//! 更新提醒只控制可见性，不改变版本缓存或请求频率。
use super::{Event, Launcher, Msg, Release, Settings, Task, Updates, after, app_update};

pub(super) const DAY: u64 = 24 * 3600;

#[derive(Clone, Copy)]
pub(in crate::launcher) enum Reminder {
    Later,
    Skip,
}

pub(super) fn snoozed(settings: &Settings, now: u64) -> bool {
    // 时钟回退或无效的配置不能让提醒永久消失。
    (1..=DAY).contains(&settings.app_update_snoozed_until.saturating_sub(now))
}

impl Updates {
    pub(in crate::launcher) fn leave_settings(&mut self) {
        self.manual_view = false;
    }

    pub(in crate::launcher) fn badge(&self, settings: &Settings, now: u64) -> Option<&Release> {
        self.available.as_ref().filter(|r| {
            settings.check_app_updates
                && !snoozed(settings, now)
                && settings.skipped_app_version.as_deref() != Some(&r.version)
        })
    }

    pub(in crate::launcher) fn details(&self, settings: &Settings, now: u64) -> Option<&Release> {
        // 手动查看只影响本次设置页面，不重新开启侧栏提醒。
        if self.manual_view || self.transfer.kind().is_some() {
            self.available.as_ref()
        } else {
            self.badge(settings, now)
        }
    }

    pub(super) fn remind(&mut self, settings: &mut Settings, reminder: Reminder, now: u64) -> bool {
        let Some(release) = self.details(settings, now) else {
            return false;
        };
        if self.checking() || self.transfer.busy() {
            return false;
        }
        match reminder {
            Reminder::Skip => {
                settings.skipped_app_version = Some(release.version.clone());
                settings.app_update_snoozed_until = 0;
            }
            Reminder::Later => {
                settings.app_update_snoozed_until = now.saturating_add(DAY);
                if settings.skipped_app_version.as_deref() == Some(&release.version) {
                    settings.skipped_app_version = None;
                }
            }
        }
        self.manual_view = false;
        self.transfer.reset();
        true
    }
}

impl Launcher {
    // 提醒到期只需让界面重新读取时间。不能改变网络检查频率或绕过限流。
    pub(super) fn reminder_timer(&self) -> Task<Msg> {
        let settings = &self.state.settings;
        let now = app_update::now();
        if self.smoke.is_none() && snoozed(settings, now) {
            let until = settings.app_update_snoozed_until;
            after((until - now) * 1000, Msg::AppUpdate(Event::Wake(until)))
        } else {
            Task::none()
        }
    }
}
