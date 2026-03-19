use crate::error::{PbsError, Result};
use reqwest::blocking::Client;
use rustls::client::danger::{HandshakeSignatureValid, ServerCertVerified, ServerCertVerifier};
use rustls::pki_types::{CertificateDer, ServerName, UnixTime};
use rustls::{DigitallySignedStruct, SignatureScheme};
use sha2::{Digest, Sha256};
use std::fmt::Write as _;
use std::sync::{Arc, Once};
use std::time::Duration;

pub const FINGERPRINT_LEN: usize = 32;

pub fn ensure_rustls_provider() {
    static INSTALL: Once = Once::new();
    INSTALL.call_once(|| {
        let _ = rustls::crypto::aws_lc_rs::default_provider().install_default();
    });
}

pub fn parse_fingerprint(value: &str) -> Result<[u8; FINGERPRINT_LEN]> {
    let hex: String = value
        .chars()
        .filter(|c| c.is_ascii_hexdigit())
        .map(|c| c.to_ascii_lowercase())
        .collect();

    if hex.len() != FINGERPRINT_LEN * 2 {
        return Err(PbsError::InvalidConfig(format!(
            "invalid SHA-256 fingerprint length: expected {} hex digits",
            FINGERPRINT_LEN * 2
        )));
    }

    let mut bytes = [0u8; FINGERPRINT_LEN];
    for (index, chunk) in hex.as_bytes().chunks_exact(2).enumerate() {
        let pair = std::str::from_utf8(chunk)
            .map_err(|_| PbsError::InvalidConfig("fingerprint contains invalid utf-8".into()))?;
        bytes[index] = u8::from_str_radix(pair, 16)
            .map_err(|_| PbsError::InvalidConfig("fingerprint contains invalid hex".into()))?;
    }

    Ok(bytes)
}

pub fn format_fingerprint(bytes: &[u8; FINGERPRINT_LEN]) -> String {
    let mut out = String::with_capacity((FINGERPRINT_LEN * 3) - 1);
    for (index, byte) in bytes.iter().enumerate() {
        if index > 0 {
            out.push(':');
        }
        write!(&mut out, "{:02x}", byte).expect("write to string");
    }
    out
}

#[derive(Debug)]
pub struct PinnedFingerprintVerifier {
    fingerprint_sha256: [u8; FINGERPRINT_LEN],
}

impl PinnedFingerprintVerifier {
    pub fn new(fingerprint_sha256: [u8; FINGERPRINT_LEN]) -> Self {
        Self { fingerprint_sha256 }
    }
}

impl ServerCertVerifier for PinnedFingerprintVerifier {
    fn verify_server_cert(
        &self,
        end_entity: &CertificateDer<'_>,
        _intermediates: &[CertificateDer<'_>],
        _server_name: &ServerName<'_>,
        _ocsp_response: &[u8],
        _now: UnixTime,
    ) -> std::result::Result<ServerCertVerified, rustls::Error> {
        let actual: [u8; FINGERPRINT_LEN] = Sha256::digest(end_entity.as_ref()).into();
        if actual != self.fingerprint_sha256 {
            return Err(rustls::Error::General(format!(
                "server certificate fingerprint mismatch: expected {}, got {}",
                format_fingerprint(&self.fingerprint_sha256),
                format_fingerprint(&actual),
            )));
        }

        Ok(ServerCertVerified::assertion())
    }

    fn verify_tls12_signature(
        &self,
        _message: &[u8],
        _cert: &CertificateDer<'_>,
        _dss: &DigitallySignedStruct,
    ) -> std::result::Result<HandshakeSignatureValid, rustls::Error> {
        Ok(HandshakeSignatureValid::assertion())
    }

    fn verify_tls13_signature(
        &self,
        _message: &[u8],
        _cert: &CertificateDer<'_>,
        _dss: &DigitallySignedStruct,
    ) -> std::result::Result<HandshakeSignatureValid, rustls::Error> {
        Ok(HandshakeSignatureValid::assertion())
    }

    fn supported_verify_schemes(&self) -> Vec<SignatureScheme> {
        vec![
            SignatureScheme::RSA_PKCS1_SHA1,
            SignatureScheme::ECDSA_SHA1_Legacy,
            SignatureScheme::RSA_PKCS1_SHA256,
            SignatureScheme::ECDSA_NISTP256_SHA256,
            SignatureScheme::RSA_PKCS1_SHA384,
            SignatureScheme::ECDSA_NISTP384_SHA384,
            SignatureScheme::RSA_PKCS1_SHA512,
            SignatureScheme::ECDSA_NISTP521_SHA512,
            SignatureScheme::RSA_PSS_SHA256,
            SignatureScheme::RSA_PSS_SHA384,
            SignatureScheme::RSA_PSS_SHA512,
            SignatureScheme::ED25519,
            SignatureScheme::ED448,
        ]
    }
}

pub fn build_hyper_tls_config(fingerprint_sha256: [u8; FINGERPRINT_LEN]) -> rustls::ClientConfig {
    ensure_rustls_provider();
    rustls::ClientConfig::builder()
        .dangerous()
        .with_custom_certificate_verifier(Arc::new(PinnedFingerprintVerifier::new(
            fingerprint_sha256,
        )))
        .with_no_client_auth()
}

pub fn build_blocking_client(
    fingerprint_sha256: [u8; FINGERPRINT_LEN],
    timeout: Duration,
) -> Result<Client> {
    ensure_rustls_provider();
    let mut tls_config = rustls::ClientConfig::builder()
        .dangerous()
        .with_custom_certificate_verifier(Arc::new(PinnedFingerprintVerifier::new(
            fingerprint_sha256,
        )))
        .with_no_client_auth();
    tls_config.alpn_protocols.push(b"h2".to_vec());
    tls_config.alpn_protocols.push(b"http/1.1".to_vec());

    Client::builder()
        .timeout(timeout)
        .http1_only()
        .use_preconfigured_tls(Some(tls_config))
        .tls_info(true)
        .build()
        .map_err(|err| PbsError::Transport(format!("build pinned reqwest client: {err}")))
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn fingerprint_roundtrip() {
        let parsed = parse_fingerprint(
            "97:c5:31:63:33:06:a9:89:26:1d:54:f6:9e:2a:0d:07:28:04:1e:35:96:1d:c3:40:75:30:0c:fd:ba:9e:21:ca",
        )
        .expect("parse");
        assert_eq!(
            format_fingerprint(&parsed),
            "97:c5:31:63:33:06:a9:89:26:1d:54:f6:9e:2a:0d:07:28:04:1e:35:96:1d:c3:40:75:30:0c:fd:ba:9e:21:ca"
        );
    }
}
