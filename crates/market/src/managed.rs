//! RTools 自营市场的本地安装记录与目录事务。调用方应在后台线程执行读写。
//! 仅管理安装器落盘并通过文件复核的目录。外部 plugin-data 由运行时独立管理。

mod integrity;
mod transaction;

use crate::{Listing, Runtime, archive, registry::valid_id, version};
use integrity::{directory, fingerprint, metadata, snapshot, write_new};
use rtools_i18n::{tr, trf};
use serde_json::{Value, json};
use std::{
    collections::BTreeMap,
    fs::{self, File},
    io::Read,
    path::{Path, PathBuf},
};

/// 与手工安装隔离。可在此目录下创建或删除空目录 disabled。
pub const MARKER: &str = ".rtools-market-v1";
const RECORD: &str = "receipt.json";
const BROKEN: &str = "RTools 安装记录损坏或与当前目录不符，已保留原文件";
const MODIFIED: &str = "插件目录有本地变更，已保留原文件，请备份后再操作";
const MAX_RECORD: u64 = 8 * 1024;

type Files = BTreeMap<String, Vec<u8>>;

/// 用户确认安装时的版本、权限及文件指纹。更新或卸载必须提供原记录。
#[derive(Clone, Debug, Eq, PartialEq)]
pub struct Receipt {
    pub id: String,
    pub version: String,
    pub runtime: Runtime,
    pub permissions: Vec<String>,
    digest: String,
}

impl Receipt {
    // 字段顺序固定，避免构建时 serde_json 的 preserve_order 特性影响已有记录。
    fn encode(&self) -> Vec<u8> {
        json!({
            "digest": self.digest,
            "id": self.id,
            "permissions": self.permissions,
            "runtime": match self.runtime {Runtime::Js => "js", Runtime::Wasm => "wasm"},
            "source": "rtools-v1",
            "version": self.version,
        })
        .to_string()
        .into_bytes()
    }

    fn decode(raw: &[u8]) -> Result<Self, String> {
        let value: Value = serde_json::from_slice(raw).map_err(|_| tr(BROKEN))?;
        let field = |k: &str| {
            value[k]
                .as_str()
                .map(str::to_owned)
                .ok_or_else(|| tr(BROKEN))
        };
        let record = Self {
            id: field("id")?,
            runtime: match value["runtime"].as_str() {
                Some("js") => Runtime::Js,
                Some("wasm") => Runtime::Wasm,
                _ => return Err(tr(BROKEN).into()),
            },
            version: field("version")?,
            permissions: serde_json::from_value(value["permissions"].clone())
                .map_err(|_| tr(BROKEN))?,
            digest: field("digest")?,
        };
        if value["source"] != "rtools-v1"
            || value.as_object().is_none_or(|o| o.len() != 6)
            || !valid_id(&record.id)
            || version(&record.version).is_none()
            || record.digest.len() != 64
            || !record.digest.bytes().all(|c| c.is_ascii_hexdigit())
        {
            return Err(tr(BROKEN).into());
        }
        Ok(record)
    }

    fn newer_than(&self, old: &Self) -> bool {
        self.id == old.id
            && self.runtime == old.runtime
            && version(&self.version) > version(&old.version)
    }
}

/// 发现插件时仅读取安装记录。未托管的目录返回 None，标记异常返回错误。
/// 修改插件文件前额外调用 inspect，避免覆盖用户改动。
pub fn receipt(dir: &Path) -> Result<Option<Receipt>, String> {
    if !directory(dir.parent().ok_or_else(|| tr(BROKEN))?)? || !directory(dir)? {
        return Ok(None);
    }
    let marker = dir.join(MARKER);
    if !directory(&marker)? {
        return Ok(None);
    }
    let path = marker.join(RECORD);
    if !metadata(&path)?.is_some_and(|m| m.is_file() && m.len() <= MAX_RECORD) {
        return Err(tr(BROKEN).into());
    }
    let mut raw = Vec::new();
    File::open(path)
        .and_then(|f| f.take(MAX_RECORD + 1).read_to_end(&mut raw))
        .map_err(|_| tr(BROKEN))?;
    let rec = Receipt::decode(&raw)?;
    if raw.len() as u64 > MAX_RECORD
        || raw != rec.encode()
        || dir.file_name().and_then(|s| s.to_str()) != Some(&rec.id)
    {
        return Err(tr(BROKEN).into());
    }
    Ok(Some(rec))
}

/// 检查所有已安装的文件、子目录及其内容。额外、丢失或更改的文件均阻止替换和删除。
pub fn inspect(dir: &Path) -> Result<Option<Receipt>, String> {
    let Some(rec) = receipt(dir)? else {
        return Ok(None);
    };
    if fingerprint(&rec, &snapshot(dir)?) != rec.digest {
        return Err(tr(MODIFIED).into());
    }
    Ok(Some(rec))
}

pub(super) fn commit(
    root: &Path,
    listing: &Listing,
    files: Files,
    previous: Option<&Receipt>,
) -> Result<PathBuf, String> {
    let mut record = Receipt {
        id: listing.id.clone(),
        version: listing.version.clone(),
        runtime: listing.runtime,
        permissions: listing.permissions.clone(),
        digest: String::new(),
    };
    record.digest = fingerprint(&record, &files);
    if !valid_id(&record.id) || version(&record.version).is_none() {
        return Err(tr(BROKEN).into());
    }
    if previous.is_some_and(|old| !record.newer_than(old)) {
        return Err(tr("只能升级相同标识和运行时的插件，且版本必须递增").into());
    }
    let tx = transaction::Session::open(root)?;
    let target = tx.root.join(&record.id);
    let disabled = if let Some(old) = previous {
        if receipt(&target)?.as_ref() != Some(old) {
            return Err(tr(MODIFIED).into());
        }
        directory(&target.join(MARKER).join("disabled"))?
    } else {
        transaction::absent(&target)?;
        false
    };
    stage_and_activate(&tx, &record, files, previous, disabled)?;
    Ok(target)
}

// 在扫描范围之外准备完整候选目录，即使文件系统写满也不会破坏现有插件。
fn stage_and_activate(
    tx: &transaction::Session,
    record: &Receipt,
    files: Files,
    previous: Option<&Receipt>,
    disabled: bool,
) -> Result<(), String> {
    let stage = tempfile::Builder::new()
        .prefix(".stage-")
        .tempdir_in(&tx.workspace)
        .map_err(|e| trf!("无法暂存插件：{}", e))?;
    let candidate = stage.path().join(&record.id);
    fs::create_dir(&candidate).map_err(|e| e.to_string())?;
    for (path, bytes) in files {
        if !archive::safe_path(&path) {
            return Err(tr("插件文件路径无效").into());
        }
        let out = candidate.join(path);
        fs::create_dir_all(out.parent().ok_or_else(|| tr(BROKEN))?).map_err(|e| e.to_string())?;
        write_new(&out, &bytes)?;
    }
    let marker = candidate.join(MARKER);
    fs::create_dir(&marker).map_err(|e| e.to_string())?;
    if disabled {
        fs::create_dir(marker.join("disabled")).map_err(|e| e.to_string())?;
    }
    write_new(&marker.join(RECORD), &record.encode())?;
    verify(&candidate, record)?;
    tx.activate(&candidate, &tx.root.join(&record.id), previous, disabled)
}

fn verify(dir: &Path, expected: &Receipt) -> Result<(), String> {
    if inspect(dir)?.as_ref() != Some(expected) {
        return Err(tr(MODIFIED).into());
    }
    Ok(())
}

/// 卸载当前版本，保留外部插件数据。拒绝手工目录、已修改目录和过期的确认。
pub fn uninstall(dir: &Path, previous: &Receipt) -> Result<(), String> {
    if receipt(dir)?.as_ref() != Some(previous) {
        return Err(tr(MODIFIED).into());
    }
    let tx = transaction::Session::open(dir.parent().ok_or_else(|| tr(BROKEN))?)?;
    tx.uninstall(previous)
}

/// 在启动扫描前恢复被中断的目录切换。无插件或无事务时不创建目录。
/// 备份或新目录异常时停止恢复并保留双方。
pub fn recover(root: &Path) -> Result<(), String> {
    transaction::recover(root)
}

#[cfg(test)]
mod tests;
