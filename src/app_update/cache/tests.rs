use super::*;
use crate::app_update::{RELEASES, rate_limit, tests::release};
use tempfile::tempdir;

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
    assert_eq!(failed.warning.as_deref(), Some("断网"));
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
    assert_eq!(rate_limit(&headers, NOW).cooldown, 600);
    headers.insert("retry-after", "300".parse().unwrap());
    let failed = query(d.path(), NOW, false, VERSION, || {
        Err(rate_limit(&headers, NOW))
    });
    assert_eq!(failed.next.as_secs(), 300);
    let blocked = query(d.path(), NOW + 100, true, VERSION, offline);
    assert!(blocked.warning.is_some());
    assert_eq!(blocked.next.as_secs(), 200);
    assert!(
        query(d.path(), NOW + 300, false, VERSION, latest)
            .warning
            .is_none()
    );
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
    let safe = query(d.path(), NOW + 1, false, VERSION, latest);
    assert_eq!(
        safe.available.unwrap().page,
        format!("{RELEASES}/tag/rust-v0.10.2")
    );
    let rollback = query(d.path(), NOW - 1, false, VERSION, || Err("断网".into()));
    assert!(rollback.warning.is_some() && rollback.available.is_none());
    let no_dir = query(&file, NOW, false, VERSION, latest);
    assert!(no_dir.available.is_some());
}
