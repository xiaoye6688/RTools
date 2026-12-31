use super::importing::Source;
use super::{BATCH_SIZE, FIELD, INPUT, LIST, Msg, Page, Panel, SEARCH};
use crate::task::blocking;
use iced::{
    Task,
    widget::{operation, scrollable, text_editor},
};
use rtools_i18n::{tr, trf};

impl Panel {
    pub fn update(&mut self, msg: Msg) -> Task<Msg> {
        match msg {
            Msg::ImportGuide => {
                if matches!(self.page, Page::Local)
                    && self.importing.is_none()
                    && self.removing.is_none()
                    && !self.previewing
                {
                    self.page = Page::ImportGuide;
                    self.message = None;
                }
            }
            Msg::ImportUtools => return self.preview_import(Source::Picker),
            Msg::PreviewImport(path) => return self.preview_import(Source::Dropped(path)),
            Msg::PreviewExample => return self.preview_import(Source::Example),
            Msg::Previewed(revision, result) => self.previewed(revision, result),
            Msg::CancelImport => self.importing = None,
            Msg::ConfirmImport => return self.install_import(),
            Msg::Imported(result) => self.finish_import(result),
            Msg::Publish => return Self::publish_guide(),
            Msg::Feed(feed) => {
                self.feed = feed;
                return self.reset_list();
            }
            Msg::Category(name) => {
                self.category = name;
                return self.reset_list();
            }
            Msg::AutoUpdate(enabled) => return self.configure_updates(enabled),
            Msg::Scheduled => return self.schedule(),
            Msg::Available(result) => return self.available(result),
            Msg::CheckUpdates => return self.check(None),
            Msg::ShowUpdate(dir) => return self.check(Some(dir)),
            Msg::Checked(result) => self.checked(result),
            Msg::Remove(dir) => self.remove(dir),
            Msg::ConfirmRemove => return self.uninstall_confirmed(),
            Msg::CancelRemove => self.removing = None,
            Msg::Removed(result) => self.finish_remove(result),
            Msg::Installed => return self.open(None),
            Msg::Market => return self.open_market(),
            Msg::Back => {
                if matches!(self.page, Page::Details(_)) {
                    self.page = Page::Market;
                    self.message = None;
                    return operation::focus(SEARCH);
                }
                return self.select(None);
            }
            Msg::Refresh => return self.refresh(),
            Msg::Folder(runtime) => return Self::open_folder(runtime),
            Msg::FolderResult(result) => self.message = result.err(),
            Msg::Filter(value) => {
                self.filter = value;
                return self.reset_list();
            }
            Msg::Compatible => {
                self.compatible = !self.compatible;
                return self.reset_list();
            }
            Msg::More => self.shown += BATCH_SIZE,
            Msg::Details(index)
                if matches!(self.page, Page::Market)
                    && !self.listing
                    && self.listing(index).is_some() =>
            {
                self.page = Page::Details(index);
                self.message = None;
            }
            Msg::Details(_) => {}
            Msg::Install => return self.install(),
            Msg::InstalledResult(result) => self.finish_install(result),
            Msg::Toggle(dir) => return self.toggle(dir),
            Msg::Discovered(result) => self.apply_catalog(result),
            Msg::Listed(result) => self.listed(result),
            Msg::Open(id) if matches!(self.page, Page::Details(_)) => return self.open(Some(&id)),
            Msg::Open(id) => return self.select(Some(&id)),
            Msg::Access(action) => return self.access(action),
            Msg::Input(value) => {
                if self.runner.busy || self.runner.grant.confirming {
                    return Task::none();
                }
                self.runner.reset(value);
                self.message = None;
            }
            Msg::Run(row) => return self.run(row, None),
            Msg::EditField(index) => return self.edit_field(index),
            Msg::Edit(action) => self.edit(action),
            Msg::CancelEdit => {
                self.runner.editing = None;
                self.message = None;
                return operation::focus(INPUT);
            }
            Msg::Rendered(revision, result) => self.rendered(revision, result),
            Msg::Copy => return self.copy(false),
            Msg::CopyImage => return self.copy(true),
            Msg::Copied(revision, result) => {
                self.runner.copying = false;
                if revision == self.runner.revision {
                    self.message =
                        Some(result.err().unwrap_or_else(|| tr("已复制到剪贴板").into()));
                }
            }
        }
        Task::none()
    }

    fn publish_guide() -> Task<Msg> {
        blocking(
            || {
                webbrowser::open("https://github.com/xiaoye6688/RTools/tree/main/marketplace")
                    .map_err(|e| trf!("无法打开发布指南 · {}", e))
            },
            Msg::FolderResult,
        )
    }

    fn open_folder(runtime: super::Runtime) -> Task<Msg> {
        blocking(
            move || {
                let root = super::catalog::root(runtime);
                std::fs::create_dir_all(&root).map_err(|e| trf!("无法创建插件目录 · {}", e))?;
                rtools_catalog::open(&root.to_string_lossy())
            },
            Msg::FolderResult,
        )
    }

    fn listed(&mut self, result: Result<(Vec<super::Listing>, bool), String>) {
        self.listing = false;
        match result {
            Ok((items, offline)) => {
                if !items.iter().any(|item| item.category == self.category) {
                    self.category.clear();
                }
                self.market = Some(items);
                self.offline = offline;
            }
            Err(e) if matches!(self.page, Page::Market) => {
                self.message = Some(trf!("获取市场目录失败 · {}", e))
            }
            Err(_) => {}
        }
    }

    fn reset_list(&mut self) -> Task<Msg> {
        self.shown = BATCH_SIZE;
        operation::snap_to(LIST, scrollable::RelativeOffset::START)
    }

    fn edit_field(&mut self, index: usize) -> Task<Msg> {
        if !self.runner.busy
            && let Some(field) = self
                .runner
                .row(index)
                .filter(|r| r.editable && r.action.is_some())
        {
            self.runner.editing = Some((index, text_editor::Content::with_text(&field.value)));
            self.message = None;
            return operation::focus(FIELD);
        }
        Task::none()
    }

    fn edit(&mut self, action: text_editor::Action) {
        if let Some((_, editor)) = &mut self.runner.editing {
            if matches!(&action,text_editor::Action::Edit(text_editor::Edit::Paste(value)) if value.len() > 32 * 1024)
            {
                self.message = Some(tr("字段内容不能超过 32 KiB").into());
                return;
            }
            editor.perform(action);
        }
    }

    fn rendered(&mut self, revision: u64, result: Result<std::sync::Arc<super::Output>, String>) {
        if revision == self.runner.revision {
            self.runner.busy = false;
            match result {
                Ok(output) => {
                    self.runner.dismissed = false;
                    self.runner.result = Some(output);
                    self.runner.editing = None;
                }
                Err(e) => self.message = Some(trf!("运行失败 · {}", e)),
            }
        }
    }

    fn open_market(&mut self) -> Task<Msg> {
        self.importing = None;
        self.runner.leave();
        self.removing = None;
        self.pending_details = None;
        self.page = Page::Market;
        self.filter.clear();
        self.shown = BATCH_SIZE;
        self.message = None;
        let focus = operation::focus(SEARCH);
        if self.market.is_none() && !self.listing {
            return Task::batch([focus, self.refresh()]);
        }
        focus
    }

    pub(super) fn run(&mut self, row: Option<usize>, approval: Option<u64>) -> Task<Msg> {
        let Page::Runner(plugin) = &self.page else {
            return Task::none();
        };
        if self.runner.busy {
            return Task::none();
        }
        if self.runner.grant.confirming
            && (approval != Some(self.runner.revision) || self.runner.grant.install.is_some())
        {
            return Task::none();
        }
        if row.is_none() && plugin.extension.local_only() && !self.runner.grant.confirming {
            self.runner.grant.confirming = true;
            self.message = None;
            return Task::none();
        }
        let token = if let Some(index) = row {
            match self.runner.token(index) {
                Ok(token) => Some(token),
                Err(error) => {
                    self.message = Some(error);
                    return Task::none();
                }
            }
        } else {
            None
        };

        let plugin = plugin.clone();
        let grant = self.runner.grant.clone();
        self.runner.grant.confirming = false;
        self.runner.grant.capture = false;
        let input = self.runner.input.clone();
        self.message = None;
        self.runner.busy = true;
        if row.is_none() {
            self.runner.result = None;
            self.runner.editing = None;
        }
        self.runner.revision += 1;
        let revision = self.runner.revision;
        blocking(
            move || plugin.execute_with(&input, token.as_deref(), grant),
            move |result| Msg::Rendered(revision, result),
        )
    }

    fn copy(&mut self, picture: bool) -> Task<Msg> {
        let Some(result) = self.runner.result.clone() else {
            return Task::none();
        };
        if self.runner.copying || self.runner.busy || !matches!(self.page, Page::Runner(_)) {
            return Task::none();
        }
        if picture && (!result.view.image_copy_allowed || result.picture.is_none())
            || !picture && result.view.copy.is_none()
        {
            return Task::none();
        }
        self.runner.copying = true;
        let revision = self.runner.revision;
        blocking(
            move || {
                if picture {
                    rtools_clipboard::copy_png(
                        result
                            .view
                            .image
                            .as_deref()
                            .ok_or_else(|| tr("没有可复制的图片"))?,
                    )
                } else {
                    rtools_clipboard::copy_text(
                        result
                            .view
                            .copy
                            .as_deref()
                            .ok_or_else(|| tr("没有可复制的内容"))?,
                    )
                }
            },
            move |r| Msg::Copied(revision, r),
        )
    }
}
