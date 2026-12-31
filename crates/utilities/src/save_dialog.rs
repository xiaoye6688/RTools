//! 截图另存为。选择路径与创建文件分开，原图始终由调用方以不覆盖的方式写入。

use rtools_i18n::tr;
use std::{
    path::PathBuf,
    time::{SystemTime, UNIX_EPOCH},
};

/// 从工作线程打开系统保存窗口，取消时返回 Ok(None)，不创建或覆盖文件。
/// 其他文件窗口占用、无法显示或无法取得本地路径时返回错误。
pub fn choose_screenshot_path() -> Result<Option<PathBuf>, String> {
    let _dialog = crate::FILE_DIALOG
        .try_lock()
        .map_err(|_| tr("文件选择窗口已打开，请先完成选择"))?;
    let now = SystemTime::now()
        .duration_since(UNIX_EPOCH)
        .unwrap_or_default();
    choose(format!("RTools-screenshot-{}.png", now.as_millis()))
}

#[cfg(windows)]
fn choose(name: String) -> Result<Option<PathBuf>, String> {
    use rtools_i18n::trf;
    use std::{ffi::OsString, os::windows::ffi::OsStringExt};
    use windows_sys::{
        Win32::UI::Controls::Dialogs::{
            CommDlgExtendedError, GetSaveFileNameW, OFN_DONTADDTORECENT, OFN_EXPLORER,
            OFN_HIDEREADONLY, OFN_NOCHANGEDIR, OFN_NODEREFERENCELINKS, OFN_NOTESTFILECREATE,
            OFN_PATHMUSTEXIST, OPENFILENAMEW,
        },
        w,
    };

    let mut path: Vec<u16> = name.encode_utf16().collect();
    path.resize(32_768, 0);
    let mut dialog = OPENFILENAMEW {
        lStructSize: size_of::<OPENFILENAMEW>() as u32,
        lpstrFilter: w!("PNG (*.png)\0*.png\0"),
        nFilterIndex: 1,
        lpstrDefExt: w!("png"),
        lpstrFile: path.as_mut_ptr(),
        nMaxFile: path.len() as u32,
        // 禁止系统为测试写权限而创建临时文件。最终由调用方原子拒绝重名。
        Flags: OFN_EXPLORER
            | OFN_NOTESTFILECREATE
            | OFN_PATHMUSTEXIST
            | OFN_HIDEREADONLY
            | OFN_DONTADDTORECENT
            | OFN_NODEREFERENCELINKS
            | OFN_NOCHANGEDIR,
        ..Default::default()
    };
    // SAFETY: 同步调用期间过滤器和扩展名静态有效，文件缓冲区可写，容量按 UTF-16 计。
    if unsafe { GetSaveFileNameW(&mut dialog) } == 0 {
        // SAFETY: 在发起对话框的同一线程立即读取错误，无资源需要释放。
        return match unsafe { CommDlgExtendedError() } {
            0 => Ok(None),
            code => Err(trf!("无法选择文件，系统错误 0x{}", format!("{code:04X}"))),
        };
    }
    let len = path
        .iter()
        .position(|&unit| unit == 0)
        .unwrap_or(path.len());
    if len == 0 {
        return Err(tr("文件选择为空").into());
    }
    Ok(Some(OsString::from_wide(&path[..len]).into()))
}

#[cfg(target_os = "macos")]
fn choose(name: String) -> Result<Option<PathBuf>, String> {
    use block2::RcBlock;
    use dispatch2::DispatchQueue;
    use objc2::MainThreadMarker;
    use objc2_app_kit::{NSModalResponse, NSModalResponseCancel, NSModalResponseOK, NSSavePanel};
    use objc2_foundation::NSString;
    use std::sync::mpsc;

    if MainThreadMarker::new().is_some() {
        return Err(tr("系统未能显示文件选择窗口").into());
    }
    let (reply, receive) = mpsc::sync_channel(1);
    DispatchQueue::main().exec_async(move || {
        let Some(mtm) = MainThreadMarker::new() else {
            let _ = reply.try_send(Err(tr("未能在主线程打开文件选择窗口").into()));
            return;
        };
        let panel = NSSavePanel::savePanel(mtm);
        panel.setNameFieldStringValue(&NSString::from_str(&name));
        panel.setMessage(Some(&NSString::from_str(tr(
            "保存原始 PNG 图片，已有文件不会被覆盖",
        ))));
        panel.setCanCreateDirectories(true);
        panel.setExtensionHidden(false);
        panel.setCanSelectHiddenExtension(false);
        panel.setShowsTagField(false);
        let displayed = panel.clone();
        let handler = RcBlock::new(move |response: NSModalResponse| {
            let selection = if response == NSModalResponseCancel {
                Ok(None)
            } else if response == NSModalResponseOK {
                displayed
                    .URL()
                    .filter(|url| url.isFileURL())
                    .and_then(|url| url.to_file_path())
                    .map(Some)
                    .ok_or_else(|| tr("无法获取本地路径").to_owned())
            } else {
                Err(tr("系统未能显示文件选择窗口").into())
            };
            let _ = reply.try_send(selection);
        });
        // 框选窗口已隐藏，不能把保存窗口挂成它的子窗口。
        panel.beginWithCompletionHandler(&handler);
    });
    receive.recv().map_err(|_| tr("文件选择窗口已关闭"))?
}

#[cfg(not(any(windows, target_os = "macos")))]
fn choose(_name: String) -> Result<Option<PathBuf>, String> {
    Err(tr("系统未能显示文件选择窗口").into())
}
