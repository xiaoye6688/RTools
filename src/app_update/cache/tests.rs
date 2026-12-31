use super::*;
use crate::app_update::{RELEASES, rate_limit, tests::release};
use tempfile::tempdir;

fn query(
    dir: &Path,
    time: u64,
    manual: bool,
    current: &str,
    request: impl FnOnce() -> Result<Metadata, Failure>,
) -> Report {
    super::query(dir, time, manual, current, |_| request())
}

const NOW: u64 = 1_800_000_000;
const VERSION: &str = "0.1.3";

fn latest() -> Result<Metadata, Failure> {
    serde_json::from_value(release()).map_err(|_| "测试数据错误".into())
}

fn offline() -> Result<Metadata, Failure> {
    panic!("不应发起网络请求")
}

#[test]
fn old_snapshots_without_asset_digests_are_refreshed() {
    let dir = tempdir().unwrap();
    let mut legacy = release();
    for asset in legacy["assets"].as_array_mut().unwrap() {
        asset.as_object_mut().unwrap().remove("digest");
    }
    let old = query(dir.path(), NOW, false, VERSION, || {
        Ok(serde_json::from_value(legacy).unwrap())
    });
    assert!(old.available.unwrap().download.is_none());
    let fresh = query(dir.path(), NOW + 30, false, VERSION, latest);
    assert_eq!(fresh.next.as_secs(), INTERVAL);
    if cfg!(any(windows, target_os = "macos")) {
        assert!(fresh.available.unwrap().download.is_some());
    }
}

#[test]
fn restart_reuses_release_until_due_and_rechecks_installed_version() {
    let d = tempdir().unwrap();
    let first = query(d.path(), NOW, false, VERSION, latest);
    let again = query(d.path(), NOW + 20, false, VERSION, offline);
    assert_eq!(again.checked_at, NOW);
    assert_eq!(first.available, again.available);
    assert_eq!(again.next.as_secs(), INTERVAL - 20);
    assert_eq!(again.available.unwrap().version, "0.10.2");
    let upgraded = query(d.path(), NOW + 30, false, "0.10.2", offline);
    assert!(upgraded.available.is_none() && upgraded.warning.is_none());
    let due = query(d.path(), NOW + INTERVAL, false, VERSION, latest);
    assert_eq!(due.next.as_secs(), INTERVAL);
}

#[test]
fn failed_manual_check_keeps_previous_notice_and_delays_background_retries() {
    let d = tempdir().unwrap();
    let first = query(d.path(), NOW, false, VERSION, latest);
    let failed = query(d.path(), NOW + 10, true, VERSION, || Err("断网".into()));
    assert_eq!(failed.warning, Some("断网".into()));
    assert_eq!(failed.available, first.available);
    let waiting = query(d.path(), NOW + 30, false, VERSION, offline);
    assert_eq!(waiting.next.as_secs(), RETRY - 20);
    assert_eq!(waiting.available, first.available);
    let retried = query(d.path(), NOW + 10 + RETRY, false, VERSION, latest);
    assert!(retried.warning.is_none());
    assert_eq!(retried.next.as_secs(), INTERVAL);
    query(d.path(), NOW + RETRY + 20, true, VERSION, || {
        Err("断网".into())
    });
    assert!(
        query(d.path(), NOW + RETRY + 21, true, VERSION, latest)
            .warning
            .is_none()
    );
}

#[test]
fn respects_server_cooldown_even_for_manual_checks() {
    let d = tempdir().unwrap();
    let mut headers = ureq::http::HeaderMap::new();
    headers.insert("x-ratelimit-remaining", "0".parse().unwrap());
    headers.insert("x-ratelimit-reset", (NOW + 600).into());
    assert_eq!(rate_limit(&headers, NOW), Failure::RetryAt(NOW + 600));
    headers.insert("retry-after", "300".parse().unwrap());
    let failed = query(d.path(), NOW, false, VERSION, || {
        Err(rate_limit(&headers, NOW))
    });
    assert_eq!(failed.next.as_secs(), 600);
    let blocked = query(d.path(), NOW + 100, true, VERSION, offline);
    assert_eq!(blocked.warning, Some(Failure::RetryAt(NOW + 600)));
    assert_eq!(blocked.next.as_secs(), 500);
    assert!(
        query(d.path(), NOW + 600, false, VERSION, latest)
            .warning
            .is_none()
    );
}

#[test]
fn accepts_delta_seconds_or_http_date_and_ignores_unrelated_quota_reset() {
    let mut headers = ureq::http::HeaderMap::new();
    headers.insert("x-ratelimit-remaining", "5".parse().unwrap());
    headers.insert("x-ratelimit-reset", (NOW + 3600).into());
    headers.insert("retry-after", "300".parse().unwrap());
    assert_eq!(rate_limit(&headers, NOW), Failure::RetryAt(NOW + 300));
    headers.insert(
        "retry-after",
        "Wed, 21 Oct 2015 07:28:00 GMT".parse().unwrap(),
    );
    assert_eq!(
        rate_limit(&headers, 1_445_412_000),
        Failure::RetryAt(1_445_412_480)
    );
    headers.insert("retry-after", "invalid".parse().unwrap());
    assert_eq!(rate_limit(&headers, NOW), Failure::RetryAt(NOW + RETRY));
    headers.insert("retry-after", u64::MAX.into());
    assert_eq!(rate_limit(&headers, NOW), Failure::RetryAt(NOW + RETRY));
}

#[test]
fn shared_limit_without_a_failure_timestamp_still_blocks_requests() {
    let d = tempdir().unwrap();
    Snapshot {
        checked_at: NOW - 2 * 86400,
        metadata: Some(latest().unwrap()),
        failed_at: None,
        limited_until: NOW + 3600,
        sources: Some(Cooldowns::default()),
    }
    .save(d.path())
    .unwrap();
    for manual in [true, false] {
        let waiting = query(d.path(), NOW, manual, "0.10.2", offline);
        assert_eq!(waiting.warning, Some(Failure::RetryAt(NOW + 3600)));
        assert!(waiting.available.is_none());
    }
    let fresh = query(d.path(), NOW + 3600, false, "0.10.2", latest);
    assert!(fresh.warning.is_none() && fresh.available.is_none());
}

#[test]
fn upgrading_during_an_api_limit_immediately_tries_the_release_link() {
    let d = tempdir().unwrap();
    let snapshot = serde_json::json!({
        "checked_at": NOW - 60, "metadata": release(), "failed_at": NOW - 10,
        "limited_until": NOW + 600
    });
    fs::write(d.path().join(CACHE), snapshot.to_string()).unwrap();
    let report = super::query(d.path(), NOW, false, VERSION, |limits| {
        assert_eq!(limits.api, NOW + 600);
        assert_eq!(limits.web, 0);
        latest()
    });
    assert!(report.warning.is_none());
    assert!(report.available.is_some());
    assert_eq!(report.checked_at, NOW);
    let saved = Snapshot::load(d.path()).unwrap();
    assert_eq!(saved.sources.unwrap().api, NOW + 600);
    assert_eq!(saved.limited_until, 0);
}

#[test]
fn repeated_limits_back_off_across_restarts_and_success_resets_delay() {
    let d = tempdir().unwrap();
    let until = NOW + 2 * 86400;
    query(d.path(), NOW, false, VERSION, || {
        Err(Failure::RetryAt(until))
    });
    let waiting = query(d.path(), NOW + 1, true, VERSION, offline);
    assert_eq!(waiting.next.as_secs(), 2 * 86400 - 1);
    let again = query(d.path(), until, false, VERSION, || {
        Err(Failure::RetryAt(until + 60))
    });
    assert_eq!(again.next.as_secs(), INTERVAL);
    let due = until + INTERVAL;
    query(d.path(), due - 1, true, VERSION, offline);
    query(d.path(), due, true, VERSION, latest);
    let first = query(d.path(), due + 10, true, VERSION, || {
        Err(Failure::RetryAt(due + 70))
    });
    assert_eq!(first.next.as_secs(), 60);
}

#[test]
fn background_failure_keeps_only_bounded_revalidated_newer_releases() {
    let d = tempdir().unwrap();
    let first = query(d.path(), NOW, false, VERSION, latest);
    let due = NOW + INTERVAL;
    let failed = query(d.path(), due, false, VERSION, || {
        Err(Failure::RetryAt(due + 300))
    });
    assert_eq!(failed.checked_at, NOW);
    assert_eq!(failed.available, first.available);
    let restart = query(d.path(), due + 10, false, VERSION, offline);
    assert_eq!(restart.checked_at, NOW);
    assert_eq!(restart.available, first.available);
    let upgraded = query(d.path(), due + 20, false, "0.10.2", offline);
    assert!(upgraded.available.is_none() && upgraded.warning.is_some());
    let expired = query(d.path(), NOW + FALLBACK_AGE, false, VERSION, || {
        Err("断网".into())
    });
    assert!(expired.available.is_none() && expired.warning.is_some());
}

#[test]
fn malformed_future_or_tampered_snapshots_do_not_supply_untrusted_urls() {
    let d = tempdir().unwrap();
    let file = d.path().join(CACHE);
    fs::write(&file, "invalid").unwrap();
    query(d.path(), NOW, false, VERSION, latest);
    let mut snapshot = Snapshot::load(d.path()).unwrap();
    snapshot.metadata.as_mut().unwrap().html_url = "https://example.org/fake".into();
    snapshot.save(d.path()).unwrap();
    let failed = query(d.path(), NOW + 1, false, VERSION, || Err("断网".into()));
    assert!(failed.available.is_none());
    let safe = query(d.path(), NOW + 2, true, VERSION, latest);
    assert_eq!(
        safe.available.unwrap().page,
        format!("{RELEASES}/tag/rust-v0.10.2")
    );
    let rollback = query(d.path(), NOW - 1, false, VERSION, || Err("断网".into()));
    assert!(rollback.warning.is_some() && rollback.available.is_none());
    let no_dir = query(&file, NOW, false, VERSION, latest);
    assert!(no_dir.available.is_some());
}
