//! 同目录暂存、验证、保留独立备份；提交元数据失败时还原原文件。
use super::{BLOCKED, CHANGED, Original, Progress, Repository, digest, ensure_active};
use rtools_i18n::{tr, trf};
use std::{
    fs::{self, File},
    io::Read,
    path::{Path, PathBuf},
};

const FAILED: &str = "无法替换原文件，请关闭正在使用它的程序并检查目录权限";

#[cfg(windows)]
fn single_link(file: &File) -> bool {
    use std::os::windows::io::AsRawHandle;
    use windows_sys::Win32::Storage::FileSystem::{
        BY_HANDLE_FILE_INFORMATION, GetFileInformationByHandle,
    };
    let mut info = BY_HANDLE_FILE_INFORMATION::default();
    // SAFETY: 同步查询，文件句柄在调用期间保持打开，info 可写。
    unsafe {
        GetFileInformationByHandle(file.as_raw_handle(), &mut info) != 0 && info.nNumberOfLinks == 1
    }
}

#[cfg(unix)]
fn single_link(file: &File) -> bool {
    use std::os::unix::fs::MetadataExt;
    file.metadata()
        .is_ok_and(|meta| meta.nlink() == 1 && meta.mode() & 0o7100 == 0o0100)
}

fn redirected(path: &Path) -> bool {
    let Ok(meta) = path.symlink_metadata() else {
        return true;
    };
    #[cfg(windows)]
    {
        use std::os::windows::fs::MetadataExt;
        if meta.file_attributes() & 0x400 != 0 {
            return true;
        }
    }
    meta.is_symlink()
}

pub(super) fn eligible(path: &Path) -> bool {
    if path.ancestors().any(redirected) {
        return false;
    }
    let Ok(mut file) = File::open(path) else {
        return false;
    };
    // 小型启动器、脚本、动态连接的包装器不适合用静态分发版替换。
    if !file.metadata().is_ok_and(|meta| {
        meta.is_file()
            && (1024 * 1024..=super::super::LIMIT).contains(&meta.len())
            && !meta.permissions().readonly()
    }) || !single_link(&file)
    {
        return false;
    }
    let mut magic = [0; 4];
    if file.read_exact(&mut magic).is_err() {
        return false;
    }
    #[cfg(windows)]
    return magic.starts_with(b"MZ");
    #[cfg(target_os = "macos")]
    return matches!(
        u32::from_be_bytes(magic),
        0xcafebabe | 0xcafebabf | 0xcffaedfe | 0xfeedfacf
    );
    #[cfg(not(any(windows, target_os = "macos")))]
    return magic == *b"\x7fELF";
}

pub(super) fn commit(
    repo: &Repository,
    plan: &Original,
    staged: &Path,
    hash: &str,
    progress: &Progress,
    save: impl FnOnce() -> Result<(), String>,
) -> Result<PathBuf, String> {
    ensure_active(progress)?;
    plan.verify(repo)?;
    let dest = &plan.path;
    let dir = dest.parent().ok_or_else(|| tr(BLOCKED))?;
    if plan.package.is_some()
        || staged.parent().and_then(Path::parent) != Some(dir)
        || staged.file_name() != dest.file_name()
        || !eligible(staged)
        || digest(staged)? != hash
    {
        return Err(tr(CHANGED).into());
    }
    #[cfg(unix)]
    {
        use std::os::unix::fs::PermissionsExt;
        let mode = dest
            .metadata()
            .map_err(|_| tr(FAILED))?
            .permissions()
            .mode()
            & 0o777;
        fs::set_permissions(staged, fs::Permissions::from_mode(mode)).map_err(|_| tr(FAILED))?;
    }
    // 不复用旧备份名称，避免覆盖用户已有文件。完整核对原件和备份后才替换。
    let backup = tempfile::Builder::new()
        .prefix(&format!("{}.rtools-", repo.tool.filename()))
        .suffix(".bak")
        .tempfile_in(dir)
        .map_err(|_| tr(FAILED))?
        .into_temp_path();
    fs::copy(dest, &backup).map_err(|_| tr(FAILED))?;
    File::options()
        .write(true)
        .open(&backup)
        .and_then(|file| file.sync_all())
        .map_err(|_| tr(FAILED))?;
    if digest(&backup)? != plan.sha256 {
        return Err(tr(CHANGED).into());
    }
    plan.verify(repo)?;
    ensure_active(progress)?;
    let backup = backup.keep().map_err(|_| tr(FAILED))?;
    if fs::rename(staged, dest).is_err() {
        let _ = fs::remove_file(backup);
        return Err(tr(FAILED).into());
    }
    // 提交后忽略取消，保证版本记录和文件一致。若第三方再次改动，保留两份供恢复。
    let recovery = || trf!("请从备份恢复原文件：{}", backup.display());
    if digest(dest).as_deref() != Ok(hash) {
        return Err(recovery());
    }
    if let Err(error) = save() {
        if digest(dest).as_deref() != Ok(hash)
            || digest(&backup).as_deref() != Ok(&plan.sha256)
            || fs::rename(&backup, dest).is_err()
        {
            return Err(recovery());
        }
        return Err(error);
    }
    Ok(backup)
}
