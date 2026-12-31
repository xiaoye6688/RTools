//! 运行前只读一次目录，网页请求只能访问此次快照中的资源。
use std::{
    collections::HashMap,
    fs::{self, Metadata, OpenOptions},
    io::Read,
    path::Path,
};

const MAX_FILE: usize = 8 * 1024 * 1024;
const MAX_TOTAL: usize = 32 * 1024 * 1024;
const MAX_ITEMS: usize = 1024;
const MAX_DEPTH: usize = 8;
const MAX_PATH: usize = 1024;
const HTML: &str = "text/html; charset=utf-8";
const INVALID: &str = "网页插件包含不支持的路径、链接或特殊文件";
const UNREADABLE: &str = "读取网页插件资源失败，请检查目录是否可访问";
const OVERSIZED: &str = "网页插件资源过大，单个文件上限 8 MiB，合计上限 32 MiB";

struct Asset {
    mime: &'static str,
    bytes: Vec<u8>,
}

pub(in crate::plugins) struct Assets {
    entry: String,
    files: HashMap<String, Asset>,
}

impl Assets {
    pub(in crate::plugins) fn load(root: &Path, entry: &str) -> Result<Self, String> {
        Self::snapshot(root, entry, |_| true)
    }

    // 导入只复制网页资源。排除依赖、构建缓存和备用清单，避免将其装入运行目录。
    pub(in crate::plugins) fn for_import(
        root: &Path,
        entry: &str,
    ) -> Result<HashMap<String, Vec<u8>>, String> {
        let snapshot = Self::snapshot(root, entry, |name| {
            !matches!(
                name.to_ascii_lowercase().as_str(),
                "node_modules"
                    | "__macosx"
                    | "target"
                    | "coverage"
                    | "plugin.json"
                    | "package.json"
                    | "package-lock.json"
                    | "tsconfig.json"
                    | "composer.json"
            )
        })?;
        Ok(snapshot
            .files
            .into_iter()
            .map(|(key, asset)| (key, asset.bytes))
            .collect())
    }

    fn snapshot(root: &Path, entry: &str, include: impl Fn(&str) -> bool) -> Result<Self, String> {
        let entry = entry.strip_prefix("./").unwrap_or(entry);
        if entry.len() > MAX_PATH || !entry.split('/').all(valid_name) || mime(entry) != Some(HTML)
        {
            return Err("网页插件入口必须是插件目录内的 HTML 文件".into());
        }
        let root = directory(root)?;
        let mut files = HashMap::new();
        let mut remaining = MAX_TOTAL;
        let mut count = 0;
        let mut pending = vec![(root.clone(), String::new(), 0)];
        while let Some((dir, prefix, depth)) = pending.pop() {
            if depth > MAX_DEPTH || !metadata(&dir)?.is_dir() {
                return Err("网页插件目录无效或子目录超过 8 层".into());
            }
            for item in fs::read_dir(&dir).map_err(|_| UNREADABLE)? {
                count += 1;
                if count > MAX_ITEMS {
                    return Err("网页插件目录最多包含 1024 个文件和子目录".into());
                }
                let item = item.map_err(|_| UNREADABLE)?;
                let path = item.path();
                let name = path.file_name().and_then(|n| n.to_str()).ok_or(INVALID)?;
                let meta = metadata(&path)?;
                if name.starts_with('.') || !include(name) {
                    continue;
                }
                let key = format!("{prefix}{name}");
                if !valid_name(name) || key.len() > MAX_PATH {
                    return Err(INVALID.into());
                }
                if meta.is_dir() {
                    pending.push((path, format!("{key}/"), depth + 1));
                } else if let Some(mime) = mime(name) {
                    let bytes = read_bounded(&root, &path, remaining.min(MAX_FILE))?;
                    remaining -= bytes.len();
                    files.insert(key, Asset { mime, bytes });
                }
            }
        }
        if files.get(entry).is_none_or(|asset| asset.bytes.is_empty()) {
            return Err("网页插件入口不存在或为空，请检查清单中的文件名和大小写".into());
        }
        Ok(Self {
            entry: encode(entry),
            files,
        })
    }

    pub(super) fn entry(&self) -> &str {
        &self.entry
    }

    pub(super) fn get(&self, url_path: &str) -> Option<(&'static str, &[u8])> {
        let key = decode(url_path.strip_prefix('/')?)?;
        let asset = self.files.get(&key)?;
        Some((asset.mime, &asset.bytes))
    }
}

pub(in crate::plugins) fn directory(path: &Path) -> Result<std::path::PathBuf, String> {
    if !metadata(path)?.is_dir() {
        return Err(INVALID.into());
    }
    path.canonicalize().map_err(|_| UNREADABLE.into())
}

pub(in crate::plugins) fn manifest(root: &Path) -> Result<String, String> {
    let path = root.join("plugin.json");
    if !metadata(&path)?.is_file() {
        return Err(INVALID.into());
    }
    let bytes = read_bounded(root, &path, 128 * 1024)?;
    String::from_utf8(bytes).map_err(|_| UNREADABLE.into())
}

// 按入口 URL 解析 HTML 中引用的脚本，最终仍只按快照键查找，绝不访问磁盘或网络。
pub(in crate::plugins) fn script_key(entry: &str, src: &str) -> Option<String> {
    if src.is_empty() || src.contains([':', '\\']) || src.starts_with("//") {
        return None;
    }
    let base = url::Url::parse(&format!("https://rtools.localhost{}", encode(entry))).ok()?;
    let url = base.join(src).ok()?;
    if url.origin() != base.origin() {
        return None;
    }
    decode(url.path().strip_prefix('/')?)
}

fn verify(meta: &Metadata) -> Result<(), String> {
    #[cfg(windows)]
    {
        use std::os::windows::fs::MetadataExt;
        if meta.file_attributes() & 0x400 != 0 {
            return Err(INVALID.into());
        }
    }
    #[cfg(unix)]
    {
        use std::os::unix::fs::MetadataExt;
        if meta.is_file() && meta.nlink() != 1 {
            return Err(INVALID.into());
        }
    }
    if meta.is_symlink() || !(meta.is_file() || meta.is_dir()) {
        return Err(INVALID.into());
    }
    Ok(())
}

fn metadata(path: &Path) -> Result<Metadata, String> {
    let meta = path.symlink_metadata().map_err(|_| UNREADABLE)?;
    verify(&meta)?;
    Ok(meta)
}

pub(super) fn open_checked(root: &Path, path: &Path) -> Result<fs::File, String> {
    let mut options = OpenOptions::new();
    options.read(true);
    #[cfg(windows)]
    {
        use std::os::windows::fs::OpenOptionsExt;
        // FILE_FLAG_OPEN_REPARSE_POINT 避免跟随检查后替换的文件链接。
        options.custom_flags(0x0020_0000);
    }
    let file = options.open(path).map_err(|_| UNREADABLE)?;
    let meta = file.metadata().map_err(|_| UNREADABLE)?;
    verify(&meta)?;
    let actual = path.canonicalize().map_err(|_| UNREADABLE)?;
    if !meta.is_file() || !actual.starts_with(root) || !same_file(&file, &actual)? {
        return Err(INVALID.into());
    }
    Ok(file)
}

fn read_bounded(root: &Path, path: &Path, limit: usize) -> Result<Vec<u8>, String> {
    let file = open_checked(root, path)?;
    let meta = file.metadata().map_err(|_| UNREADABLE)?;
    if meta.len() > limit as u64 {
        return Err(OVERSIZED.into());
    }
    let mut bytes = Vec::with_capacity(meta.len() as usize);
    file.take(limit as u64 + 1)
        .read_to_end(&mut bytes)
        .map_err(|_| UNREADABLE)?;
    if bytes.len() > limit {
        return Err(OVERSIZED.into());
    }
    Ok(bytes)
}

#[cfg(windows)]
fn same_file(file: &fs::File, actual: &Path) -> Result<bool, String> {
    use std::os::windows::{ffi::OsStringExt, io::AsRawHandle};
    use windows_sys::Win32::Storage::FileSystem::{
        BY_HANDLE_FILE_INFORMATION, GetFileInformationByHandle, GetFinalPathNameByHandleW,
    };
    let handle = file.as_raw_handle();
    let mut info = BY_HANDLE_FILE_INFORMATION::default();
    // SAFETY: file 在两次同步调用期间持有句柄。系统仅向有效的结构体和指定长度的
    // UTF-16 缓冲区写入，不保留指针。File 离开作用域时负责关闭句柄。
    let mut name = vec![0u16; 32768];
    let length = unsafe {
        if GetFileInformationByHandle(handle, &mut info) == 0 {
            return Err(UNREADABLE.into());
        }
        GetFinalPathNameByHandleW(handle, name.as_mut_ptr(), name.len() as u32, 0)
    } as usize;
    if length == 0 || length >= name.len() {
        return Err(UNREADABLE.into());
    }
    let opened = std::ffi::OsString::from_wide(&name[..length]);
    Ok(info.nNumberOfLinks == 1 && Path::new(&opened) == actual)
}

#[cfg(unix)]
fn same_file(file: &fs::File, actual: &Path) -> Result<bool, String> {
    use std::os::unix::fs::MetadataExt;
    let opened = file.metadata().map_err(|_| UNREADABLE)?;
    let current = metadata(actual)?;
    Ok(opened.dev() == current.dev() && opened.ino() == current.ino())
}

fn valid_name(name: &str) -> bool {
    if name.is_empty()
        || name.starts_with('.')
        || name.ends_with(['.', ' '])
        || name.contains([':', '/', '\\', '<', '>', '"', '|', '?', '*'])
        || name.chars().any(char::is_control)
    {
        return false;
    }
    // Windows 设备名即便带扩展名也保留其特殊含义。
    let stem = name
        .split('.')
        .next()
        .unwrap_or_default()
        .trim_end()
        .to_ascii_uppercase();
    if matches!(
        stem.as_str(),
        "AUX" | "CON" | "PRN" | "NUL" | "CONIN$" | "CONOUT$"
    ) {
        return false;
    }
    let number = stem
        .strip_prefix("COM")
        .or_else(|| stem.strip_prefix("LPT"));
    !number.is_some_and(|s| s.chars().count() == 1 && "0123456789¹²³".contains(s))
}

fn mime(path: &str) -> Option<&'static str> {
    Some(
        match path.rsplit_once('.')?.1.to_ascii_lowercase().as_str() {
            "html" | "htm" => HTML,
            "css" => "text/css; charset=utf-8",
            "js" | "mjs" => "text/javascript; charset=utf-8",
            "json" => "application/json",
            "png" => "image/png",
            "jpg" | "jpeg" => "image/jpeg",
            "gif" => "image/gif",
            "webp" => "image/webp",
            "avif" => "image/avif",
            "svg" => "image/svg+xml",
            "ico" => "image/x-icon",
            "woff" => "font/woff",
            "woff2" => "font/woff2",
            "ttf" => "font/ttf",
            _ => return None,
        },
    )
}

fn encode(entry: &str) -> String {
    const HEX: &[u8; 16] = b"0123456789ABCDEF";
    let mut out = String::from("/");
    for b in entry.bytes() {
        if b.is_ascii_alphanumeric() || b"-._~/".contains(&b) {
            out.push(char::from(b));
        } else {
            out.push('%');
            out.push(char::from(HEX[usize::from(b >> 4)]));
            out.push(char::from(HEX[usize::from(b & 15)]));
        }
    }
    out
}

// 仅解码一次，不做文件系统归一化；百分号编码的分隔符不能别名到子目录。
fn decode(key: &str) -> Option<String> {
    if key.len() > MAX_PATH * 3 {
        return None;
    }
    let mut decoded = Vec::with_capacity(key.len());
    let mut bytes = key.bytes();
    while let Some(b) = bytes.next() {
        if b == b'%' {
            let high = char::from(bytes.next()?).to_digit(16)?;
            let low = char::from(bytes.next()?).to_digit(16)?;
            let byte = (high * 16 + low) as u8;
            if byte == b'/' {
                return None;
            }
            decoded.push(byte);
        } else {
            decoded.push(b);
        }
    }
    let key = String::from_utf8(decoded).ok()?;
    key.split('/').all(valid_name).then_some(key)
}

#[cfg(test)]
mod tests;
