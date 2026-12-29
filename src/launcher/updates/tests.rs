use super::reminders::DAY;
use super::*;
use crate::app_update::Package;

const NOW: u64 = 1_800_000_000;

fn success(available: Option<Release>) -> Report {
    Report {
        available,
        warning: None,
        next: Duration::from_secs(120),
    }
}

fn release(version: &str) -> Release {
    Release {
        version: version.into(),
        page: "notes".into(),
        download: Some(Package {
            name: "installer".into(),
            url: "https://github.com/installer".into(),
            size: 100,
            sha256: "ff".repeat(32),
        }),
        portable: None,
    }
}

fn found(trigger: Trigger, settings: &Settings, version: &str) -> Updates {
    let mut checks = Updates::default();
    assert!(checks.start(trigger, settings.check_app_updates));
    checks.finish(
        Ok(success(Some(release(version)))),
        settings.check_app_updates,
    );
    checks
}

#[test]
fn status_templates_keep_the_package_size_version_and_local_reminder_time() {
    let mut settings = Settings::default();
    let mut checks = found(Trigger::Startup, &settings, "1.2.3");
    let release = checks.available.as_mut().unwrap();
    release.download.as_mut().unwrap().size = 12_300_000;
    assert_eq!(
        checks.status(&settings, NOW),
        "12.3 MB  ·  下载后需手动安装"
    );
    assert!(checks.remind(&mut settings, Reminder::Skip, NOW));
    assert_eq!(checks.status(&settings, NOW), "已跳过 1.2.3，仍可手动检查");

    let mut checks = found(Trigger::Manual, &settings, "1.2.3");
    assert!(checks.remind(&mut settings, Reminder::Later, NOW));
    let until = std::time::UNIX_EPOCH + Duration::from_secs(NOW + DAY);
    let local = chrono::DateTime::<chrono::Local>::from(until);
    assert_eq!(
        checks.status(&settings, NOW),
        format!("已暂停提醒至 {}", local.format("%m 月 %d 日 %H:%M"))
    );
}

#[test]
fn disabled_checks_allow_manual_use_and_ignore_late_automatic_results() {
    let mut checks = Updates::default();
    assert!(!checks.start(Trigger::Startup, false));
    assert!(!checks.start(Trigger::Scheduled, false));
    assert!(checks.start(Trigger::Scheduled, true));
    assert!(!checks.start(Trigger::Manual, true));
    checks.finish(Ok(success(Some(release("1.0.1")))), false);
    assert!(checks.last_check.is_none());
    assert!(checks.available.is_none());
    assert!(checks.start(Trigger::Manual, false));
    checks.finish(Ok(success(None)), false);
    assert_eq!(checks.next, Duration::from_secs(120));
    assert_eq!(checks.status(&Settings::default(), NOW), "已是最新版本");
    assert!(!checks.start(Trigger::Startup, true));
}

#[test]
fn failure_keeps_validated_links_but_a_new_success_replaces_them() {
    let settings = Settings::default();
    let mut checks = found(Trigger::Startup, &settings, "1.0.1");
    assert!(checks.start(Trigger::Scheduled, true));
    checks.finish(Err("offline".into()), true);
    assert_eq!(checks.status(&settings, NOW), "offline");
    let current = checks.details(&settings, NOW).unwrap();
    assert_eq!(Kind::Installer.package(current).unwrap().name, "installer");
    assert!(Kind::Portable.package(current).is_none());
    assert_eq!(checks.notes(), "notes");
    assert!(checks.start(Trigger::Manual, true));
    checks.finish(Ok(success(None)), true);
    assert_eq!(checks.notes(), app_update::RELEASES);
    assert!(checks.details(&settings, NOW).is_none());
}

#[test]
fn skip_survives_restart_manual_check_and_network_failure_until_the_next_release() {
    let mut settings = Settings::default();
    let mut checks = found(Trigger::Startup, &settings, "1.0.1");
    assert!(checks.remind(&mut settings, Reminder::Skip, NOW));
    assert!(checks.badge(&settings, NOW).is_none());
    assert!(checks.details(&settings, NOW).is_none());
    assert!(checks.status(&settings, NOW).contains("已跳过"));
    let mut checks = found(Trigger::Startup, &settings, "1.0.1");
    assert!(checks.details(&settings, NOW + DAY).is_none());
    assert!(checks.start(Trigger::Manual, true));
    checks.finish(Err("offline".into()), true);
    assert!(checks.details(&settings, NOW + DAY).is_some());
    assert!(checks.badge(&settings, NOW + DAY).is_none());
    assert!(checks.start(Trigger::Manual, true));
    checks.finish(Ok(success(Some(release("1.0.1")))), true);
    assert!(checks.details(&settings, NOW + DAY).is_some());
    checks.leave_settings();
    assert!(checks.details(&settings, NOW + DAY).is_none());
    assert!(checks.start(Trigger::Scheduled, true));
    checks.finish(Ok(success(Some(release("1.0.2")))), true);
    assert_eq!(checks.badge(&settings, NOW + DAY).unwrap().version, "1.0.2");
}

#[test]
fn snooze_expires_at_24_hours_and_is_not_extended_by_refresh_or_restart() {
    let mut settings = Settings::default();
    let mut checks = found(Trigger::Startup, &settings, "1.0.1");
    assert!(checks.remind(&mut settings, Reminder::Later, NOW));
    assert_eq!(settings.app_update_snoozed_until, NOW + DAY);
    assert!(checks.status(&settings, NOW).contains("暂停提醒"));
    let mut checks = found(Trigger::Manual, &settings, "1.0.1");
    assert!(checks.details(&settings, NOW + 1).is_some());
    assert!(checks.badge(&settings, NOW + 1).is_none());
    checks.leave_settings();
    assert!(checks.details(&settings, NOW + 1).is_none());
    let checks = found(Trigger::Startup, &settings, "1.0.2");
    assert!(checks.badge(&settings, NOW + DAY - 1).is_none());
    assert!(checks.badge(&settings, NOW + DAY).is_some());
    assert_eq!(checks.next, Duration::from_secs(120));
    settings.app_update_snoozed_until = u64::MAX;
    assert!(checks.badge(&settings, NOW).is_some());
}

#[test]
fn changing_the_reminder_after_manual_check_replaces_the_previous_choice() {
    let mut settings = Settings::default();
    let mut checks = Updates::default();
    assert!(!checks.remind(&mut settings, Reminder::Skip, NOW));
    for choice in [Reminder::Skip, Reminder::Later, Reminder::Skip] {
        let mut checks = found(Trigger::Manual, &settings, "1.0.1");
        assert!(checks.remind(&mut settings, choice, NOW));
        assert!(checks.details(&settings, NOW).is_none());
        assert_eq!(snoozed(&settings, NOW), matches!(choice, Reminder::Later));
        assert_eq!(
            settings.skipped_app_version.is_some(),
            matches!(choice, Reminder::Skip)
        );
    }
    settings.check_app_updates = false;
    let checks = found(Trigger::Manual, &settings, "1.0.2");
    assert!(checks.details(&settings, NOW).is_some());
    assert!(checks.badge(&settings, NOW).is_none());
}

#[test]
fn active_download_blocks_duplicate_actions_and_defers_a_due_check() {
    let mut settings = Settings::default();
    let mut checks = found(Trigger::Startup, &settings, "1.0.1");
    checks.transfer.begin(Kind::Installer, 100);
    assert!(!checks.start(Trigger::Manual, true));
    assert!(!checks.deferred_check);
    assert!(!checks.remind(&mut settings, Reminder::Later, NOW));
    assert!(!checks.start(Trigger::Scheduled, true));
    assert!(checks.deferred_check);
    checks
        .transfer
        .finish(checks.transfer.ticket, Ok("file".into()));
    assert!(checks.start(Trigger::Scheduled, true));
    assert!(!checks.deferred_check);
    checks.finish(Ok(success(Some(release("1.0.1")))), true);
    assert!(matches!(checks.transfer.phase, Phase::Ready(..)));
    assert!(checks.start(Trigger::Scheduled, true));
    checks.finish(Ok(success(Some(release("1.0.2")))), true);
    assert!(matches!(checks.transfer.phase, Phase::Idle));
}
