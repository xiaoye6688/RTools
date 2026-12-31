use crate::launcher::library::{Entry, Match, file_item};
use crate::launcher::{Launcher, Msg, Page, Section, library, links};
use iced::Task;
use iced::widget::image::Handle;
use rtools_i18n::{tr, trf};
use rtools_search::FileIndex;
use rtools_store::Item;
use std::path::PathBuf;

impl Launcher {
    pub(super) fn apps_loaded(&mut self, apps: Vec<Entry>) -> Task<Msg> {
        self.apps_loading = false;
        self.library.apps = apps;
        if self.is_launcher() {
            return self.refresh();
        }

        Task::none()
    }

    pub(super) fn query_changed(&mut self, query: String) -> Task<Msg> {
        self.menu = None;
        self.pin_drag = None;
        self.pin_hover = None;
        self.query = query;
        self.pin_editor = None;
        self.selected = 0;
        self.notice = None;
        self.refresh()
    }

    pub(super) fn fetch_files(&mut self, rev: u64) -> Task<Msg> {
        if rev != self.revision {
            return Task::none();
        }
        if let Some(index) = self.index.clone() {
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

        self.files_loaded(rev, Vec::new())
    }

    pub(super) fn files_loaded(&mut self, rev: u64, files: Vec<PathBuf>) -> Task<Msg> {
        if rev == self.revision {
            let external = self.external_search().enabled();
            self.loading_files = external;
            self.awaiting_index |= self.index.as_ref().is_some_and(FileIndex::is_scanning);
            let selected = self.result_selection_target();
            library::add_files(&mut self.items, files);
            self.restore_selection(selected);
            let icons = self.load_icons();
            return if external {
                Task::batch([icons, self.queue_external(rev)])
            } else {
                icons
            };
        }

        Task::none()
    }

    pub(super) fn file_dropped(&mut self, path: PathBuf) -> Task<Msg> {
        if self.page == Page::Super {
            return self.drop_in_panel(path);
        }
        if matches!(self.page, Page::Tool("ocr" | "image")) {
            return self.pictures.dropped(path).map(Msg::Pictures);
        }
        if self.page == Page::Tool("archive") {
            return self.archives.dropped(path).map(Msg::Archives);
        }
        if matches!(
            self.page,
            Page::Tool("file-compare" | "json-format" | "crypto-tool" | "qr-code")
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
            self.notice = Some(tr("已在固定区").into())
        }

        Task::none()
    }

    pub(super) fn turn_page(&mut self, step: i32) -> Task<Msg> {
        if self.is_launcher()
            && let Some(start) = self.pages().turn(step)
        {
            self.pin_hover = None;
            return self.select(start);
        }

        Task::none()
    }

    /// 仅由显式选择进入。搜索过程不生成外部网址，也不将搜索词交给插件。
    pub(in crate::launcher) fn use_match(&mut self, action: Match) -> Task<Msg> {
        let query = self.query.trim();
        if !self.is_launcher() || query.is_empty() || query.len() > 512 {
            return Task::none();
        }
        let input = query.to_owned();
        match action {
            Match::Translate => {
                self.present_panel(Ok(rtools_desktop::Selection::Text(input)), false)
            }
            Match::Plugins => {
                #[cfg(feature = "legacy-js")]
                let open = self.open_section(Section::Market, None);
                #[cfg(not(feature = "legacy-js"))]
                let open = self.open_section(Section::Plugins, None);
                let filter = self.plugin.update(crate::plugins::Msg::Filter(input));
                Task::batch([open, filter.map(Msg::Plugins)])
            }
            Match::Clipboard => {
                let open = self.open_tool("clipboard", None);
                let filter = self
                    .clips
                    .update(crate::history::Msg::Search(input), self.history.as_mut());
                Task::batch([open, filter.map(Msg::History)])
            }
            Match::Files => {
                let search = self.query_changed(format!("file: {input}"));
                Task::batch([
                    search,
                    self.focus()
                        .chain(iced::widget::operation::move_cursor_to_end(
                            crate::launcher::SEARCH,
                        )),
                ])
            }
            Match::Baidu | Match::Bing => {
                let prefix = if action == Match::Baidu { "bd " } else { "?" };
                if let Some(link) = links::link(&format!("{prefix}{input}")) {
                    return self.launch(link);
                }
                self.notice = Some(tr("搜索词太长，请缩短后再试").into());
                Task::none()
            }
        }
    }

    pub(super) fn started(&mut self, item: Item, result: Result<(), String>) -> Task<Msg> {
        match result {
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
                self.notice = Some(trf!("无法打开 {}，{}", item.name, e));
                return self.show();
            }
        }
        Task::none()
    }

    pub(super) fn tick(&mut self) -> Task<Msg> {
        if self.smoke.is_none()
            && let Some(history) = self.history.as_mut()
        {
            history.poll();
        }
        // Refresh a query submitted before the initial index was ready.
        if self.visible
            && self.is_launcher()
            && self.searching()
            && !self.loading_files
            && let Some(index) = &self.index
        {
            if self.awaiting_index && !index.is_scanning() {
                return self.refresh();
            }
            self.awaiting_index |= index.refresh_changed();
        }

        Task::none()
    }

    pub(super) fn icon_loaded(&mut self, target: String, handle: Option<Handle>) -> Task<Msg> {
        if let Some(handle) = handle
            && self.requested.contains(&target)
        {
            self.icons.insert(target, handle);
        }
        Task::none()
    }

    pub(super) fn forget_recent(&mut self, item: Item) -> Task<Msg> {
        self.state
            .recent
            .retain(|entry| entry.target != item.target);
        self.persist();
        self.refresh()
    }

    pub(super) fn reveal_item(&mut self, item: Item) -> Task<Msg> {
        if let Err(e) = rtools_catalog::reveal(&item.target) {
            if self.page == Page::Super {
                self.panel.reveal_error(e);
            } else {
                self.notice = Some(e);
            }
        } else {
            self.hide()
        }
        Task::none()
    }
}
