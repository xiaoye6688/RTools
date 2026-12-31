//! 独立安装与原位置更新分开处理，后者必须来自已确认的来源快照。
mod original;
mod packages;
pub(super) use original::Original;
#[cfg(windows)]
pub(super) use packages::refreshed;
mod publish;
#[cfg(test)]
mod tests;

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
    #[serde(default, skip_serializing_if = "Vec::is_empty")]
    retired: Vec<String>,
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

fn executable(path: &Path) -> bool {
    #[cfg(unix)]
    {
        use std::os::unix::fs::PermissionsExt;
        file_ok(path)
            && path
                .symlink_metadata()
                .is_ok_and(|m| m.permissions().mode() & 0o100 != 0)
    }
    #[cfg(not(unix))]
    file_ok(path)
}

fn ensure_active(progress: &Progress) -> Result<(), String> {
    if progress.cancelled() {
        return Err(tr("已取消").into());
    }
    Ok(())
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

fn valid_hash(hash: &str) -> bool {
    hash.len() == 64
        && hash
            .bytes()
            .all(|b| b.is_ascii_hexdigit() && !b.is_ascii_uppercase())
}

fn managed_path(root: &Path, tool: Tool, hash: &str) -> Option<PathBuf> {
    if !valid_hash(hash) {
        return None;
    }
    let directory = root.join(hash);
    let path = directory.join(tool.filename());
    (fs::symlink_metadata(directory).is_ok_and(|m| m.is_dir()) && executable(&path)).then_some(path)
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
        let record: Record = serde_json::from_slice(&bytes).map_err(|_| tr(SAVE))?;
        record.validate_retired()?;
        Ok(record)
    }

    fn prepare(&self) -> Result<(), String> {
        self.validate_directories()?;
        fs::create_dir_all(&self.root).map_err(|_| tr(SAVE))?;
        self.validate_directories()
    }

    fn save(&self, record: &Record, progress: Option<&Progress>) -> Result<(), String> {
        record.validate_retired()?;
        self.prepare()?;
        let mut temp = tempfile::NamedTempFile::new_in(&self.root).map_err(|_| tr(SAVE))?;
        let bytes = serde_json::to_vec(record).map_err(|_| tr(SAVE))?;
        if bytes.len() > 16384 {
            return Err(tr(SAVE).into());
        }
        temp.write_all(&bytes)
            .and_then(|_| temp.as_file().sync_all())
            .map_err(|_| tr(SAVE))?;
        if let Some(progress) = progress {
            ensure_active(progress)?;
        }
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
        let mut state = self.load()?;
        if self.first_access() {
            self.clean_retired(&mut state);
        }
        Ok(self.describe(&state))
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
        self.save(&state, Some(progress))
    }

    pub(super) fn install(&self, release: &Release, progress: &Progress) -> Result<(), String> {
        ensure_active(progress)?;
        let state = self.load()?;
        self.prepare()?;
        let (stage, new) = self.download_to(&self.root, release, progress)?;
        self.publish(state, stage, new, progress)
    }

    // 原位置更新在目标文件旁暂存，避免跨卷重命名。两种安装共用摘要和实际版本校验。
    fn download_to(
        &self,
        directory: &Path,
        release: &Release,
        progress: &Progress,
    ) -> Result<(tempfile::TempDir, Installation), String> {
        let stage = tempfile::Builder::new()
            .prefix(".install-")
            .tempdir_in(directory)
            .map_err(|_| tr(release::SAVE))?;
        let path = stage.path().join(self.tool.filename());
        release::download(self.tool, release, &path, progress)?;
        ensure_active(progress)?;
        if !file_ok(&path) {
            return Err(tr(INVALID).into());
        }
        #[cfg(unix)]
        {
            use std::os::unix::fs::PermissionsExt;
            fs::set_permissions(&path, fs::Permissions::from_mode(0o700)).map_err(|_| tr(SAVE))?;
        }
        let sha256 = digest(&path)?;
        ensure_active(progress)?;
        let version = probe(self.tool, &path, progress)?;
        let new = Installation {
            tag: release.version.clone(),
            version,
            sha256,
        };
        Ok((stage, new))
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
