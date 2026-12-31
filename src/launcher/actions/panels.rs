#[cfg(feature = "legacy-js")]
use crate::launcher::Section;
use crate::launcher::{Launcher, Msg, OptionKey, Page, after};
use crate::{organizer, plugins, productivity, toolkit};
use iced::Task;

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

    pub(super) fn tool_action(&mut self, msg: toolkit::Msg) -> Task<Msg> {
        match msg {
            toolkit::Msg::PickColor => {
                self.capture_after_hide(rtools_utilities::pick_color, Msg::Picked)
            }
            toolkit::Msg::ScreenshotTo(target) => self.route_screenshot(target),
            toolkit::Msg::OpenMonitor if self.page == Page::Tool("system-info") => {
                self.launch(crate::launcher::library::tool_item("monitor"))
            }
            toolkit::Msg::Capture(region) => self.capture(region),
            msg => self.tools.update(msg).map(Msg::Toolkit),
        }
    }

    fn route_screenshot(&mut self, target: &'static str) -> Task<Msg> {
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
            .open_screenshot(std::sync::Arc::unwrap_or_clone(bytes))
            .map(Msg::Pictures);
        Task::batch([open, load])
    }

    pub(super) fn back_from_tool(&mut self) -> Task<Msg> {
        if let Some(action) = self.tool_back_action() {
            return self.handle(action);
        }
        if self.page == Page::Tool("qr-code") && self.tools.restore_screenshot() {
            self.page = Page::Tool("screenshot");
            return Task::none();
        }
        if matches!(self.page, Page::Tool("ocr" | "image"))
            && let Some(png) = self.pictures.previous_screenshot()
        {
            // 只恢复已完成的选区，不能用 open_tool 重新开始桌面截屏。
            self.pictures.reset(false);
            self.page = Page::Tool("screenshot");
            let _ = self.tools.open("screenshot", "");
            return self
                .tools
                .captured(Ok(std::sync::Arc::unwrap_or_clone(png)))
                .map(Msg::Toolkit);
        }
        self.navigate(Page::Home)
    }

    pub(super) fn picked(&mut self, result: Result<String, String>) -> Task<Msg> {
        if self.main_was_hidden() {
            return self.restore_main(Msg::Picked(result));
        }
        self.capturing = false;
        Task::batch([self.show(), self.tools.picked(result).map(Msg::Toolkit)])
    }

    pub(super) fn capture(&mut self, region: bool) -> Task<Msg> {
        if region && self.page == Page::Tool("screenshot") {
            return self.start_screenshot();
        }
        let capture = if region {
            rtools_utilities::screenshot_region
        } else {
            rtools_utilities::screenshot
        };
        self.capture_after_hide(capture, Msg::Captured)
    }

    pub(super) fn captured(&mut self, result: Result<Vec<u8>, String>) -> Task<Msg> {
        if self.main_was_hidden() {
            return self.restore_main(Msg::Captured(result));
        }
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
        self.clips.open(self.history.as_ref()).map(Msg::History)
    }

    pub(super) fn update_productivity(&mut self, msg: productivity::Msg) -> Task<Msg> {
        let action = self.productivity.update(msg).map(Msg::Productivity);
        if let Some(notice) = self.productivity.take_notice() {
            self.notice = Some(notice);
        }
        action
    }
}
