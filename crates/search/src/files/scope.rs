//! 同一套路径边界用于本地扫描、缓存和系统候选。
use crate::matcher::normalise;
use std::fs::{self, Metadata};
use std::path::{Component, Path, PathBuf};

/// Prefer OS-known folders (including redirected Windows Documents/Desktop)
/// over assuming an English directory layout. Never fall back to indexing a drive.
pub fn default_roots() -> Vec<PathBuf> {
    let home = dirs::home_dir();
    [
        (dirs::desktop_dir(), "Desktop"),
        (dirs::document_dir(), "Documents"),
        (dirs::download_dir(), "Downloads"),
    ]
    .into_iter()
    .filter_map(|(known, fallback)| known.or_else(|| home.as_ref().map(|h| h.join(fallback))))
    .collect()
}

#[derive(Clone, Debug, Default)]
pub(crate) struct Exclusions(Vec<PathBuf>);

fn key(path: &Path) -> PathBuf {
    if cfg!(windows) {
        normalise(&path.to_string_lossy()).into()
    } else {
        path.to_owned()
    }
}

impl Exclusions {
    pub(crate) fn new(paths: &[PathBuf]) -> Self {
        Self(
            paths
                .iter()
                .filter(|p| p.is_absolute())
                .map(|p| key(p))
                .collect(),
        )
    }

    pub(crate) fn contains(&self, path: &Path) -> bool {
        if self.0.is_empty() {
            return false;
        }
        let path = key(path);
        self.0.iter().any(|root| path.starts_with(root))
    }
}

pub(crate) fn local_path(path: &Path) -> bool {
    #[cfg(windows)]
    if !matches!(path.components().next(), Some(Component::Prefix(p)) if matches!(p.kind(), std::path::Prefix::Disk(_)))
    {
        return false;
    }
    path.is_absolute()
        && path.parent().is_some()
        && !path.components().any(|c| c == Component::ParentDir)
        && !path.as_os_str().as_encoded_bytes().contains(&0)
}

/// 在工作线程校验用户选择的目录。禁止整盘、网络共享和链接。
pub fn allowed_folder(path: &Path) -> bool {
    local_path(path)
        && Drives::default().local(path)
        && path.to_str().is_some()
        && path
            .ancestors()
            .all(|p| fs::symlink_metadata(p).is_ok_and(|m| m.is_dir() && !is_link(&m)))
        && fs::symlink_metadata(path).is_ok_and(|m| !excluded(&m))
}

pub(super) fn valid_roots(mut roots: Vec<PathBuf>) -> Vec<PathBuf> {
    roots.sort_by_key(|p| p.components().count());
    let mut accepted = Vec::new();
    let mut seen: Vec<PathBuf> = Vec::new();
    for root in roots {
        if !allowed_folder(&root) {
            continue;
        }
        let k = key(&root);
        if seen.iter().any(|other| k.starts_with(other)) {
            continue;
        }
        seen.push(k);
        accepted.push(root);
    }
    accepted
}

pub(crate) fn skip_name(label: &str) -> bool {
    label.starts_with('.') || label.starts_with("~$")
}

pub(crate) fn noisy_directory(label: &str) -> bool {
    matches!(
        label.to_ascii_lowercase().as_str(),
        "appdata"
            | "library"
            | "node_modules"
            | "__pycache__"
            | "target"
            | "cache"
            | "caches"
            | "code cache"
            | "gpucache"
            | "tmp"
            | "temp"
            | "system volume information"
            | "$recycle.bin"
            | "recycler"
            | "bower_components"
    )
}

fn is_link(metadata: &Metadata) -> bool {
    #[cfg(windows)]
    {
        use std::os::windows::fs::MetadataExt;
        const REPARSE_POINT: u32 = 0x400;
        if metadata.file_attributes() & REPARSE_POINT != 0 {
            return true;
        }
    }
    metadata.file_type().is_symlink()
}

pub(crate) fn excluded(metadata: &Metadata) -> bool {
    #[cfg(windows)]
    {
        use std::os::windows::fs::MetadataExt;
        const HIDDEN_OR_SYSTEM: u32 = 0x2 | 0x4;
        if metadata.file_attributes() & HIDDEN_OR_SYSTEM != 0 {
            return true;
        }
    }
    is_link(metadata)
}

/// Reject stale / remote / linked results before they reach icon loading or launch.
pub(crate) fn current_item(
    path: &Path,
    roots: &[PathBuf],
    drives: &mut Drives,
) -> Option<Metadata> {
    if !local_path(path) || !drives.local(path) {
        return None;
    }
    let mut parts = path
        .ancestors()
        .filter(|part| part.parent().is_some())
        .collect::<Vec<_>>();
    parts.reverse();
    let mut last = None;
    for part in parts {
        // A selected known folder may be redirected below a hidden parent.
        if roots.iter().any(|root| root.starts_with(part)) {
            if !fs::symlink_metadata(part).is_ok_and(|m| m.is_dir() && !is_link(&m)) {
                return None;
            }
            continue;
        }
        let name = part.file_name()?.to_str()?;
        if skip_name(name) {
            return None;
        }
        let meta = fs::symlink_metadata(part).ok()?;
        if excluded(&meta) || (meta.is_dir() && noisy_directory(name)) {
            return None;
        }
        last = Some(meta);
    }
    last.filter(|m| m.is_dir() || m.is_file())
}

#[derive(Default)]
pub(crate) struct Drives {
    #[cfg(windows)]
    local: [Option<bool>; 26],
}

impl Drives {
    #[cfg(not(windows))]
    fn local(&mut self, _path: &Path) -> bool {
        true
    }

    #[cfg(windows)]
    fn local(&mut self, path: &Path) -> bool {
        use windows_sys::Win32::Storage::FileSystem::GetDriveTypeW;
        let Some(Component::Prefix(p)) = path.components().next() else {
            return false;
        };
        let std::path::Prefix::Disk(letter) = p.kind() else {
            return false;
        };
        if !letter.is_ascii_alphabetic() {
            return false;
        }
        let drive = letter.to_ascii_uppercase();
        *self.local[(drive - b'A') as usize].get_or_insert_with(|| {
            let root = [drive as u16, b':' as u16, b'\\' as u16, 0];
            // SAFETY: root is a NUL-terminated drive root for this synchronous call.
            // DRIVE_REMOVABLE, DRIVE_FIXED, DRIVE_CDROM or DRIVE_RAMDISK.
            matches!(unsafe { GetDriveTypeW(root.as_ptr()) }, 2 | 3 | 5 | 6)
        })
    }
}
