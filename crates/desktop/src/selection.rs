//! 选区由用户主动触发。平台实现只取当前选区，不借用系统剪贴板。

#[cfg(target_os = "macos")]
mod macos;
#[cfg(windows)]
mod windows;
#[cfg(windows)]
pub use windows::SelectionSource;

#[derive(Clone, Default, PartialEq, Eq)]
pub enum Selection {
    #[default]
    Empty,
    Text(String),
    Files(Vec<std::path::PathBuf>),
    /// Shell 确认选区含文件夹。此时不能只看路径后缀来推荐文件转换。
    WithFolder(Vec<std::path::PathBuf>),
}

// 避免在界面消息的调试输出中泄露选区内容。
impl std::fmt::Debug for Selection {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        match self {
            Self::Empty => f.write_str("Empty"),
            Self::Text(_) => f.write_str("Text(…)"),
            Self::Files(paths) | Self::WithFolder(paths) => {
                f.debug_tuple("Files").field(&paths.len()).finish()
            }
        }
    }
}

/// 在面板获得焦点前从工作线程调用。无权限时返回可供用户处理的提示。
pub fn read_selection() -> Result<Selection, String> {
    read_with_timeout(read).map_err(crate::localize_error)
}

/// 文件视图可能也把项目名称作为选中文字暴露。优先使用系统确认的文件选区，
/// 避免把文件名当成用户选中的正文送去翻译。编辑框和普通应用仍只读取文本。
fn focused_selection(
    file_view: bool,
    files: impl FnOnce() -> Result<Selection, String>,
    text: impl FnOnce() -> Result<Selection, String>,
) -> Result<Selection, String> {
    if file_view {
        let selected = files()?;
        if selected != Selection::Empty {
            return Ok(selected);
        }
    }
    text()
}

fn read_with_timeout(
    work: impl FnOnce() -> Result<Selection, String> + Send + 'static,
) -> Result<Selection, String> {
    use std::{
        sync::{
            atomic::{AtomicBool, Ordering},
            mpsc,
        },
        time::Duration,
    };
    // 第三方应用的辅助功能提供器可能不响应。限制为单个在途调用，避免反复唤起堆积线程。
    static READING: AtomicBool = AtomicBool::new(false);
    if READING.swap(true, Ordering::AcqRel) {
        return Err("上一项选区读取尚未结束，可直接粘贴文字".into());
    }
    struct Guard;
    impl Drop for Guard {
        fn drop(&mut self) {
            READING.store(false, Ordering::Release);
        }
    }
    let guard = Guard;
    let (sender, receiver) = mpsc::sync_channel(1);
    std::thread::Builder::new()
        .name("selection".into())
        .spawn(move || {
            let _guard = guard;
            let _ = sender.send(work());
        })
        .map_err(|_| "选区读取暂不可用，请直接粘贴文字")?;
    receiver
        .recv_timeout(Duration::from_millis(1500))
        .map_err(|_| "读取选区超时，可直接粘贴文字".to_owned())?
}

fn read() -> Result<Selection, String> {
    #[cfg(target_os = "macos")]
    return macos::read();
    #[cfg(windows)]
    return windows::read();
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn file_selection_and_errors_never_fall_through_to_item_labels() {
        for expected in [
            Ok(Selection::Files(vec!["照片.png".into(), "说明.txt".into()])),
            Ok(Selection::WithFolder(vec!["目录.zip".into()])),
            Err("选区包含不可用项目".into()),
        ] {
            let result = focused_selection(true, || expected.clone(), || panic!("不应读取标签"));
            assert_eq!(result, expected);
        }
    }

    #[test]
    fn text_fields_ignore_stale_files_and_empty_file_views_allow_real_text() {
        let text = || Ok(Selection::Text("选中文字".into()));
        assert_eq!(
            focused_selection(false, || panic!("不应读取其他视图"), text),
            text()
        );
        assert_eq!(
            focused_selection(true, || Ok(Selection::Empty), text),
            text()
        );
    }
}
