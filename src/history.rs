//! 本地剪贴板历史。监听状态由主程序控制，打开面板不会自行开始记录。
mod cards;
mod preview;
mod view;

use iced::{
    Task,
    widget::{image, operation, scrollable},
};
use rtools_clipboard::{Entry, History, Kind, SavedImage};
use rtools_i18n::tr;
use std::{collections::HashMap, path::PathBuf};

pub(crate) const SEARCH: &str = "clipboard-search";
const LIST: &str = "clipboard-results";
const PREVIEW: &str = "clipboard-preview";

#[derive(Clone, Copy, Debug, Default, Eq, PartialEq)]
pub enum Filter {
    #[default]
    All,
    Pinned,
    Type(Kind),
}

impl Filter {
    fn accepts(self, entry: &Entry) -> bool {
        match self {
            Self::All => true,
            Self::Pinned => entry.pinned,
            Self::Type(kind) => entry.kind() == kind,
        }
    }
}

#[derive(Clone, Debug)]
pub enum Msg {
    Enable,
    Search(String),
    ClearSearch,
    Filter(Filter),
    Copy(u64),
    CopyPaths(u64),
    Pin(u64),
    Preview(u64),
    Loaded(u64, u64, Result<preview::Content, String>),
    KeepImage(u64),
    ImageSaved(u64, u64, Result<SavedImage, String>),
    AskRemove(u64),
    ConfirmRemove(u64),
    AskClear,
    Cancel,
    ConfirmClear,
    ClearUnpinned,
}

// 记录的顺序会随系统剪贴板变化。预览和确认始终绑定记录 ID。
#[derive(Clone, Copy, Default, Eq, PartialEq)]
enum Selection {
    #[default]
    None,
    Preview(u64),
    Remove(u64),
    Clear,
}

#[derive(Default)]
pub struct Panel {
    query: String,
    filter: Filter,
    selection: Selection,
    feedback: Option<String>,
    preview: Option<Result<preview::Content, String>>,
    thumbnails: Option<HashMap<u64, image::Handle>>,
    generation: u64,
    saving: bool,
}

impl Panel {
    pub(crate) fn preview_copy(&self, history: &History) -> Option<Msg> {
        match self.selection {
            Selection::Preview(id) if history.entries().iter().any(|entry| entry.id == id) => {
                Some(Msg::Copy(id))
            }
            _ => None,
        }
    }

    pub(crate) fn back_action(&self) -> Option<Msg> {
        if self.selection != Selection::None {
            Some(Msg::Cancel)
        } else if !self.query.is_empty() {
            Some(Msg::ClearSearch)
        } else if self.filter != Filter::All {
            Some(Msg::Filter(Filter::All))
        } else {
            None
        }
    }

    /// 切换记录开关时释放预览数据，使旧后台结果失效。
    pub(crate) fn reset(&mut self) {
        *self = Self {
            generation: self.generation.wrapping_add(1),
            ..Self::default()
        };
    }

    /// 离开时释放预览并拒绝迟到的解码结果。保留副本任务仍需原记录和代次。
    pub(crate) fn close(&mut self) {
        if self.saving {
            self.preview = None;
            self.thumbnails = None;
        } else {
            self.reset();
        }
    }

    pub fn open(&mut self, history: Option<&History>) -> Task<Msg> {
        self.reset();
        if let Some(history) = history {
            self.thumbnails = Some(HashMap::new());
            self.sync_thumbnails(history);
        }
        focus_start()
    }

    /// 离屏预览需等后台解码完成后再取图。
    pub(crate) fn image_preview_ready(&self) -> bool {
        matches!(self.preview, Some(Ok(preview::Content::Image(_))))
    }

    fn accepts_result(&self, history: &History, id: u64, generation: u64) -> bool {
        self.generation == generation
            && self.selection == Selection::Preview(id)
            && history.entries().iter().any(|entry| entry.id == id)
    }

    pub fn update(&mut self, msg: Msg, history: Option<&mut History>) -> Task<Msg> {
        let Some(history) = history else {
            return Task::none();
        };
        // 异步回调和复制操作保留当前选择。其他交互使旧请求失效。
        let selection = self.selection;
        if !matches!(
            msg,
            Msg::Loaded(..)
                | Msg::ImageSaved(..)
                | Msg::KeepImage(_)
                | Msg::Copy(_)
                | Msg::CopyPaths(_)
        ) {
            self.generation = self.generation.wrapping_add(1);
            self.selection = Selection::None;
            self.preview = None;
            self.saving = false;
            self.feedback = None;
        }
        match msg {
            Msg::Loaded(id, generation, result) => {
                // 保存副本期间关闭面板会保留代次，但已结束的预览不能再回填。
                if self.thumbnails.is_some() && self.accepts_result(history, id, generation) {
                    self.preview = Some(result);
                }
                return Task::none();
            }
            Msg::ImageSaved(id, generation, result) => {
                if self.saving && self.accepts_result(history, id, generation) {
                    self.saving = false;
                    self.feedback = Some(
                        match result.and_then(|image| history.keep_image(id, image)) {
                            Ok(()) => {
                                self.sync_thumbnails(history);
                                tr("已保留图片副本").to_owned()
                            }
                            Err(error) => error,
                        },
                    );
                }
                return Task::none();
            }
            Msg::KeepImage(id) => return self.keep_image(history, id),
            Msg::Enable => return self.open(Some(history)),
            Msg::Search(query) => {
                self.query = query;
                return operation::snap_to(LIST, scrollable::RelativeOffset::START);
            }
            Msg::ClearSearch => {
                self.query.clear();
                return focus_start();
            }
            Msg::Filter(filter) => {
                self.filter = filter;
                return focus_start();
            }
            Msg::Copy(id)
                if matches!(selection, Selection::None | Selection::Remove(_))
                    || selection == Selection::Preview(id) =>
            {
                if matches!(selection, Selection::Remove(_)) {
                    self.selection = Selection::None;
                }
                self.feedback = Some(history.copy_feedback(id).unwrap_or_else(|error| error));
                return operation::focus(SEARCH);
            }
            Msg::CopyPaths(id) if selection == Selection::Preview(id) && !history.is_sample() => {
                self.feedback = Some(copy_paths(history, id).unwrap_or_else(|error| error));
                return operation::focus(SEARCH);
            }
            Msg::Pin(id) => {
                if history.toggle_pin(id) {
                    self.feedback = Some(
                        if history.entries().iter().any(|e| e.id == id && e.pinned) {
                            tr("已收藏").into()
                        } else {
                            tr("已取消收藏").into()
                        },
                    );
                    return focus_start();
                }
            }
            Msg::Preview(id) => {
                self.selection = Selection::Preview(id);
                // 点击预览会让搜索框失焦，恢复焦点才能由 on_submit 复制预览项。
                return Task::batch([
                    operation::focus(SEARCH),
                    operation::snap_to(PREVIEW, scrollable::RelativeOffset::START),
                    preview::load(history, id, self.generation),
                ]);
            }
            Msg::AskRemove(id) => self.selection = Selection::Remove(id),
            Msg::ConfirmRemove(id) if selection == Selection::Remove(id) => {
                self.feedback = Some(if history.remove(id) {
                    self.sync_thumbnails(history);
                    tr("已移除这条记录").into()
                } else {
                    tr("这条记录已失效").into()
                });
            }
            Msg::AskClear => self.selection = Selection::Clear,
            Msg::Cancel => return operation::focus(SEARCH),
            Msg::ConfirmClear if selection == Selection::Clear => {
                history.clear();
                let focus = self.open(Some(history));
                self.feedback = Some(tr("已清空本地历史，系统剪贴板内容未变").into());
                return focus;
            }
            Msg::ClearUnpinned if selection == Selection::Clear => {
                let changed = history.clear_unpinned();
                let focus = self.open(Some(history));
                if changed {
                    self.feedback = Some(tr("已清空未收藏的记录").into());
                }
                return focus;
            }
            Msg::ConfirmClear
            | Msg::ClearUnpinned
            | Msg::ConfirmRemove(_)
            | Msg::CopyPaths(_)
            | Msg::Copy(_) => {}
        }
        Task::none()
    }
}

// “复制路径”只在文件预览中显式触发。默认复制仍保留系统文件列表类型。
fn copy_paths(history: &History, id: u64) -> Result<String, String> {
    let paths = history
        .entries()
        .iter()
        .find(|e| e.id == id)
        .and_then(Entry::files)
        .ok_or_else(|| tr("文件记录已失效").to_string())?;
    rtools_clipboard::copy_text(&path_lines(paths)?)?;
    Ok(tr("已复制文件路径").into())
}

fn path_lines(paths: &[PathBuf]) -> Result<String, String> {
    paths
        .iter()
        .map(|p| {
            p.to_str()
                .ok_or_else(|| tr("文件路径无法转换为文本").to_string())
        })
        .collect::<Result<Vec<_>, _>>()
        .map(|lines| lines.join("\n"))
}

fn focus_start() -> Task<Msg> {
    Task::batch([
        operation::focus(SEARCH),
        operation::snap_to(LIST, scrollable::RelativeOffset::START),
    ])
}

#[cfg(test)]
mod tests;
