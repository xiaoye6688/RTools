mod panels;
mod pins;
mod search;
mod tool_keys;

use super::library::{COLUMNS, Shelf, tool_item};
use super::startup::{new_history, new_index, scan};
use super::{Launcher, Msg, OptionKey, Page, Section, library, search_title, smoke};
use crate::{history, monitor, pictures, toolkit};
use iced::keyboard::{Key, key::Named};
use iced::{Task, keyboard, window};
use rtools_desktop as desktop;
use std::path::Path;

impl Launcher {
    pub fn update(&mut self, msg: Msg) -> Task<Msg> {
        let ready = if let Msg::Ready(id) = &msg {
            Some(*id)
        } else {
            None
        };
        let old_size = self.window_size();
        let was_panel = self.page == Page::Super;
        let work = self.handle(msg);
        #[cfg(windows)]
        if was_panel != (self.page == Page::Super && self.visible) && self.smoke.is_none() {
            let session = if was_panel {
                None
            } else {
                self.panel.opening = self.panel.opening.wrapping_add(1);
                Some(self.panel.opening)
            };
            desktop::watch_panel(search_title(), session);
        }
        let (width, height) = self.window_size();
        if !self.offscreen
            && self.visible
            && (width, height) != old_size
            && (was_panel || self.page != Page::Super)
        {
            if self.page == Page::Super {
                desktop::resize_panel(search_title(), width, height, self.panel.direction);
            } else {
                desktop::resize(search_title(), width, height);
            }
        }
        self.sync_opacity(ready, work)
    }

    pub(super) fn handle(&mut self, msg: Msg) -> Task<Msg> {
        match msg {
            Msg::Ready(id) => self.ready(id),
            Msg::SystemTheme(mode) => {
                self.system_mode = mode;
                Task::none()
            }
            Msg::Window(id, event) => self.window_event(id, event),
            Msg::Section(page) => self.open_section(page, None),
            Msg::QuickTool(_) if self.capturing => Task::none(),
            Msg::QuickTool(id) => {
                let action = self.launch(tool_item(id));
                Task::batch([action, self.show()])
            }
            Msg::Native(event) => self.native(event),
            Msg::Super(event) => self.panel_action(event),
            Msg::QuickSearch => self.native(desktop::Event::Show),
            #[cfg(windows)]
            Msg::CheckSearchFocus(request) => self.check_search_focus(request),
            Msg::Quit => self.native(desktop::Event::Quit),
            Msg::Focus(focused) => self.focus_changed(focused),
            Msg::Drag => window::drag(self.window),
            Msg::Hide => {
                self.hide();
                Task::none()
            }
            Msg::Back
                if self.page == Page::Super || (self.page == Page::Home && !self.searching()) =>
            {
                self.hide();
                Task::none()
            }
            Msg::Back => self.back_from_tool(),
            Msg::Key(key, mods) if self.visible => self.key(key, mods),
            Msg::Key(_, _) => Task::none(),
            Msg::Apps(apps) => self.apps_loaded(apps),
            Msg::Icon(target, handle) => self.icon_loaded(target, handle),
            Msg::Query(query) => self.query_changed(query),
            Msg::Fetch(rev) => self.fetch_files(rev),
            Msg::Files(rev, files) => self.files_loaded(rev, files),
            Msg::Drop(path) => self.file_dropped(path),
            Msg::Browse(s) => self.navigate(Page::Shelf(s)),
            Msg::Turn(step) => self.turn_page(step),
            Msg::Launch(item) => self.launch(item),
            Msg::MenuAt(target, position) => self.show_menu(target, position),
            Msg::MenuHover(action) => {
                if let Some(menu) = &mut self.menu {
                    menu.highlight = Some(action);
                }
                Task::none()
            }
            Msg::MenuPick(action) => self.pick_menu(action),
            Msg::CloseMenu => {
                self.menu = None;
                self.focus()
            }
            Msg::Submit if self.menu.is_some() => Task::none(),
            Msg::Submit if self.pin_editor.is_some() => self.finish_pins(true),
            Msg::Submit => self
                .items
                .get(self.selected)
                .cloned()
                .map_or_else(Task::none, |item| self.launch(item)),
            Msg::Started(item, result) => self.started(item, result),
            Msg::GrabPin(index) => self.grab_pin(index),
            Msg::HoverPin(index, inside) => {
                self.hover_pin(index, inside);
                Task::none()
            }
            Msg::DropPin(target) => self.drop_pin(target),
            Msg::Pin(item) => self.toggle_pin(item),
            Msg::Shift(index, dir) => {
                self.reorder_pin(index, index.saturating_add_signed(dir as isize))
            }
            Msg::Forget(item) => self.forget_recent(item),
            Msg::Reveal(item) => self.reveal_item(item),
            Msg::EditPins => self.start_pins(),
            Msg::FinishPins(save) => self.finish_pins(save),
            Msg::Dismiss => {
                self.notice = None;
                Task::none()
            }
            Msg::Change(key) => self.change(key),
            Msg::Hotkey(event) => self.edit_hotkey(event),
            Msg::AutoStart(event) => self.auto_start_event(event),
            Msg::Background(event) => self.background_event(event),
            Msg::AppUpdate(event) => self.app_update(event),
            Msg::About(event) => self.about.handle(event, self.smoke.is_some()),
            Msg::WebDav(event) => self.webdav_action(event),
            Msg::Save(seq) => {
                if seq == self.saving {
                    self.flush()
                }
                Task::none()
            }
            Msg::Tick => self.tick(),
            Msg::Organizer(msg) => self.organize(msg),
            Msg::History(history::Msg::Enable) => self.enable_history(),
            Msg::History(msg) => self
                .clips
                .update(msg, self.history.as_mut())
                .map(Msg::History),
            Msg::Plugins(msg) => self.update_plugins(msg),
            Msg::Toolkit(msg) => self.tool_action(msg),
            Msg::Pictures(pictures::Msg::Capture) => self.capture(true),
            Msg::Pictures(msg) => self.update_picture(msg),
            Msg::Picked(result) => self.picked(result),
            Msg::Captured(result) => self.captured(result),
            Msg::Screen(event) => self.screen_event(event),
            Msg::Monitor(monitor::Msg::ConfirmEnd(_)) if self.smoke.is_some() => Task::none(),
            Msg::Monitor(msg) if self.page == Page::Tool("monitor") => {
                self.monitor.update(msg).map(Msg::Monitor)
            }
            Msg::Monitor(_) => Task::none(),
            Msg::Productivity(msg) => self.update_productivity(msg),
            Msg::Snippets(msg) => self.snippets.update(msg).map(Msg::Snippets),
            Msg::Archives(msg) => self.archives.update(msg).map(Msg::Archives),
            Msg::Smoke(step) => self.test_step(step),
        }
    }

    fn ready(&mut self, id: window::Id) -> Task<Msg> {
        if id == self.window {
            if self.smoke.is_some() {
                return Task::batch([self.show(), self.smoke_after(1600, smoke::Step::Inspect)]);
            }
            let restore = self.restore_backgrounds();
            if self.background {
                restore
            } else {
                Task::batch([restore, self.present_main()])
            }
        } else if self.main_window == Some(id) {
            window::gain_focus(id)
        } else {
            self.screen_ready(id)
        }
    }

    fn native(&mut self, event: desktop::Event) -> Task<Msg> {
        match event {
            desktop::Event::Toggle | desktop::Event::SuperPanel if self.editing_key.is_some() => {
                Task::none()
            }
            #[cfg(windows)]
            desktop::Event::PanelFrom(_) if self.editing_key.is_some() => Task::none(),
            desktop::Event::SuperPanel if !self.capturing => self.request_panel(),
            #[cfg(windows)]
            desktop::Event::PanelFrom(source) if !self.capturing => self.panel_from(source),
            #[cfg(windows)]
            desktop::Event::OutsidePanel(opening)
                if self.visible && self.page == Page::Super && self.panel.opening == opening =>
            {
                self.hide();
                Task::none()
            }
            desktop::Event::PanelError(reason) => {
                self.notice = Some(reason.into());
                Task::none()
            }
            desktop::Event::Main if !self.capturing => self.present_main(),
            desktop::Event::Settings if !self.capturing => {
                self.open_section(Section::Settings, None)
            }
            desktop::Event::Quit => {
                self.flush();
                if self.dirty {
                    self.show()
                } else {
                    self.updates.transfer.cancel();
                    iced::exit()
                }
            }
            #[cfg(windows)]
            desktop::Event::Toggle if self.search_needs_activation() => self.show(),
            desktop::Event::Toggle if self.visible => {
                self.hide();
                Task::none()
            }
            desktop::Event::Show | desktop::Event::Toggle if !self.capturing => {
                Task::batch([self.navigate(Page::Home), self.show()])
            }
            _ => Task::none(),
        }
    }

    fn focus_changed(&mut self, focused: bool) -> Task<Msg> {
        #[cfg(windows)]
        if !focused {
            // 某些窗口先收到 Unfocused，不能因此取消尚未完成的首次激活。
            if self.visible
                && self.is_launcher()
                && !self.capturing
                && self.pin_editor.is_none()
                && self.menu.is_none()
                && self
                    .pending_search
                    .is_some_and(|request| request.may_defer_blur())
            {
                return Task::none();
            }
            self.pending_search = None;
        }
        // Windows 置顶显示并不保证先收到 Focused。超级面板必须响应首次 Unfocused。
        let lost = self.visible
            && (self.focused || (cfg!(windows) && self.page == Page::Super))
            && !focused;
        self.focused = self.visible && focused;
        // 授权定位或钥匙串时，系统对话框会暂时拿走键盘焦点。
        let authorizing = self.page == Page::Tool("qr-code") && self.tools.wifi_pending();
        if lost && self.smoke.is_none() && !self.capturing && !authorizing {
            self.hide()
        } else if focused {
            return self.focus();
        }
        Task::none()
    }

    pub(super) fn select(&mut self, index: usize) -> Task<Msg> {
        self.selected = index.min(self.items.len().saturating_sub(1));
        self.offset = self.pages().range.start;
        self.load_icons()
    }

    fn lengths(&self) -> Vec<usize> {
        if self.searching() {
            library::result_lengths(&self.items)
        } else if self.page == Page::Home {
            self.library
                .home(&self.state)
                .into_iter()
                .filter_map(|group| self.items.get(group.range))
                .flat_map(|items| items.chunks(COLUMNS).map(|row| row.len()))
                .collect()
        } else {
            self.items
                .chunks(COLUMNS)
                .map(|chunk| chunk.len())
                .collect()
        }
    }

    fn key(&mut self, key: Key, mods: keyboard::Modifiers) -> Task<Msg> {
        let command = mods.command();
        if self.page == Page::Super {
            return self.panel_key(key, mods);
        }
        if self.pin_editor.is_some() {
            return self.pin_key(key, mods);
        }
        if key == Key::Named(Named::Escape) {
            if self.page == Page::Home {
                self.hide();
                return Task::none();
            }
            return self.back_from_tool();
        }
        if self.page == Page::Tool("monitor") && self.monitor.popup_open() {
            return Task::none();
        }
        if let Page::Tool(id) = self.page
            && let Some(work) = self.tool_key(id, &key, mods)
        {
            return work;
        }
        if command && key.as_ref() == Key::Character(",") {
            self.flush();
            self.tools.close();
            return self.open_tool("settings", None);
        }
        if key == Key::Named(Named::Enter)
            && self.page == Page::Tool("screenshot")
            && self.tools.screenshot_bytes().is_some()
        {
            return self.handle(Msg::Toolkit(toolkit::Msg::Copy));
        }
        if !self.is_launcher() {
            return Task::none();
        }
        let selected = self.items.get(self.selected).cloned();
        let len = self.items.len().max(1);
        match key.as_ref() {
            Key::Named(Named::ArrowDown | Named::ArrowUp) => {
                let dir = if key == Key::Named(Named::ArrowDown) {
                    1
                } else {
                    -1
                };
                self.select(library::step(&self.lengths(), self.selected, dir))
            }
            Key::Named(Named::ArrowRight | Named::ArrowLeft)
                if self.query.is_empty() || (self.searching() && mods.is_empty()) =>
            {
                let dir = if key == Key::Named(Named::ArrowRight) {
                    1
                } else {
                    -1
                };
                if mods.shift() && self.page == Page::Shelf(Shelf::Pinned) {
                    return self.handle(Msg::Shift(self.selected, dir));
                }
                let selected =
                    self.select((self.selected as i32 + dir).rem_euclid(len as i32) as usize);
                if self.searching() {
                    // 搜索框仍有焦点，导航时不能让光标跟着移动，影响下一次输入。
                    return Task::batch([
                        selected,
                        iced::widget::operation::move_cursor_to_end(super::SEARCH),
                    ]);
                }
                selected
            }
            Key::Named(Named::PageDown) => self.handle(Msg::Turn(1)),
            Key::Named(Named::PageUp) => self.handle(Msg::Turn(-1)),
            Key::Character("p" | "P") if command && selected.is_some() => {
                self.handle(Msg::Pin(selected.unwrap()))
            }
            Key::Character("o" | "O")
                if command
                    && selected
                        .as_ref()
                        .is_some_and(|i| Path::new(&i.target).is_absolute()) =>
            {
                self.handle(Msg::Reveal(selected.unwrap()))
            }
            Key::Character(digit) if command && digit.len() == 1 => {
                if let Ok(n @ 1..=9) = digit.parse::<usize>()
                    && let Some(item) = self.state.pins.get(n - 1)
                {
                    return self.launch(item.clone());
                }
                Task::none()
            }
            _ => Task::none(),
        }
    }

    fn change(&mut self, key: OptionKey) -> Task<Msg> {
        self.notice = None;
        let settings = &mut self.state.settings;
        match key {
            OptionKey::Appearance(value) => settings.theme = value.to_owned(),
            OptionKey::Scheme(scheme) => settings.color_scheme = scheme,
            OptionKey::Language(value) => {
                settings.language = value.to_owned();
                rtools_i18n::select(value);
                #[cfg(target_os = "macos")]
                if !self.offscreen {
                    desktop::refresh_language();
                }
                self.library.reload_language();
                self.persist();
                return if self.is_launcher() {
                    self.refresh()
                } else {
                    Task::none()
                };
            }
            OptionKey::Clipboard => {
                self.clips.reset();
                settings.clipboard = !settings.clipboard;
                self.history = settings.clipboard.then(new_history);
            }
            OptionKey::Files => {
                settings.file_search = !settings.file_search;
                self.index = settings.file_search.then(new_index);
            }
            OptionKey::Reindex => {
                if let Some(index) = &self.index {
                    index.refresh();
                }
                self.icons.clear();
                self.requested.clear();
                self.apps_loading = true;
                return scan();
            }
        }
        self.persist();
        Task::none()
    }
}
