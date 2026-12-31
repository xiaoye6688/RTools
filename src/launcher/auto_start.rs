//! 用户配置只缓存上次结果。启动、进入设置和返回设置页时均以系统状态为准。
use super::{Launcher, Msg};
use crate::task::blocking;
use iced::Task;
use rtools_utilities::AutoStartStatus as Status;

#[derive(Clone)]
pub(super) enum Event {
    Refresh,
    Set(bool),
    Finished(Result<Status, String>),
    OpenSettings,
    Opened(Result<(), String>),
}

#[derive(Clone, Copy)]
enum Request {
    Read,
    Write(bool),
}

#[derive(Default)]
pub(super) struct AutoStart {
    pub(super) status: Option<Result<Status, String>>,
    pending: Option<Request>,
}

impl AutoStart {
    pub(super) fn busy(&self) -> bool {
        self.pending.is_some()
    }

    fn begin(&mut self, request: Request) -> bool {
        // 读写串行。切回设置页时不能用另一次读取覆盖尚未完成的写入。
        if self.busy() {
            return false;
        }
        if let Request::Write(enabled) = request {
            let Some(Ok(status)) = self.status else {
                return false;
            };
            if enabled != (status == Status::Disabled) {
                return false;
            }
        }
        self.pending = Some(request);
        true
    }

    fn finish(&mut self, result: Result<Status, String>, cached: &mut bool) -> bool {
        let Some(request) = self.pending.take() else {
            return false;
        };
        let save = if let Ok(status) = result {
            *cached = status == Status::Enabled;
            matches!(request, Request::Write(_))
        } else {
            false
        };
        self.status = Some(result);
        save
    }
}

impl Launcher {
    pub(super) fn refresh_auto_start(&mut self) -> Task<Msg> {
        self.auto_start_event(Event::Refresh)
    }

    pub(super) fn auto_start_event(&mut self, event: Event) -> Task<Msg> {
        let request = match event {
            Event::Refresh => Request::Read,
            Event::Set(on) => Request::Write(on),
            Event::Finished(result) => {
                if self
                    .auto_start
                    .finish(result, &mut self.state.settings.launch_at_login)
                {
                    self.persist();
                }
                return Task::none();
            }
            Event::OpenSettings => {
                if self.smoke.is_some() || self.auto_start.busy() {
                    return Task::none();
                }
                #[cfg(windows)]
                let open = || rtools_catalog::open("ms-settings:startupapps");
                #[cfg(target_os = "macos")]
                let open = rtools_utilities::open_login_settings;
                return blocking(open, |result| Msg::AutoStart(Event::Opened(result)));
            }
            Event::Opened(result) => {
                if let Err(reason) = result {
                    self.notice = Some(reason);
                }
                return Task::none();
            }
        };
        if !self.auto_start.begin(request) {
            return Task::none();
        }
        if self.smoke.is_some() {
            // 隔离自检不接触真实启动项，仍走同一套消息、状态和缓存更新。
            let result = match request {
                Request::Read => self
                    .auto_start
                    .status
                    .clone()
                    .unwrap_or(Ok(Status::Disabled)),
                Request::Write(true) => Ok(Status::Enabled),
                Request::Write(false) => Ok(Status::Disabled),
            };
            return self.auto_start_event(Event::Finished(result));
        }
        blocking(
            move || match request {
                Request::Read => rtools_utilities::auto_start_status(),
                Request::Write(on) => rtools_utilities::set_auto_start(on),
            },
            |result| Msg::AutoStart(Event::Finished(result)),
        )
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn only_confirmed_changes_are_saved_and_no_request_can_overtake_a_write() {
        let mut state = AutoStart::default();
        let mut cached = true;
        assert!(!state.begin(Request::Write(false)));
        assert!(state.begin(Request::Read));
        assert!(!state.finish(Ok(Status::Disabled), &mut cached));
        assert!(!cached);
        assert!(state.begin(Request::Write(true)));
        assert!(!state.begin(Request::Read));
        assert!(!state.begin(Request::Write(true)));
        assert!(state.finish(Ok(Status::Enabled), &mut cached));
        assert!(cached);
        assert!(!state.finish(Ok(Status::Disabled), &mut cached));
        assert!(cached);
        assert!(state.begin(Request::Read));
        assert!(!state.finish(Ok(Status::RequiresApproval), &mut cached));
        assert!(!cached);
        assert!(!state.begin(Request::Write(true)));
        assert!(state.begin(Request::Write(false)));
        assert!(state.finish(Ok(Status::Disabled), &mut cached));
    }

    #[test]
    fn errors_do_not_turn_into_disabled_or_allow_blind_writes() {
        let mut state = AutoStart::default();
        let mut cached = true;
        assert!(state.begin(Request::Read));
        assert!(!state.finish(Err("denied".into()), &mut cached));
        assert!(cached);
        assert!(!state.begin(Request::Write(true)));
        assert!(state.begin(Request::Read));
        assert!(!state.finish(Ok(Status::Enabled), &mut cached));
        assert!(state.begin(Request::Write(false)));
        assert!(!state.finish(Err("conflict".into()), &mut cached));
        assert!(cached);
        assert!(matches!(state.status, Some(Err(_))));
    }
}
