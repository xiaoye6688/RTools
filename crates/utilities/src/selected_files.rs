//! 本机文件选择与受限读取。文件名筛选用于展示，读取时重新检查路径和句柄。
use crate::{FILE_DIALOG, platform};
use rtools_i18n::{tr, trf};
use std::{
    fs::{self, Metadata, OpenOptions},
    io::Read,
    path::{Component, Path, PathBuf},
};

/// 用户一次最多可以交给插件的文件数。
pub const MAX_INPUT_FILES: usize = 64;
/// 单次输入中所有原始文件与截图的总字节预算。
pub const MAX_INPUT_BYTES: usize = 8 * 1024 * 1024;
const MAX_IMAGE_BYTES: usize = 32 * 1024 * 1024;
const TOO_LARGE: &str = "文件和截图合计不能超过 8 MiB";
const INVALID: &str = "请选择本机的普通文件，不能使用目录、链接或网络位置";
const UNAVAILABLE: &str = "无法读取所选文件，请检查文件是否仍然存在并允许访问";

pub(crate) fn is_settings_file(path: &Path) -> bool {
    path.extension()
        .is_some_and(|ext| ext.eq_ignore_ascii_case("json"))
}

/// 在工作线程打开配置文件单选框，只返回本机 JSON 文件路径。取消返回 None。
/// 已有文件对话框、不可访问的路径及非法文件类型返回错误。
pub fn choose_settings_file() -> Result<Option<PathBuf>, String> {
    let _dialog = FILE_DIALOG
        .try_lock()
        .map_err(|_| tr("文件选择窗口已打开，请先完成选择"))?;
    let Some(path) = platform::choose_settings_file()? else {
        return Ok(None);
    };
    if !is_settings_file(&path) {
        return Err(tr("请选择 JSON 配置文件").into());
    }
    validate(&path)?;
    Ok(Some(path))
}

pub(crate) fn is_background_image(path: &Path) -> bool {
    path.extension()
        .and_then(|s| s.to_str())
        .is_some_and(|ext| {
            ["png", "jpg", "jpeg"]
                .iter()
                .any(|s| ext.eq_ignore_ascii_case(s))
        })
}

/// 在工作线程打开本地背景图单选框。取消返回 None，选择错误或无效路径返回错误。
pub fn choose_background_image() -> Result<Option<PathBuf>, String> {
    let _dialog = FILE_DIALOG
        .try_lock()
        .map_err(|_| tr("文件选择窗口已打开，请先完成选择"))?;
    let Some(path) = platform::choose_background_image()? else {
        return Ok(None);
    };
    if !is_background_image(&path) {
        return Err(tr("请选择 PNG 或 JPEG 图片").into());
    }
    validate(&path)?;
    Ok(Some(path))
}

/// 仅从本地普通文件读取至多 32 MiB 的背景图。每次加载都重新校验路径和文件句柄，
/// 即使路径来自已保存的设置。图片内容与解码尺寸由调用方另外校验。
pub fn read_background_image(path: &Path) -> Result<Vec<u8>, String> {
    if !is_background_image(path) {
        return Err(tr("请选择 PNG 或 JPEG 图片").into());
    }
    read_local(path, MAX_IMAGE_BYTES, "图片超过 32 MiB 限制")
}

/// 在工作线程调用。按扩展名筛选本机文件，空列表允许全部类型，取消返回空列表。
/// 对话框忙、系统调用失败或选择不符合限制时返回错误。此处不读取文件内容。
pub fn choose_plugin_files(extensions: &[String]) -> Result<Vec<PathBuf>, String> {
    if extensions.len() > 128
        || extensions.iter().any(|s| {
            s.is_empty()
                || s.len() > 64
                || !s
                    .bytes()
                    .all(|b| b.is_ascii_alphanumeric() || b == b'-' || b == b'_')
        })
    {
        return Err(tr("插件的文件类型筛选无效").into());
    }
    let _dialog = FILE_DIALOG
        .try_lock()
        .map_err(|_| tr("文件选择窗口已打开，请先完成选择"))?;
    let paths = platform::choose_plugin_files(extensions)?;
    if paths.len() > MAX_INPUT_FILES {
        return Err(trf!("一次最多选择 {} 个文件", crate::MAX_INPUT_FILES));
    }
    for path in &paths {
        if !matches_extension(path, extensions) {
            return Err(tr("请选择插件支持的文件类型").into());
        }
        validate(path)?;
    }
    Ok(paths)
}

pub(crate) fn matches_extension(path: &Path, extensions: &[String]) -> bool {
    extensions.is_empty()
        || path
            .extension()
            .and_then(|s| s.to_str())
            .is_some_and(|ext| extensions.iter().any(|s| ext.eq_ignore_ascii_case(s)))
}

/// 在工作线程只读用户授权的本地文件，超过剩余预算、路径含链接或文件发生变化时失败。
/// 不在错误中包含本机路径，不跟随重解析点，不会截断结果。
pub fn read_selected_file(path: &Path, remaining: usize) -> Result<Vec<u8>, String> {
    read_local(path, remaining.min(MAX_INPUT_BYTES), TOO_LARGE)
}

fn read_local(path: &Path, limit: usize, too_large: &str) -> Result<Vec<u8>, String> {
    let (file, actual) = open_local(path, limit as u64, too_large)?;
    let mut bytes = Vec::with_capacity(actual.len() as usize);
    file.take(limit as u64 + 1)
        .read_to_end(&mut bytes)
        .map_err(|_| tr(UNAVAILABLE))?;
    if bytes.len() > limit {
        return Err(tr(too_large).into());
    }
    if bytes.len() as u64 != actual.len() {
        return Err(tr("读取期间文件发生变化，请重新选择").into());
    }
    Ok(bytes)
}

/// 确认用户选择的本机文件可读，返回长度。用于已获路径授权的大文件，不加载文件内容。
pub fn selected_file_size(path: &Path) -> Result<u64, String> {
    open_local(path, u64::MAX, TOO_LARGE).map(|(_, meta)| meta.len())
}

/// 供内置工具在工作线程流式读取用户选中的本地文件。返回只读句柄，不读取文件内容。
/// 非普通文件、链接或路径验证失败时返回错误。插件输入仍走有总量限制的 read_selected_file。
pub fn open_selected_file(path: &Path) -> Result<fs::File, String> {
    open_local(path, u64::MAX, TOO_LARGE).map(|(file, _)| file)
}

fn open_local(path: &Path, limit: u64, too_large: &str) -> Result<(fs::File, Metadata), String> {
    let meta = validate(path)?;
    if meta.len() > limit {
        return Err(tr(too_large).into());
    }
    let mut options = OpenOptions::new();
    options.read(true);
    #[cfg(windows)]
    {
        use std::os::windows::fs::OpenOptionsExt;
        use windows_sys::Win32::Storage::FileSystem::FILE_FLAG_OPEN_REPARSE_POINT;
        options.custom_flags(FILE_FLAG_OPEN_REPARSE_POINT);
    }
    #[cfg(target_os = "macos")]
    {
        use std::os::unix::fs::OpenOptionsExt;
        options.custom_flags(libc::O_NOFOLLOW_ANY | libc::O_NONBLOCK);
    }
    let file = options.open(path).map_err(|_| tr(UNAVAILABLE))?;
    let actual = file.metadata().map_err(|_| tr(UNAVAILABLE))?;
    if !regular(&actual) || meta.len() != actual.len() {
        return Err(tr(UNAVAILABLE).into());
    }
    #[cfg(any(windows, target_os = "macos"))]
    verify_location(&file, path)?;
    Ok((file, actual))
}

fn regular(meta: &Metadata) -> bool {
    meta.is_file() && !is_link(meta)
}

fn is_link(meta: &Metadata) -> bool {
    #[cfg(windows)]
    {
        use std::os::windows::fs::MetadataExt;
        use windows_sys::Win32::Storage::FileSystem::FILE_ATTRIBUTE_REPARSE_POINT;
        if meta.file_attributes() & FILE_ATTRIBUTE_REPARSE_POINT != 0 {
            return true;
        }
    }
    meta.is_symlink()
}

pub(crate) fn validate_destination(path: &Path) -> Result<(), String> {
    validate_parent(path)?;
    #[cfg(target_os = "macos")]
    {
        let parent = path.parent().ok_or_else(|| tr(INVALID))?;
        let dir = fs::File::open(parent).map_err(|_| tr(UNAVAILABLE))?;
        verify_location(&dir, parent)?;
    }
    Ok(())
}

fn validate_parent(path: &Path) -> Result<(), String> {
    if !path.is_absolute()
        || path.file_name().is_none()
        || path
            .components()
            .any(|part| matches!(part, Component::ParentDir))
    {
        return Err(tr(INVALID).into());
    }
    #[cfg(windows)]
    check_drive(path)?;
    #[cfg(unix)]
    if path.as_os_str().as_encoded_bytes().starts_with(b"//") {
        return Err(tr(INVALID).into());
    }
    // 从根向下检查，先拒绝目录链接，避免访问链接指向的远程目录。
    let mut current = PathBuf::new();
    let parent = path.parent().ok_or_else(|| tr(INVALID))?;
    for part in parent.components() {
        current.push(part);
        if matches!(part, Component::Normal(_)) {
            let meta = fs::symlink_metadata(&current).map_err(|_| tr(UNAVAILABLE))?;
            if !meta.is_dir() || is_link(&meta) {
                return Err(tr(INVALID).into());
            }
        }
    }
    Ok(())
}

fn validate(path: &Path) -> Result<Metadata, String> {
    validate_parent(path)?;
    let meta = fs::symlink_metadata(path).map_err(|_| tr(UNAVAILABLE))?;
    if regular(&meta) {
        return Ok(meta);
    }
    Err(tr(INVALID).into())
}

#[cfg(windows)]
fn check_drive(path: &Path) -> Result<(), String> {
    use std::path::Prefix;
    use windows_sys::Win32::{
        Storage::FileSystem::GetDriveTypeW,
        System::WindowsProgramming::{DRIVE_CDROM, DRIVE_FIXED, DRIVE_RAMDISK, DRIVE_REMOVABLE},
    };
    let mut parts = path.components();
    let Some(Component::Prefix(prefix)) = parts.next() else {
        return Err(tr(INVALID).into());
    };
    let Prefix::Disk(drive) = prefix.kind() else {
        return Err(tr(INVALID).into());
    };
    // 拒绝 NTFS 备用数据流及系统对结尾空格和点的隐式归一化。
    if parts.any(|p| {
        let s = p.as_os_str().as_encoded_bytes();
        s.contains(&b':') || matches!(s.last(), Some(b' ' | b'.'))
    }) {
        return Err(tr(INVALID).into());
    }
    let root = [drive as u16, b':' as u16, b'\\' as u16, 0];
    // SAFETY: 根目录缓冲区以 NUL 结尾，系统调用期间保持存活，没有所有权转移。
    match unsafe { GetDriveTypeW(root.as_ptr()) } {
        DRIVE_FIXED | DRIVE_REMOVABLE | DRIVE_CDROM | DRIVE_RAMDISK => Ok(()),
        _ => Err(tr(INVALID).into()),
    }
}

#[cfg(windows)]
fn verify_location(file: &fs::File, path: &Path) -> Result<(), String> {
    use std::{
        ffi::OsString,
        os::windows::{ffi::OsStringExt, io::AsRawHandle},
    };
    use windows_sys::Win32::Storage::FileSystem::GetFinalPathNameByHandleW;
    let mut buffer = vec![0u16; 32_768];
    // SAFETY: File 在整个调用期间拥有句柄，输出长度按 UTF-16 单元提供，指针不被保存。
    let len = unsafe {
        GetFinalPathNameByHandleW(
            file.as_raw_handle(),
            buffer.as_mut_ptr(),
            buffer.len() as u32,
            0,
        )
    } as usize;
    let prefix = [b'\\' as u16, b'\\' as u16, b'?' as u16, b'\\' as u16];
    if len < 4 || len >= buffer.len() || !buffer.starts_with(&prefix) {
        return Err(tr(INVALID).into());
    }
    // 若打开前目录被替换为联接，句柄解析出的最终位置与用户选中的路径不同。
    let resolved = PathBuf::from(OsString::from_wide(&buffer[4..len]));
    let selected = path.components().collect::<PathBuf>();
    if resolved
        .as_os_str()
        .eq_ignore_ascii_case(selected.as_os_str())
    {
        Ok(())
    } else {
        Err(tr(INVALID).into())
    }
}

#[cfg(target_os = "macos")]
fn verify_location(file: &fs::File, _path: &Path) -> Result<(), String> {
    use std::{mem::MaybeUninit, os::fd::AsRawFd};
    let mut info = MaybeUninit::<libc::statfs>::uninit();
    // SAFETY: 句柄从 File 借用，fstatfs 成功时完整初始化输出，系统不会保存指针。
    let local = unsafe {
        libc::fstatfs(file.as_raw_fd(), info.as_mut_ptr()) == 0
            && info.assume_init().f_flags & libc::MNT_LOCAL as u32 != 0
    };
    if !local {
        return Err(tr(INVALID).into());
    }
    Ok(())
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn file_types_are_exact_case_insensitive_extensions() {
        assert!(is_settings_file(Path::new("个人配置.JsOn")));
        assert!(!is_settings_file(Path::new("配置.json.exe")));
        assert!(validate_destination(Path::new("relative.json")).is_err());
        let filters = ["png".to_owned(), "jpg".to_owned()];
        assert!(matches_extension(Path::new("图片.PnG"), &filters));
        assert!(!matches_extension(Path::new("图片.png.txt"), &filters));
        assert!(!matches_extension(Path::new("png"), &filters));
        assert!(matches_extension(Path::new("无扩展名"), &[]));
        for pattern in ["", "*", "jpg;*.*", ".png", "a\0png"] {
            assert!(choose_plugin_files(&[pattern.into()]).is_err());
        }
    }

    #[test]
    fn image_extension_and_size_limit_are_independent_from_plugin_input() {
        for ext in ["png", "JpG", "jpeg"] {
            assert!(is_background_image(Path::new(&format!("照片.{ext}"))));
        }
        assert!(!is_background_image(Path::new("照片.jpg.exe")));
        assert!(read_background_image(Path::new("relative.png")).is_err());
        let dir = tempfile::tempdir().unwrap();
        let root = dir.path().canonicalize().unwrap();
        #[cfg(windows)]
        let root = Path::new(root.to_str().unwrap().strip_prefix(r"\\?\").unwrap());
        let path = root.join("背景.png");
        let file = fs::File::create(&path).unwrap();
        file.set_len(MAX_INPUT_BYTES as u64 + 1).unwrap();
        assert_eq!(
            read_selected_file(&path, usize::MAX).unwrap_err(),
            TOO_LARGE
        );
        assert_eq!(
            read_background_image(&path).unwrap().len(),
            MAX_INPUT_BYTES + 1
        );
        file.set_len(MAX_IMAGE_BYTES as u64 + 1).unwrap();
        assert_eq!(
            read_background_image(&path).unwrap_err(),
            "图片超过 32 MiB 限制"
        );
    }

    #[test]
    fn reads_only_existing_files_within_budget() {
        let dir = tempfile::tempdir().unwrap();
        // 临时目录可能使用短路径或链接。模拟文件选择器返回的普通绝对路径。
        let root = dir.path().canonicalize().unwrap();
        #[cfg(windows)]
        let root = Path::new(root.to_str().unwrap().strip_prefix(r"\\?\").unwrap());
        let file = root.join("测试 文件.bin");
        assert!(validate_destination(&root.join("导出.json")).is_ok());
        assert!(validate_destination(&root.join("missing/导出.json")).is_err());
        let missing = read_selected_file(&file, 4).unwrap_err();
        assert!(!missing.contains("测试 文件.bin"));
        fs::write(&file, [0, 1, 0, 255]).unwrap();
        assert_eq!(read_selected_file(&file, 4).unwrap(), [0, 1, 0, 255]);
        assert_eq!(read_selected_file(&file, 3).unwrap_err(), TOO_LARGE);
        assert!(read_selected_file(&root.join("."), 100).is_err());
        assert!(read_selected_file(&root.join("x/../测试 文件.bin"), 4).is_err());
        assert!(read_selected_file(Path::new("relative"), 4).is_err());
        assert_eq!(fs::read(&file).unwrap(), [0, 1, 0, 255]);
        let oversized = fs::File::create(&file).unwrap();
        oversized.set_len(MAX_INPUT_BYTES as u64 + 1).unwrap();
        let handle = open_selected_file(&file).unwrap();
        assert_eq!(handle.metadata().unwrap().len(), MAX_INPUT_BYTES as u64 + 1);
        assert!(open_selected_file(file.parent().unwrap()).is_err());
        assert_eq!(
            read_selected_file(&file, usize::MAX).unwrap_err(),
            TOO_LARGE
        );
    }

    #[cfg(windows)]
    #[test]
    fn rejects_non_local_paths_and_alternate_streams_before_disk_access() {
        for path in [
            r"\\invalid\share\file",
            r"\\?\UNC\invalid\share\file",
            r"\\.\pipe\name",
            r"C:\data\a.txt:other",
            r"C:\data\a.txt.",
        ] {
            assert_eq!(check_drive(Path::new(path)).unwrap_err(), INVALID);
        }
    }

    #[cfg(unix)]
    #[test]
    fn rejects_symlinks_in_any_component() {
        use std::os::unix::fs::symlink;
        let dir = tempfile::tempdir().unwrap();
        let root = dir.path().canonicalize().unwrap();
        fs::write(root.join("input"), b"abc").unwrap();
        symlink(root.join("input"), root.join("alias")).unwrap();
        symlink(&root, root.join("sub")).unwrap();
        assert!(validate_destination(&root.join("sub/导出.json")).is_err());
        for path in ["alias", "sub/input"] {
            assert!(read_selected_file(&root.join(path), 8).is_err());
        }
    }
}
