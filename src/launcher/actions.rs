mod panels;
mod pins;
mod search;

use super::library::{COLUMNS, Shelf, tool_item};
use super::startup::{new_history, new_index, scan};
use super::{Launcher, Msg, OptionKey, Page, Section, TITLE, after, library, smoke};
use crate::{history, monitor, pictures, toolkit};
use iced::keyboard::{Key, key::Named};
use iced::{Task, keyboard, window};
use rtools_desktop as desktop;
use std::path::Path;

impl Launcher {
    pub fn update(&mut self, msg: Msg) -> Task<Msg> {
        let old_size = self.window_size();
        let was_panel = self.page == Page::Super;
        let work = self.handle(msg);
        let (width, height) = self.window_size();
        if self.visible && (width, height) != old_size && (was_panel || self.page != Page::Super) {
            desktop::resize(TITLE, width, height);
        }
        work
    }

    pub(super) fn handle(&mut self, msg: Msg) -> Task<Msg> {
        match msg {
            Msg::Ready(id) => self.ready(id),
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
            Msg::AppUpdate(event) => self.app_update(event),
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
            Msg::Toolkit(toolkit::Msg::PickColor) => self.pick_color(),
            Msg::Pictures(pictures::Msg::Capture) => self.capture(true),
            Msg::Pictures(msg) => self.update_picture(msg),
            Msg::Toolkit(toolkit::Msg::ScreenshotTo(target)) => self.route_screenshot(target),
            Msg::Toolkit(toolkit::Msg::OpenMonitor) if self.page == Page::Tool("system-info") => {
                self.launch(tool_item("monitor"))
            }
            Msg::Toolkit(toolkit::Msg::Capture(region)) => self.capture(region),
            Msg::Picked(result) => {
                self.capturing = false;
                Task::batch([self.show(), self.tools.picked(result).map(Msg::Toolkit)])
            }
            Msg::Captured(result) => self.captured(result),
            Msg::Toolkit(msg) => self.tools.update(msg).map(Msg::Toolkit),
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
                return Task::batch([self.show(), after(1600, Msg::Smoke(smoke::Step::Inspect))]);
            }
            if !self.background {
                return self.present_main();
            }
        } else if self.main_window == Some(id) {
            return window::gain_focus(id);
        }
        Task::none()
    }

    fn native(&mut self, event: desktop::Event) -> Task<Msg> {
        match event {
            desktop::Event::SuperPanel if !self.capturing => self.request_panel(),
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
        let lost = self.visible && self.focused && !focused;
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
        self.offset = self.selected / self.capacity() * self.capacity();
        self.load_icons()
    }

    fn lengths(&self) -> Vec<usize> {
        if self.page == Page::Home && !self.searching() {
            self.library
                .home(&self.state)
                .into_iter()
                .flat_map(|group| self.items[group.range].chunks(COLUMNS).map(|row| row.len()))
                .collect()
        } else {
            self.items
                .chunks(if self.searching() { 1 } else { COLUMNS })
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
        if self.page == Page::Tool("monitor") && self.monitor.popup_open() {
            if key == Key::Named(Named::Escape) {
                return self.handle(Msg::Monitor(monitor::Msg::Dismiss));
            }
            return Task::none();
        }
        if key == Key::Named(Named::Escape) {
            if self.page == Page::Home {
                self.hide();
                return Task::none();
            }
            return self.back_from_tool();
        }
        if command && key.as_ref() == Key::Character(",") {
            self.flush();
            self.tools.close();
            return self.open_tool("settings", None);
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
            Key::Named(Named::ArrowRight | Named::ArrowLeft) if self.query.is_empty() => {
                let dir = if key == Key::Named(Named::ArrowRight) {
                    1
                } else {
                    -1
                };
                if mods.shift() && self.page == Page::Shelf(Shelf::Pinned) {
                    return self.handle(Msg::Shift(self.selected, dir));
                }
                self.select((self.selected as i32 + dir).rem_euclid(len as i32) as usize)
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
            OptionKey::Alt => match desktop::set_double_alt(!settings.double_alt) {
                Ok(()) => settings.double_alt = !settings.double_alt,
                Err(e) => self.notice = Some(e),
            },
            OptionKey::AutoStart => {
                match rtools_utilities::set_auto_start(!settings.launch_at_login) {
                    Ok(()) => settings.launch_at_login = !settings.launch_at_login,
                    Err(e) => self.notice = Some(e),
                }
            }
            OptionKey::Clipboard => {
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
