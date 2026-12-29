use super::{BATCH_SIZE, FIELD, INPUT, LIST, Msg, Page, Panel, SEARCH};
use crate::task::blocking;
use iced::{
    Task,
    widget::{operation, scrollable, text_editor},
};

impl Panel {
    pub fn update(&mut self, msg: Msg) -> Task<Msg> {
        match msg {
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
            Msg::Folder(runtime) => {
                return blocking(
                    move || {
                        let root = runtime.root();
                        std::fs::create_dir_all(&root)
                            .map_err(|e| format!("无法创建插件目录 · {e}"))?;
                        rtools_catalog::open(&root.to_string_lossy())
                    },
                    Msg::FolderResult,
                );
            }
            Msg::FolderResult(result) => self.message = result.err(),
            Msg::Filter(value) => {
                self.filter = value;
                self.shown = BATCH_SIZE;
                return operation::snap_to(LIST, scrollable::RelativeOffset::START);
            }
            Msg::Compatible => {
                self.compatible = !self.compatible;
                self.shown = BATCH_SIZE;
                return operation::snap_to(LIST, scrollable::RelativeOffset::START);
            }
            Msg::More => self.shown += BATCH_SIZE,
            Msg::Details(index) if !self.listing && self.listing(index).is_some() => {
                self.page = Page::Details(index);
                self.message = None;
            }
            Msg::Details(_) => {}
            Msg::Install => return self.install(),
            Msg::InstalledResult(result) => self.finish_install(result),
            Msg::Toggle(dir) => return self.toggle(dir),
            Msg::Discovered(result) => self.apply_catalog(result),
            Msg::Listed(result) => {
                self.listing = false;
                match result {
                    Ok(items) => self.market = Some(items),
                    Err(e) if matches!(self.page, Page::Market) => {
                        self.message = Some(format!("获取市场目录失败 · {e}"))
                    }
                    Err(_) => {}
                }
            }
            Msg::Open(id) if matches!(self.page, Page::Details(_)) => return self.open(Some(&id)),
            Msg::Open(id) => return self.select(Some(&id)),
            Msg::Input(value) => {
                self.runner.reset(value);
                self.message = None;
            }
            Msg::Run(row) => return self.run(row),
            Msg::EditField(index) if !self.runner.busy => {
                if let Some(field) = self
                    .runner
                    .row(index)
                    .filter(|r| r.editable && r.action.is_some())
                {
                    self.runner.editing =
                        Some((index, text_editor::Content::with_text(&field.value)));
                    self.message = None;
                    return operation::focus(FIELD);
                }
            }
            Msg::EditField(_) => {}
            Msg::Edit(action) => {
                if let Some((_, editor)) = &mut self.runner.editing {
                    if matches!(&action, text_editor::Action::Edit(text_editor::Edit::Paste(value)) if value.len() > 32 * 1024)
                    {
                        self.message = Some("字段内容不能超过 32 KiB".into());
                        return Task::none();
                    }
                    editor.perform(action);
                }
            }
            Msg::CancelEdit => {
                self.runner.editing = None;
                self.message = None;
                return operation::focus(INPUT);
            }
            Msg::Rendered(revision, result) => {
                self.runner.busy = false;
                if revision == self.runner.revision {
                    match result {
                        Ok(output) => {
                            self.runner.result = Some(output);
                            self.runner.editing = None;
                        }
                        Err(e) => self.message = Some(format!("运行失败 · {e}")),
                    }
                }
            }
            Msg::Copy => return self.copy(false),
            Msg::CopyImage => return self.copy(true),
            Msg::Copied(revision, result) => {
                self.runner.copying = false;
                if revision == self.runner.revision {
                    self.message = Some(result.err().unwrap_or_else(|| "已复制到剪贴板".into()));
                }
            }
        }
        Task::none()
    }

    fn open_market(&mut self) -> Task<Msg> {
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

    fn run(&mut self, row: Option<usize>) -> Task<Msg> {
        let Page::Runner(plugin) = &self.page else {
            return Task::none();
        };
        if self.runner.busy {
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
            move || plugin.execute(&input, token.as_deref()),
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
                        result.view.image.as_deref().ok_or("没有可复制的图片")?,
                    )
                } else {
                    rtools_clipboard::copy_text(
                        result.view.copy.as_deref().ok_or("没有可复制的内容")?,
                    )
                }
            },
            move |r| Msg::Copied(revision, r),
        )
    }
}
