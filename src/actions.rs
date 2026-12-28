use super::*;

impl Launcher {
    pub fn update(&mut self, msg: Msg) -> Task<Msg> {
        let old_size = self.window_size();
        let work = self.handle(msg);
        let (width, height) = self.window_size();
        if self.visible && (width, height) != old_size {
            desktop::resize(TITLE, width, height);
        }
        work
    }
    pub(super) fn handle(&mut self, msg: Msg) -> Task<Msg> {
        match msg {
            Msg::Ready(id) if id == self.window => {
                if self.smoke.is_some() {
                    return Task::batch([
                        self.show(),
                        after(1600, Msg::Smoke(smoke::Step::Inspect)),
                    ]);
                }
                if !self.background {
                    return self.present_main();
                }
            }
            Msg::Ready(id) if self.main_window == Some(id) => return window::gain_focus(id),
            Msg::Ready(_) => {}
            Msg::Window(id, event) => return self.window_event(id, event),
            Msg::Section(page) => return self.open_section(page, None),
            Msg::QuickTool(id) => {
                let action = self.launch(tool_item(id));
                return Task::batch([action, self.show()]);
            }
            Msg::Native(desktop::Event::Main) if !self.capturing => return self.present_main(),
            Msg::Native(desktop::Event::Settings) if !self.capturing => {
                return self.open_section(Section::Settings, None);
            }
            Msg::Native(desktop::Event::Quit) | Msg::Quit => {
                self.flush();
                if !self.dirty {
                    return iced::exit();
                }
                return self.show();
            }
            Msg::Native(desktop::Event::Toggle) if self.visible => self.hide(),
            Msg::Native(desktop::Event::Show | desktop::Event::Toggle) | Msg::QuickSearch
                if !self.capturing =>
            {
                return Task::batch([self.navigate(Page::Home), self.show()]);
            }
            Msg::Native(_) | Msg::QuickSearch => {}
            Msg::Focus(focused) => {
                let lost = self.visible && self.focused && !focused;
                self.focused = self.visible && focused;
                if lost && self.smoke.is_none() && !self.capturing {
                    self.hide()
                } else if focused {
                    return self.focus();
                }
            }
            Msg::Drag => return window::drag(self.window),
            Msg::Hide => self.hide(),
            Msg::Back => {
                if self.page == Page::Home && !self.searching() {
                    self.hide()
                } else {
                    return self.navigate(Page::Home);
                }
            }
            Msg::Key(key, mods) if self.visible => return self.key(key, mods),
            Msg::Key(_, _) => {}
            Msg::Apps(apps) => {
                self.apps_loading = false;
                self.library.apps = apps;
                if self.is_launcher() {
                    return self.refresh();
                }
            }
            Msg::Icon(target, handle) => {
                if let Some(handle) = handle
                    && self.requested.contains(&target)
                {
                    self.icons.insert(target, handle);
                }
            }
            Msg::Query(query) => {
                self.menu = None;
                self.pin_drag = None;
                self.pin_hover = None;
                self.query = query;
                self.pin_editor = None;
                self.selected = 0;
                self.notice = None;
                return self.refresh();
            }
            Msg::Fetch(rev) => {
                if rev == self.revision
                    && let Some(index) = self.index.clone()
                {
                    let query = self.query.clone();
                    return Task::perform(
                        async move {
                            tokio::task::spawn_blocking(move || index.search(&query, 60))
                                .await
                                .unwrap_or_default()
                        },
                        move |items| Msg::Files(rev, items),
                    );
                }
            }
            Msg::Files(rev, files) => {
                if rev == self.revision {
                    self.loading_files = false;
                    self.awaiting_index |= self.index.as_ref().is_some_and(FileIndex::is_scanning);
                    library::add_files(&mut self.items, files);
                    return self.load_icons();
                }
            }
            Msg::Drop(path) => {
                if matches!(self.page, Page::Tool("ocr" | "image")) {
                    return self.pictures.dropped(path).map(Msg::Pictures);
                }
                if self.page == Page::Tool("archive") {
                    return self.archives.dropped(path).map(Msg::Archives);
                }
                if matches!(
                    self.page,
                    Page::Tool("file-compare" | "json-format" | "crypto-tool")
                ) {
                    return self.tools.dropped(path).map(Msg::Toolkit);
                }
                if self.is_launcher()
                    && let Some(item) = file_item(path)
                {
                    let pins = self
                        .pin_editor
                        .as_ref()
                        .map_or(&self.state, |edit| &edit.draft);
                    if !pins.is_pinned(&item.target) {
                        return self.handle(Msg::Pin(item));
                    }
                    self.notice = Some("已在固定区".into())
                }
            }
            Msg::Browse(s) => return self.navigate(Page::Shelf(s)),
            Msg::Turn(step) => {
                if self.is_launcher() && self.items.len() > self.capacity() {
                    let start = self
                        .offset
                        .saturating_add_signed(step as isize * self.capacity() as isize);
                    if start < self.items.len() {
                        self.pin_hover = None;
                        return self.select(start);
                    }
                }
            }
            Msg::Launch(item) => return self.launch(item),
            Msg::MenuAt(target, position) => return self.show_menu(target, position),
            Msg::MenuHover(action) => {
                if let Some(menu) = &mut self.menu {
                    menu.highlight = Some(action);
                }
            }
            Msg::MenuPick(action) => return self.pick_menu(action),
            Msg::CloseMenu => {
                self.menu = None;
                return self.focus();
            }
            Msg::Submit if self.menu.is_some() => {}
            Msg::Submit if self.pin_editor.is_some() => return self.finish_pins(true),
            Msg::Submit => {
                if let Some(item) = self.items.get(self.selected) {
                    return self.launch(item.clone());
                }
            }
            Msg::Started(item, result) => match result {
                Ok(()) => {
                    // Web searches may contain personal queries. Only manual pins persist.
                    if !item.target.starts_with(links::PREFIX) {
                        self.state.record(item);
                    }
                    self.persist();
                    if self.is_launcher() {
                        return self.refresh();
                    }
                }
                Err(e) => {
                    self.notice = Some(format!("无法打开 {}，{e}", item.name));
                    return self.show();
                }
            },
            Msg::GrabPin(index) => {
                if self.pin_editor.is_some() {
                    self.selected = index;
                }
                self.pin_drag = Some((index, false));
                self.pin_hover = Some(index);
            }
            Msg::HoverPin(index, inside) => {
                if inside {
                    self.pin_hover = Some(index)
                } else if self.pin_hover == Some(index) {
                    self.pin_hover = None
                }
                if let Some((start, moved)) = &mut self.pin_drag
                    && (*start != index || !inside)
                {
                    *moved = true;
                }
            }
            Msg::DropPin(target) => {
                if let (Some((from, moved)), Some(to)) = (self.pin_drag.take(), target) {
                    if from == to
                        && !moved
                        && self.pin_editor.is_none()
                        && let Some(item) = self.state.pins.get(to)
                    {
                        return self.launch(item.clone());
                    }
                    return self.reorder_pin(from, to);
                }
            }
            Msg::Pin(item) => {
                self.pin_drag = None;
                self.pin_hover = None;
                if !item.target.starts_with("copy:") {
                    let editing = self.pin_editor.is_some();
                    let state = self
                        .pin_editor
                        .as_mut()
                        .map_or(&mut self.state, |edit| &mut edit.draft);
                    // 所有入口共用限制。旧配置可以超过上限，始终允许整理和移除。
                    if state.pins.len() >= MAX_PINS && !state.is_pinned(&item.target) {
                        self.notice = Some(format!("最多固定 {MAX_PINS} 项，请先取消一个固定项"));
                        return Task::none();
                    }
                    self.notice = None;
                    let home = !editing && self.page == Page::Home && self.query.trim().is_empty();
                    let previous = home.then(|| self.library.home(state)[1].range.clone());
                    state.toggle_pin(item);
                    if editing {
                        return self.refresh();
                    }
                    // 固定区变长或缩短时，保持下方已选工具不变。
                    if let Some(previous) = previous {
                        let end = previous.start + state.pins.len().min(MAX_PINS);
                        if self.selected >= previous.end {
                            self.selected = end + (self.selected - previous.end);
                        } else if self.selected >= end {
                            self.selected = end.saturating_sub(1);
                        }
                    }
                    self.persist();
                    return Task::batch([self.refresh(), self.focus()]);
                }
            }
            Msg::Shift(index, dir) => {
                return self.reorder_pin(index, index.saturating_add_signed(dir as isize));
            }
            Msg::Forget(item) => {
                self.state
                    .recent
                    .retain(|entry| entry.target != item.target);
                self.persist();
                return self.refresh();
            }
            Msg::Reveal(item) => {
                if let Err(e) = rtools_catalog::reveal(&item.target) {
                    self.notice = Some(e)
                } else {
                    self.hide()
                }
            }
            Msg::EditPins => return self.start_pins(),
            Msg::FinishPins(save) => return self.finish_pins(save),
            Msg::Dismiss => self.notice = None,
            Msg::Change(key) => return self.change(key),
            Msg::Save(seq) => {
                if seq == self.saving {
                    self.flush()
                }
            }
            Msg::Tick => {
                if let Some(history) = self.history.as_mut() {
                    history.poll();
                }
                // Refresh a query submitted before the initial index was ready.
                if self.visible
                    && self.is_launcher()
                    && self.searching()
                    && !self.loading_files
                    && self.awaiting_index
                    && !self.index.as_ref().is_some_and(FileIndex::is_scanning)
                {
                    return self.refresh();
                }
            }
            Msg::Organizer(msg) => {
                let (changed, task) = self.notes.update(msg, &mut self.state);
                if changed {
                    self.dirty = true;
                    self.saving += 1;
                    return Task::batch([
                        task.map(Msg::Organizer),
                        after(300, Msg::Save(self.saving)),
                    ]);
                }
                return task.map(Msg::Organizer);
            }
            Msg::History(history::Msg::Enable) => {
                if self.history.is_none() {
                    let _ = self.change(OptionKey::Clipboard);
                }
                return self.clips.open().map(Msg::History);
            }
            Msg::History(msg) => {
                return self
                    .clips
                    .update(msg, self.history.as_mut())
                    .map(Msg::History);
            }
            Msg::Plugins(msg) => {
                let changed = msg.changes_catalog();
                let task = self.plugin.update(msg).map(Msg::Plugins);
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
                let plugins = self.plugin.entries();
                self.library.update_plugins(plugins);
                if self.is_launcher() {
                    return Task::batch([task, self.refresh()]);
                }
                return task;
            }
            Msg::Toolkit(toolkit::Msg::PickColor) => {
                self.begin_capture();
                return Task::perform(
                    async {
                        tokio::time::sleep(Duration::from_millis(220)).await;
                        tokio::task::spawn_blocking(rtools_utilities::pick_color)
                            .await
                            .unwrap_or_else(|e| Err(e.to_string()))
                    },
                    Msg::Picked,
                );
            }
            Msg::Pictures(pictures::Msg::Capture) => {
                return self.handle(Msg::Toolkit(toolkit::Msg::Capture(true)));
            }
            Msg::Pictures(msg) => return self.pictures.update(msg).map(Msg::Pictures),
            Msg::Toolkit(toolkit::Msg::Capture(region)) => {
                self.begin_capture();
                return Task::perform(
                    async move {
                        tokio::time::sleep(Duration::from_millis(220)).await;
                        let capture = if region {
                            rtools_utilities::screenshot_region
                        } else {
                            rtools_utilities::screenshot
                        };
                        tokio::task::spawn_blocking(capture)
                            .await
                            .unwrap_or_else(|e| Err(e.to_string()))
                    },
                    Msg::Captured,
                );
            }
            Msg::Picked(result) => {
                self.capturing = false;
                return Task::batch([self.show(), self.tools.picked(result).map(Msg::Toolkit)]);
            }
            Msg::Captured(result) => {
                self.capturing = false;
                if matches!(self.page, Page::Tool("ocr" | "image")) {
                    return Task::batch([
                        self.show(),
                        self.pictures.captured(result).map(Msg::Pictures),
                    ]);
                }
                return Task::batch([self.show(), self.tools.captured(result).map(Msg::Toolkit)]);
            }
            Msg::Toolkit(msg) => return self.tools.update(msg).map(Msg::Toolkit),
            Msg::Monitor(msg) if self.page == Page::Tool("monitor") => {
                return self.monitor.update(msg).map(Msg::Monitor);
            }
            Msg::Monitor(_) => {}
            Msg::Productivity(msg) => {
                let action = self.productivity.update(msg).map(Msg::Productivity);
                if let Some(notice) = self.productivity.take_notice() {
                    self.notice = Some(notice);
                }
                return action;
            }
            Msg::Snippets(msg) => return self.snippets.update(msg).map(Msg::Snippets),
            Msg::Archives(msg) => return self.archives.update(msg).map(Msg::Archives),
            Msg::Smoke(step) => return self.test_step(step),
        }
        Task::none()
    }
    fn begin_capture(&mut self) {
        self.capturing = true;
        self.visible = false;
        self.focused = false;
        desktop::hide(TITLE)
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
        if self.pin_editor.is_some() {
            return self.pin_key(key, mods);
        }
        if key == Key::Named(Named::Escape) {
            if self.page == Page::Home {
                self.hide();
                return Task::none();
            }
            return self.navigate(Page::Home);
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
