//! 切换版本时保留批量任务已解析的路径。桌面端按用户单实例运行，下一次启动后再清旧文件。
use super::{
    DAMAGED, Installation, Progress, Record, Repository, SAVE, Source, digest, ensure_active,
    executable, managed_path, valid_hash,
};
use rtools_i18n::tr;
use std::{
    collections::HashSet,
    fs,
    io::ErrorKind,
    path::{Path, PathBuf},
    sync::{LazyLock, Mutex},
};
use tempfile::{TempDir, TempPath};

const MAX_RETIRED: usize = 32;

impl Record {
    pub(super) fn validate_retired(&self) -> Result<(), String> {
        if self.retired.len() > MAX_RETIRED || self.retired.iter().any(|hash| !valid_hash(hash)) {
            return Err(tr(SAVE).into());
        }
        Ok(())
    }

    fn activate(&mut self, new: Installation) -> Result<(), String> {
        self.retired.retain(|hash| hash != &new.sha256);
        if let Some(old) = &self.installed
            && old.sha256 != new.sha256
            && valid_hash(&old.sha256)
            && !self.retired.contains(&old.sha256)
        {
            self.retired.push(old.sha256.clone());
        }
        self.installed = Some(new);
        self.source = Some(Source::Managed);
        self.validate_retired()
    }
}

impl Repository {
    pub(super) fn first_access(&self) -> bool {
        static VISITED: LazyLock<Mutex<HashSet<PathBuf>>> = LazyLock::new(Mutex::default);
        VISITED
            .lock()
            .is_ok_and(|mut roots| roots.insert(self.root.clone()))
    }

    pub(super) fn clean_retired(&self, state: &mut Record) {
        let Some(current) = &state.installed else {
            return;
        };
        if state.retired.is_empty() || self.checked(state, Some(Source::Managed)).is_err() {
            return;
        }
        let external: Vec<_> = [&self.system, &self.bundled]
            .into_iter()
            .flatten()
            .filter_map(|path| path.canonicalize().ok())
            .collect();
        let before = state.retired.len();
        state.retired.retain(|hash| {
            if hash == &current.sha256 {
                return false;
            }
            let Some(path) = managed_path(&self.root, self.tool, hash) else {
                return false;
            };
            // PATH 中的程序可能通过符号链接指向受管副本，仍作为其他来源使用时不可删除。
            if !external.is_empty()
                && path
                    .canonicalize()
                    .map_or(true, |real| external.contains(&real))
            {
                return true;
            }
            // 读取失败或文件正被使用时留到下次启动重试。用户修改过的文件永不再清理。
            let Ok(actual) = digest(&path) else {
                return true;
            };
            if actual != *hash {
                return false;
            }
            if fs::remove_file(path).is_err() {
                return true;
            }
            let _ = fs::remove_dir(self.root.join(hash));
            false
        });
        if before != state.retired.len() {
            // 即使清单写回失败，下次也仅会重复检查清单内的已知哈希。
            let _ = self.save(state, None);
        }
    }

    pub(super) fn publish(
        &self,
        mut state: Record,
        stage: TempDir,
        new: Installation,
        progress: &Progress,
    ) -> Result<(), String> {
        ensure_active(progress)?;
        if !valid_hash(&new.sha256) {
            return Err(tr(DAMAGED).into());
        }
        // 首次扫描可能就在安装完成后，不能将这次安装的旧版本视为可清理。
        self.first_access();
        let repair = state
            .installed
            .as_ref()
            .is_some_and(|old| old.sha256 == new.sha256);
        let mut change = Change {
            dir: self.root.join(&new.sha256),
            hash: new.sha256.clone(),
            created_dir: false,
            inserted: false,
            backup: None,
        };
        state.activate(new)?;
        let result = change
            .place(self, stage.path(), repair, progress)
            .and_then(|_| self.save(&state, Some(progress)));
        if result.is_err() {
            change.rollback(self);
        }
        result
    }
}

struct Change {
    dir: PathBuf,
    hash: String,
    created_dir: bool,
    inserted: bool,
    backup: Option<TempPath>,
}

impl Change {
    fn place(
        &mut self,
        repo: &Repository,
        stage: &Path,
        repair: bool,
        progress: &Progress,
    ) -> Result<(), String> {
        let filename = repo.tool.filename();
        let dest = self.dir.join(filename);
        let staged = stage.join(filename);
        if !executable(&staged) {
            return Err(tr(DAMAGED).into());
        }
        // 准备好可无覆盖发布的源文件，再接触旧副本。
        let temp = TempPath::try_from_path(staged).map_err(|_| tr(SAVE))?;
        ensure_active(progress)?;
        match fs::create_dir(&self.dir) {
            Ok(()) => self.created_dir = true,
            Err(e) if e.kind() == ErrorKind::AlreadyExists => {
                if !fs::symlink_metadata(&self.dir).is_ok_and(|m| m.is_dir()) {
                    return Err(tr(DAMAGED).into());
                }
                if executable(&dest) && digest(&dest).is_ok_and(|hash| hash == self.hash) {
                    return Ok(());
                }
                if !repair {
                    return Err(tr(DAMAGED).into());
                }
                self.preserve(repo, &dest, progress)?;
            }
            Err(_) => return Err(tr(SAVE).into()),
        }
        ensure_active(progress)?;
        temp.persist_noclobber(dest).map_err(|_| tr(SAVE))?;
        self.inserted = true;
        Ok(())
    }

    fn preserve(
        &mut self,
        repo: &Repository,
        dest: &Path,
        progress: &Progress,
    ) -> Result<(), String> {
        match fs::symlink_metadata(dest) {
            Err(e) if e.kind() == ErrorKind::NotFound => return Ok(()),
            Ok(meta) if meta.is_file() => {}
            _ => return Err(tr(DAMAGED).into()),
        }
        let backup = tempfile::Builder::new()
            .prefix(".damaged-")
            .tempdir_in(&repo.root)
            .map_err(|_| tr(SAVE))?;
        let mut saved = TempPath::try_from_path(backup.path().join(repo.tool.filename()))
            .map_err(|_| tr(SAVE))?;
        // 恢复失败也必须保留原始文件，不能让 TempPath 在析构时删除备份。
        saved.disable_cleanup(true);
        ensure_active(progress)?;
        fs::rename(dest, &saved).map_err(|_| tr(SAVE))?;
        let _ = backup.keep();
        self.backup = Some(saved);
        Ok(())
    }

    fn rollback(self, repo: &Repository) {
        let dest = self.dir.join(repo.tool.filename());
        if self.inserted
            && let Some(path) = managed_path(&repo.root, repo.tool, &self.hash)
            && digest(&path).is_ok_and(|hash| hash == self.hash)
        {
            let _ = fs::remove_file(path);
        }
        if let Some(saved) = self.backup {
            let folder = saved.parent().map(Path::to_owned);
            if saved.persist_noclobber(dest).is_ok()
                && let Some(folder) = folder
            {
                let _ = fs::remove_dir(folder);
            }
        }
        if self.created_dir {
            let _ = fs::remove_dir(self.dir);
        }
    }
}
