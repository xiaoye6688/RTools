//! Native folder selection on a temporary STA, independent of the UI apartment.
use rtools_i18n::tr;
use std::{ffi::OsString, os::windows::ffi::OsStringExt, path::PathBuf};
use windows::Win32::{
    Foundation::ERROR_CANCELLED,
    System::Com::{
        CLSCTX_INPROC_SERVER, COINIT_APARTMENTTHREADED, CoCreateInstance, CoInitializeEx,
        CoTaskMemFree, CoUninitialize,
    },
    UI::Shell::{
        FOS_DONTADDTORECENT, FOS_FORCEFILESYSTEM, FOS_PATHMUSTEXIST, FOS_PICKFOLDERS,
        FileOpenDialog, IFileOpenDialog, SIGDN_FILESYSPATH,
    },
};
use windows::core::HRESULT;

pub(crate) fn choose_search_folder() -> Result<Option<PathBuf>, String> {
    std::thread::Builder::new()
        .name("rtools-folder".into())
        .spawn(|| {
            // SAFETY: The dedicated thread owns this apartment until all interfaces drop.
            unsafe { CoInitializeEx(None, COINIT_APARTMENTTHREADED).ok()? };
            let selection = select();
            // SAFETY: Balances the successful initialization on this same thread.
            unsafe { CoUninitialize() };
            selection
        })
        .ok()
        .and_then(|thread| thread.join().ok())
        .and_then(Result::ok)
        .ok_or_else(|| tr("系统未能显示文件选择窗口").into())
}

fn select() -> windows::core::Result<Option<PathBuf>> {
    // SAFETY: STA is active throughout. COM owns the dialog and selected item.
    // The task-allocated UTF-16 path is copied before being released once.
    unsafe {
        let dialog: IFileOpenDialog =
            CoCreateInstance(&FileOpenDialog, None, CLSCTX_INPROC_SERVER)?;
        dialog.SetOptions(
            dialog.GetOptions()?
                | FOS_PICKFOLDERS
                | FOS_FORCEFILESYSTEM
                | FOS_PATHMUSTEXIST
                | FOS_DONTADDTORECENT,
        )?;
        match dialog.Show(None) {
            Err(e) if e.code() == HRESULT::from_win32(ERROR_CANCELLED.0) => return Ok(None),
            result => result?,
        }
        let name = dialog.GetResult()?.GetDisplayName(SIGDN_FILESYSPATH)?;
        let path = OsString::from_wide(name.as_wide());
        CoTaskMemFree(Some(name.0.cast()));
        Ok(Some(path.into()))
    }
}
