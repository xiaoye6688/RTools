//! 本地插件清单。这里只解析能力，授权和文件选择由宿主负责。
use crate::tools::Dependency;
use rtools_i18n::tr;
use serde::Deserialize;
use std::path::{Path, PathBuf};

#[derive(Clone, Copy, Debug, Default, PartialEq, Eq, Deserialize)]
#[serde(rename_all = "lowercase")]
pub enum Kind {
    #[default]
    Js,
    Webview,
    Node,
    Typescript,
    Rust,
}

impl Kind {
    /// 对应本机执行器的名称。返回 Some 的运行器没有系统访问隔离。
    pub fn program(self) -> Option<&'static str> {
        match self {
            Self::Node => Some("node"),
            Self::Typescript => Some("typescript"),
            Self::Rust => Some("rust"),
            _ => None,
        }
    }

    pub(crate) fn extensions(self) -> &'static [&'static str] {
        match self {
            Self::Js => &["js"],
            Self::Webview => &["html", "htm"],
            Self::Node => &["js", "mjs", "cjs"],
            Self::Typescript => &["ts", "mts", "cts"],
            Self::Rust => &["rs"],
        }
    }
}

#[derive(Default, Deserialize)]
#[serde(default)]
struct Window {
    width: Option<u32>,
    height: Option<u32>,
}

#[derive(Default, Deserialize)]
#[serde(default)]
struct Options {
    #[serde(rename = "type")]
    kind: Kind,
    #[serde(rename = "fileTypes")]
    file_types: Vec<String>,
    commands: Vec<String>,
    origins: Vec<String>,
    window: Window,
    tools: Vec<Dependency>,
}

#[derive(Clone, Debug, Default, PartialEq, Eq)]
pub struct Extension {
    pub kind: Kind,
    pub entry: String,
    pub file_types: Vec<String>,
    pub commands: Vec<String>,
    pub origins: Vec<String>,
    pub size: (u32, u32),
    pub files: bool,
    pub file_paths: bool,
    pub screenshot: bool,
    pub tools: Vec<Dependency>,
}

impl Extension {
    pub(super) fn parse(
        raw: serde_json::Value,
        entry: &str,
        permissions: &[String],
    ) -> Result<Self, String> {
        let options: Options =
            serde_json::from_value(raw).map_err(|_| tr("插件运行方式或权限配置无效").to_owned())?;
        let ext = Path::new(entry)
            .extension()
            .and_then(|e| e.to_str())
            .unwrap_or("");
        if !options.kind.extensions().contains(&ext) {
            return Err(tr("入口文件与运行方式不匹配").into());
        }
        let has = |name: &str| permissions.iter().any(|p| p == name);
        if options.kind.program().is_some() != has("native") {
            return Err(tr("仅本机程序需要声明 native 权限").into());
        }
        if !options.file_types.is_empty() && !has("files.read") {
            return Err(tr("关联文件类型需要声明 files.read 权限").into());
        }
        if has("files.path") && !(has("native") && has("files.read")) {
            return Err(tr("传递文件路径需要本机程序同时声明 files.read 和 native").into());
        }
        if !options.origins.is_empty() && !has("network") {
            return Err(tr("联网需要声明 network 权限").into());
        }
        let tools = dependencies(options.tools, options.kind)?;
        let mut origins = Vec::new();
        for origin in &options.origins {
            let url = url::Url::parse(origin).map_err(|_| tr("无效的联网地址"))?;
            let normalized = url.origin().ascii_serialization();
            if url.scheme() != "https"
                || origin.len() > 256
                || origins.len() >= 8
                || origin != &normalized
                || origin.contains('*')
            {
                return Err(tr("只支持明确的 HTTPS 来源，例如 https://example.org").into());
            }
            origins.push(normalized);
        }
        let mut file_types = Vec::new();
        for ext in options.file_types {
            let value = ext.strip_prefix('.').unwrap_or(&ext).to_ascii_lowercase();
            if value.is_empty()
                || value.len() > 24
                || file_types.len() >= 64
                || !value
                    .bytes()
                    .all(|b| b.is_ascii_alphanumeric() || matches!(b, b'-' | b'_'))
            {
                return Err(tr("文件扩展名无效").into());
            }
            if !file_types.contains(&value) {
                file_types.push(value);
            }
        }
        if options.commands.len() > 32
            || options.commands.iter().any(|c| {
                c.trim().is_empty()
                    || c.trim() != c
                    || c.chars().count() > 80
                    || c.chars().any(char::is_control)
            })
        {
            return Err(tr("插件命令无效").into());
        }
        Ok(Self {
            kind: options.kind,
            entry: entry.strip_prefix("./").unwrap_or(entry).to_owned(),
            commands: options.commands,
            size: (
                options.window.width.unwrap_or(880).clamp(320, 2560),
                options.window.height.unwrap_or(620).clamp(240, 1600),
            ),
            files: has("files.read"),
            file_paths: has("files.path"),
            screenshot: has("screenshot"),
            origins,
            file_types,
            tools,
        })
    }

    /// 运行前重新核对磁盘上的插件标识及能力，拒绝使用旧授权运行已变更的清单。
    pub fn verify(&self, dir: &Path, id: &str) -> Result<(), String> {
        let (current, profile) = super::package::profile(dir)?;
        if id != current || *self != profile {
            return Err(tr("插件入口或权限已变化，请刷新后重新确认").into());
        }
        Ok(())
    }

    /// 检查多选中的每个扩展名，不读取文件或执行脚本。
    pub fn matches_files(&self, paths: &[PathBuf]) -> bool {
        self.files
            && !paths.is_empty()
            && paths.len() <= 64
            && paths.iter().all(|path| {
                path.extension()
                    .and_then(|v| v.to_str())
                    .is_some_and(|ext| self.file_types.iter().any(|t| t.eq_ignore_ascii_case(ext)))
            })
    }

    /// 需要用户额外授权的本地功能不能由市场包隐式启用。
    pub fn local_only(&self) -> bool {
        self.kind != Kind::Js || self.files || self.screenshot || !self.origins.is_empty()
    }
}

fn dependencies(deps: Vec<Dependency>, kind: Kind) -> Result<Vec<Dependency>, String> {
    if deps.len() > 12 || (!deps.is_empty() && kind.program().is_none()) {
        return Err(tr("仅本机程序可以声明依赖工具，最多 12 项").into());
    }
    let mut names = std::collections::HashSet::new();
    let mut tools = Vec::new();
    for dep in deps {
        dep.validate()?;
        if dep.applicable() {
            if !names.insert(dep.name.to_ascii_lowercase()) {
                return Err(tr("依赖工具重名").into());
            }
            tools.push(dep);
        }
    }
    Ok(tools)
}

#[cfg(test)]
mod tests;
