//! 浏览可回退到随安装程序分发的只读快照。后台更新必须在线复查，永不降级。
use crate::{
    CATALOG_LIMIT, Listing, archive, get,
    managed::{self, Receipt},
    registry, verify_bytes,
};
use rtools_i18n::tr;
use std::path::{Path, PathBuf};

const SEED: &[u8] = include_bytes!("../seed/catalog.json");

/// 仅检查 RTools 在线目录，不下载包，不上传本机插件清单。
pub fn check_updates() -> Result<Vec<Listing>, String> {
    parse_catalog(&index(get)?)
}

/// 解析 RTools 发布工具生成的目录，只检查格式。安装时仍须从固定来源再验证。
pub fn parse_catalog(bytes: &[u8]) -> Result<Vec<Listing>, String> {
    if bytes.len() as u64 > CATALOG_LIMIT {
        return Err(tr("插件市场目录过大").into());
    }
    registry::parse(bytes, false)
}

fn index(mut fetch: impl FnMut(&str, u64) -> Result<Vec<u8>, String>) -> Result<Vec<u8>, String> {
    fetch(&format!("{}/catalog.json", registry::SITE), CATALOG_LIMIT)
}

/// 随应用版本固定的三个示例。公开投稿不会自动进入桌面程序。
pub fn bundled() -> Result<Vec<Listing>, String> {
    registry::parse(SEED, true)
}

fn builtin_package(id: &str) -> Result<&'static [u8], String> {
    match id {
        "tag-dedupe" => Ok(include_bytes!("../seed/tag-dedupe.zip")),
        "text-stats" => Ok(include_bytes!("../seed/text-stats.zip")),
        "ascii-uppercase" => Ok(include_bytes!("../seed/ascii-uppercase.zip")),
        _ => Err(tr("无对应的随附插件").into()),
    }
}

/// 返回目录与是否使用内置版本。服务端成功返回的空目录或无效数据不会被替换。
pub fn browse() -> Result<(Vec<Listing>, bool), String> {
    match index(get) {
        Ok(bytes) => parse_catalog(&bytes).map(|items| (items, false)),
        Err(_) => bundled().map(|items| (items, true)),
    }
}

#[derive(Clone, Copy, PartialEq, Eq)]
pub enum UpdateMode {
    Automatic,
    Confirmed,
}

/// 更新指定版本。自动更新拒绝停用、增加权限、缺少旧版本或内容被改动的插件。
pub fn update(
    item: &Listing,
    root: &Path,
    previous: &Receipt,
    mode: UpdateMode,
) -> Result<PathBuf, String> {
    apply_with(item, root, Some((previous, mode)), get)
}

/// 用户确认插件及权限后调用。成功返回新插件目录，拒绝覆盖同名目录。
pub fn install(item: &Listing, root: &Path) -> Result<PathBuf, String> {
    apply_with(item, root, None, get)
}

fn ensure_enabled(root: &Path, id: &str) -> Result<(), String> {
    match root
        .join(id)
        .join(managed::MARKER)
        .join("disabled")
        .symlink_metadata()
    {
        Err(e) if e.kind() == std::io::ErrorKind::NotFound => Ok(()),
        _ => Err(tr("插件已停用或状态异常，已跳过自动更新").into()),
    }
}

fn apply_with(
    item: &Listing,
    root: &Path,
    update: Option<(&Receipt, UpdateMode)>,
    mut fetch: impl FnMut(&str, u64) -> Result<Vec<u8>, String>,
) -> Result<PathBuf, String> {
    if !registry::valid_id(&item.id) {
        return Err(tr("插件标识无效").into());
    }
    let package = item.checked_package()?;
    let automatic = matches!(update, Some((_, UpdateMode::Automatic)));
    if let Some((old, _)) = update {
        if !item.updates(old) {
            return Err(tr("更新要求同一插件的较新在线版本").into());
        }
        if automatic {
            if item.requests_more(old) {
                return Err(tr("新增权限需要手动确认").into());
            }
            ensure_enabled(root, &item.id)?;
        }
    }
    // 用户看到的元数据和安装时的条目必须完全相同，防止审批之后换包。
    let current = if package.bundled {
        bundled()?
    } else {
        parse_catalog(&index(&mut fetch)?)?
    };
    if !current.contains(item) {
        return Err(tr("插件已变更或下架，请刷新并重新确认").into());
    }
    let bytes = if package.bundled {
        builtin_package(&item.id)?.to_vec()
    } else {
        fetch(&package.url, package.size)?
    };
    verify_bytes(package, &bytes)?;
    let files = archive::unpack(&bytes, item, package)?;
    if automatic {
        ensure_enabled(root, &item.id)?;
    }
    managed::commit(root, item, files, update.map(|(old, _)| old))
}

#[cfg(test)]
mod tests;
