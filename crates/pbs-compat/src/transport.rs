use crate::config::{PbsClientConfig, TransferLimits};
use crate::error::{PbsError, Result};
use crate::protocol::{backup_endpoint, build_url, protocol_name, query_pairs, SnapshotId};
use crate::tls::build_hyper_tls_config;
use async_trait::async_trait;
use bytes::Bytes;
use http::header::{HeaderValue, AUTHORIZATION, CONNECTION, UPGRADE};
use http::{Method, Request};
use http_body_util::{BodyExt, Empty};
use hyper_rustls::HttpsConnectorBuilder;
use hyper_util::client::legacy::Client as HyperClient;
use hyper_util::rt::TokioExecutor;
use std::sync::Arc;
use std::time::{Duration, Instant};
use tokio::sync::Mutex;
use tokio::time::sleep;

const BODY_CHUNK_SIZE: usize = 64 * 1024;

#[derive(Clone, Debug, PartialEq, Eq)]
pub struct SessionRequest {
    pub method: Method,
    pub path: String,
    pub query: Vec<(String, String)>,
    pub content_type: Option<String>,
    pub body: Bytes,
}

#[derive(Clone, Debug, PartialEq, Eq)]
pub struct SessionResponse {
    pub status: u16,
    pub body: Bytes,
}

#[async_trait]
pub trait SessionTransport: Send {
    async fn request(&mut self, request: SessionRequest) -> Result<SessionResponse>;
}

#[async_trait]
pub trait TransportFactory: Send + Sync {
    async fn connect(
        &self,
        config: &PbsClientConfig,
        snapshot: &SnapshotId,
    ) -> Result<Box<dyn SessionTransport>>;
}

pub struct NetworkTransportFactory;

#[async_trait]
impl TransportFactory for NetworkTransportFactory {
    async fn connect(
        &self,
        config: &PbsClientConfig,
        snapshot: &SnapshotId,
    ) -> Result<Box<dyn SessionTransport>> {
        let fingerprint = config.fingerprint_sha256.ok_or_else(|| {
            PbsError::InvalidConfig(
                "fingerprint_sha256 is required for upgraded backup transport".into(),
            )
        })?;

        let status = probe_upgrade(UpgradeProbeRequest {
            base_url: &config.base_url,
            path: backup_endpoint(),
            protocol: protocol_name(false),
            query: &query_pairs(&config.datastore, config.namespace.as_deref(), snapshot),
            authorization: config.auth.authorization_header().as_deref(),
            fingerprint_sha256: fingerprint,
        })
        .await?;

        if status.status != 101 {
            return Err(PbsError::Http {
                status: status.status,
                body: String::from_utf8_lossy(&status.body).trim().to_string(),
            });
        }

        let sender = connect_h2_session(
            &config.base_url,
            backup_endpoint(),
            protocol_name(false),
            &query_pairs(&config.datastore, config.namespace.as_deref(), snapshot),
            config.auth.authorization_header().as_deref(),
            fingerprint,
        )
        .await?;

        Ok(Box::new(NetworkSessionTransport {
            sender: Arc::new(Mutex::new(sender)),
            authorization: config.auth.authorization_header(),
            limits: config
                .transfer_limits
                .as_ref()
                .map(TransferLimiterSet::from_config),
        }))
    }
}

#[derive(Debug)]
struct NetworkSessionTransport {
    sender: Arc<Mutex<h2::client::SendRequest<Bytes>>>,
    authorization: Option<String>,
    limits: Option<TransferLimiterSet>,
}

#[async_trait]
impl SessionTransport for NetworkSessionTransport {
    async fn request(&mut self, request: SessionRequest) -> Result<SessionResponse> {
        let path = if request.path.starts_with('/') {
            request.path
        } else {
            format!("/{}", request.path)
        };
        let uri = if request.query.is_empty() {
            path
        } else {
            let mut uri = path;
            uri.push('?');
            for (index, (key, value)) in request.query.iter().enumerate() {
                if index > 0 {
                    uri.push('&');
                }
                uri.push_str(&crate::protocol::encode_query_component(key));
                uri.push('=');
                uri.push_str(&crate::protocol::encode_query_component(value));
            }
            uri
        };

        let mut builder = Request::builder().method(request.method).uri(uri);
        if let Some(content_type) = request.content_type.as_deref() {
            builder = builder.header(http::header::CONTENT_TYPE, content_type);
        }
        if let Some(authorization) = self.authorization.as_deref() {
            builder = builder.header(AUTHORIZATION, authorization);
        }

        let request_body = request.body.clone();
        let request = builder
            .body(())
            .map_err(|err| PbsError::Transport(format!("build h2 request: {err}")))?;
        let (response_future, mut send_stream) = {
            let mut sender = self.sender.lock().await;
            sender
                .send_request(request, request_body.is_empty())
                .map_err(|err| PbsError::Transport(format!("send h2 request: {err}")))?
        };
        if !request_body.is_empty() {
            let upload = self.limits.as_ref().map(|limits| limits.upload.clone());
            let mut offset = 0usize;
            while offset < request_body.len() {
                let end = (offset + BODY_CHUNK_SIZE).min(request_body.len());
                let chunk = request_body.slice(offset..end);
                if let Some(limiter) = &upload {
                    limiter.acquire(chunk.len()).await?;
                }
                let eos = end == request_body.len();
                send_stream
                    .send_data(chunk, eos)
                    .map_err(|err| PbsError::Transport(format!("send h2 request body: {err}")))?;
                offset = end;
            }
        }

        let response = response_future
            .await
            .map_err(|err| PbsError::Transport(format!("receive h2 response: {err}")))?;
        let status = response.status().as_u16();
        let mut body = response.into_body();
        let mut bytes = Vec::new();
        let download = self.limits.as_ref().map(|limits| limits.download.clone());
        while let Some(chunk) = body.data().await {
            let chunk = chunk.map_err(|err| PbsError::Transport(format!("read h2 body: {err}")))?;
            if let Some(limiter) = &download {
                limiter.acquire(chunk.len()).await?;
            }
            bytes.extend_from_slice(&chunk);
        }

        Ok(SessionResponse {
            status,
            body: Bytes::from(bytes),
        })
    }
}

#[derive(Clone, Debug)]
struct TransferLimiterSet {
    upload: RateLimiter,
    download: RateLimiter,
}

impl TransferLimiterSet {
    fn from_config(config: &TransferLimits) -> Self {
        Self {
            upload: RateLimiter::new(config.upload_bytes_per_sec),
            download: RateLimiter::new(config.download_bytes_per_sec),
        }
    }
}

#[derive(Clone, Debug)]
struct RateLimiter {
    rate: Option<u64>,
    state: Arc<Mutex<RateLimiterState>>,
}

#[derive(Clone, Debug)]
struct RateLimiterState {
    tokens: f64,
    last: Instant,
}

impl RateLimiter {
    fn new(rate: Option<u64>) -> Self {
        Self {
            rate,
            state: Arc::new(Mutex::new(RateLimiterState {
                tokens: rate.unwrap_or(0) as f64,
                last: Instant::now(),
            })),
        }
    }

    async fn acquire(&self, bytes: usize) -> Result<()> {
        let Some(rate) = self.rate else {
            return Ok(());
        };
        if bytes == 0 {
            return Ok(());
        }

        loop {
            let wait = {
                let mut state = self.state.lock().await;
                let now = Instant::now();
                let elapsed = now.saturating_duration_since(state.last);
                state.last = now;
                let refill = elapsed.as_secs_f64() * rate as f64;
                state.tokens = (state.tokens + refill).min(rate as f64);
                let needed = bytes as f64;
                if state.tokens >= needed {
                    state.tokens -= needed;
                    None
                } else {
                    let deficit = needed - state.tokens;
                    state.tokens = 0.0;
                    Some(Duration::from_secs_f64(deficit / rate as f64))
                }
            };

            if let Some(wait) = wait {
                sleep(wait).await;
            } else {
                return Ok(());
            }
        }
    }
}

async fn connect_h2_session(
    base_url: &str,
    path: &str,
    protocol: &str,
    query: &[(String, String)],
    authorization: Option<&str>,
    fingerprint_sha256: [u8; 32],
) -> Result<h2::client::SendRequest<Bytes>> {
    let url = build_url(base_url, path, query);
    let https = HttpsConnectorBuilder::new()
        .with_tls_config(build_hyper_tls_config(fingerprint_sha256))
        .https_or_http()
        .enable_http1()
        .build();
    let client: HyperClient<_, Empty<Bytes>> =
        HyperClient::builder(TokioExecutor::new()).build(https);

    let mut request = Request::builder()
        .method("GET")
        .uri(url)
        .header("User-Agent", "proxmox-backup-client/1.0")
        .header(CONNECTION, HeaderValue::from_static("upgrade"))
        .header(
            UPGRADE,
            HeaderValue::from_str(protocol)
                .map_err(|err| PbsError::InvalidConfig(format!("invalid protocol name: {err}")))?,
        )
        .body(Empty::<Bytes>::new())
        .map_err(|err| PbsError::Transport(format!("build upgrade request: {err}")))?;

    if let Some(authorization) = authorization {
        request.headers_mut().insert(
            AUTHORIZATION,
            HeaderValue::from_str(authorization)
                .map_err(|err| PbsError::InvalidConfig(format!("invalid auth header: {err}")))?,
        );
    }

    let mut response = client
        .request(request)
        .await
        .map_err(|err| PbsError::Transport(format!("send upgrade request: {err}")))?;
    if response.status() != 101 {
        let status = response.status().as_u16();
        let body = response
            .into_body()
            .collect()
            .await
            .map_err(|err| PbsError::Transport(format!("read upgrade response: {err}")))?
            .to_bytes();
        return Err(PbsError::Http {
            status,
            body: String::from_utf8_lossy(&body).trim().to_string(),
        });
    }

    let upgraded = hyper::upgrade::on(&mut response)
        .await
        .map_err(|err| PbsError::Transport(format!("upgrade HTTP connection: {err}")))?;
    let io = hyper_util::rt::TokioIo::new(upgraded);
    let (sender, connection) = h2::client::handshake(io)
        .await
        .map_err(|err| PbsError::Transport(format!("start h2 session: {err}")))?;
    tokio::spawn(async move {
        if let Err(err) = connection.await {
            eprintln!("PBS h2 session terminated: {err}");
        }
    });
    Ok(sender)
}

pub async fn probe_upgrade(request: UpgradeProbeRequest<'_>) -> Result<SessionResponse> {
    let url = build_url(request.base_url, request.path, request.query);
    let https = HttpsConnectorBuilder::new()
        .with_tls_config(build_hyper_tls_config(request.fingerprint_sha256))
        .https_or_http()
        .enable_http1()
        .build();
    let client: HyperClient<_, Empty<Bytes>> =
        HyperClient::builder(TokioExecutor::new()).build(https);

    let mut http_request = Request::builder()
        .method("GET")
        .uri(url)
        .header("User-Agent", "proxmox-backup-client/1.0")
        .header(CONNECTION, HeaderValue::from_static("upgrade"))
        .header(
            UPGRADE,
            HeaderValue::from_str(request.protocol)
                .map_err(|err| PbsError::InvalidConfig(format!("invalid protocol name: {err}")))?,
        )
        .body(Empty::<Bytes>::new())
        .map_err(|err| PbsError::Transport(format!("build upgrade request: {err}")))?;

    if let Some(authorization) = request.authorization {
        http_request.headers_mut().insert(
            AUTHORIZATION,
            HeaderValue::from_str(authorization)
                .map_err(|err| PbsError::InvalidConfig(format!("invalid auth header: {err}")))?,
        );
    }

    let response = client
        .request(http_request)
        .await
        .map_err(|err| PbsError::Transport(format!("send upgrade request: {err}")))?;

    let status = response.status().as_u16();
    let body = response
        .into_body()
        .collect()
        .await
        .map_err(|err| PbsError::Transport(format!("read upgrade response: {err}")))?
        .to_bytes();

    Ok(SessionResponse { status, body })
}

#[derive(Clone, Copy, Debug)]
pub struct UpgradeProbeRequest<'a> {
    pub base_url: &'a str,
    pub path: &'a str,
    pub protocol: &'a str,
    pub query: &'a [(String, String)],
    pub authorization: Option<&'a str>,
    pub fingerprint_sha256: [u8; 32],
}
