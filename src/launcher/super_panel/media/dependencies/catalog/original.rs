//! 只允许更新当前解析出的程序。预览和提交都重新识别来源，不信任配置中的路径。
mod replace;
#[cfg(test)]
mod tests;

use super::{
    Catalog, Detected, INVALID, Progress, Release, Repository, Source, Tool, digest, ensure_active,
    fingerprint,
    packages::{self, Package, Routing},
    probe,
};
use rtools_i18n::{tr, trf};
use std::path::{Path, PathBuf};

const CHANGED: &str = "原文件或来源已变化，请重新检查更新";
const BLOCKED: &str = "无法安全更新此位置，请使用原安装渠道或下载独立版";
const NOT_NEWER: &str = "未找到更高版本，已保留原文件";
const RECHECK: &str = "请重启 RTools 后重新检测原安装版本";

#[derive(Clone)]
pub(in crate::launcher::super_panel::media::dependencies) struct Original {
    source: Source,
    pub(in crate::launcher::super_panel::media::dependencies) path: PathBuf,
    pub(in crate::launcher::super_panel::media::dependencies) version: String,
    package: Option<Package>,
    canonical: PathBuf,
    sha256: String,
}

impl Original {
    pub(in crate::launcher::super_panel::media::dependencies) fn channel(
        &self,
    ) -> Option<&'static str> {
        self.package.as_ref().map(Package::name)
    }

    fn verify(&self, repo: &Repository) -> Result<(), String> {
        let (source, path) = repo.active_original()?;
        if source != self.source
            || path != self.path
            || path.canonicalize().ok().as_ref() != Some(&self.canonical)
            || classify(repo, &path)? != self.package
            || digest(&path)? != self.sha256
        {
            return Err(tr(CHANGED).into());
        }
        Ok(())
    }

    pub(in crate::launcher::super_panel::media::dependencies) fn sample(tool: Tool) -> Self {
        let path = PathBuf::from("Tools").join(tool.filename());
        Self {
            source: Source::System,
            canonical: path.clone(),
            path,
            version: "7.1.1".into(),
            package: None,
            sha256: String::new(),
        }
    }
}

fn classify(repo: &Repository, path: &Path) -> Result<Option<Package>, String> {
    let canonical = path.canonicalize().map_err(|_| tr(BLOCKED))?;
    if !super::installed::local(path)
        || !super::installed::local(&canonical)
        || path.file_name() != Some(repo.tool.filename().as_ref())
        || repo
            .root
            .canonicalize()
            .is_ok_and(|root| canonical.starts_with(root))
    {
        return Err(tr(BLOCKED).into());
    }
    match packages::route(repo.tool, path) {
        Routing::Managed(package) if repo.system.as_deref() == Some(path) => Ok(Some(package)),
        Routing::Direct if replace::eligible(path) => Ok(None),
        _ => Err(tr(BLOCKED).into()),
    }
}

impl Repository {
    fn active_original(&self) -> Result<(Source, PathBuf), String> {
        let state = self.load()?;
        let info = self.describe(&state);
        let Some(source @ (Source::Bundled | Source::System)) = info.active else {
            return Err(tr(CHANGED).into());
        };
        let path = info.path(Some(source)).ok_or_else(|| tr(CHANGED))?;
        Ok((source, path.to_owned()))
    }

    pub(in crate::launcher::super_panel::media::dependencies) fn review(
        &self,
        displayed: &Catalog,
        progress: &Progress,
    ) -> Result<Original, String> {
        let (source, path) = self.active_original()?;
        if displayed.active != Some(source) || displayed.path(Some(source)) != Some(&path) {
            return Err(tr(CHANGED).into());
        }
        let package = classify(self, &path)?;
        let canonical = path.canonicalize().map_err(|_| tr(BLOCKED))?;
        let sha256 = digest(&path)?;
        ensure_active(progress)?;
        let version = probe(self.tool, &path, progress)?;
        if package.is_none() && numeric(&version).is_none() {
            return Err(tr(BLOCKED).into());
        }
        Ok(Original {
            source,
            path,
            canonical,
            sha256,
            version,
            package,
        })
    }

    pub(in crate::launcher::super_panel::media::dependencies) fn update_original(
        &mut self,
        plan: &Original,
        release: &Release,
        progress: &Progress,
    ) -> Result<String, String> {
        ensure_active(progress)?;
        plan.verify(self)?;
        if let Some(package) = &plan.package {
            // 只让原包管理器修改其安装。失败绝不降级为直接覆盖。
            package.update()?;
            let current = package.target().ok_or_else(|| tr(RECHECK))?;
            self.system = Some(current.clone());
            let result = self.detect(Some(Source::System), &Progress::default());
            if result.is_err() {
                return Err(tr(RECHECK).into());
            }
            let current = self.scan()?.version.ok_or_else(|| tr(RECHECK))?;
            return Ok(if current == plan.version {
                tr("原安装渠道未提供更新").to_owned()
            } else {
                trf!("原安装已更新至 {}", current)
            });
        }

        let dir = plan.path.parent().ok_or_else(|| tr(BLOCKED))?;
        let (stage, new) = self.download_to(dir, release, progress)?;
        let downloaded = stage.path().join(self.tool.filename());
        // 发布标签不等于可执行文件版本，尤其是 macOS 的 FFmpeg 静态构建。
        let newer = numeric(&new.version)
            .zip(numeric(&plan.version))
            .is_some_and(|(next, old)| next > old);
        if !newer {
            return Err(tr(NOT_NEWER).into());
        }
        let mut state = self.load()?;
        let backup = replace::commit(self, plan, &downloaded, &new.sha256, progress, || {
            let (stamp, size) = fingerprint(&plan.path).ok_or_else(|| tr(INVALID))?;
            state.source = Some(plan.source);
            state.detected = Some(Detected {
                path: plan.path.clone(),
                version: new.version.clone(),
                stamp,
                size,
            });
            self.save(&state, None)
        })?;
        Ok(trf!("已更新原文件，备份位于 {}", backup.display()))
    }
}

fn numeric(version: &str) -> Option<[u32; 4]> {
    let core = version
        .trim_start_matches('v')
        .split(['-', '+', '_'])
        .next()?;
    let mut result = [0; 4];
    for (index, part) in core.split('.').enumerate() {
        *result.get_mut(index)? = part.parse().ok()?;
    }
    Some(result)
}
