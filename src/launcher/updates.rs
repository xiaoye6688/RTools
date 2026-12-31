//! 正式版检查、提醒偏好和手动下载。插件的更新策略由插件面板独立管理。

mod reminders;
mod sample;
#[cfg(test)]
mod tests;
mod transfer;

use super::{Launcher, Msg, after, links};
use crate::{
    app_update::{self, Failure, Release, Report},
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
    Expire(u64),
    Notes,
    Opened(Result<(), String>),
    Transfer(Action),
}

#[derive(Default)]
pub(super) struct Updates {
    pending: Option<Trigger>,
    available: Option<Release>,
    checked_at: u64,
    manual_view: bool,
    last_check: Option<Result<(), Failure>>,
    next: Duration,
    deferred_check: bool,
    pub(super) transfer: Transfer,
}

impl Updates {
    pub(super) fn checking(&self) -> bool {
        self.pending.is_some()
    }

    pub(super) fn check_error(&self) -> bool {
        self.manual_view && matches!(self.last_check, Some(Err(Failure::Error(_))))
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
        // 即使缓存目录只读，本次运行内的重复点击也不会提前向服务器发请求。
        if let Some(Err(Failure::RetryAt(until))) = self.last_check {
            let remaining = until.saturating_sub(app_update::now());
            if remaining > 0 {
                self.next = Duration::from_secs(remaining);
                return false;
            }
        }
        self.pending = Some(trigger);
        true
    }

    fn current(&self, now: u64) -> Option<&Release> {
        self.available.as_ref().filter(|_| {
            now.checked_sub(self.checked_at)
                .is_some_and(|age| age < app_update::FALLBACK_AGE)
        })
    }

    fn expire(&mut self, now: u64) {
        // 不打断已开始的下载或本地复验。完成后再清理任务状态和已过期的地址。
        if self.available.is_some() && self.current(now).is_none() && !self.transfer.busy() {
            self.available = None;
            self.transfer.reset();
            if matches!(self.last_check, Some(Ok(()))) {
                self.last_check = None;
            }
        }
    }

    fn expiry_timer(&self, now: u64) -> Task<Msg> {
        if self.current(now).is_none() {
            return Task::none();
        }
        let until = self.checked_at.saturating_add(app_update::FALLBACK_AGE);
        after(
            (until - now) * 1000,
            Msg::AppUpdate(Event::Expire(self.checked_at)),
        )
    }

    fn finish(&mut self, result: Result<Report, String>, enabled: bool, now: u64) {
        let Some(trigger) = self.pending.take() else {
            return;
        };
        if !enabled && trigger != Trigger::Manual {
            return;
        }
        // 缓存目录只读时内存可能比磁盘更新。回退结果不得延长核验时间或覆盖更新的记录。
        self.next = Duration::from_secs(app_update::RETRY);
        self.last_check = Some(result.map_err(Failure::Error).and_then(|report| {
            self.next = report.next;
            if report.warning.is_none()
                || (report.available.is_some()
                    && (self.current(now).is_none() || report.checked_at >= self.checked_at))
            {
                self.checked_at = report.checked_at;
                if report.available != self.available {
                    self.transfer.reset();
                    self.available = report.available;
                }
            }
            report.warning.map_or(Ok(()), Err)
        }));
        self.expire(now);
    }

    fn transfer_action(&mut self, action: Action, now: u64) -> Task<Action> {
        // 即使设置页尚未重绘，排队的下载、重试或打开操作也必须再次核对有效期。
        if self.checking() {
            return Task::none();
        }
        if matches!(action, Action::Start(_) | Action::Open | Action::Reveal)
            && self.current(now).is_none()
        {
            self.expire(now);
            return Task::none();
        }
        let Some(release) = &self.available else {
            return Task::none();
        };
        let task = self.transfer.update(action, release);
        self.expire(now);
        task
    }

    pub(super) fn status(&self, settings: &Settings, now: u64) -> String {
        if self.checking() {
            return tr("正在检查 GitHub 正式版…").into();
        }
        // 后台失败不盖住已知版本。手动检查的提示随本次设置页关闭而清除。
        if self.manual_view
            && let Some(Err(error)) = &self.last_check
        {
            match error {
                Failure::Error(reason) => return tr(reason).to_owned(),
                Failure::RetryAt(until) if *until > now => {
                    let time = std::time::UNIX_EPOCH + Duration::from_secs(*until);
                    let local = chrono::DateTime::<chrono::Local>::from(time);
                    return trf!(
                        "暂时无法检查更新，{} 后可重试，或查看更新日志",
                        local.format("%m-%d %H:%M:%S")
                    );
                }
                Failure::RetryAt(_) => {}
            }
        }
        if let Some(release) = self.details(settings, now) {
            return match release.download.as_ref().or(release.portable.as_ref()) {
                Some(pkg) => trf!(
                    if cfg!(windows) && release.download.is_some() {
                        "{} MB  ·  可直接打开安装包更新"
                    } else {
                        "{} MB  ·  下载后需手动安装"
                    },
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
        match self.current(now) {
            Some(r) if settings.skipped_app_version.as_deref() == Some(&r.version) => {
                trf!("已跳过 {}，仍可手动检查", r.version)
            }
            None if self.available.is_none() && matches!(self.last_check, Some(Ok(()))) => {
                tr("已是最新版本").into()
            }
            _ => tr("从 GitHub Releases 获取正式版").into(),
        }
    }

    fn notes(&self, now: u64) -> &str {
        if self.manual_view && matches!(self.last_check, Some(Err(_))) {
            // 刷新失败时打开所有发行版，让用户也能查看缓存版本之后的更新。
            return app_update::RELEASES;
        }
        self.current(now).map_or(app_update::RELEASES, |r| &r.page)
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
                let now = app_update::now();
                let previous = self.updates.current(now).map(|_| self.updates.checked_at);
                self.updates
                    .finish(*result, self.state.settings.check_app_updates, now);
                if previous != Some(self.updates.checked_at) {
                    return self.updates.expiry_timer(now);
                }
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
            Event::Expire(checked_at) => {
                // 仅刷新显示，不触发网络请求，也不改变服务端的重试时间。
                if checked_at == self.updates.checked_at {
                    let now = app_update::now();
                    self.updates.expire(now);
                    return self.updates.expiry_timer(now);
                }
            }
            Event::Notes => {
                let url = self.updates.notes(app_update::now()).to_owned();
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
                let task = self
                    .updates
                    .transfer_action(action, app_update::now())
                    .map(|action| Msg::AppUpdate(Event::Transfer(action)));
                if self.updates.deferred_check && !self.updates.transfer.busy() {
                    let check = self.app_update(Event::Check(Trigger::Scheduled));
                    return Task::batch([task, check]);
                }
                return task;
            }
        }
        Task::none()
    }
}
