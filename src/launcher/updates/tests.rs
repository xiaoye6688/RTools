use super::reminders::DAY;
use super::*;
use crate::app_update::Package;

const NOW: u64 = 1_800_000_000;

fn success(available: Option<Release>) -> Report {
    Report {
        checked_at: NOW,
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
        NOW,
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
        if cfg!(windows) {
            "12.3 MB  ·  可直接打开安装包更新"
        } else {
            "12.3 MB  ·  下载后需手动安装"
        }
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
    checks.finish(Ok(success(Some(release("1.0.1")))), false, NOW);
    assert!(checks.last_check.is_none());
    assert!(checks.available.is_none());
    assert!(checks.start(Trigger::Manual, false));
    checks.finish(Ok(success(None)), false, NOW);
    assert_eq!(checks.next, Duration::from_secs(120));
    assert_eq!(checks.status(&Settings::default(), NOW), "已是最新版本");
    assert!(!checks.start(Trigger::Startup, true));
}

#[test]
fn failure_keeps_validated_links_but_a_new_success_replaces_them() {
    let settings = Settings::default();
    let mut checks = found(Trigger::Startup, &settings, "1.0.1");
    assert!(checks.start(Trigger::Scheduled, true));
    checks.finish(Err("offline".into()), true, NOW);
    assert_eq!(
        checks.status(&settings, NOW),
        if cfg!(windows) {
            "0.0 MB  ·  可直接打开安装包更新"
        } else {
            "0.0 MB  ·  下载后需手动安装"
        }
    );
    assert!(!checks.check_error());
    let current = checks.details(&settings, NOW).unwrap();
    assert_eq!(Kind::Installer.package(current).unwrap().name, "installer");
    assert!(Kind::Portable.package(current).is_none());
    assert_eq!(checks.notes(NOW), "notes");
    assert!(checks.start(Trigger::Manual, true));
    checks.finish(Ok(success(None)), true, NOW);
    assert_eq!(checks.notes(NOW), app_update::RELEASES);
    assert!(checks.details(&settings, NOW).is_none());
}

#[test]
fn background_errors_never_claim_up_to_date_or_leave_a_persistent_alert() {
    let mut checks = Updates::default();
    let settings = Settings::default();
    let initial = checks.status(&settings, NOW);
    assert!(checks.start(Trigger::Startup, true));
    checks.finish(Err("offline".into()), true, NOW);
    assert_eq!(checks.status(&settings, NOW), initial);
    assert!(!checks.check_error());
    assert!(checks.start(Trigger::Manual, true));
    checks.finish(Err("offline".into()), true, NOW);
    assert_eq!(checks.status(&settings, NOW), "offline");
    assert!(checks.check_error());
    checks.leave_settings();
    assert_eq!(checks.status(&settings, NOW), initial);
    assert!(!checks.check_error());
}

#[test]
fn limited_manual_check_reports_local_deadline_and_keeps_the_release_usable() {
    let now = app_update::now();
    let until = now + 3600;
    let settings = Settings::default();
    let mut checks = found(Trigger::Startup, &settings, "1.0.1");
    checks.checked_at = now;
    let description = checks.status(&settings, now);
    assert!(checks.start(Trigger::Scheduled, true));
    checks.finish(
        Ok(Report {
            checked_at: 0,
            available: None,
            warning: Some(Failure::RetryAt(until)),
            next: Duration::from_secs(3600),
        }),
        true,
        now,
    );
    assert_eq!(checks.status(&settings, now), description);
    assert!(!checks.start(Trigger::Manual, false));
    assert!(!checks.checking() && !checks.check_error());
    let deadline = std::time::UNIX_EPOCH + Duration::from_secs(until);
    let local = chrono::DateTime::<chrono::Local>::from(deadline);
    assert_eq!(
        checks.status(&settings, now),
        format!(
            "暂时无法检查更新，{} 后可重试，或查看更新日志",
            local.format("%m-%d %H:%M:%S")
        )
    );
    assert_eq!(checks.notes(now), app_update::RELEASES);
    assert!(checks.details(&settings, now).is_some());
    assert_eq!(checks.status(&settings, until), description);
    checks.leave_settings();
    assert_eq!(checks.status(&settings, now), description);
    assert_eq!(checks.notes(now), "notes");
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
    checks.finish(Err("offline".into()), true, NOW);
    assert!(checks.details(&settings, NOW + DAY).is_some());
    assert!(checks.badge(&settings, NOW + DAY).is_none());
    assert!(checks.start(Trigger::Manual, true));
    checks.finish(Ok(success(Some(release("1.0.1")))), true, NOW);
    assert!(checks.details(&settings, NOW + DAY).is_some());
    checks.leave_settings();
    assert!(checks.details(&settings, NOW + DAY).is_none());
    assert!(checks.start(Trigger::Scheduled, true));
    checks.finish(Ok(success(Some(release("1.0.2")))), true, NOW);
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
    checks.finish(Ok(success(Some(release("1.0.1")))), true, NOW);
    assert!(matches!(checks.transfer.phase, Phase::Ready(..)));
    assert!(checks.start(Trigger::Scheduled, true));
    checks.finish(Ok(success(Some(release("1.0.2")))), true, NOW);
    assert!(matches!(checks.transfer.phase, Phase::Idle));
}

#[test]
fn expired_offline_report_clears_in_process_release_and_download_state() {
    let settings = Settings::default();
    let expires = NOW + 7 * DAY;
    for trigger in [Trigger::Scheduled, Trigger::Manual] {
        let mut checks = found(Trigger::Startup, &settings, "1.0.1");
        checks.transfer.begin(Kind::Installer, 100);
        checks
            .transfer
            .finish(checks.transfer.ticket, Ok("file".into()));
        assert!(checks.start(trigger, true));
        checks.finish(
            Ok(Report {
                checked_at: NOW,
                available: None,
                warning: Some(Failure::Error("offline".into())),
                next: Duration::from_secs(7200),
            }),
            true,
            expires,
        );
        assert!(checks.available.is_none());
        assert!(checks.badge(&settings, expires).is_none());
        assert!(checks.details(&settings, expires).is_none());
        assert!(matches!(checks.transfer.phase, Phase::Idle));
        assert_eq!(checks.notes(expires), app_update::RELEASES);
        assert_eq!(checks.next.as_secs(), 7200);
        assert_eq!(checks.check_error(), trigger == Trigger::Manual);
        checks.leave_settings();
        assert_eq!(
            checks.status(&settings, expires),
            Updates::default().status(&settings, expires)
        );
    }
}

#[test]
fn cached_release_cannot_outlive_its_original_check_during_a_long_cooldown() {
    let settings = Settings::default();
    let mut checks = Updates::default();
    let expires = NOW + 7 * DAY;
    let until = expires + DAY;
    assert!(checks.start(Trigger::Startup, true));
    checks.finish(
        Ok(Report {
            checked_at: NOW,
            available: Some(release("1.0.1")),
            warning: Some(Failure::RetryAt(until)),
            next: Duration::from_secs(DAY + 1),
        }),
        true,
        expires - 1,
    );
    assert!(checks.badge(&settings, expires - 1).is_some());
    assert!(checks.details(&settings, expires - 1).is_some());
    assert!(checks.badge(&settings, expires).is_none());
    assert_eq!(checks.notes(expires), app_update::RELEASES);
    // 手动查看和已排队的点击均不能绕过过期判断，即使界面还没重绘。
    checks.manual_view = true;
    assert!(checks.details(&settings, expires).is_none());
    let _ = checks.transfer_action(Action::Start(Kind::Installer), expires);
    assert!(!checks.transfer.busy());
    assert!(checks.available.is_none());
    assert_eq!(checks.last_check, Some(Err(Failure::RetryAt(until))));
    assert_eq!(checks.next.as_secs(), DAY + 1);
}

#[test]
fn revalidation_renews_the_same_version_but_offline_fallback_does_not() {
    let settings = Settings::default();
    let mut checks = found(Trigger::Startup, &settings, "1.0.1");
    let refreshed = NOW + 6 * DAY;
    assert!(checks.start(Trigger::Scheduled, true));
    let mut report = success(Some(release("1.0.1")));
    report.checked_at = refreshed;
    checks.finish(Ok(report), true, refreshed);
    assert!(checks.current(NOW + 7 * DAY).is_some());
    assert!(checks.current(refreshed - 1).is_none());
    assert!(checks.start(Trigger::Scheduled, true));
    checks.finish(Err("offline".into()), true, refreshed + 7 * DAY);
    assert!(checks.available.is_none());
    assert!(!checks.check_error());
}

#[test]
fn transfer_crossing_expiry_can_still_cancel_and_finish() {
    let settings = Settings::default();
    let mut checks = found(Trigger::Startup, &settings, "1.0.1");
    let expires = NOW + 7 * DAY;
    checks.transfer.begin(Kind::Installer, 100);
    let ticket = checks.transfer.ticket;
    checks.expire(expires);
    assert!(checks.details(&settings, expires).is_none());
    let _ = checks.transfer_action(Action::Cancel, expires);
    assert!(checks.transfer.cancelling());
    let _ = checks.transfer_action(Action::Finished(ticket, Err("cancel".into())), expires);
    assert!(!checks.transfer.busy());
    assert!(checks.available.is_none());
}
