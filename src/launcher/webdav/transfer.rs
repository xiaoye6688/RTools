//! 手动导入或导出可携带的偏好。文件选择、读取和暂存均在工作线程进行。
use super::{
    Direction, Outcome, Preferences, Preview, Remote, STALE, Snapshot, snapshot::MAX_BYTES,
};
use rtools_i18n::{tr, trf};
use rtools_store::Settings;
use std::{
    fs,
    io::{ErrorKind, Read, Write},
    path::{Path, PathBuf},
    sync::Arc,
};
use tempfile::NamedTempFile;

const READ: &str = "无法读取配置文件，请选择不超过 16 KiB 的本地 JSON 文件";
const SAVE: &str = "导出失败，请检查保存位置和写入权限";
const KEEP: &str = "无法替换该文件，已保留原文件，请更换文件名";

fn file_name(path: &Path) -> String {
    let name = path.file_name().unwrap_or_default().to_string_lossy();
    crate::launcher::views::shorten(&name, 58)
}

fn read(path: &Path) -> Result<Vec<u8>, String> {
    let mut data = Vec::new();
    rtools_utilities::open_selected_file(path)?
        .take(MAX_BYTES + 1)
        .read_to_end(&mut data)
        .map_err(|_| tr(READ))?;
    if data.len() as u64 > MAX_BYTES {
        return Err(tr(READ).into());
    }
    Ok(data)
}

pub(super) fn import(path: Option<PathBuf>, before: Preferences) -> Result<Outcome, String> {
    let Some(path) = path else {
        return Ok(Outcome::Cancelled);
    };
    let file = Remote {
        snapshot: Snapshot::decode(&read(&path)?)?,
        etag: None,
    };
    // 确认时直接使用这次预览的快照，防止文件被更换后导入未经预览的内容。
    let mut result = Preview::prepare(Direction::Import, before, Some(file))?;
    if let Outcome::Preview(preview) = &mut result {
        preview.file_name = Some(file_name(&path));
    }
    Ok(result)
}

#[derive(Clone)]
pub(super) struct PendingExport(Arc<Export>);

struct Export {
    before: Preferences,
    temp: NamedTempFile,
    path: PathBuf,
    previous: Option<Vec<u8>>,
}

// 即使用户在系统面板中确认了覆盖，也不能把其他 JSON、损坏文件或备份直接替换掉。
fn existing(path: &Path) -> Result<Option<Vec<u8>>, String> {
    if path
        .file_name()
        .is_some_and(|name| name.eq_ignore_ascii_case(super::local::BACKUP))
    {
        return Err(tr(KEEP).into());
    }
    match fs::symlink_metadata(path) {
        Err(error) if error.kind() == ErrorKind::NotFound => Ok(None),
        Ok(meta) if meta.is_file() => {
            let data = read(path).map_err(|_| tr(KEEP))?;
            Snapshot::decode(&data).map_err(|_| tr(KEEP))?;
            Ok(Some(data))
        }
        _ => Err(tr(KEEP).into()),
    }
}

pub(super) fn export(path: Option<PathBuf>, before: Preferences) -> Result<Outcome, String> {
    let Some(path) = path else {
        return Ok(Outcome::Cancelled);
    };
    let previous = existing(&path)?;
    let data = Snapshot::encode(before.clone())?;
    let parent = path.parent().ok_or_else(|| tr(SAVE))?;
    let mut temp = NamedTempFile::new_in(parent).map_err(|_| tr(SAVE))?;
    temp.write_all(&data)
        .and_then(|_| temp.as_file().sync_all())
        .map_err(|_| tr(SAVE))?;
    Ok(Outcome::Export(PendingExport(Arc::new(Export {
        before,
        temp,
        path,
        previous,
    }))))
}

impl PendingExport {
    /// 仅匹配当前会话的完成消息可发布。丢弃过期消息会自动移除临时文件。
    pub(super) fn publish(self, current: &Settings) -> Result<String, String> {
        let Export {
            before,
            temp,
            path,
            previous,
        } = Arc::try_unwrap(self.0).map_err(|_| tr(SAVE))?;
        if Preferences::capture(current) != before {
            return Err(tr(STALE).into());
        }
        if let Some(previous) = previous {
            if existing(&path)?.as_ref() != Some(&previous) {
                return Err(tr(KEEP).into());
            }
            temp.persist(&path).map_err(|_| tr(SAVE))?;
        } else {
            temp.persist_noclobber(&path).map_err(|err| {
                if err.error.kind() == ErrorKind::AlreadyExists {
                    tr(KEEP)
                } else {
                    tr(SAVE)
                }
            })?;
        }
        Ok(trf!("已保存到 {}", file_name(&path)))
    }
}
