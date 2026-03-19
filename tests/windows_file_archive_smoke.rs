#![cfg(windows)]

#[test]
#[ignore]
fn windows_file_archive_smoke_is_scaffolded_only() {
    assert!(std::env::var("PBS_RUN_WINDOWS_INTEGRATION").ok().as_deref() == Some("1"));
}
