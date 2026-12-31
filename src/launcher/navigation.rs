//! 搜索结果、窗口可见性、页面切换与打开目标。

use super::library::{
    COLUMNS, HOME_CAPACITY, MAX_PINS, Match, PAGE, Pages, Shelf, is_external, is_plugin,
};
use super::{
    GRID_HEIGHT, Launcher, Msg, PANEL_HEIGHT, Page, ROW_GAP, SEARCH, Section, TILE_HEIGHT, WIDTH,
    after, home_height, links, pin_editor, search_title,
};
use crate::task::blocking;
use iced::Task;
use iced::widget::operation;
use rtools_desktop as desktop;
use rtools_search::FileIndex;
use rtools_store::Item;

impl Launcher {
    pub(super) fn searching(&self) -> bool {
        !self.query.trim().is_empty()
    }

    pub(super) fn is_launcher(&self) -> bool {
        matches!(self.page, Page::Home | Page::Shelf(_))
    }

    pub(super) fn window_size(&self) -> (u32, u32) {
        if self.pin_editor.is_some() {
            return pin_editor::size(self.visible_items().len());
        }
        let height = match self.page {
            Page::Super => return self.panel_size(),
            Page::Tool(_) => PANEL_HEIGHT,
            _ if self.searching() => self.result_height(),
            Page::Home => home_height(self.state.pins.len()),
            Page::Shelf(Shelf::Pinned) => {
                let rows = self.visible_items().len().div_ceil(COLUMNS).max(1);
                GRID_HEIGHT - (PAGE / COLUMNS - rows) as u32 * (TILE_HEIGHT + ROW_GAP)
            }
            Page::Shelf(_) => GRID_HEIGHT,
        };
        (WIDTH, height)
    }

    pub(super) fn focus(&self) -> Task<Msg> {
        if self.visible && self.is_launcher() && self.pin_editor.is_none() {
            operation::focus(SEARCH)
        } else {
            Task::none()
        }
    }

    pub(super) fn show(&mut self) -> Task<Msg> {
        if self.capturing {
            return Task::none();
        }
        if self.page != Page::Super {
            self.panel.clear();
        }
        self.visible = true;
        if self.offscreen {
            return self.focus();
        }
        #[cfg(windows)]
        {
            self.pending_search = (self.is_launcher() && self.pin_editor.is_none())
                .then(|| desktop::SearchActivation::begin(search_title()))
                .flatten();
        }
        let (width, height) = self.window_size();
        if self.page == Page::Super {
            self.panel.direction = desktop::show_panel(search_title(), width, height);
        } else {
            desktop::show(search_title(), width, height);
        }
        #[cfg(windows)]
        if let Some(request) = self.pending_search {
            // 输入框立即接收文字。首次激活成功也保留短暂的失焦核对窗口，
            // 原应用可能仍在响应 Alt 松键。每次唤起只安排一次检查。
            let delay = request.check_delay_ms();
            return Task::batch([self.focus(), after(delay, Msg::CheckSearchFocus(request))]);
        }
        self.focus()
    }

    #[cfg(windows)]
    pub(super) fn check_search_focus(&mut self, request: desktop::SearchActivation) -> Task<Msg> {
        if self.pending_search != Some(request) {
            return Task::none();
        }
        self.pending_search = None;
        if !self.visible
            || !self.is_launcher()
            || self.pin_editor.is_some()
            || self.capturing
            || self.menu.is_some()
        {
            return Task::none();
        }
        if request.has_focus() {
            return if self.focused {
                Task::none()
            } else {
                self.handle(Msg::Focus(true))
            };
        }
        if request.finish(search_title()) {
            return self.handle(Msg::Focus(true));
        }
        if self.focused {
            // 短暂失焦并未恢复，按普通失焦流程关闭，不能留下挡住桌面的空窗。
            return self.handle(Msg::Focus(false));
        }
        Task::none()
    }

    #[cfg(windows)]
    pub(super) fn search_needs_activation(&self) -> bool {
        self.visible
            && self.is_launcher()
            && !self.offscreen
            && !self.capturing
            && self.pin_editor.is_none()
            && self.pending_search.is_none()
            && !desktop::SearchActivation::is_foreground(search_title())
    }

    pub(super) fn hide(&mut self) {
        #[cfg(windows)]
        {
            self.pending_search = None;
        }
        self.panel.clear();
        self.menu = None;
        self.pin_drag = None;
        self.pin_hover = None;
        self.awaiting_index = false;
        self.pictures.reset(false);
        self.flush();
        self.tools.close();
        self.visible = false;
        self.focused = false;
        if !self.offscreen {
            desktop::hide(search_title());
        }
        self.page = Page::Home;
        self.pin_editor = None;
        self.query.clear();
        self.revision += 1;
        self.loading_files = false;
        self.selected = 0;
        self.offset = 0;
        self.library.update_plugins(&self.plugin);
        self.items = self.library.results(&self.state, "", None);
    }

    pub(super) fn flush(&mut self) {
        if self.dirty {
            match rtools_store::save(&self.state) {
                Ok(()) => self.dirty = false,
                Err(e) => self.notice = Some(e),
            }
        }
    }

    pub(super) fn persist(&mut self) {
        self.dirty = true;
        self.flush();
    }

    pub(super) fn refresh(&mut self) -> Task<Msg> {
        let section = match self.page {
            Page::Shelf(s) => Some(s),
            _ => None,
        };
        let selected = self.result_selection_target();
        self.items = if let Some(editor) = &self.pin_editor {
            self.library.shelf(&editor.draft, Shelf::Pinned)
        } else {
            self.library.results(&self.state, &self.query, section)
        };
        self.restore_selection(selected);
        self.revision += 1;
        let query = self.query.trim();
        self.loading_files = self.is_launcher()
            && (self.index.is_some() || self.external_search().enabled())
            && (2..=512).contains(&query.len());
        self.awaiting_index =
            self.loading_files && self.index.as_ref().is_some_and(FileIndex::is_scanning);
        let lookup = if self.loading_files {
            after(130, Msg::Fetch(self.revision))
        } else {
            Task::none()
        };
        Task::batch([lookup, self.load_icons()])
    }

    /// 应用或文件异步返回后，已移到某项的选择跟随其目标。首项仍跟随最新排序。
    pub(super) fn result_selection_target(&self) -> Option<String> {
        if !self.searching() || (self.selected == 0 && self.menu.is_none()) {
            return None;
        }
        self.items
            .get(self.selected)
            .map(|item| item.target.clone())
    }

    pub(super) fn restore_selection(&mut self, target: Option<String>) {
        let next = match target {
            // 原结果被移除时回到首项，不能把原文件的下标误当作网页搜索操作。
            Some(target) => self
                .items
                .iter()
                .position(|i| i.target == target)
                .unwrap_or(0),
            None => self.selected.min(self.items.len().saturating_sub(1)),
        };
        if next != self.selected {
            self.menu = None;
        }
        self.selected = next;
        self.offset = self.pages().range.start;
    }

    pub(super) fn pages(&self) -> Pages {
        if self.searching() {
            return Pages::search(&self.items, self.selected);
        }
        let size = if self.pin_editor.is_some() || self.page == Page::Shelf(Shelf::Pinned) {
            MAX_PINS
        } else if self.page == Page::Home {
            HOME_CAPACITY
        } else {
            PAGE
        };
        Pages::regular(self.items.len(), self.selected, size)
    }

    pub(super) fn visible_items(&self) -> &[Item] {
        &self.items[self.pages().range]
    }

    pub(super) fn load_icons(&mut self) -> Task<Msg> {
        // Visible entries only. Keep disk and shell calls off the event loop.
        let external = |i: &Item| {
            (is_external(&i.target) && !i.target.starts_with(links::PREFIX))
                .then(|| i.target.clone())
        };
        let targets: Vec<_> = if self.page == Page::Super {
            self.panel_pins().filter_map(external).collect()
        } else if self.is_launcher() {
            self.visible_items().iter().filter_map(external).collect()
        } else {
            return Task::none();
        };
        if self.requested.len() > 480 {
            self.requested.retain(|s| targets.contains(s));
            self.icons.retain(|s, _| targets.contains(s));
        }
        let pending = targets
            .into_iter()
            .filter(|target| self.requested.insert(target.clone()));
        let Some(queue) = &self.icon_queue else {
            // 后台自检没有常驻的图标订阅，当前页的任务完成后即可绘制。
            return Task::batch(pending.map(super::smoke::load_icon));
        };
        for target in pending {
            let _ = queue.send(target);
        }
        Task::none()
    }

    pub(super) fn navigate(&mut self, page: Page) -> Task<Msg> {
        self.panel.clear();
        self.menu = None;
        self.pin_hover = None;
        self.pin_drag = None;
        self.pictures.reset(false);
        self.flush();
        self.tools.close();
        self.page = page;
        self.selected = 0;
        self.offset = 0;
        self.pin_editor = None;
        self.query.clear();
        if self.visible {
            self.notice = None;
        }
        self.library.update_plugins(&self.plugin);
        Task::batch([self.refresh(), self.focus()])
    }

    pub(super) fn open_tool(&mut self, id: &'static str, target: Option<&str>) -> Task<Msg> {
        let input = if self.page == Page::Super
            && matches!(
                id,
                "json-format"
                    | "qr-code"
                    | "calculator"
                    | "crypto-tool"
                    | "file-compare"
                    | "timestamp"
            ) {
            self.panel.input().to_owned()
        } else if id == "calculator" && rtools_tools::calculate(&self.query).is_some() {
            self.query.clone()
        } else {
            String::new()
        };
        self.panel.clear();
        self.menu = None;
        match id {
            "super-panel" => return self.manual_panel(),
            "settings" => return self.open_section(Section::Settings, None),
            "plugins" => return self.open_section(Section::Plugins, target),
            _ => {}
        }
        self.pin_drag = None;
        self.pin_hover = None;
        self.awaiting_index = false;
        self.pictures.reset(id == "ocr");
        self.page = Page::Tool(id);
        self.pin_editor = None;
        self.notice = None;
        self.revision += 1;
        self.query.clear();
        let work = match id {
            "screenshot" if self.smoke.is_none() => {
                let _ = self.tools.open(id, &input);
                return self.start_screenshot();
            }
            "memo" | "todo" => self.notes.open(id, &self.state).map(Msg::Organizer),
            "ocr" | "image" => Task::none(),
            "calendar" | "focus" => self.productivity.open(id).map(Msg::Productivity),
            "clipboard" => self.clips.open().map(Msg::History),
            "archive" => self.archives.open().map(Msg::Archives),
            "snippets" | "emoji" => self.snippets.open(id).map(Msg::Snippets),
            "monitor" => self.monitor.open().map(Msg::Monitor),
            _ => return self.tools.open(id, &input).map(Msg::Toolkit),
        };
        // 专用面板不会经过 tools.open，也要丢弃上一个工具中的图片、密码和未完成请求。
        self.tools.close();
        work
    }

    fn finish_launch(&mut self, action: Task<Msg>) -> Task<Msg> {
        self.persist();
        // 独立主窗口里的导航可能没有调用 hide。此时隐藏的快捷窗仍会重绘，
        // 必须和新写入的最近记录同步，不能继续用上一次的分组和下标。
        if self.is_launcher() {
            Task::batch([action, self.refresh()])
        } else {
            action
        }
    }

    pub(super) fn launch(&mut self, item: Item) -> Task<Msg> {
        if let Some(action) = Match::parse(&item.target) {
            return self.use_match(action);
        }
        if let Some(value) = item.target.strip_prefix("copy:") {
            match rtools_clipboard::copy_text(value) {
                Ok(()) => self.hide(),
                Err(e) => self.notice = Some(e),
            }
            return Task::none();
        }
        if let Some(id) = item.target.strip_prefix("tool:") {
            if let Some(t) = rtools_builtin::get(id) {
                self.state.record(item);
                let action = self.open_tool(t.id, None);
                return self.finish_launch(action);
            }
            self.notice = Some(rtools_i18n::tr("此工具暂不可用").into());
            return Task::none();
        }
        if is_plugin(&item.target) {
            self.state.record(item.clone());
            #[cfg(feature = "legacy-js")]
            let command = self
                .library
                .matches_command(&item.target, &self.query)
                .then(|| self.query.trim().to_owned());
            let action = self.open_tool("plugins", Some(&item.target));
            #[cfg(feature = "legacy-js")]
            if let Some(input) = command
                && self
                    .plugin
                    .active_item()
                    .is_some_and(|p| p.target == item.target)
            {
                let _ = self.plugin.update(crate::plugins::Msg::Input(input));
            }
            return self.finish_launch(action);
        }
        self.notice = None;
        self.hide();
        let target = item.target.clone();
        blocking(
            move || match target.strip_prefix(links::PREFIX) {
                Some(link) => links::open(link),
                None => rtools_catalog::open(&target),
            },
            move |result| Msg::Started(item, result),
        )
    }
}
