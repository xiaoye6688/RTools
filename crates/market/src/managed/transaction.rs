//! 每个插件根目录一次只允许一个事务。rollback 存放未完成切换的原版本，
//! 原子移入 .retired-* 的目录已从运行时移除，清理中断也不影响后续操作。

use super::{BROKEN, MARKER, MODIFIED, Receipt, directory, inspect, metadata, valid_id, verify};
use rtools_i18n::{tr, trf};
use std::{
    fs::{self, File},
    path::{Path, PathBuf},
};

const WORK: &str = ".rtools-transactions-v1";
const BACKUP: &str = "rollback";
const OWNER: &[u8] = b"rtools-market-transactions-v1";

pub(super) struct Session {
    pub(super) root: PathBuf,
    pub(super) workspace: PathBuf,
    _lock: File,
}

pub(super) fn absent(path: &Path) -> Result<(), String> {
    if metadata(path)?.is_some() {
        return Err(tr("插件目录已存在，操作不会覆盖其他文件").into());
    }
    Ok(())
}

fn workspace_lock(root: &Path, workspace: &Path) -> Result<File, String> {
    if !directory(workspace)? {
        let stage = tempfile::Builder::new()
            .prefix(".init-")
            .tempdir_in(root)
            .map_err(|e| trf!("无法创建插件事务目录：{}", e))?;
        super::write_new(&stage.path().join("lock"), OWNER)?;
        fs::create_dir(stage.path().join(BACKUP)).map_err(|e| e.to_string())?;
        move_dir(stage.path(), workspace)?;
        let _ = stage.keep();
    }
    // 同名手工目录必须完整保留。不要为没有所有权标记的旧目录补写文件。
    let path = workspace.join("lock");
    if !metadata(&path)?.is_some_and(|m| m.is_file() && m.len() == OWNER.len() as u64)
        || !directory(&workspace.join(BACKUP))?
    {
        return Err(tr("插件事务目录已被占用或损坏").into());
    }
    let mut lock = File::options()
        .read(true)
        .write(true)
        .open(path)
        .map_err(|e| trf!("无法打开插件事务锁：{}", e))?;
    lock.try_lock()
        .map_err(|_| tr("插件目录正被使用，请稍后重试"))?;
    let mut marker = [0u8; OWNER.len()];
    if std::io::Read::read_exact(&mut lock, &mut marker).is_err() || marker != OWNER {
        return Err(tr("插件事务记录无效").into());
    }
    Ok(lock)
}

fn move_dir(from: &Path, to: &Path) -> Result<(), String> {
    absent(to)?;
    if !directory(from)? {
        return Err(tr(MODIFIED).into());
    }
    fs::rename(from, to).map_err(|e| trf!("移动插件目录失败：{}", e))
}

pub(super) fn recover(root: &Path) -> Result<(), String> {
    if directory(root)? && directory(&root.join(WORK))? {
        Session::open(root)?;
    }
    Ok(())
}

impl Session {
    pub(super) fn open(root: &Path) -> Result<Self, String> {
        if !directory(root)? {
            fs::create_dir_all(root).map_err(|e| trf!("无法创建插件目录：{}", e))?;
        }
        let root = root.canonicalize().map_err(|e| e.to_string())?;
        let workspace = root.join(WORK);
        let lock = workspace_lock(&root, &workspace)?;
        let tx = Self {
            root,
            workspace,
            _lock: lock,
        };
        tx.resume()?;
        Ok(tx)
    }

    fn resume(&self) -> Result<(), String> {
        let entries = fs::read_dir(self.workspace.join(BACKUP)).map_err(|e| e.to_string())?;
        for entry in entries {
            let path = entry.map_err(|e| e.to_string())?.path();
            let old = inspect(&path)?.ok_or_else(|| tr(BROKEN))?;
            let target = self.root.join(&old.id);
            if !directory(&target)? {
                move_dir(&path, &target)?;
                continue;
            }
            let current = inspect(&target)?.ok_or_else(|| tr(MODIFIED))?;
            if !current.newer_than(&old) {
                return Err(tr("插件恢复出现版本冲突，已保留两个目录").into());
            }
            self.retire(&path, &old)?;
        }
        Ok(())
    }

    pub(super) fn activate(
        &self,
        candidate: &Path,
        target: &Path,
        old: Option<&Receipt>,
        disabled: bool,
    ) -> Result<(), String> {
        let Some(old) = old else {
            return move_dir(candidate, target);
        };
        verify(target, old)?;
        let backup = self.workspace.join(BACKUP).join(&old.id);
        move_dir(target, &backup)?;
        let activate = || {
            verify(&backup, old)?;
            if directory(&backup.join(MARKER).join("disabled"))? != disabled {
                return Err(tr("插件启停状态已变化，请刷新").into());
            }
            move_dir(candidate, target)
        };
        if let Err(error) = activate() {
            return match move_dir(&backup, target) {
                Ok(()) => Err(error),
                Err(rollback) => Err(trf!("{}；{}，旧版已保留在事务目录", error, rollback)),
            };
        }
        // 新版已就位。若系统暂时占用备份文件，下次扫描时再清理，避免误报更新失败。
        let _ = self.retire(&backup, old);
        Ok(())
    }

    pub(super) fn uninstall(&self, previous: &Receipt) -> Result<(), String> {
        if !valid_id(&previous.id) {
            return Err(tr(BROKEN).into());
        }
        self.retire(&self.root.join(&previous.id), previous)
    }

    fn retire(&self, from: &Path, previous: &Receipt) -> Result<(), String> {
        verify(from, previous)?;
        // 每次回收使用新的临时目录。即便崩溃留下部分文件，也不会占用下一次事务。
        let retired = tempfile::Builder::new()
            .prefix(".retired-")
            .tempdir_in(&self.workspace)
            .map_err(|e| trf!("无法创建插件回收目录：{}", e))?;
        let trash = retired.path().join(&previous.id);
        move_dir(from, &trash)?;
        if let Err(error) = verify(&trash, previous) {
            // 回退失败时不得自动清理现场，保留本地改动。
            let _ = retired.keep();
            move_dir(&trash, from)?;
            return Err(error);
        }
        // 只有已复核的托管文件才允许随临时目录一起清理。
        Ok(())
    }
}
