//! 仅在用户主动唤起面板时运行。保留前台应用焦点，不模拟复制、不读剪贴板。

mod ax;

use super::Selection;
use ax::Element;
use objc2::rc::autoreleasepool;
use objc2_app_kit::NSWorkspace;
use std::path::PathBuf;

const MAX_FILES: usize = 64;

pub(super) fn read() -> Result<Selection, String> {
    autoreleasepool(|_| {
        let workspace = NSWorkspace::sharedWorkspace();
        let Some(app) = workspace.frontmostApplication() else {
            return Ok(Selection::Empty);
        };
        let pid = app.processIdentifier();
        if pid <= 0 || pid as u32 == std::process::id() {
            return Ok(Selection::Empty);
        }
        let root = Element::application(pid)?;
        let Some(focus) = root.element("AXFocusedUIElement")? else {
            return Ok(Selection::Empty);
        };
        let finder = app
            .bundleIdentifier()
            .is_some_and(|id| id.to_string() == "com.apple.finder");
        let selected = selection(&focus, finder)?;
        // 读取过程中切走窗口或切换输入框时，不把旧选区交给后续自动翻译。
        if workspace
            .frontmostApplication()
            .is_none_or(|now| now.processIdentifier() != pid)
            || root.element("AXFocusedUIElement")?.as_ref() != Some(&focus)
        {
            return Ok(Selection::Empty);
        }
        Ok(selected)
    })
}

fn protected(role: &str, subrole: Option<&str>, contains_protected: bool) -> bool {
    role == "AXSecureTextField" || subrole == Some("AXSecureTextField") || contains_protected
}

fn selection(focus: &Element, finder: bool) -> Result<Selection, String> {
    let Some(role) = focus.text("AXRole")? else {
        return Ok(Selection::Empty);
    };
    let subrole = focus.text("AXSubrole")?;
    if protected(
        &role,
        subrole.as_deref(),
        focus.flag("AXContainsProtectedContent")?,
    ) {
        return Ok(Selection::Empty);
    }
    super::focused_selection(
        may_read_files(finder, &role),
        || finder_files(focus),
        || {
            // 不用 AXValue 或整篇文本模拟选区。
            Ok(match focus.text("AXSelectedText")? {
                Some(text) if !text.trim().is_empty() => Selection::Text(text),
                _ => Selection::Empty,
            })
        },
    )
}

fn may_read_files(finder: bool, role: &str) -> bool {
    // 访达重命名、地址栏和搜索框中即使没有选文，也不读取背后的文件选区。
    finder
        && !matches!(
            role,
            "AXTextField" | "AXTextArea" | "AXComboBox" | "AXSearchField"
        )
}

fn finder_files(focus: &Element) -> Result<Selection, String> {
    let mut container = focus.clone();
    // 只在焦点所在视图内查找明确选中的项目，不能把当前窗口地址当成文件选区。
    for _ in 0..5 {
        for key in ["AXSelectedRows", "AXSelectedChildren"] {
            let selected = container.children(key, MAX_FILES + 1)?;
            if selected.is_empty() {
                continue;
            }
            return selected_files(selected.iter().map(|item| selected_path(item, 2)));
        }
        let Some(parent) = container.element("AXParent")? else {
            break;
        };
        if matches!(
            parent.text("AXRole")?.as_deref(),
            Some("AXWindow" | "AXApplication")
        ) {
            break;
        }
        container = parent;
    }
    if focus.flag("AXSelected")?
        && let Some(url) = focus.local_path()?
    {
        return Ok(Selection::Files(vec![url]));
    }
    Ok(Selection::Empty)
}

// 列表中的 URL 可能位于已选中行的名称单元格。只向下检查两层，避免遍历文件树。
fn selected_path(item: &Element, depth: usize) -> Result<Option<PathBuf>, String> {
    if let Some(path) = item.local_path()? {
        return Ok(Some(path));
    }
    if depth > 0 {
        for child in item.children("AXChildren", 8)? {
            if let Some(path) = selected_path(&child, depth - 1)? {
                return Ok(Some(path));
            }
        }
    }
    Ok(None)
}

fn selected_files(
    items: impl ExactSizeIterator<Item = Result<Option<PathBuf>, String>>,
) -> Result<Selection, String> {
    if items.len() > MAX_FILES {
        return Err("一次最多选择 64 个文件，请缩小选择范围".into());
    }
    let mut files = Vec::with_capacity(items.len());
    for item in items {
        let path = item?.ok_or("访达未提供所有选中项的路径，请更换视图后重试")?;
        if !files.contains(&path) {
            files.push(path);
        }
    }
    Ok(Selection::Files(files))
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn passwords_and_protected_controls_do_not_expose_text() {
        assert!(protected("AXTextField", Some("AXSecureTextField"), false));
        assert!(protected("AXSecureTextField", None, false));
        assert!(protected("AXTextArea", None, true));
        assert!(!protected("AXTextField", Some("AXSearchField"), false));
    }

    #[test]
    fn only_finder_views_can_prefer_files_over_labels() {
        for role in ["AXList", "AXRow", "AXCell", "AXOutline", "AXIcon"] {
            assert!(may_read_files(true, role));
            assert!(!may_read_files(false, role));
        }
        for role in ["AXTextField", "AXTextArea", "AXComboBox", "AXSearchField"] {
            assert!(!may_read_files(true, role));
        }
    }

    #[test]
    fn finder_never_silently_drops_unavailable_or_excess_files() {
        let item = Ok(Some(PathBuf::from("/tmp/demo")));
        let paths = selected_files([item.clone(), item.clone()].into_iter()).unwrap();
        assert_eq!(paths, Selection::Files(vec![PathBuf::from("/tmp/demo")]));
        assert!(selected_files([item.clone(), Ok(None)].into_iter()).is_err());
        assert!(selected_files(vec![item; MAX_FILES + 1].into_iter()).is_err());
    }
}
