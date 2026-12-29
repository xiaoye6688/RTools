//! 正式版检查、提醒偏好和手动下载。插件的更新策略由插件面板独立管理。

mod reminders;
mod sample;
#[cfg(test)]
mod tests;
mod transfer;

use super::{Launcher, Msg, after, links};
use crate::{
    app_update::{self, Release, Report},
    task::blocking,
};
use iced::{Subscription, Task};
pub(super) use reminders::Reminder;
use reminders::snoozed;
use rtools_i18n::{tr, trf};
use rtools_store::Settings;
use std::time::Duration;
use transfer::Transfer;
pub(super) use transfer::{Action, Kind, Phase};

#[derive(Clone, Copy, PartialEq, Eq)]
pub(super) enum Trigger {
    Startup,
    Scheduled,
    Manual,
}

#[derive(Clone)]
pub(super) enum Event {
    Toggle(bool),
    Check(Trigger),
    Checked(Box<Result<Report, String>>),
    Remind(Reminder),
    Wake(u64),
    Notes,
    Opened(Result<(), String>),
    Transfer(Action),
}

#[derive(Default)]
pub(super) struct Updates {
    pending: Option<Trigger>,
    available: Option<Release>,
    manual_view: bool,
    last_check: Option<Result<(), String>>,
    next: Duration,
    deferred_check: bool,
    pub(super) transfer: Transfer,
}

impl Updates {
    pub(super) fn checking(&self) -> bool {
        self.pending.is_some()
    }

    pub(super) fn check_error(&self) -> Option<&str> {
        self.last_check.as_ref()?.as_ref().err().map(String::as_str)
    }

    fn start(&mut self, trigger: Trigger, enabled: bool) -> bool {
        if self.checking()
            || (!enabled && trigger != Trigger::Manual)
            || (trigger == Trigger::Startup && self.last_check.is_some())
        {
            return false;
        }
        if self.transfer.busy() {
            self.deferred_check |= trigger != Trigger::Manual;
            return false;
        }
        self.deferred_check = false;
        self.manual_view = trigger == Trigger::Manual;
        self.pending = Some(trigger);
        true
    }

    fn finish(&mut self, result: Result<Report, String>, enabled: bool) {
        let Some(trigger) = self.pending.take() else {
            return;
        };
        if !enabled && trigger != Trigger::Manual {
            return;
        }
        // 网络暂时不可用时保留本次运行中已核验的版本和地址。
        self.next = Duration::from_secs(app_update::RETRY);
        self.last_check = Some(result.and_then(|report| {
            self.next = report.next;
            if (report.warning.is_none() || report.available.is_some())
                && report.available != self.available
            {
                self.transfer.reset();
                self.available = report.available;
            }
            report.warning.map_or(Ok(()), Err)
        }));
    }

    pub(super) fn status(&self, settings: &Settings, now: u64) -> String {
        if self.checking() {
            return tr("正在检查 GitHub 正式版…").into();
        }
        if let Some(reason) = self.check_error() {
            // 检查结果可能早于用户的语言切换，展示时再翻译。
            return tr(reason).to_owned();
        }
        if let Some(release) = self.details(settings, now) {
            return match release.download.as_ref().or(release.portable.as_ref()) {
                Some(pkg) => trf!(
                    "{} MB  ·  下载后需手动安装",
                    format_args!("{:.1}", pkg.size as f64 / 1e6)
                ),
                None => tr("没有可校验的安装包，请查看更新日志").into(),
            };
        }
        if snoozed(settings, now) {
            let until =
                std::time::UNIX_EPOCH + Duration::from_secs(settings.app_update_snoozed_until);
            let local = chrono::DateTime::<chrono::Local>::from(until);
            return trf!(
                "已暂停提醒至 {} 月 {} 日 {}",
                local.format("%m"),
                local.format("%d"),
                local.format("%H:%M")
            );
        }
        match self.available.as_ref() {
            Some(r) if settings.skipped_app_version.as_deref() == Some(&r.version) => {
                trf!("已跳过 {}，仍可手动检查", r.version)
            }
            None if self.last_check.is_some() => tr("已是最新版本").into(),
            _ => tr("从 GitHub Releases 获取正式版").into(),
        }
    }

    fn notes(&self) -> &str {
        self.available
            .as_ref()
            .map_or(app_update::RELEASES, |r| &r.page)
    }
}

impl Launcher {
    pub(super) fn initial_update_check(&self) -> Task<Msg> {
        let startup = if self.smoke.is_none() && self.state.settings.check_app_updates {
            after(4000, Msg::AppUpdate(Event::Check(Trigger::Startup)))
        } else {
            Task::none()
        };
        Task::batch([startup, self.reminder_timer()])
    }

    pub(super) fn update_subscription(&self) -> Subscription<Msg> {
        if self.smoke.is_some() {
            return Subscription::none();
        }
        let progress = if matches!(self.updates.transfer.phase, Phase::Fetching { .. }) {
            iced::time::every(Duration::from_millis(150))
                .map(|_| Msg::AppUpdate(Event::Transfer(Action::Progress)))
        } else {
            Subscription::none()
        };
        // 下载期间保留原来的检查计时器，恰好到期时在任务结束后补查。
        let checks = if self.state.settings.check_app_updates
            && !self.updates.checking()
            && !self.updates.deferred_check
            && !self.updates.next.is_zero()
        {
            iced::time::every(self.updates.next)
                .map(|_| Msg::AppUpdate(Event::Check(Trigger::Scheduled)))
        } else {
            Subscription::none()
        };
        Subscription::batch([checks, progress])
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
                    return blocking(
                        move || Ok(app_update::check(trigger == Trigger::Manual)),
                        |result| Msg::AppUpdate(Event::Checked(Box::new(result))),
                    );
                }
            }
            Event::Checked(result) => {
                self.updates
                    .finish(*result, self.state.settings.check_app_updates);
            }
            Event::Remind(choice) => {
                if self
                    .updates
                    .remind(&mut self.state.settings, choice, app_update::now())
                {
                    self.persist();
                    return self.reminder_timer();
                }
            }
            Event::Wake(until) => {
                if until == self.state.settings.app_update_snoozed_until {
                    return self.reminder_timer();
                }
            }
            Event::Notes => {
                let url = self.updates.notes().to_owned();
                return blocking(
                    move || links::open(&url),
                    |result| Msg::AppUpdate(Event::Opened(result)),
                );
            }
            Event::Opened(Err(_)) => {
                self.notice = Some(tr("无法打开浏览器，请检查默认浏览器设置").into())
            }
            Event::Opened(Ok(())) => {}
            Event::Transfer(action) => {
                if !self.updates.checking()
                    && let Some(release) = &self.updates.available
                {
                    let task = self
                        .updates
                        .transfer
                        .update(action, release)
                        .map(|action| Msg::AppUpdate(Event::Transfer(action)));
                    if self.updates.deferred_check && !self.updates.transfer.busy() {
                        let check = self.app_update(Event::Check(Trigger::Scheduled));
                        return Task::batch([task, check]);
                    }
                    return task;
                }
            }
        }
        Task::none()
    }
}
