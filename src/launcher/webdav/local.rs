//! 地址和账号仅在用户验证并保存后写入。备份只存可同步偏好，可在离线时恢复。
use super::{
    snapshot::{MAX_BYTES, Snapshot},
    transport::Account,
};
use rtools_i18n::tr;
use std::{
    fs::{self, File},
    io::{ErrorKind, Read, Write},
    path::Path,
    sync::Arc,
};
use tempfile::NamedTempFile;

const PROFILE: &str = "webdav-account.json";
pub(super) const BACKUP: &str = "webdav-previous.json";
const LOCAL: &str = "无法读写本机同步文件，请检查数据目录";
const BACKUP_FAILED: &str = "无法保存本机备份，未修改设置";

fn read(file: &Path) -> Result<Option<Vec<u8>>, String> {
    match fs::symlink_metadata(file) {
        Err(e) if e.kind() == ErrorKind::NotFound => return Ok(None),
        Ok(meta) if meta.is_file() && meta.len() <= MAX_BYTES => {}
        _ => return Err(tr(LOCAL).into()),
    }
    let mut bytes = Vec::new();
    File::open(file)
        .and_then(|f| f.take(MAX_BYTES + 1).read_to_end(&mut bytes))
        .map_err(|_| tr(LOCAL))?;
    if bytes.len() as u64 > MAX_BYTES {
        return Err(tr(LOCAL).into());
    }
    Ok(Some(bytes))
}

fn stage(root: &Path, bytes: &[u8]) -> Result<NamedTempFile, String> {
    fs::create_dir_all(root).map_err(|_| tr(LOCAL))?;
    let mut temp = NamedTempFile::new_in(root).map_err(|_| tr(LOCAL))?;
    temp.write_all(bytes)
        .and_then(|_| temp.as_file().sync_all())
        .map_err(|_| tr(LOCAL))?;
    Ok(temp)
}

pub(super) fn profile(root: &Path) -> Result<Option<Account>, String> {
    let Some(data) = read(&root.join(PROFILE))? else {
        return Ok(None);
    };
    let account: Account = serde_json::from_slice(&data).map_err(|_| tr(LOCAL))?;
    account.directory()?;
    Ok(Some(account))
}

pub(super) fn remember(root: &Path, account: &Account) -> Result<PendingFile, String> {
    account.directory()?;
    profile(root)?;
    let data = serde_json::to_vec(account).map_err(|_| tr(LOCAL))?;
    Ok(PendingFile(Arc::new(Staged {
        file: stage(root, &data)?,
        rollback: None,
        name: PROFILE,
    })))
}

pub(super) fn forget(root: &Path) -> Result<(), String> {
    if profile(root)?.is_some() {
        fs::remove_file(root.join(PROFILE)).map_err(|_| tr(LOCAL))?;
    }
    Ok(())
}

pub(super) fn previous(root: &Path) -> Result<Option<Snapshot>, String> {
    read(&root.join(BACKUP))?
        .map(|bytes| Snapshot::decode(&bytes))
        .transpose()
}

struct Staged {
    file: NamedTempFile,
    rollback: Option<NamedTempFile>,
    name: &'static str,
}

#[derive(Clone)]
pub(super) struct PendingFile(Arc<Staged>);

impl PendingFile {
    pub(super) fn backup(root: &Path, bytes: &[u8]) -> Result<Self, String> {
        // 写入新备份前，先把已有文件按原字节保存到同一目录，磁盘写满也不会丢失它。
        let rollback = read(&root.join(BACKUP))?
            .map(|old| {
                Snapshot::decode(&old)?;
                stage(root, &old)
            })
            .transpose()?;
        let file = stage(root, bytes).map_err(|_| tr(BACKUP_FAILED))?;
        Ok(Self(Arc::new(Staged {
            file,
            rollback,
            name: BACKUP,
        })))
    }

    /// 仅在 UI 确认当前操作仍有效后原子替换；取消的任务只销毁临时文件。
    pub(super) fn publish(self) -> Result<(), String> {
        self.commit(|| Ok(()))
    }

    /// 将新备份与本机偏好作为一次操作提交。偏好保存失败时原样恢复旧备份。
    pub(super) fn commit(self, save: impl FnOnce() -> Result<(), String>) -> Result<(), String> {
        let failure = if self.0.name == BACKUP {
            tr(BACKUP_FAILED)
        } else {
            tr(LOCAL)
        };
        let Staged {
            file,
            rollback,
            name,
        } = Arc::try_unwrap(self.0).map_err(|_| failure)?;
        let dest = file.path().with_file_name(name);
        file.persist(&dest).map_err(|_| failure)?;
        if let Err(error) = save() {
            if let Some(old) = rollback {
                if let Err(err) = old.persist(&dest) {
                    // 二次故障时保留可手动恢复的原文件，不随临时文件清理。
                    let _ = err.file.keep();
                    return Err(tr(LOCAL).into());
                }
            } else {
                fs::remove_file(&dest).map_err(|_| tr(LOCAL))?;
            }
            return Err(error);
        }
        Ok(())
    }
}
