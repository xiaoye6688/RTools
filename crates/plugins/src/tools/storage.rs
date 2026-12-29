//! 每个本地插件独享 .rtools。创建子目录之前逐层验证现有目录。
use crate::package::check_file;
use rtools_i18n::tr;
use serde::Serialize;
use std::{
    fmt, fs,
    io::ErrorKind,
    path::{Component, Path, PathBuf},
};

const INVALID: &str = "工具目录必须位于本机，且不能包含链接或重解析点";

/// 只交给已获本机执行授权的插件。数据目录和工具目录不会随运行结束清空。
#[derive(Serialize)]
pub struct Paths {
    pub tools: PathBuf,
    pub data: PathBuf,
    pub cache: PathBuf,
}

impl fmt::Debug for Paths {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        f.debug_struct("Paths").finish_non_exhaustive()
    }
}

impl Paths {
    pub(super) fn vacant(&self, name: &str) -> Result<(), String> {
        check_dir(&self.tools)?;
        match fs::symlink_metadata(self.tools.join(name)) {
            Err(e) if e.kind() == ErrorKind::NotFound => Ok(()),
            Ok(_) => {
                Err(tr("同名工具已存在，已保留原文件。请使用新名称或先手动备份并移走旧文件").into())
            }
            Err(_) => Err(tr("无法检查工具目录的写入位置").into()),
        }
    }
}

/// 在已存在的本地插件目录内按需创建 .rtools/{tools,data,cache}。
/// 遇到同名文件、链接或无写入权限时返回错误，保留所有原有内容。
pub fn prepare(dir: &Path) -> Result<Paths, String> {
    check_dir(dir)?;
    let root = ensure_child(dir, ".rtools")?;
    Ok(Paths {
        tools: ensure_child(&root, "tools")?,
        data: ensure_child(&root, "data")?,
        cache: ensure_child(&root, "cache")?,
    })
}

fn ensure_child(parent: &Path, name: &str) -> Result<PathBuf, String> {
    let path = parent.join(name);
    if let Err(error) = fs::create_dir(&path)
        && error.kind() != ErrorKind::AlreadyExists
    {
        return Err(tr("无法创建插件专属目录，请检查目录权限与可用空间").into());
    }
    check_dir(&path)?;
    Ok(path)
}

fn check_dir(path: &Path) -> Result<(), String> {
    if !path.is_absolute()
        || path.file_name().is_none()
        || path.components().any(|c| matches!(c, Component::ParentDir))
    {
        return Err(tr(INVALID).into());
    }
    #[cfg(windows)]
    check_drive(path)?;
    #[cfg(unix)]
    if path.as_os_str().as_encoded_bytes().starts_with(b"//") {
        return Err(tr(INVALID).into());
    }
    let mut current = PathBuf::new();
    for part in path.components() {
        current.push(part);
        if matches!(part, Component::Normal(_)) {
            check_file(&current, true).map_err(|_| tr(INVALID))?;
            #[cfg(target_os = "macos")]
            check_volume(&current)?;
        }
    }
    Ok(())
}

#[cfg(windows)]
fn check_drive(path: &Path) -> Result<(), String> {
    use std::path::Prefix;
    use windows_sys::Win32::{
        Storage::FileSystem::GetDriveTypeW,
        System::WindowsProgramming::{DRIVE_FIXED, DRIVE_RAMDISK, DRIVE_REMOVABLE},
    };
    let mut parts = path.components();
    let Some(Component::Prefix(prefix)) = parts.next() else {
        return Err(tr(INVALID).into());
    };
    let Prefix::Disk(drive) = prefix.kind() else {
        return Err(tr(INVALID).into());
    };
    if parts.any(|part| {
        let bytes = part.as_os_str().as_encoded_bytes();
        bytes.contains(&b':') || matches!(bytes.last(), Some(b' ' | b'.'))
    }) {
        return Err(tr(INVALID).into());
    }
    let root = [drive as u16, b':' as u16, b'\\' as u16, 0];
    // SAFETY: 根目录缓冲区传递给同步系统调用，以 NUL 结尾，所有权不转移。
    match unsafe { GetDriveTypeW(root.as_ptr()) } {
        DRIVE_FIXED | DRIVE_REMOVABLE | DRIVE_RAMDISK => Ok(()),
        _ => Err(tr(INVALID).into()),
    }
}

#[cfg(target_os = "macos")]
fn check_volume(path: &Path) -> Result<(), String> {
    use std::{mem::MaybeUninit, os::fd::AsRawFd, os::unix::fs::OpenOptionsExt};
    let dir = fs::OpenOptions::new()
        .read(true)
        .custom_flags(libc::O_DIRECTORY | libc::O_NOFOLLOW_ANY)
        .open(path)
        .map_err(|_| tr(INVALID))?;
    let mut info = MaybeUninit::<libc::statfs>::uninit();
    // SAFETY: dir 保持借用描述符有效。仅当 fstatfs 成功初始化整个结构后才读取它。
    let local = unsafe {
        libc::fstatfs(dir.as_raw_fd(), info.as_mut_ptr()) == 0
            && info.assume_init().f_flags & libc::MNT_LOCAL as u32 != 0
    };
    if !local {
        return Err(tr(INVALID).into());
    }
    Ok(())
}
