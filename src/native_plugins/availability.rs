//! 精简版不链接市场客户端。只读标准版的启停状态，发现异常时保留文件并隐藏入口。

use rtools_i18n::tr;
use std::{
    fs::{self, Metadata},
    io::{ErrorKind, Read},
    path::Path,
};

const MARKER: &str = ".rtools-market-v1";
const RECEIPT: &str = "receipt.json";
const MAX_RECORD: u64 = 8 * 1024;

#[derive(Clone, PartialEq, Eq)]
pub(super) enum Availability {
    Manual,
    Enabled(Vec<u8>),
}

impl Availability {
    pub(super) fn read(dir: &Path) -> Option<Self> {
        // 运行时只发现根目录下一层。运行前还需拒绝根目录被换成链接的情况。
        if dir.file_name()?.to_str()?.starts_with('.')
            || !plain_metadata(dir.parent()?)?.is_dir()
            || !plain_metadata(dir)?.is_dir()
        {
            return None;
        }
        let marker = dir.join(MARKER);
        match marker.symlink_metadata() {
            Err(e) if e.kind() == ErrorKind::NotFound => return Some(Self::Manual),
            Ok(meta) if meta.is_dir() && !is_link(&meta) => (),
            _ => return None,
        }

        // 启用时只有一份安装记录。disabled 无论是目录、文件还是悬空链接都拒绝。
        let mut entries = fs::read_dir(marker).ok()?;
        let entry = entries.next()?.ok()?;
        if entry.file_name() != RECEIPT || entries.next().is_some() {
            return None;
        }
        let path = entry.path();
        let meta = plain_metadata(&path)?;
        if !meta.is_file() || meta.len() > MAX_RECORD {
            return None;
        }
        let mut bytes = Vec::new();
        fs::File::open(path)
            .ok()?
            .take(MAX_RECORD + 1)
            .read_to_end(&mut bytes)
            .ok()?;
        if bytes.len() as u64 != meta.len() || !valid_receipt(dir, &bytes) {
            return None;
        }
        Some(Self::Enabled(bytes))
    }

    pub(super) fn run(&self, dir: &Path, input: &str) -> Result<String, String> {
        if Self::read(dir).as_ref() != Some(self) {
            return Err(tr("插件已停用或安装状态已变化，请刷新后重试。").into());
        }
        rtools_wasm::run_localized(dir, input, rtools_i18n::language())
    }
}

fn plain_metadata(path: &Path) -> Option<Metadata> {
    let meta = path.symlink_metadata().ok()?;
    (!is_link(&meta)).then_some(meta)
}

fn is_link(meta: &Metadata) -> bool {
    #[cfg(windows)]
    {
        use std::os::windows::fs::MetadataExt;
        if meta.file_attributes() & 0x400 != 0 {
            return true;
        }
    }
    meta.is_symlink()
}

// 对齐 rtools_market::managed 的 v1 安装记录。只接受无权限 WASM 的规范字节，
// 运行前比较整份记录，阻止列表加载之后替换插件版本或移除市场标记。
fn valid_receipt(dir: &Path, bytes: &[u8]) -> bool {
    let Ok(record) = serde_json::from_slice::<serde_json::Value>(bytes) else {
        return false;
    };
    let Some(version) = record["version"].as_str() else {
        return false;
    };
    let Some(digest) = record["digest"].as_str() else {
        return false;
    };
    record["source"] == "rtools-v1"
        && record["runtime"] == "wasm"
        && record["permissions"].as_array().is_some_and(Vec::is_empty)
        && record["id"].as_str() == dir.file_name().and_then(|s| s.to_str())
        && record.as_object().is_some_and(|o| o.len() == 6)
        && version.split('.').count() == 3
        && version
            .split('.')
            .all(|part| part.parse::<u32>().is_ok_and(|n| n.to_string() == part))
        && digest.len() == 64
        && digest.bytes().all(|b| b.is_ascii_hexdigit())
        && record.to_string().as_bytes() == bytes
}

#[cfg(test)]
mod tests;
