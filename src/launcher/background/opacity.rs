//! 搜索、工具与超级面板共用窗口。只在窗口就绪或目标不透明度变化时更新系统。
use super::{Event, Launcher, Msg};
use iced::{Task, window};
use rtools_i18n::tr;
use rtools_store::Surface;

#[derive(Default)]
pub(super) struct Windows {
    popup: Option<(window::Id, u8)>,
    main: Option<(window::Id, u8)>,
}

impl Launcher {
    pub(in crate::launcher) fn sync_opacity(
        &mut self,
        ready: Option<window::Id>,
        work: Task<Msg>,
    ) -> Task<Msg> {
        if self.smoke.is_some() || self.offscreen {
            return work;
        }
        let mut tasks = work;
        let popup = self.popup_surface();
        let windows = &mut self.background_ui.windows;
        for (id, state, surface) in [
            (Some(self.window), &mut windows.popup, popup),
            (self.main_window, &mut windows.main, Surface::Main),
        ] {
            let Some(id) = id else {
                *state = None;
                continue;
            };
            let value = self.state.settings.backgrounds[surface].window_opacity;
            if needs_update(state, id, ready, value) {
                let apply = window::run(id, move |window| {
                    let ok = apply_opacity(window, value);
                    Msg::Background(Event::Applied(id, value, ok))
                });
                tasks = Task::batch([tasks, apply]);
            }
        }
        tasks
    }

    pub(super) fn opacity_result(&mut self, id: window::Id, value: u8, ok: bool) {
        let windows = &self.background_ui.windows;
        if !ok && [windows.popup, windows.main].contains(&Some((id, value))) {
            self.notice = Some(tr("系统未能调整窗口不透明度").into());
        }
    }
}

fn needs_update(
    state: &mut Option<(window::Id, u8)>,
    id: window::Id,
    ready: Option<window::Id>,
    value: u8,
) -> bool {
    if ready == Some(id) {
        *state = Some((id, 100));
    }
    if !matches!(state, Some((current,last)) if *current == id && *last != value) {
        return false;
    }
    *state = Some((id, value));
    true
}

fn apply_opacity(window: &dyn window::Window, value: u8) -> bool {
    #[cfg(any(windows, target_os = "macos"))]
    {
        use iced::window::raw_window_handle::RawWindowHandle;
        let Ok(handle) = window.window_handle() else {
            return false;
        };
        let raw = match handle.as_raw() {
            #[cfg(windows)]
            RawWindowHandle::Win32(win) => win.hwnd.get() as usize,
            #[cfg(target_os = "macos")]
            RawWindowHandle::AppKit(mac) => mac.ns_view.as_ptr() as usize,
            _ => return false,
        };
        rtools_desktop::set_window_opacity(raw, value)
    }
    #[cfg(not(any(windows, target_os = "macos")))]
    {
        let _ = (window, value);
        false
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn only_ready_windows_receive_changes_and_reused_popups_reset() {
        let search = window::Id::unique();
        let editor = window::Id::unique();
        let mut state = None;
        assert!(!needs_update(&mut state, search, Some(editor), 60));
        assert!(needs_update(&mut state, search, Some(search), 60));
        assert!(!needs_update(&mut state, search, None, 60));
        assert!(needs_update(&mut state, search, None, 100));
        assert!(!needs_update(&mut state, search, Some(editor), 100));
        let reopened = window::Id::unique();
        assert!(needs_update(&mut state, reopened, Some(reopened), 80));
    }
}
