#[cfg(feature = "legacy-js")]
use crate::launcher::Section;
use crate::launcher::{Launcher, Msg, OptionKey, Page, after, search_title};
use crate::{organizer, plugins, productivity, task::run_blocking};
use iced::Task;
use rtools_desktop as desktop;
use std::time::Duration;

impl Launcher {
    pub(super) fn organize(&mut self, msg: organizer::Msg) -> Task<Msg> {
        let (changed, task) = self.notes.update(msg, &mut self.state);
        if changed {
            self.dirty = true;
            self.saving += 1;
            return Task::batch([task.map(Msg::Organizer), after(300, Msg::Save(self.saving))]);
        }
        task.map(Msg::Organizer)
    }

    pub(super) fn update_plugins(&mut self, msg: plugins::Msg) -> Task<Msg> {
        #[cfg(feature = "legacy-js")]
        if let plugins::Msg::Removed(Ok((_, target))) = &msg {
            self.state.pins.retain(|item| item.target != *target);
            self.state.recent.retain(|item| item.target != *target);
            self.persist();
        }
        let changed = msg.changes_catalog();
        let task = self.plugin.update(msg).map(Msg::Plugins);
        #[cfg(feature = "legacy-js")]
        if self.smoke.is_none()
            && (self.plugin.auto_update != self.state.settings.plugin_auto_update
                || self.plugin.file_menu != self.state.settings.file_plugins)
        {
            self.state.settings.plugin_auto_update = self.plugin.auto_update;
            self.state
                .settings
                .file_plugins
                .clone_from(&self.plugin.file_menu);
            self.persist();
        }
        #[cfg(feature = "legacy-js")]
        if matches!(self.section, Section::Plugins | Section::Market) {
            self.section = if self.plugin.market_open() {
                Section::Market
            } else {
                Section::Plugins
            };
        }
        if !changed {
            return task;
        }
        self.library.update_plugins(&self.plugin);
        if self.is_launcher() {
            return Task::batch([task, self.refresh()]);
        }
        task
    }

    pub(super) fn update_picture(&mut self, msg: crate::pictures::Msg) -> Task<Msg> {
        if !matches!(self.page, Page::Tool("ocr" | "image")) {
            return Task::none();
        }
        let task = self.pictures.update(msg).map(Msg::Pictures);
        self.page = Page::Tool(self.pictures.tool_id());
        task
    }

    pub(super) fn route_screenshot(&mut self, target: &'static str) -> Task<Msg> {
        if self.page != Page::Tool("screenshot") || !matches!(target, "ocr" | "image" | "qr-code") {
            return Task::none();
        }
        let item = crate::launcher::library::tool_item(target);
        if target == "qr-code" {
            let Some(task) = self.tools.read_screenshot() else {
                return Task::none();
            };
            self.page = Page::Tool(target);
            self.state.record(item);
            self.persist();
            return task.map(Msg::Toolkit);
        }
        let Some(bytes) = self.tools.screenshot_bytes() else {
            return Task::none();
        };
        let open = self.launch(item);
        let load = self
            .pictures
            .captured(Ok(std::sync::Arc::unwrap_or_clone(bytes)))
            .map(Msg::Pictures);
        Task::batch([open, load])
    }

    pub(super) fn back_from_tool(&mut self) -> Task<Msg> {
        if self.page == Page::Tool("qr-code") && self.tools.restore_screenshot() {
            self.page = Page::Tool("screenshot");
            return Task::none();
        }
        self.navigate(Page::Home)
    }

    pub(super) fn pick_color(&mut self) -> Task<Msg> {
        self.capture_after_hide(rtools_utilities::pick_color, Msg::Picked)
    }

    pub(super) fn capture(&mut self, region: bool) -> Task<Msg> {
        let capture = if region {
            rtools_utilities::screenshot_region
        } else {
            rtools_utilities::screenshot
        };
        self.capture_after_hide(capture, Msg::Captured)
    }

    fn capture_after_hide<T: Send + 'static>(
        &mut self,
        capture: fn() -> Result<T, String>,
        done: fn(Result<T, String>) -> Msg,
    ) -> Task<Msg> {
        self.capturing = true;
        self.visible = false;
        self.focused = false;
        desktop::hide(search_title());
        Task::perform(
            async move {
                // 取色和截图都需要等待系统完成隐藏动画，以免读到快捷窗本身。
                tokio::time::sleep(Duration::from_millis(220)).await;
                run_blocking(capture).await
            },
            done,
        )
    }

    pub(super) fn captured(&mut self, result: Result<Vec<u8>, String>) -> Task<Msg> {
        self.capturing = false;
        if matches!(self.page, Page::Tool("ocr" | "image")) {
            return Task::batch([
                self.show(),
                self.pictures.captured(result).map(Msg::Pictures),
            ]);
        }
        Task::batch([self.show(), self.tools.captured(result).map(Msg::Toolkit)])
    }

    pub(super) fn enable_history(&mut self) -> Task<Msg> {
        if self.history.is_none() {
            let _ = self.change(OptionKey::Clipboard);
        }
        self.clips.open().map(Msg::History)
    }

    pub(super) fn update_productivity(&mut self, msg: productivity::Msg) -> Task<Msg> {
        let action = self.productivity.update(msg).map(Msg::Productivity);
        if let Some(notice) = self.productivity.take_notice() {
            self.notice = Some(notice);
        }
        action
    }
}
