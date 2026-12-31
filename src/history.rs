//! 本地剪贴板历史。监听状态由主程序控制，打开面板不会自行开始记录。
mod view;

use iced::{
    Task,
    widget::{operation, scrollable},
};
use rtools_clipboard::{Entry, History, Kind};
use rtools_i18n::tr;
use std::path::PathBuf;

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
    AskRemove(u64),
    ConfirmRemove(u64),
    AskClear,
    Cancel,
    ConfirmClear,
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

    pub fn open(&mut self) -> Task<Msg> {
        *self = Self::default();
        focus_start()
    }

    pub fn update(&mut self, msg: Msg, history: Option<&mut History>) -> Task<Msg> {
        let Some(history) = history else {
            return Task::none();
        };
        self.feedback = None;
        let selection = std::mem::take(&mut self.selection);
        match msg {
            Msg::Enable => return self.open(),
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
            Msg::Copy(id) => {
                if selection == Selection::Preview(id) {
                    self.selection = selection;
                }
                self.feedback = Some(match history.copy(id) {
                    Ok(()) => tr("已复制到系统剪贴板").into(),
                    Err(error) => error,
                });
            }
            Msg::CopyPaths(id) if selection == Selection::Preview(id) => {
                self.selection = selection;
                let paths = history
                    .entries()
                    .iter()
                    .find(|e| e.id == id)
                    .and_then(Entry::files);
                let copied = paths
                    .ok_or_else(|| tr("文件记录已失效").to_string())
                    .and_then(path_lines)
                    .and_then(|value| rtools_clipboard::copy_text(&value));
                self.feedback = Some(match copied {
                    Ok(()) => tr("已复制文件路径").into(),
                    Err(error) => error,
                });
            }
            Msg::Pin(id) => {
                if history.toggle_pin(id) {
                    self.feedback = Some(
                        if history.entries().iter().any(|e| e.id == id && e.pinned) {
                            tr("已固定").into()
                        } else {
                            tr("已取消固定").into()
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
                ]);
            }
            Msg::AskRemove(id) => self.selection = Selection::Remove(id),
            Msg::ConfirmRemove(id) if selection == Selection::Remove(id) => {
                self.feedback = Some(if history.remove(id) {
                    tr("已移除这条记录").into()
                } else {
                    tr("这条记录已失效").into()
                });
            }
            Msg::AskClear => self.selection = Selection::Clear,
            Msg::Cancel => return operation::focus(SEARCH),
            Msg::ConfirmClear if selection == Selection::Clear => {
                history.clear();
                *self = Self::default();
                self.feedback = Some(tr("已清空本地历史，系统剪贴板内容未变").into());
                return focus_start();
            }
            Msg::ConfirmClear | Msg::ConfirmRemove(_) | Msg::CopyPaths(_) => {}
        }
        Task::none()
    }
}

// “复制路径”只在文件预览中显式触发。默认复制仍保留系统文件列表类型。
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
mod tests {
    use super::*;

    #[test]
    fn file_paths_as_text_keep_spaces_and_order_without_a_trailing_newline() {
        let paths = [
            PathBuf::from("中文 文件.txt"),
            PathBuf::from("b.txt"),
            PathBuf::from("已固定"),
        ];
        assert_eq!(path_lines(&paths).unwrap(), "中文 文件.txt\nb.txt\n已固定");
    }

    // History::new 只打开临时数据目录。这里不调用 poll 或复制接口。
    #[test]
    fn clearing_search_keeps_filter_and_disarms_stale_actions() {
        let tmp = tempfile::tempdir().unwrap();
        let mut history = History::new(tmp.path().to_owned());
        let mut panel = Panel::default();
        let _ = panel.update(Msg::Filter(Filter::Pinned), Some(&mut history));
        let _ = panel.update(Msg::Search("示例".into()), Some(&mut history));
        let _ = panel.update(Msg::AskRemove(31), Some(&mut history));
        assert!(panel.selection == Selection::Remove(31));
        let _ = panel.update(Msg::ClearSearch, Some(&mut history));
        assert!(panel.query.is_empty());
        assert_eq!(panel.filter, Filter::Pinned);
        let _ = panel.update(Msg::ConfirmRemove(31), Some(&mut history));
        assert!(panel.feedback.is_none());
        let preview = panel.update(Msg::Preview(22), Some(&mut history));
        assert_eq!(preview.units(), 2, "需要同时恢复回车焦点和滚动位置");
        let _ = panel.update(Msg::Filter(Filter::All), Some(&mut history));
        assert!(panel.selection == Selection::None);
    }

    #[test]
    fn back_closes_preview_before_clearing_search_and_filter() {
        let tmp = tempfile::tempdir().unwrap();
        let mut history = History::new(tmp.path().to_owned());
        let mut panel = Panel::default();
        for message in [
            Msg::Filter(Filter::Pinned),
            Msg::Search("关键词".into()),
            Msg::Preview(87),
        ] {
            let _ = panel.update(message, Some(&mut history));
        }
        assert!(panel.preview_copy(&history).is_none());
        let _ = panel.update(panel.back_action().unwrap(), Some(&mut history));
        assert_eq!(panel.query, "关键词");
        let _ = panel.update(panel.back_action().unwrap(), Some(&mut history));
        assert!(panel.query.is_empty() && panel.filter == Filter::Pinned);
        let _ = panel.update(panel.back_action().unwrap(), Some(&mut history));
        assert!(panel.filter == Filter::All && panel.back_action().is_none());
    }

    #[test]
    fn removal_requires_the_same_id_and_a_missing_entry_reports_failure() {
        let tmp = tempfile::tempdir().unwrap();
        let mut history = History::new(tmp.path().to_owned());
        let mut panel = Panel::default();
        let _ = panel.update(Msg::AskRemove(31), Some(&mut history));
        let _ = panel.update(Msg::ConfirmRemove(32), Some(&mut history));
        assert!(panel.feedback.is_none());
        let _ = panel.update(Msg::AskClear, Some(&mut history));
        let _ = panel.update(Msg::Cancel, Some(&mut history));
        let _ = panel.update(Msg::ConfirmClear, Some(&mut history));
        assert!(panel.feedback.is_none());
        let _ = panel.update(Msg::AskRemove(31), Some(&mut history));
        let _ = panel.update(Msg::ConfirmRemove(31), Some(&mut history));
        assert_eq!(panel.feedback.as_deref(), Some("这条记录已失效"));
    }
}
