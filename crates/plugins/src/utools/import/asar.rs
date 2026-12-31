//! 只解析公开的 Electron ASAR 格式。UPX 通常在外层再包一层 gzip。
use super::archive::{DAMAGED, Index, MAX_TOTAL, UNSUPPORTED};
use flate2::bufread::GzDecoder;
use rtools_i18n::tr;
use serde::{
    Deserialize, Deserializer,
    de::{MapAccess, Visitor},
};
use sha2::{Digest, Sha256};
use std::{fmt, io::Read};

const MAX_HEADER: usize = 1024 * 1024;
const INVALID: &str = "插件包包含无效、加密或不支持的文件";

#[derive(Deserialize)]
struct Node {
    files: Option<Children>,
    offset: Option<String>,
    size: Option<usize>,
    link: Option<String>,
    #[serde(default)]
    unpacked: bool,
    integrity: Option<Integrity>,
}

#[derive(Deserialize)]
struct Integrity {
    algorithm: String,
    hash: String,
}

// 保留重复 JSON 键交给统一索引拒绝，避免后一个文件悄悄覆盖前一个。
struct Children(Vec<(String, Node)>);

impl<'de> Deserialize<'de> for Children {
    fn deserialize<D: Deserializer<'de>>(deserializer: D) -> Result<Self, D::Error> {
        struct Entries;
        impl<'de> Visitor<'de> for Entries {
            type Value = Children;
            fn expecting(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
                f.write_str("ASAR files")
            }
            fn visit_map<A: MapAccess<'de>>(self, mut map: A) -> Result<Children, A::Error> {
                let mut entries = Vec::new();
                while let Some(pair) = map.next_entry()? {
                    entries.push(pair);
                }
                Ok(Children(entries))
            }
        }
        deserializer.deserialize_map(Entries)
    }
}

pub(super) fn read(bytes: Vec<u8>, index: &mut Index) -> Result<Vec<u8>, String> {
    let raw = if bytes.starts_with(b"\x1f\x8b") {
        let decoder = GzDecoder::new(bytes.as_slice());
        let mut reader = decoder.take(MAX_TOTAL as u64 + 1);
        let mut decoded = Vec::new();
        reader.read_to_end(&mut decoded).map_err(|_| tr(DAMAGED))?;
        if decoded.len() > MAX_TOTAL {
            return Err(tr("插件包解压后超过 32 MiB").into());
        }
        if !reader.into_inner().into_inner().is_empty() {
            return Err(tr(DAMAGED).into());
        }
        decoded
    } else {
        bytes
    };
    let (tree, base) = header(&raw)?;
    let mut ranges = Vec::new();
    let mut dirs = vec![(String::new(), tree)];
    while let Some((parent, files)) = dirs.pop() {
        for (name, node) in files.0 {
            if node.link.is_some() || node.unpacked || name.contains('/') {
                return Err(tr(INVALID).into());
            }
            let path = format!("{parent}{name}");
            match (node.files, node.offset, node.size) {
                (Some(children), None, None) => {
                    index.insert(&path, None)?;
                    dirs.push((format!("{path}/"), children));
                }
                (None, Some(offset), Some(size)) => {
                    let start = offset
                        .parse::<usize>()
                        .ok()
                        .and_then(|i| base.checked_add(i))
                        .ok_or_else(|| tr(DAMAGED))?;
                    let end = start
                        .checked_add(size)
                        .filter(|&i| i <= raw.len())
                        .ok_or_else(|| tr(DAMAGED))?;
                    index.insert(&path, Some((start, size)))?;
                    if let Some(hash) = node.integrity
                        && (hash.algorithm != "SHA256"
                            || !hash.hash.eq_ignore_ascii_case(&format!(
                                "{:x}",
                                Sha256::digest(&raw[start..end])
                            )))
                    {
                        return Err(tr("插件包 SHA-256 校验失败，已取消安装").into());
                    }
                    if size > 0 {
                        ranges.push((start, end));
                    }
                }
                _ => return Err(tr(INVALID).into()),
            }
        }
    }
    ranges.sort_unstable();
    if ranges.windows(2).any(|pair| pair[0].1 > pair[1].0) {
        return Err(tr("插件包条目过多、重复或重叠").into());
    }
    Ok(raw)
}

fn header(raw: &[u8]) -> Result<(Children, usize), String> {
    // Pickle 序列化的头大小和 JSON 字符串各带一个长度字段，字符串按 4 字节对齐。
    let mut words = raw.as_chunks::<4>().0.iter();
    let mut word = || words.next().map(|b| u32::from_le_bytes(*b) as usize);
    if word() != Some(4) {
        return Err(tr(UNSUPPORTED).into());
    }
    let size = word().ok_or_else(|| tr(DAMAGED))?;
    let payload = word().ok_or_else(|| tr(DAMAGED))?;
    let len = word().ok_or_else(|| tr(DAMAGED))?;
    if len > MAX_HEADER
        || size != len.next_multiple_of(4) + 8
        || payload != size - 4
        || size + 8 > raw.len()
    {
        return Err(tr(DAMAGED).into());
    }
    let tree: Node = serde_json::from_slice(&raw[16..16 + len]).map_err(|_| tr(DAMAGED))?;
    if tree.link.is_some() || tree.unpacked || tree.size.is_some() || tree.offset.is_some() {
        return Err(tr(INVALID).into());
    }
    Ok((tree.files.ok_or_else(|| tr(DAMAGED))?, size + 8))
}
