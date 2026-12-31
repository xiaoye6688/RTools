//! 导入网页的私有小型存储。只接受完整 JSON 快照，不接收网页提供的文件名或路径。
//! 工作进程正常关窗后合并写一次。窗口内无磁盘写入，异常终止不替换旧数据。
use super::assets;
use serde_json::Value;
use std::{
    cell::RefCell,
    fs::{self, File},
    io::{Read, Write},
    path::{Path, PathBuf},
    rc::Rc,
    time::{Duration, Instant},
};

const FILE: &str = ".rtools-web-data-v1";
const LOCK: &str = ".rtools-web-lock-v1";
const LIMIT: usize = 128 * 1024;
const BAD_DATA: &str = "插件数据格式错误或超限，原数据已保留";
const CHANGED: &str = "插件数据已被更新，请重新运行插件后再操作";
const CANNOT_SAVE: &str = "无法保存网页插件数据，原数据已保留";

/// 仅在安装快照中建立私有数据文件。隐藏文件不会出现在 WebView 的资源映射中。
pub(in crate::plugins) fn initialize(root: &Path) -> Result<(), String> {
    File::create_new(root.join(LOCK)).map_err(|_| CANNOT_SAVE)?;
    File::create_new(root.join(FILE))
        .and_then(|mut f| f.write_all(b"[]"))
        .map_err(|_| CANNOT_SAVE.to_owned())
}

#[derive(Clone)]
pub(super) struct Storage(Rc<State>);

struct State {
    root: PathBuf,
    original: String,
    inbox: RefCell<Inbox>,
}

struct Inbox {
    start: Instant,
    budget: usize,
    pending: Option<Result<String, &'static str>>,
}

impl Inbox {
    fn new() -> Self {
        Self {
            start: Instant::now(),
            budget: 128 * LIMIT,
            pending: None,
        }
    }
}

fn validate(data: &str) -> Result<(), String> {
    if data.len() > LIMIT {
        return Err(BAD_DATA.into());
    }
    let items: Vec<(String, Value)> = serde_json::from_str(data).map_err(|_| BAD_DATA)?;
    if items.len() > 256 || items.iter().any(|(key, _)| key.len() > 256) {
        return Err(BAD_DATA.into());
    }
    Ok(())
}

fn read(file: &File) -> Result<String, String> {
    let mut data = String::new();
    file.take(LIMIT as u64 + 1)
        .read_to_string(&mut data)
        .map_err(|_| BAD_DATA)?;
    validate(&data)?;
    Ok(data)
}

impl Storage {
    pub(super) fn open(
        dir: &Path,
        origins: &[String],
        input: &mut Value,
    ) -> Result<Option<Self>, String> {
        // 普通网页、已授权外部访问的网页及旧版无存储标记的安装均不启用此通道。
        let installed = dir
            .file_name()
            .and_then(|s| s.to_str())
            .and_then(|s| s.strip_prefix("utools-"))
            .is_some_and(|s| s.len() == 32 && s.bytes().all(|b| b.is_ascii_hexdigit()));
        if !installed
            || !origins.is_empty()
            || !input.is_object()
            || !input["screenshot"].is_null()
            || !input["files"].is_null() && !input["files"].as_array().is_some_and(Vec::is_empty)
        {
            return Ok(None);
        }
        let root = assets::directory(dir)?;
        let path = root.join(FILE);
        match fs::symlink_metadata(&path) {
            Err(e) if e.kind() == std::io::ErrorKind::NotFound => return Ok(None),
            Ok(meta) if meta.is_file() => {}
            _ => return Err(BAD_DATA.into()),
        }
        let original = read(&assets::open_checked(&root, &path)?)?;
        input["utoolsStorage"] = Value::String(original.clone());
        input["utoolsAppVersion"] = Value::String(env!("CARGO_PKG_VERSION").into());
        Ok(Some(Self(Rc::new(State {
            root,
            original,
            inbox: RefCell::new(Inbox::new()),
        }))))
    }

    pub(super) fn receive(&self, data: &str) {
        let mut inbox = self.0.inbox.borrow_mut();
        if matches!(inbox.pending, Some(Err(_))) {
            return;
        }
        if inbox.start.elapsed() >= Duration::from_secs(1) {
            *inbox = Inbox::new();
        }
        // 每秒最多 1024 个小快照或 16 MiB 输入，内存只保留最新一份，退出后校验。
        let cost = data.len().max(16 * 1024);
        if data.len() > LIMIT || cost > inbox.budget {
            inbox.pending = Some(Err(BAD_DATA));
            return;
        }
        inbox.budget -= cost;
        inbox.pending = Some(Ok(data.to_owned()));
    }

    pub(super) fn commit(self) -> Result<(), String> {
        let state = &self.0;
        let Some(update) = state.inbox.borrow_mut().pending.take() else {
            return Ok(());
        };
        let data = update?;
        validate(&data)?;
        if data == state.original {
            return Ok(());
        }
        let root = assets::directory(&state.root)?;
        if root != state.root {
            return Err(CHANGED.into());
        }
        let path = root.join(FILE);
        // 使用独立文件作进程间锁，Windows 不允许原子替换仍打开的目标文件。
        let lock = assets::open_checked(&root, &root.join(LOCK))?;
        lock.try_lock().map_err(|_| CHANGED)?;
        if read(&assets::open_checked(&root, &path)?)? != state.original {
            return Err(CHANGED.into());
        }
        let mut tmp = tempfile::NamedTempFile::new_in(root).map_err(|_| CANNOT_SAVE)?;
        tmp.write_all(data.as_bytes())
            .and_then(|_| tmp.as_file().sync_all())
            .map_err(|_| CANNOT_SAVE)?;
        tmp.persist(path).map_err(|_| CANNOT_SAVE)?;
        Ok(())
    }
}

#[cfg(test)]
mod tests;
