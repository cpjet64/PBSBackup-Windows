use anyhow::Result;
use pbs_compat::{
    live_smoke_guard, live_test_guard, LivePbsClient, LivePbsConfig, UpgradeProbeOutcome,
};

#[test]
#[ignore]
fn version_endpoint_is_reachable() -> Result<()> {
    live_test_guard()?;
    let config = LivePbsConfig::from_env()?;
    assert!(
        config.has_auth(),
        "set PBS_TEST_TOKEN_ID and PBS_TEST_TOKEN_SECRET"
    );
    let client = LivePbsClient::new(config)?;
    let version = client.version()?;
    eprintln!("PBS version payload: {version}");
    Ok(())
}

#[test]
#[ignore]
fn datastore_list_is_reachable() -> Result<()> {
    live_test_guard()?;
    let config = LivePbsConfig::from_env()?;
    assert!(
        config.has_auth(),
        "set PBS_TEST_TOKEN_ID and PBS_TEST_TOKEN_SECRET"
    );
    let client = LivePbsClient::new(config)?;
    let datastores = client.datastore_names()?;
    eprintln!("PBS datastores: {datastores:?}");
    Ok(())
}

#[test]
#[ignore]
fn default_datastore_is_configured() -> Result<()> {
    live_test_guard()?;
    let config = LivePbsConfig::from_env()?;
    assert!(
        config.has_auth(),
        "set PBS_TEST_TOKEN_ID and PBS_TEST_TOKEN_SECRET"
    );
    assert_eq!(config.repository(), "10.0.2.21:ZFS-Pool");
    let client = LivePbsClient::new(config)?;
    let datastore = client.selected_datastore().to_string();
    assert_eq!(datastore, "ZFS-Pool");
    eprintln!("PBS datastore selected: {datastore}");
    Ok(())
}

#[test]
#[ignore]
fn backup_protocol_upgrade_is_reachable() -> Result<()> {
    live_smoke_guard()?;
    let config = LivePbsConfig::from_env()?;
    assert!(
        config.has_auth(),
        "set PBS_TEST_TOKEN_ID and PBS_TEST_TOKEN_SECRET"
    );
    let client = LivePbsClient::new(config)?;
    let outcome = client.ping_backup_endpoint()?;
    assert!(
        matches!(outcome, UpgradeProbeOutcome::Upgraded { .. }),
        "backup upgrade probe returned unexpected outcome: {outcome:?}"
    );
    eprintln!("PBS backup upgrade outcome: {outcome:?}");
    Ok(())
}

#[test]
#[ignore]
fn reader_protocol_upgrade_is_reachable() -> Result<()> {
    live_smoke_guard()?;
    let config = LivePbsConfig::from_env()?;
    assert!(
        config.has_auth(),
        "set PBS_TEST_TOKEN_ID and PBS_TEST_TOKEN_SECRET"
    );
    let client = LivePbsClient::new(config)?;
    let outcome = client.ping_reader_endpoint()?;
    assert!(
        matches!(outcome, UpgradeProbeOutcome::Upgraded { .. }),
        "reader upgrade probe returned unexpected outcome: {outcome:?}"
    );
    eprintln!("PBS reader upgrade outcome: {outcome:?}");
    Ok(())
}
