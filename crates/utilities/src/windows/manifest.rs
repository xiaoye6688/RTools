//! 由用户选择背景图片、插件清单或输入文件。对话框关闭后只返回路径，由调用方复验。

use super::wide;
use rtools_i18n::{tr, trf};
use std::{
    ffi::OsString,
    os::windows::ffi::OsStringExt,
    path::{Path, PathBuf},
    ptr::null_mut,
};
use windows_sys::Win32::{
    Foundation::HWND,
    UI::{
        Controls::Dialogs::{
            CommDlgExtendedError, GetOpenFileNameW, OFN_ALLOWMULTISELECT, OFN_DONTADDTORECENT,
            OFN_EXPLORER, OFN_FILEMUSTEXIST, OFN_HIDEREADONLY, OFN_NOCHANGEDIR,
            OFN_NODEREFERENCELINKS, OFN_PATHMUSTEXIST, OPENFILENAMEW,
        },
        WindowsAndMessaging::{GetForegroundWindow, GetWindowThreadProcessId},
    },
};

fn owner() -> HWND {
    let mut pid = 0;
    // SAFETY: 只借用系统窗口句柄，不管理其生命周期。pid 在函数返回前始终可写。
    unsafe {
        let hwnd = GetForegroundWindow();
        if !hwnd.is_null()
            && GetWindowThreadProcessId(hwnd, &mut pid) != 0
            && pid == std::process::id()
        {
            return hwnd;
        }
    }
    null_mut()
}

pub(crate) fn choose_plugin_manifest() -> Result<Option<PathBuf>, String> {
    choose(
        tr("导入 uTools 插件"),
        &format!(
            "{} (plugin.json, *.upx, *.zip)\0plugin.json;*.upx;*.zip\0",
            tr("导入 uTools 插件")
        ),
        false,
    )
    .map(|paths| paths.into_iter().next())
}

pub(crate) fn choose_settings_file() -> Result<Option<PathBuf>, String> {
    choose(tr("导入配置文件"), "RTools JSON (*.json)\0*.json\0", false)
        .map(|paths| paths.into_iter().next())
}

pub(crate) fn choose_background_image() -> Result<Option<PathBuf>, String> {
    choose(
        tr("请选择 PNG 或 JPEG 图片"),
        &format!("{} (*.png;*.jpg;*.jpeg)\0*.png;*.jpg;*.jpeg\0", tr("图片")),
        false,
    )
    .map(|paths| paths.into_iter().next())
}

pub(crate) fn choose_plugin_files(extensions: &[String]) -> Result<Vec<PathBuf>, String> {
    let pattern = if extensions.is_empty() {
        "*.*".to_owned()
    } else {
        format!("*.{}", extensions.join(";*."))
    };
    let filter = format!("{} ({pattern})\0{pattern}\0", tr("插件输入文件"));
    choose(tr("选择要交给插件的文件"), &filter, true)
}

fn choose(title: &str, filter: &str, multiple: bool) -> Result<Vec<PathBuf>, String> {
    let title = wide(title);
    // wide 再补一个 NUL，符合 Win32 要求的双 NUL 结尾。
    let filter = wide(filter);
    let mut path = vec![0u16; 65_536];
    let mut dialog = OPENFILENAMEW {
        lStructSize: size_of::<OPENFILENAMEW>() as u32,
        hwndOwner: owner(),
        lpstrTitle: title.as_ptr(),
        lpstrFilter: filter.as_ptr(),
        nFilterIndex: 1,
        lpstrFile: path.as_mut_ptr(),
        nMaxFile: path.len() as u32,
        Flags: OFN_EXPLORER
            | OFN_FILEMUSTEXIST
            | OFN_PATHMUSTEXIST
            | OFN_HIDEREADONLY
            | OFN_DONTADDTORECENT
            | OFN_NODEREFERENCELINKS
            | OFN_NOCHANGEDIR
            | if multiple { OFN_ALLOWMULTISELECT } else { 0 },
        ..Default::default()
    };
    // SAFETY: 同步调用期间所有输入字符串、结构体和输出缓冲区均存活，容量按 UTF-16 单元计。
    if unsafe { GetOpenFileNameW(&mut dialog) } == 0 {
        // SAFETY: 在发起对话框的同一线程立即读取状态，无资源需要释放。
        return match unsafe { CommDlgExtendedError() } {
            0 => Ok(Vec::new()),
            code => Err(trf!("无法选择文件，系统错误 0x{}", format!("{code:04X}"))),
        };
    }
    selected_paths(&path)
}

// Explorer 风格的缓冲区单选时给出完整路径，多选时先给目录，再给各个文件名。
fn selected_paths(buffer: &[u16]) -> Result<Vec<PathBuf>, String> {
    let mut parts = buffer
        .split(|unit| *unit == 0)
        .take_while(|p| !p.is_empty());
    let root = PathBuf::from(OsString::from_wide(parts.next().ok_or(tr("文件选择为空"))?));
    let mut paths = Vec::new();
    for part in parts {
        if paths.len() >= crate::MAX_INPUT_FILES {
            return Err(trf!("一次最多选择 {} 个文件", crate::MAX_INPUT_FILES));
        }
        let name = OsString::from_wide(part);
        if Path::new(&name).file_name() != Some(&name) {
            return Err(tr("文件选择中存在无效的名称").into());
        }
        paths.push(root.join(name));
    }
    if paths.is_empty() {
        paths.push(root);
    }
    Ok(paths)
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn explorer_preserves_unicode_and_checks_multiple_names() {
        assert_eq!(
            selected_paths(&wide("C:\\输入\\图片 1.PNG\0")).unwrap(),
            [PathBuf::from(r"C:\输入\图片 1.PNG")]
        );
        assert_eq!(
            selected_paths(&wide("C:\\输入\0a.png\0图 2.jpg\0")).unwrap(),
            [
                PathBuf::from(r"C:\输入\a.png"),
                PathBuf::from(r"C:\输入\图 2.jpg")
            ]
        );
        assert!(selected_paths(&wide("C:\\输入\0..\\a.png\0")).is_err());
        assert!(selected_paths(&wide("C:\\输入\0D:\\b.png\0")).is_err());
        let many = format!("C:\\输入\0{}", "x.jpg\0".repeat(65));
        assert!(selected_paths(&wide(&many)).is_err());
    }
}
