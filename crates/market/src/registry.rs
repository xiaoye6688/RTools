//! 自营目录协议。来源和下载路径由客户端固定，清单无法改写。
use crate::{DOWNLOAD_LIMIT, Listing, Package, archive, managed::Receipt};
use serde::Deserialize;
use std::collections::HashSet;

pub(super) const SITE: &str = "https://raw.githubusercontent.com/xiaoye6688/RTools/marketplace";
const INVALID: &str = "RTools 插件目录格式无效，请稍后刷新";

#[derive(Debug, Clone, Copy, Default, PartialEq, Eq)]
pub enum Source {
    #[default]
    RTools,
    ZTools,
}

impl Source {
    pub fn label(self) -> &'static str {
        match self {
            Self::RTools => "RTools",
            Self::ZTools => "ZTools",
        }
    }
}

#[derive(Debug, Clone, Copy, PartialEq, Eq, Deserialize)]
#[serde(rename_all = "lowercase")]
pub enum Runtime {
    Js,
    Wasm,
}

impl Runtime {
    pub fn label(self) -> &'static str {
        match self {
            Self::Js => "JS",
            Self::Wasm => "WASM",
        }
    }
}

/// 市场仅接受稳定版本，按三段数值比较，拒绝多余前导零和溢出。
pub fn version(s: &str) -> Option<[u32; 3]> {
    let mut parts = s.split('.');
    let mut numbers = [0; 3];
    for n in &mut numbers {
        let value = parts.next()?;
        if value.len() > 1 && value.starts_with('0') || !value.bytes().all(|b| b.is_ascii_digit()) {
            return None;
        }
        *n = value.parse().ok()?;
    }
    parts.next().is_none().then_some(numbers)
}

pub(crate) fn valid_id(id: &str) -> bool {
    archive::safe_component(id)
        && id.len() <= 64
        && id
            .bytes()
            .all(|c| c.is_ascii_lowercase() || c.is_ascii_digit() || b"-_".contains(&c))
}

#[derive(Deserialize)]
#[serde(deny_unknown_fields)]
struct Index {
    schema: u32,
    plugins: Vec<Record>,
}

#[derive(Deserialize)]
#[serde(deny_unknown_fields)]
struct Record {
    id: String,
    name: String,
    author: String,
    category: String,
    description: String,
    changelog: String,
    version: String,
    runtime: Runtime,
    permissions: Vec<String>,
    featured: bool,
    entry: String,
    size: u64,
    sha256: String,
}

fn valid_label(value: &str, limit: usize) -> bool {
    !value.trim().is_empty()
        && value.chars().count() <= limit
        && !value.chars().any(char::is_control)
}

impl Record {
    fn listing(self, bundled: bool) -> Result<Listing, String> {
        if !valid_id(&self.id)
            || version(&self.version).is_none()
            || !valid_label(&self.name, 64)
            || !valid_label(&self.author, 64)
            || !valid_label(&self.category, 24)
            || !valid_label(&self.description, 256)
            || !valid_label(&self.changelog, 512)
            || !(1..=DOWNLOAD_LIMIT).contains(&self.size)
            || self.sha256.len() != 64
            || !self.sha256.bytes().all(|b| b.is_ascii_hexdigit())
            || !archive::safe_path(&self.entry)
        {
            return Err(INVALID.into());
        }
        let supported = match self.runtime {
            Runtime::Js => {
                self.entry.ends_with(".js")
                    && (self.permissions.is_empty() || self.permissions == ["clipboard"])
            }
            Runtime::Wasm => self.entry == "plugin.wasm" && self.permissions.is_empty(),
        };
        let package = if supported {
            Ok(Package {
                bundled,
                url: format!("{SITE}/packages/{}/{}.zip", self.id, self.version),
                size: self.size,
                sha256: self.sha256.to_ascii_lowercase(),
                entry: self.entry,
            })
        } else {
            Err("当前版本不支持此插件的权限或入口".into())
        };
        Ok(Listing {
            source: Source::RTools,
            runtime: self.runtime,
            id: self.id,
            name: self.name,
            author: self.author,
            description: self.description,
            version: self.version,
            permissions: self.permissions,
            category: self.category,
            changelog: self.changelog,
            featured: self.featured,
            package,
        })
    }
}

pub(super) fn parse(bytes: &[u8], bundled: bool) -> Result<Vec<Listing>, String> {
    let index: Index = serde_json::from_slice(bytes).map_err(|_| INVALID)?;
    if index.schema != 1 || index.plugins.len() > 4096 {
        return Err(INVALID.into());
    }
    let mut ids = HashSet::new();
    index
        .plugins
        .into_iter()
        .map(|item| {
            if !ids.insert(item.id.clone()) {
                return Err("RTools 目录中有重复的插件标识".into());
            }
            item.listing(bundled)
        })
        .collect()
}

impl Listing {
    /// 只有同一市场、同一插件、同一运行时的较新在线版本可以升级。
    pub fn updates(&self, old: &Receipt) -> bool {
        self.source == Source::RTools
            && self.id == old.id
            && self.runtime == old.runtime
            && self.package.as_ref().is_ok_and(|p| !p.bundled)
            && version(&self.version) > version(&old.version)
    }

    pub fn requests_more(&self, old: &Receipt) -> bool {
        self.permissions
            .iter()
            .any(|p| !old.permissions.contains(p))
    }
}

#[derive(Deserialize)]
#[serde(deny_unknown_fields)]
struct Script {
    id: String,
    name: String,
    description: String,
    entry: String,
    version: String,
    permissions: Vec<String>,
}

#[derive(Deserialize)]
#[serde(deny_unknown_fields)]
struct Module {
    abi: u32,
    id: String,
    name: String,
    description: String,
}

pub(super) fn verify_manifest(
    bytes: &[u8],
    item: &Listing,
    package: &Package,
) -> Result<(), String> {
    let matches = match item.runtime {
        Runtime::Js => serde_json::from_slice::<Script>(bytes).is_ok_and(|m| {
            m.id == item.id
                && m.name == item.name
                && m.description == item.description
                && m.entry == package.entry
                && m.version == item.version
                && m.permissions == item.permissions
        }),
        Runtime::Wasm => serde_json::from_slice::<Module>(bytes).is_ok_and(|m| {
            m.id == item.id
                && m.name == item.name
                && m.description == item.description
                && m.abi == 1
        }),
    };
    if !matches {
        return Err("安装包清单与 RTools 审核的条目不匹配".into());
    }
    Ok(())
}
