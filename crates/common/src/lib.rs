pub mod config;
pub mod rpc;
pub mod status;

pub const SERVICE_PIPE_NAME: &str = r"\\.\pipe\pbsbackup-agent";
pub const PROTOCOL_VERSION: u32 = 1;

pub fn json<T: serde::Serialize>(value: &T) -> anyhow::Result<String> {
    Ok(serde_json::to_string_pretty(value)?)
}
