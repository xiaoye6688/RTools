//! 应用更新只检查正式发布信息，与插件的下载、安装及更新设置互相独立。

use super::{Launcher, Msg, after, links};
use crate::{
    app_update::{self, Release},
    task::blocking,
};
use iced::{Subscription, Task};
use std::time::Duration;

#[derive(Clone, Copy, PartialEq, Eq)]
pub(super) enum Trigger {
    Startup,
    Scheduled,
    Manual,
}

#[derive(Clone, Copy)]
pub(super) enum Link {
    Notes,
    Installer,
    Portable,
}

#[derive(Clone)]
pub(super) enum Event {
    Toggle(bool),
    Check(Trigger),
    Checked(Result<Option<Release>, String>),
    Open(Link),
    Opened(Result<(), String>),
}

#[derive(Default)]
pub(super) struct Updates {
    pending: Option<Trigger>,
    pub(super) available: Option<Release>,
    last_check: Option<Result<(), String>>,
}

impl Updates {
    pub(super) fn checking(&self) -> bool {
        self.pending.is_some()
    }

    fn start(&mut self, trigger: Trigger, enabled: bool) -> bool {
        // 启动等待期间用户可能已经手动查过，或关闭了自动检查。
        if self.checking()
            || (!enabled && trigger != Trigger::Manual)
            || (trigger == Trigger::Startup && self.last_check.is_some())
        {
            return false;
        }
        self.pending = Some(trigger);
        true
    }

    fn finish(&mut self, result: Result<Option<Release>, String>, enabled: bool) {
        let Some(trigger) = self.pending.take() else {
            return;
        };
        if !enabled && trigger != Trigger::Manual {
            return;
        }
        // 网络暂时不可用时保留本次运行中已核验的版本和地址。
        self.last_check = Some(result.map(|release| self.available = release));
    }

    pub(super) fn status(&self) -> &str {
        if self.checking() {
            return "正在检查 GitHub 正式版…";
        }
        match &self.last_check {
            Some(Err(reason)) => reason,
            Some(Ok(())) if self.available.is_none() => "已是最新版本",
            _ if let Some(release) = &self.available => {
                if release.download.is_none() && release.portable.is_none() {
                    "暂无匹配的安装包，请查看版本说明"
                } else {
                    "通过浏览器下载，退出 RTools 后再安装"
                }
            }
            _ => "从 GitHub Releases 获取正式版",
        }
    }

    fn destination(&self, link: Link) -> Option<&str> {
        match link {
            Link::Notes => Some(
                self.available
                    .as_ref()
                    .map_or(app_update::RELEASES, |r| &r.page),
            ),
            Link::Installer => self.available.as_ref()?.download.as_deref(),
            Link::Portable => self.available.as_ref()?.portable.as_deref(),
        }
    }
}

impl Launcher {
    fn automatic_checks(&self) -> bool {
        self.smoke.is_none() && self.state.settings.check_app_updates
    }

    pub(super) fn initial_update_check(&self) -> Task<Msg> {
        if self.automatic_checks() {
            after(4000, Msg::AppUpdate(Event::Check(Trigger::Startup)))
        } else {
            Task::none()
        }
    }

    pub(super) fn update_subscription(&self) -> Subscription<Msg> {
        if self.automatic_checks() {
            iced::time::every(Duration::from_secs(12 * 3600))
                .map(|_| Msg::AppUpdate(Event::Check(Trigger::Scheduled)))
        } else {
            Subscription::none()
        }
    }

    pub(super) fn app_update(&mut self, event: Event) -> Task<Msg> {
        if self.smoke.is_some() {
            return Task::none();
        }
        match event {
            Event::Toggle(enabled) => {
                self.state.settings.check_app_updates = enabled;
                self.persist();
                if enabled {
                    return self.app_update(Event::Check(Trigger::Scheduled));
                }
            }
            Event::Check(trigger) => {
                if self
                    .updates
                    .start(trigger, self.state.settings.check_app_updates)
                {
                    return blocking(app_update::check, |result| {
                        Msg::AppUpdate(Event::Checked(result))
                    });
                }
            }
            Event::Checked(result) => {
                self.updates
                    .finish(result, self.state.settings.check_app_updates);
            }
            Event::Open(link) => {
                if let Some(url) = self.updates.destination(link).map(str::to_owned) {
                    return blocking(
                        move || links::open(&url),
                        |result| Msg::AppUpdate(Event::Opened(result)),
                    );
                }
            }
            Event::Opened(Err(_)) => {
                self.notice = Some("无法打开浏览器，请检查默认浏览器设置".into())
            }
            Event::Opened(Ok(())) => {}
        }
        Task::none()
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn disabled_checks_allow_manual_use_and_ignore_late_automatic_results() {
        let mut checks = Updates::default();
        assert!(!checks.start(Trigger::Startup, false));
        assert!(!checks.start(Trigger::Scheduled, false));
        assert!(checks.start(Trigger::Scheduled, true));
        assert!(!checks.start(Trigger::Manual, true));
        checks.finish(Ok(None), false);
        assert!(checks.last_check.is_none());
        assert!(checks.start(Trigger::Manual, false));
        checks.finish(Ok(None), false);
        assert_eq!(checks.status(), "已是最新版本");
        assert!(!checks.start(Trigger::Startup, true));
    }

    #[test]
    fn failure_keeps_validated_links_but_a_new_success_replaces_them() {
        let mut checks = Updates::default();
        let release = Release {
            version: "1.0.1".into(),
            page: "notes".into(),
            download: Some("installer".into()),
            portable: None,
        };
        assert!(checks.start(Trigger::Startup, true));
        checks.finish(Ok(Some(release)), true);
        assert!(checks.start(Trigger::Scheduled, true));
        checks.finish(Err("offline".into()), true);
        assert_eq!(checks.status(), "offline");
        assert_eq!(checks.destination(Link::Installer), Some("installer"));
        assert_eq!(checks.destination(Link::Notes), Some("notes"));
        assert_eq!(checks.destination(Link::Portable), None);
        assert!(checks.start(Trigger::Manual, true));
        checks.finish(Ok(None), true);
        assert_eq!(checks.destination(Link::Notes), Some(app_update::RELEASES));
        assert_eq!(checks.destination(Link::Installer), None);
    }
}
