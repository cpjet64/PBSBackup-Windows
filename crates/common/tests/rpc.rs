use common::{
    config::{BackupJobConfig, RecoveryMediaConfig, RepositoryConfig, RestoreJobConfig},
    json,
    rpc::{authorize_rpc, AuthorizationError, CallerContext, RpcRequest, RpcResponse, ServiceRole},
};

fn repo() -> RepositoryConfig {
    RepositoryConfig {
        server: "pbs.example.local".to_string(),
        datastore: "windows".to_string(),
        namespace: Some("prod".to_string()),
        auth_id: "agent@pbs!windows".to_string(),
        fingerprint_sha256: None,
    }
}

#[test]
fn request_roundtrip_json() {
    let request = RpcRequest::StartRestore(RestoreJobConfig {
        snapshot: "snap".to_string(),
        repository: repo(),
        runtime: None,
        destination: r"D:\restore".to_string(),
        offline: true,
        block_delta: false,
    });
    let encoded = serde_json::to_string(&request).expect("encode");
    let decoded: RpcRequest = serde_json::from_str(&encoded).expect("decode");
    assert_eq!(request, decoded);
}

#[test]
fn common_json_helper_formats() {
    let response = RpcResponse::Completed;
    let pretty = json(&response).expect("json");
    assert!(pretty.contains("Completed"));
}

#[test]
fn rpc_authorization_requires_roles() {
    let caller = CallerContext {
        user_sid: "S-1-5-21-1".to_string(),
        roles: vec![ServiceRole::Viewer],
    };
    let request = RpcRequest::StartBackup(BackupJobConfig {
        name: "default".to_string(),
        repository: repo(),
        runtime: None,
        chunk_size: 1024,
        volumes: vec![r"C:\".to_string()],
        include_file_archive: true,
        include_esp: true,
        schedule: None,
    });
    assert!(matches!(
        authorize_rpc(&request, &caller),
        Err(AuthorizationError::MissingRole {
            required: ServiceRole::Operator,
            ..
        })
    ));
}

#[test]
fn recovery_media_request_requires_recovery_role() {
    let caller = CallerContext {
        user_sid: "S-1-5-21-1".to_string(),
        roles: vec![ServiceRole::Viewer],
    };
    let request = RpcRequest::BuildRecoveryMedia(RecoveryMediaConfig {
        output_dir: r"D:\recovery".to_string(),
        include_usb_image: true,
        include_iso_image: true,
        drivers: vec![],
    });
    assert!(matches!(
        authorize_rpc(&request, &caller),
        Err(AuthorizationError::MissingRole {
            required: ServiceRole::Recovery,
            ..
        })
    ));
}
