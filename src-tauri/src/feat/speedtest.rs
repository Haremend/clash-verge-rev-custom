use crate::{
    cmd::CommandFailure,
    config::Config,
    core::handle::Handle,
    enhance::speed_test::{listener_endpoint, SPEED_TEST_GROUP},
};
use anyhow::{Result, ensure};
use clash_verge_network::{DownloadMeasurement, NetworkClient};
use serde::Serialize;
use std::time::Duration;
use tokio::sync::Mutex;

const DEFAULT_SPEED_TEST_URL: &str = "https://speed.cloudflare.com/__down?bytes=25000000";
const DEFAULT_SPEED_TEST_DURATION: u16 = 5;
const MIN_SPEED_TEST_DURATION: u16 = 3;
const MAX_SPEED_TEST_DURATION: u16 = 15;
const MIN_SPEED_TEST_BYTES: u64 = 64 * 1024;
const MAX_SPEED_TEST_BYTES: u64 = 512 * 1024 * 1024;
const SPEED_TEST_STALL: Duration = Duration::from_secs(10);

static SPEED_TEST_LOCK: Mutex<()> = Mutex::const_new(());

#[derive(Debug, Clone, PartialEq, Serialize, specta::Type)]
#[serde(rename_all = "camelCase")]
pub struct SpeedTestReport {
    pub group_name: String,
    pub node_name: String,
    pub bytes: u64,
    pub elapsed_ms: u64,
    pub bytes_per_second: f64,
}

pub async fn test_current_group(group_name: String) -> Result<SpeedTestReport, CommandFailure> {
    let (test_url, duration) = read_settings().await.map_err(CommandFailure::plain)?;
    ensure_group(&group_name).await.map_err(CommandFailure::plain)?;
    let (port, username, password) = listener_endpoint().map_err(CommandFailure::plain)?;

    let _test_guard = SPEED_TEST_LOCK.lock().await;
    let mihomo = Handle::mihomo();
    let node_name = mihomo
        .get_proxy_by_name(&group_name)
        .await
        .map_err(CommandFailure::plain)?
        .now
        .filter(|name| !name.is_empty())
        .ok_or_else(|| CommandFailure::plain("current proxy group has no active node"))?;

    if let Err(error) = mihomo
        .select_node_for_group(SPEED_TEST_GROUP, &group_name)
        .await
    {
        return Err(CommandFailure::plain(error));
    }

    let measurement = measure(&test_url, duration, port, username, password).await;
    let restore_result = mihomo.select_node_for_group(SPEED_TEST_GROUP, "DIRECT").await;
    let measurement = measurement.map_err(CommandFailure::plain)?;
    restore_result.map_err(CommandFailure::plain)?;

    if measurement.bytes < MIN_SPEED_TEST_BYTES {
        return Err(CommandFailure::plain(format!(
            "speed test received only {} bytes",
            measurement.bytes
        )));
    }
    let elapsed_seconds = measurement.elapsed.as_secs_f64();
    if elapsed_seconds <= f64::EPSILON {
        return Err(CommandFailure::plain("speed test completed too quickly"));
    }

    Ok(SpeedTestReport {
        group_name,
        node_name,
        bytes: measurement.bytes,
        elapsed_ms: measurement.elapsed.as_millis().min(u128::from(u64::MAX)) as u64,
        bytes_per_second: measurement.bytes as f64 / elapsed_seconds,
    })
}

async fn read_settings() -> Result<(String, Duration)> {
    let verge = Config::verge().await.latest_arc();
    test_settings(verge.speed_test_url.as_deref(), verge.speed_test_duration)
}

fn test_settings(url: Option<&str>, duration_seconds: Option<u16>) -> Result<(String, Duration)> {
    let url = url
        .map(str::trim)
        .filter(|url| !url.is_empty())
        .unwrap_or(DEFAULT_SPEED_TEST_URL);
    let parsed = reqwest::Url::parse(url)?;
    ensure!(
        matches!(parsed.scheme(), "http" | "https") && parsed.host_str().is_some(),
        "speed test URL must be an absolute http or https URL"
    );

    let seconds = duration_seconds.unwrap_or(DEFAULT_SPEED_TEST_DURATION);
    ensure!(
        (MIN_SPEED_TEST_DURATION..=MAX_SPEED_TEST_DURATION).contains(&seconds),
        "speed test duration must be between {MIN_SPEED_TEST_DURATION} and {MAX_SPEED_TEST_DURATION} seconds"
    );
    Ok((url.to_owned(), Duration::from_secs(u64::from(seconds))))
}

async fn ensure_group(group_name: &str) -> Result<()> {
    ensure!(
        group_name != SPEED_TEST_GROUP,
        "the internal speed test group cannot be tested"
    );
    let proxy = Handle::mihomo().get_proxy_by_name(group_name).await?;
    ensure!(
        proxy.all.is_some(),
        "the selected target is not a proxy group"
    );
    Ok(())
}

async fn measure(
    url: &str,
    duration: Duration,
    port: u16,
    username: &str,
    password: &str,
) -> Result<DownloadMeasurement> {
    let proxy = format!("http://{username}:{password}@127.0.0.1:{port}");
    let client = NetworkClient::builder()
        .proxy(Some(proxy))
        .user_agent(Some(format!("clash-verge/v{}", env!("CARGO_PKG_VERSION"))))
        .timeout_secs(None)
        .build()?;
    client
        .measure_download(url, duration, MAX_SPEED_TEST_BYTES, SPEED_TEST_STALL)
        .await
}

#[cfg(test)]
mod tests {
    use super::{
        DEFAULT_SPEED_TEST_DURATION,
        DEFAULT_SPEED_TEST_URL,
        MAX_SPEED_TEST_DURATION,
        MIN_SPEED_TEST_DURATION,
        test_settings,
    };

    #[test]
    fn uses_defaults_for_missing_settings() {
        let (url, duration) = test_settings(None, None).expect("defaults should be valid");
        assert_eq!(url, DEFAULT_SPEED_TEST_URL);
        assert_eq!(duration.as_secs(), u64::from(DEFAULT_SPEED_TEST_DURATION));
    }

    #[test]
    fn rejects_unsupported_schemes_and_durations() {
        assert!(test_settings(Some("ftp://example.com/file"), Some(5)).is_err());
        assert!(
            test_settings(
                Some("https://example.com/file"),
                Some(MIN_SPEED_TEST_DURATION - 1),
            )
            .is_err()
        );
        assert!(
            test_settings(
                Some("https://example.com/file"),
                Some(MAX_SPEED_TEST_DURATION + 1),
            )
            .is_err()
        );
    }
}
