//! 自动查询跨重启复用公开元数据。缓存命中时仍按当前应用版本、系统和架构重新校验。

use super::{Failure, Metadata, Release, fetch, resolve};
use serde::{Deserialize, Serialize};
use std::{
    env::consts,
    fs::{self, File},
    io::{self, Read, Write},
    path::Path,
    time::Duration,
};

const INTERVAL: u64 = 12 * 3600;
pub(crate) const RETRY: u64 = 2 * 3600;
const MAX_BYTES: u64 = 1024 * 1024;
const CACHE: &str = "github-release.json";

#[derive(Clone)]
pub(crate) struct Report {
    pub(crate) available: Option<Release>,
    pub(crate) warning: Option<String>,
    pub(crate) next: Duration,
}

#[derive(Default, Deserialize, Serialize)]
struct Snapshot {
    checked_at: u64,
    metadata: Option<Metadata>,
    failed_at: Option<u64>,
    limited_until: u64,
}

impl Snapshot {
    fn load(dir: &Path) -> Option<Self> {
        let mut bytes = Vec::new();
        File::open(dir.join(CACHE))
            .ok()?
            .take(MAX_BYTES + 1)
            .read_to_end(&mut bytes)
            .ok()?;
        if bytes.len() as u64 > MAX_BYTES {
            return None;
        }
        serde_json::from_slice(&bytes).ok()
    }

    fn save(&self, dir: &Path) -> io::Result<()> {
        fs::create_dir_all(dir)?;
        let mut tmp = tempfile::NamedTempFile::new_in(dir)?;
        tmp.write_all(&serde_json::to_vec(self)?)?;
        tmp.persist(dir.join(CACHE))?;
        Ok(())
    }

    fn recent(&self, now: u64, current: &str) -> Option<Report> {
        let age = now.checked_sub(self.checked_at)?;
        if age >= INTERVAL {
            return None;
        }
        let metadata = self.metadata.as_ref()?;
        // 0.1.3 的缓存没有保存摘要。升级后重新取一次，不能据此直接下载安装包。
        if !metadata.assets.is_empty() && metadata.assets.iter().all(|a| a.digest.is_none()) {
            return None;
        }
        let available = resolve(metadata, current, consts::OS, consts::ARCH).ok()?;
        Some(Report {
            available,
            warning: None,
            next: Duration::from_secs(INTERVAL - age),
        })
    }

    fn retry(&self, now: u64, current: &str, reason: &str, delay: u64) -> Report {
        Report {
            available: self.recent(now, current).and_then(|r| r.available),
            warning: Some(reason.into()),
            next: Duration::from_secs(delay),
        }
    }

    fn cached(&self, now: u64, manual: bool, current: &str) -> Option<Report> {
        let limited = self.limited_until.saturating_sub(now);
        // 手动刷新可以绕过一般缓存，但仍须遵守 GitHub 的限流时间。
        if (1..=86400).contains(&limited) {
            return Some(self.retry(now, current, "GitHub 暂时限制访问，请稍后再试", limited));
        }
        if manual || self.limited_until != 0 {
            return None;
        }
        if let Some(age) = self.failed_at.and_then(|t| now.checked_sub(t)) {
            return (age < RETRY)
                .then(|| self.retry(now, current, "上次检查失败，稍后将自动重试", RETRY - age));
        }
        self.recent(now, current)
    }
}

/// 在工作线程读取或刷新独立缓存。缓存目录只读时仍然返回本次查询的结果。
pub(crate) fn check(manual: bool) -> Report {
    let now = super::now();
    query(
        &rtools_store::data_dir(),
        now,
        manual,
        env!("CARGO_PKG_VERSION"),
        || fetch(now),
    )
}

fn query(
    dir: &Path,
    now: u64,
    manual: bool,
    current: &str,
    request: impl FnOnce() -> Result<Metadata, Failure>,
) -> Report {
    let mut snapshot = Snapshot::load(dir).unwrap_or_default();
    if let Some(report) = snapshot.cached(now, manual, current) {
        return report;
    }
    let outcome = request().and_then(|metadata| {
        let release = resolve(&metadata, current, consts::OS, consts::ARCH)?;
        Ok((metadata, release))
    });
    let report = match outcome {
        Ok((metadata, available)) => {
            snapshot = Snapshot {
                checked_at: now,
                metadata: Some(metadata),
                ..Default::default()
            };
            Report {
                available,
                warning: None,
                next: Duration::from_secs(INTERVAL),
            }
        }
        Err(error) => {
            snapshot.failed_at = (error.cooldown == 0).then_some(now);
            snapshot.limited_until = if error.cooldown == 0 {
                0
            } else {
                now.saturating_add(error.cooldown)
            };
            let delay = if error.cooldown == 0 {
                RETRY
            } else {
                error.cooldown
            };
            snapshot.retry(now, current, error.reason, delay)
        }
    };
    let _ = snapshot.save(dir);
    report
}

#[cfg(test)]
mod tests;
