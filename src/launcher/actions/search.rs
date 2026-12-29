use crate::launcher::library::{Entry, file_item};
use crate::launcher::{Launcher, Msg, Page, library, links};
use iced::Task;
use iced::widget::image::Handle;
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

        Task::none()
    }

    pub(super) fn files_loaded(&mut self, rev: u64, files: Vec<PathBuf>) -> Task<Msg> {
        if rev == self.revision {
            self.loading_files = false;
            self.awaiting_index |= self.index.as_ref().is_some_and(FileIndex::is_scanning);
            library::add_files(&mut self.items, files);
            return self.load_icons();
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
            self.notice = Some("已在固定区".into())
        }

        Task::none()
    }

    pub(super) fn turn_page(&mut self, step: i32) -> Task<Msg> {
        if self.is_launcher() && self.items.len() > self.capacity() {
            let start = self
                .offset
                .saturating_add_signed(step as isize * self.capacity() as isize);
            if start < self.items.len() {
                self.pin_hover = None;
                return self.select(start);
            }
        }

        Task::none()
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
                self.notice = Some(format!("无法打开 {}，{e}", item.name));
                return self.show();
            }
        }
        Task::none()
    }

    pub(super) fn tick(&mut self) -> Task<Msg> {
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
