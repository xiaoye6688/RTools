//! 自动查询跨重启复用公开元数据。缓存命中时仍按当前应用版本、系统和架构重新校验。

use super::{
    Failure, Metadata, Release,
    github::{self, Cooldowns},
    resolve,
};
use serde::{Deserialize, Serialize};
use std::{
    env::consts,
    fs::{self, File},
    io::{self, Read, Write},
    path::Path,
    time::Duration,
};

const INTERVAL: u64 = 12 * 3600;
// 到期仍要联网刷新。仅当刷新失败时，才使用一周内已经核验的新版信息。
pub(crate) const FALLBACK_AGE: u64 = 7 * 24 * 3600;
pub(crate) const RETRY: u64 = 2 * 3600;
const MAX_BYTES: u64 = 1024 * 1024;
const CACHE: &str = "github-release.json";

#[derive(Clone)]
pub(crate) struct Report {
    /// 原始成功检查时间。磁盘命中、离线回退和限流均不能刷新这个时间。
    pub(crate) checked_at: u64,
    pub(crate) available: Option<Release>,
    pub(crate) warning: Option<Failure>,
    pub(crate) next: Duration,
}

#[derive(Default, Deserialize, Serialize)]
struct Snapshot {
    checked_at: u64,
    metadata: Option<Metadata>,
    failed_at: Option<u64>,
    limited_until: u64,
    #[serde(default)]
    sources: Option<Cooldowns>,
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

    fn validated(&self, now: u64, current: &str, max_age: u64) -> Option<Option<Release>> {
        let age = now.checked_sub(self.checked_at)?;
        if age >= max_age {
            return None;
        }
        let metadata = self.metadata.as_ref()?;
        // 0.1.3 的缓存没有保存摘要。升级后重新取一次，不能据此直接下载安装包。
        if !metadata.assets.is_empty() && metadata.assets.iter().all(|a| a.digest.is_none()) {
            return None;
        }
        resolve(metadata, current, consts::OS, consts::ARCH).ok()
    }

    fn retry(&self, now: u64, current: &str, error: Failure) -> Report {
        let until = match error {
            Failure::RetryAt(until) => until,
            Failure::Error(_) => self.failed_at.unwrap_or(now).saturating_add(RETRY),
        };
        Report {
            checked_at: self.checked_at,
            available: self.validated(now, current, FALLBACK_AGE).flatten(),
            warning: Some(error),
            next: Duration::from_secs(until.saturating_sub(now)),
        }
    }

    fn failed(&mut self, now: u64, current: &str, mut error: Failure) -> Report {
        if let Failure::RetryAt(until) = &mut error {
            // 连续限流时加倍等待，客户端追加的等待不超过正常检查间隔。
            if self.limited_until != 0 && now.saturating_sub(self.limited_until) < INTERVAL {
                let previous = self
                    .limited_until
                    .saturating_sub(self.failed_at.unwrap_or(now));
                let backoff = previous.saturating_mul(2).min(INTERVAL);
                *until = (*until).max(now.saturating_add(backoff));
            }
            self.limited_until = *until;
        } else {
            self.limited_until = 0;
        }
        self.failed_at = Some(now);
        self.retry(now, current, error)
    }

    fn cached(&self, now: u64, manual: bool, current: &str) -> Option<Report> {
        // 旧版只访问 REST。上次失败时必须试用新通道，不能把更早的成功当成本次结果。
        if self.sources.is_none() && (self.limited_until != 0 || self.failed_at.is_some()) {
            return None;
        }
        // 手动刷新可以绕过一般缓存，但仍须遵守 GitHub 的限流时间。
        if self.limited_until > now && self.limited_until <= super::MAX_DEADLINE {
            return Some(self.retry(now, current, Failure::RetryAt(self.limited_until)));
        }
        if manual || self.limited_until != 0 {
            return None;
        }
        if let Some(age) = self.failed_at.and_then(|t| now.checked_sub(t)) {
            return (age < RETRY)
                .then(|| self.retry(now, current, "上次检查失败，稍后将自动重试".into()));
        }
        Some(Report {
            checked_at: self.checked_at,
            available: self.validated(now, current, INTERVAL)?,
            warning: None,
            next: Duration::from_secs(INTERVAL - (now - self.checked_at)),
        })
    }
}

/// 在工作线程读取或刷新独立缓存。缓存目录只读时仍然返回本次查询的结果。
pub(crate) fn check(manual: bool) -> Report {
    let current = env!("CARGO_PKG_VERSION");
    query(
        &rtools_store::data_dir(),
        super::now(),
        manual,
        current,
        |limits| github::fetch(current, consts::OS, consts::ARCH, limits),
    )
}

fn query(
    dir: &Path,
    now: u64,
    manual: bool,
    current: &str,
    request: impl FnOnce(&mut Cooldowns) -> Result<Metadata, Failure>,
) -> Report {
    let mut snapshot = Snapshot::load(dir).unwrap_or_default();
    if let Some(report) = snapshot.cached(now, manual, current) {
        return report;
    }
    let limits = snapshot.sources.get_or_insert_with(|| Cooldowns {
        api: std::mem::take(&mut snapshot.limited_until),
        web: 0,
    });
    let outcome = request(limits).and_then(|metadata| {
        let release = resolve(&metadata, current, consts::OS, consts::ARCH)?;
        Ok((metadata, release))
    });
    let report = match outcome {
        Ok((metadata, available)) => {
            snapshot = Snapshot {
                checked_at: now,
                metadata: Some(metadata),
                sources: snapshot.sources,
                ..Default::default()
            };
            Report {
                checked_at: now,
                available,
                warning: None,
                next: Duration::from_secs(INTERVAL),
            }
        }
        Err(error) => snapshot.failed(now, current, error),
    };
    let _ = snapshot.save(dir);
    report
}

#[cfg(test)]
mod tests;
