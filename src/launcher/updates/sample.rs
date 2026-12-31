//! 隔离自检使用模拟版本和进度，不联网、不启动系统安装程序。

use super::{Kind, Launcher, Msg, Phase, Reminder, Trigger};
use crate::app_update::{self, Failure, Package, Release, Report};
use iced::Task;
use std::time::Duration;

impl Launcher {
    pub(in crate::launcher) fn show_update_sample(&mut self, page: &str) -> Task<Msg> {
        assert!(self.smoke.is_some());
        let mut next = semver::Version::parse(env!("CARGO_PKG_VERSION")).expect("应用版本");
        next.patch += 1;
        let pkg = Package {
            name: "sample".into(),
            url: String::new(),
            size: 12_300_000,
            sha256: String::new(),
        };
        let release = Release {
            version: next.to_string(),
            page: String::new(),
            download: Some(pkg.clone()),
            portable: cfg!(windows).then_some(pkg.clone()),
        };
        self.state.settings.theme = if page == "update-dark" {
            "dark"
        } else {
            "light"
        }
        .into();
        self.updates = Default::default();
        if matches!(page, "update-limited-auto" | "update-limited-manual") {
            self.show_limited_check(page == "update-limited-manual");
            return Task::none();
        }
        // 暂缓后通过手动检查改为跳过，再次手动检查仍应能查看该版本。
        let trigger = if matches!(page, "update-skipped" | "update-manual") {
            Trigger::Manual
        } else {
            Trigger::Startup
        };
        assert!(self.updates.start(trigger, true));
        let now = app_update::now();
        self.updates.finish(
            Ok(Report {
                checked_at: now,
                available: Some(release),
                warning: None,
                next: Duration::from_secs(43200),
            }),
            true,
            now,
        );
        let settings = &mut self.state.settings;
        match page {
            "update-available" | "update-dark" => {
                assert!(self.updates.badge(settings, now).is_some())
            }
            "update-progress" | "update-ready" | "update-failed" => {
                let transfer = &mut self.updates.transfer;
                transfer.begin(Kind::Installer, pkg.size);
                match page {
                    "update-progress" => {
                        if let Phase::Fetching { received, .. } = &mut transfer.phase {
                            *received = 7_380_000;
                        }
                    }
                    "update-ready" => transfer.finish(transfer.ticket, Ok("sample".into())),
                    _ => transfer.finish(
                        transfer.ticket,
                        Err("更新包 SHA-256 校验失败，请重新下载".into()),
                    ),
                }
            }
            "update-snoozed" | "update-skipped" => {
                let choice = if page == "update-snoozed" {
                    Reminder::Later
                } else {
                    Reminder::Skip
                };
                assert!(self.updates.remind(settings, choice, now));
                assert!(self.updates.badge(settings, now).is_none());
                assert!(self.updates.details(settings, now).is_none());
                self.persist();
                assert_eq!(rtools_store::load().settings, self.state.settings);
            }
            "update-manual" => {
                assert!(self.updates.details(settings, now).is_some());
                assert!(self.updates.badge(settings, now).is_none());
            }
            _ => unreachable!("未知应用更新自检页面"),
        }
        Task::none()
    }

    fn show_limited_check(&mut self, manual: bool) {
        let now = app_update::now();
        let settings = &self.state.settings;
        let initial = self.updates.status(settings, now);
        assert!(self.updates.start(Trigger::Startup, true));
        self.updates.finish(
            Ok(Report {
                checked_at: 0,
                available: None,
                warning: Some(Failure::RetryAt(now + 3600)),
                next: Duration::from_secs(3600),
            }),
            true,
            now,
        );
        assert_eq!(self.updates.status(settings, now), initial);
        if manual {
            assert!(!self.updates.start(Trigger::Manual, true));
            assert_ne!(self.updates.status(settings, now), initial);
            assert_eq!(self.updates.notes(now), app_update::RELEASES);
        }
        assert!(!self.updates.check_error());
        assert!(!self.updates.checking());
    }
}
