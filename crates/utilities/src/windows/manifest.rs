//! 单次选择现有的 plugin.json。路径在对话框关闭后复制为原生 OsString。

use super::wide;
use std::{ffi::OsString, os::windows::ffi::OsStringExt, path::PathBuf, ptr::null_mut};
use windows_sys::Win32::{
    Foundation::HWND,
    UI::{
        Controls::Dialogs::{
            CommDlgExtendedError, GetOpenFileNameW, OFN_DONTADDTORECENT, OFN_EXPLORER,
            OFN_FILEMUSTEXIST, OFN_HIDEREADONLY, OFN_NOCHANGEDIR, OFN_NODEREFERENCELINKS,
            OFN_PATHMUSTEXIST, OPENFILENAMEW,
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
    let title = wide("选择 uTools 插件的 plugin.json 文件");
    // wide 再补一个 NUL，符合 Win32 要求的双 NUL 结尾。
    let filter = wide("插件清单 (plugin.json)\0plugin.json\0");
    let mut path = vec![0u16; 32_768];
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
            | OFN_NOCHANGEDIR,
        ..Default::default()
    };
    // SAFETY: 同步调用期间所有输入字符串、结构体和输出缓冲区均存活，容量按 UTF-16 单元计。
    if unsafe { GetOpenFileNameW(&mut dialog) } == 0 {
        // SAFETY: 在发起对话框的同一线程立即读取状态，无资源需要释放。
        return match unsafe { CommDlgExtendedError() } {
            0 => Ok(None),
            code => Err(format!("无法选择插件清单，系统错误 0x{code:04X}")),
        };
    }
    let end = path
        .iter()
        .position(|&unit| unit == 0)
        .ok_or("插件路径过长")?;
    Ok(Some(OsString::from_wide(&path[..end]).into()))
}
