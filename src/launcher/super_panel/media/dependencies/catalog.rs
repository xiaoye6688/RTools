//! 每个工具有自己的版本和来源。系统路径和应用随附目录只读，更新只发布到私有副本。
use super::super::installed;
use super::{Progress, Release, Tool, release};
use crate::launcher::super_panel::online;
use rtools_i18n::tr;
use serde::{Deserialize, Serialize};
use sha2::{Digest, Sha256};
use std::{
    fs::{self, File},
    io::{Read, Write},
    path::{Path, PathBuf},
    process::Command,
    time::{Duration, UNIX_EPOCH},
};

const SAVE: &str = "无法保存工具版本，已保留原配置";
const INVALID: &str = "无法读取版本，请检查工具是否可用";
const MISSING: &str = "未找到工具，请下载或重新检测";
pub(super) const DAMAGED: &str = "工具文件已变更，请重新下载";
const LIMIT: u64 = 512 * 1024 * 1024;

#[derive(Serialize, Deserialize, Clone, Copy, PartialEq, Eq, Debug)]
pub(in crate::launcher) enum Source {
    Managed,
    System,
    Bundled,
}

#[derive(Serialize, Deserialize, Default)]
struct Record {
    source: Option<Source>,
    installed: Option<Installation>,
    detected: Option<Detected>,
}

#[derive(Serialize, Deserialize)]
struct Installation {
    tag: String,
    version: String,
    sha256: String,
}

#[derive(Serialize, Deserialize)]
struct Detected {
    path: PathBuf,
    version: String,
    stamp: u128,
    size: u64,
}

#[derive(Default, Clone)]
pub(super) struct Catalog {
    pub(super) available: Vec<(Source, PathBuf)>,
    pub(super) active: Option<Source>,
    pub(super) version: Option<String>,
    pub(super) tag: Option<String>,
}

impl Catalog {
    pub(super) fn path(&self, source: Option<Source>) -> Option<&Path> {
        self.available
            .iter()
            .find(|(s, _)| Some(*s) == source)
            .map(|(_, p)| p.as_path())
    }
}

pub(super) struct Repository {
    pub(super) tool: Tool,
    pub(super) root: PathBuf,
    pub(super) system: Option<PathBuf>,
    pub(super) bundled: Option<PathBuf>,
}

fn file_ok(path: &Path) -> bool {
    fs::symlink_metadata(path).is_ok_and(|m| m.is_file() && m.len() > 0 && m.len() <= LIMIT)
}

fn digest(path: &Path) -> Result<String, String> {
    let file = File::open(path).map_err(|_| tr(DAMAGED))?;
    let mut hasher = Sha256::new();
    let size = std::io::copy(&mut file.take(LIMIT + 1), &mut hasher).map_err(|_| tr(DAMAGED))?;
    if !(1..=LIMIT).contains(&size) {
        return Err(tr(DAMAGED).into());
    }
    Ok(format!("{:x}", hasher.finalize()))
}

fn fingerprint(path: &Path) -> Option<(u128, u64)> {
    let meta = path.metadata().ok()?;
    let time = meta.modified().ok()?.duration_since(UNIX_EPOCH).ok()?;
    Some((time.as_nanos(), meta.len()))
}

fn managed_path(root: &Path, tool: Tool, hash: &str) -> Option<PathBuf> {
    if hash.len() != 64 || !hash.bytes().all(|b| b.is_ascii_hexdigit()) {
        return None;
    }
    let directory = root.join(hash);
    let path = directory.join(tool.filename());
    (fs::symlink_metadata(directory).is_ok_and(|m| m.is_dir()) && file_ok(&path)).then_some(path)
}

impl Repository {
    pub(super) fn new(tool: Tool) -> Self {
        Self {
            tool,
            root: rtools_store::data_dir()
                .join("media-tools")
                .join(tool.name()),
            system: installed::find_on_path(tool.name()),
            bundled: installed::bundled(tool.filename()),
        }
    }

    fn validate_directories(&self) -> Result<(), String> {
        for dir in self.root.ancestors().take(2) {
            match fs::symlink_metadata(dir) {
                Ok(meta) if meta.is_dir() => {}
                Err(e) if e.kind() == std::io::ErrorKind::NotFound => {}
                _ => return Err(tr(SAVE).into()),
            }
        }
        Ok(())
    }

    fn load(&self) -> Result<Record, String> {
        self.validate_directories()?;
        let path = self.root.join("version.json");
        match fs::symlink_metadata(&path) {
            Err(e) if e.kind() == std::io::ErrorKind::NotFound => return Ok(Record::default()),
            Ok(meta) if meta.is_file() && meta.len() <= 16384 => {}
            _ => return Err(tr(SAVE).into()),
        }
        let mut bytes = Vec::new();
        File::open(path)
            .and_then(|f| f.take(16385).read_to_end(&mut bytes))
            .map_err(|_| tr(SAVE))?;
        serde_json::from_slice(&bytes).map_err(|_| tr(SAVE).to_owned())
    }

    fn prepare(&self) -> Result<(), String> {
        self.validate_directories()?;
        fs::create_dir_all(&self.root).map_err(|_| tr(SAVE))?;
        self.validate_directories()
    }

    fn save(&self, record: Record) -> Result<(), String> {
        self.prepare()?;
        let mut temp = tempfile::NamedTempFile::new_in(&self.root).map_err(|_| tr(SAVE))?;
        let bytes = serde_json::to_vec(&record).map_err(|_| tr(SAVE))?;
        if bytes.len() > 16384 {
            return Err(tr(SAVE).into());
        }
        temp.write_all(&bytes)
            .and_then(|_| temp.as_file().sync_all())
            .map_err(|_| tr(SAVE))?;
        temp.persist(self.root.join("version.json"))
            .map_err(|_| tr(SAVE))?;
        Ok(())
    }

    fn describe(&self, state: &Record) -> Catalog {
        let mut result = Catalog::default();
        if let Some(saved) = &state.installed
            && let Some(path) = managed_path(&self.root, self.tool, &saved.sha256)
        {
            result.available.push((Source::Managed, path));
            result.tag = Some(saved.tag.clone());
        }
        for (source, file) in [
            (Source::Bundled, &self.bundled),
            (Source::System, &self.system),
        ] {
            if let Some(path) = file {
                result.available.push((source, path.clone()));
            }
        }
        result.active = state
            .source
            .or_else(|| result.available.first().map(|v| v.0));
        if let Some(path) = result.path(result.active) {
            result.version = if result.active == Some(Source::Managed) {
                state.installed.as_ref().map(|m| m.version.clone())
            } else {
                state
                    .detected
                    .as_ref()
                    .filter(|d| d.path == path && fingerprint(path) == Some((d.stamp, d.size)))
                    .map(|d| d.version.clone())
            };
        }
        result
    }

    pub(super) fn scan(&self) -> Result<Catalog, String> {
        Ok(self.describe(&self.load()?))
    }

    fn checked(&self, state: &Record, choice: Option<Source>) -> Result<PathBuf, String> {
        let inventory = self.describe(state);
        let source = choice.or(inventory.active);
        let missing = if source == Some(Source::Managed) && state.installed.is_some() {
            DAMAGED
        } else {
            MISSING
        };
        let path = inventory.path(source).ok_or_else(|| tr(missing))?;
        if source == Some(Source::Managed) {
            let managed = state.installed.as_ref().ok_or_else(|| tr(MISSING))?;
            if digest(path)? != managed.sha256 {
                return Err(tr(DAMAGED).into());
            }
        }
        Ok(path.into())
    }

    pub(super) fn verify_managed(&self) -> Result<(), String> {
        let state = self.load()?;
        if state.installed.is_some() {
            self.checked(&state, Some(Source::Managed))?;
        }
        Ok(())
    }

    pub(super) fn resolve(&self) -> Result<PathBuf, String> {
        self.checked(&self.load()?, None)
    }

    pub(super) fn detect(&self, source: Option<Source>, progress: &Progress) -> Result<(), String> {
        let mut state = self.load()?;
        let path = self.checked(&state, source)?;
        let version = probe(self.tool, &path, progress)?;
        let (stamp, size) = fingerprint(&path).ok_or_else(|| tr(INVALID))?;
        state.source = source.or(state.source);
        state.detected = Some(Detected {
            path,
            version,
            stamp,
            size,
        });
        self.save(state)
    }

    pub(super) fn install(&self, release: &Release, progress: &Progress) -> Result<(), String> {
        let state = self.load()?;
        self.prepare()?;
        let stage = tempfile::Builder::new()
            .prefix(".install-")
            .tempdir_in(&self.root)
            .map_err(|_| tr(SAVE))?;
        let path = stage.path().join(self.tool.filename());
        release::download(self.tool, release, &path, progress)?;
        if !file_ok(&path) || progress.cancelled() {
            return Err(tr(if progress.cancelled() {
                "已取消"
            } else {
                INVALID
            })
            .into());
        }
        #[cfg(unix)]
        {
            use std::os::unix::fs::PermissionsExt;
            fs::set_permissions(&path, fs::Permissions::from_mode(0o700)).map_err(|_| tr(SAVE))?;
        }
        let sha256 = digest(&path)?;
        let version = probe(self.tool, &path, progress)?;
        let new = Installation {
            tag: release.version.clone(),
            version,
            sha256,
        };
        self.publish(state, stage, new, progress)
    }

    // 只修复清单指向的文件。保留用户修改过的程序和同目录其他内容。
    pub(super) fn repair(&self, stage: &Path, dest: &Path) -> Result<(), String> {
        let mut original = None;
        if let Ok(meta) = fs::symlink_metadata(dest) {
            if !meta.is_file() {
                return Err(tr(DAMAGED).into());
            }
            let backup = tempfile::Builder::new()
                .prefix(".damaged-")
                .tempdir_in(&self.root)
                .map_err(|_| tr(SAVE))?;
            let saved = backup.keep().join(self.tool.filename());
            fs::rename(dest, &saved).map_err(|_| tr(SAVE))?;
            original = Some(saved);
        }
        let temp = tempfile::TempPath::try_from_path(stage.join(self.tool.filename()))
            .map_err(|_| tr(SAVE))?;
        if temp.persist_noclobber(dest).is_err() {
            if let Some(saved) = original
                && matches!(dest.try_exists(), Ok(false))
            {
                let _ = fs::rename(saved, dest);
            }
            return Err(tr(SAVE).into());
        }
        Ok(())
    }

    fn publish(
        &self,
        mut state: Record,
        stage: tempfile::TempDir,
        new: Installation,
        progress: &Progress,
    ) -> Result<(), String> {
        if progress.cancelled() {
            return Err(tr("已取消").into());
        }
        let root = self.root.join(&new.sha256);
        if !root.try_exists().map_err(|_| tr(SAVE))? {
            fs::rename(stage.path(), &root).map_err(|_| tr(SAVE))?;
        } else {
            if !fs::symlink_metadata(&root).is_ok_and(|m| m.is_dir()) {
                return Err(tr(DAMAGED).into());
            }
            let file = root.join(self.tool.filename());
            let valid = file_ok(&file) && digest(&file).is_ok_and(|hash| hash == new.sha256);
            if !valid {
                if state
                    .installed
                    .as_ref()
                    .is_none_or(|old| old.sha256 != new.sha256)
                {
                    return Err(tr(DAMAGED).into());
                }
                self.repair(stage.path(), &file)?;
            }
        }
        let old = state.installed.replace(new);
        state.source = Some(Source::Managed);
        self.save(state)?;
        // 仅清理清单中的旧副本，校验失败、用户添加的文件或仍在运行的工具原样保留。
        if let Some(old) = old
            && self.root.join(&old.sha256) != root
            && let Some(path) = managed_path(&self.root, self.tool, &old.sha256)
            && digest(&path).is_ok_and(|hash| hash == old.sha256)
            && fs::remove_file(path).is_ok()
        {
            let _ = fs::remove_dir(self.root.join(old.sha256));
        }
        Ok(())
    }
}

fn probe(tool: Tool, path: &Path, progress: &Progress) -> Result<String, String> {
    let cwd = tempfile::tempdir().map_err(|_| tr(INVALID))?;
    let mut cmd = Command::new(path);
    cmd.current_dir(cwd.path())
        .env_remove("FFREPORT")
        .env_remove("PYTHONPATH")
        .env("YTDLP_NO_PLUGINS", "1");
    match tool {
        Tool::Ffmpeg => {
            cmd.arg("-version");
        }
        Tool::YtDlp => {
            cmd.args(["--ignore-config", "--no-plugin-dirs", "--version"]);
        }
    }
    let bytes = online::process::run(cmd, &progress.cancel, Duration::from_secs(12), INVALID)?;
    parse(tool, &bytes).ok_or_else(|| tr(INVALID).to_owned())
}

pub(super) fn parse(tool: Tool, bytes: &[u8]) -> Option<String> {
    let first = std::str::from_utf8(bytes).ok()?.lines().next()?.trim();
    let value = match tool {
        Tool::Ffmpeg => first
            .strip_prefix("ffmpeg version ")?
            .split_whitespace()
            .next()?,
        Tool::YtDlp => first,
    };
    (value.len() <= 128
        && value.bytes().any(|b| b.is_ascii_digit())
        && value
            .bytes()
            .all(|b| b.is_ascii_alphanumeric() || b".-_+~".contains(&b)))
    .then(|| value.to_string())
}
