//! Host-owned storage and bounded interaction replay. The child never knows
//! the storage root or a file name. An action is scoped to one rendered view.
use crate::{View, package, worker};
use serde::{Deserialize, Serialize};
use sha2::{Digest, Sha256};
use std::{
    collections::VecDeque,
    fs,
    io::{Read, Write},
    path::{Path, PathBuf},
    sync::Mutex,
    time::{SystemTime, UNIX_EPOCH},
};

const MAX_STORAGE: usize = 128 * 1024;
const MAX_SESSIONS: usize = 12;
const MAX_ACTIONS: usize = 16;
const MAX_FIELD: usize = 32 * 1024;
const EXPIRED: &str = "插件会话已变化，请重新运行插件";
const BAD_STORAGE: &str = "插件数据格式错误或超限，原数据已保留";

#[derive(Serialize, Deserialize, Clone)]
pub(super) struct Replay {
    pub plugin_id: String,
    pub script_version: Option<String>,
    pub query: String,
    pub steps: Vec<(usize, Option<String>)>,
    pub initial: String,
    pub clock: u64,
    pub random: Vec<String>,
}

#[derive(Serialize, Deserialize)]
pub(super) struct Reply {
    pub view: View,
    pub storage: Option<String>,
    pub script_version: String,
    pub random: Vec<String>,
}

#[derive(Clone)]
struct Session {
    path: PathBuf,
    revision: [u8; 32],
    replay: Replay,
    actions: Vec<(usize, bool)>,
}

#[derive(Serialize, Deserialize)]
struct Token {
    session: u64,
    index: usize,
    input: Option<String>,
}

static SESSIONS: Mutex<VecDeque<(u64, Session)>> = Mutex::new(VecDeque::new());

pub(super) fn with_input(action: &str, input: &str) -> Result<String, String> {
    if input.len() > MAX_FIELD {
        return Err("单个输入框最多支持 32 KiB 文本".into());
    }
    let mut token: Token = serde_json::from_str(action).map_err(|_| EXPIRED)?;
    token.input = Some(input.to_owned());
    serde_json::to_string(&token).map_err(|e| e.to_string())
}

fn validate(storage: &str) -> Result<(), String> {
    if storage.len() > MAX_STORAGE {
        return Err(BAD_STORAGE.into());
    }
    let entries: Vec<(String, serde_json::Value)> =
        serde_json::from_str(storage).map_err(|_| BAD_STORAGE)?;
    if entries.len() > 256 || entries.iter().any(|(key, _)| key.len() > 256) {
        return Err(BAD_STORAGE.into());
    }
    Ok(())
}

fn load(path: &Path) -> Result<String, String> {
    match fs::symlink_metadata(path) {
        Err(e) if e.kind() == std::io::ErrorKind::NotFound => return Ok("[]".into()),
        Err(e) => return Err(e.to_string()),
        Ok(_) => package::check_file(path, false)?,
    }
    let mut data = String::new();
    fs::File::open(path)
        .and_then(|f| f.take((MAX_STORAGE + 1) as u64).read_to_string(&mut data))
        .map_err(|e| format!("读取插件数据失败：{e}"))?;
    validate(&data)?;
    Ok(data)
}

fn save(session: &mut Session, data: &str) -> Result<(), String> {
    validate(data)?;
    let root = session.path.parent().ok_or(BAD_STORAGE)?;
    package::check_file(root, true)?;
    let current = load(&session.path)?;
    if session.revision != <[u8; 32]>::from(Sha256::digest(current.as_bytes())) {
        return Err("插件数据已被更新，请重新运行插件后再操作".into());
    }
    if current != data {
        let mut temporary = tempfile::NamedTempFile::new_in(root).map_err(|e| e.to_string())?;
        temporary
            .write_all(data.as_bytes())
            .and_then(|_| temporary.as_file().sync_all())
            .map_err(|e| format!("保存插件数据失败：{e}"))?;
        temporary
            .persist(&session.path)
            .map_err(|e| format!("替换插件数据失败：{e}"))?;
        session.revision = Sha256::digest(data.as_bytes()).into();
    }
    Ok(())
}

fn resume(path: &Path, query: &str, action: &str) -> Result<Session, String> {
    let token: Token = serde_json::from_str(action).map_err(|_| EXPIRED)?;
    let mut session = SESSIONS
        .lock()
        .map_err(|_| EXPIRED)?
        .iter()
        .find(|(id, _)| *id == token.session)
        .ok_or(EXPIRED)?
        .1
        .clone();
    if session.path != path
        || session.replay.query != query
        || session.replay.steps.len() >= MAX_ACTIONS
        || !session
            .actions
            .contains(&(token.index, token.input.is_some()))
        || token
            .input
            .as_ref()
            .is_some_and(|input| input.len() > MAX_FIELD)
    {
        return Err(EXPIRED.into());
    }
    session.replay.steps.push((token.index, token.input));
    Ok(session)
}

fn attach_actions(view: &mut View, id: u64, session: &mut Session) -> Result<(), String> {
    session.actions.clear();
    let complete = session.replay.steps.len() == MAX_ACTIONS;
    if complete {
        view.notice = "已达到本次操作上限，请重新运行插件".into();
    }
    for row in &mut view.rows {
        if complete {
            row.action = None;
            row.editable = false;
        } else if let Some(index) = &row.action {
            let index = index.parse().map_err(|_| EXPIRED)?;
            session.actions.push((index, row.editable));
            row.action = Some(
                serde_json::to_string(&Token {
                    session: id,
                    index,
                    input: None,
                })
                .map_err(|e| e.to_string())?,
            );
        }
    }
    Ok(())
}

pub(super) fn render(
    root: &Path,
    dir: &Path,
    query: &str,
    action: Option<&str>,
) -> Result<View, String> {
    if query.len() > 96 * 1024 {
        return Err("插件输入超过 96 KiB".into());
    }
    let plugin_id = package::identity(dir)?;
    let dir = fs::canonicalize(dir).map_err(|e| e.to_string())?;
    fs::create_dir_all(root).map_err(|e| format!("创建插件数据目录失败：{e}"))?;
    package::check_file(root, true)?;
    // Distinct installations with the same manifest id do not share data.
    let key = Sha256::new()
        .chain_update(dir.as_os_str().as_encoded_bytes())
        .chain_update([0])
        .chain_update(plugin_id.as_bytes())
        .finalize();
    let path = root.join(format!("{key:x}.json"));
    let mut session = if let Some(action) = action {
        resume(&path, query, action)?
    } else {
        let initial = load(&path)?;
        Session {
            path,
            revision: Sha256::digest(initial.as_bytes()).into(),
            replay: Replay {
                plugin_id,
                initial,
                query: query.into(),
                steps: Vec::new(),
                clock: SystemTime::now()
                    .duration_since(UNIX_EPOCH)
                    .unwrap_or_default()
                    .as_millis() as u64,
                script_version: None,
                random: Vec::new(),
            },
            actions: Vec::new(),
        }
    };
    let mut reply = worker::render(&dir, &session.replay)?;
    if reply.random.len() > 256 || reply.random.iter().map(String::len).sum::<usize>() > 96 * 1024 {
        return Err("插件会话超出资源限制".into());
    }
    session.replay.script_version = Some(reply.script_version);
    session.replay.random = reply.random;
    let mut bytes = [0u8; 8];
    getrandom::fill(&mut bytes).map_err(|e| e.to_string())?;
    let id = u64::from_le_bytes(bytes);
    attach_actions(&mut reply.view, id, &mut session)?;
    // Serialize compare-and-swap and publication, never the worker itself.
    let mut sessions = SESSIONS.lock().map_err(|_| EXPIRED)?;
    if let (Some(data), Some(_)) = (reply.storage, action) {
        save(&mut session, &data)?;
    }
    if sessions.len() == MAX_SESSIONS {
        sessions.pop_front();
    }
    sessions.push_back((id, session));
    Ok(reply.view)
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn oversized_and_invalid_storage_is_rejected() {
        assert!(validate("[]").is_ok());
        assert!(validate("not json").is_err());
        assert!(validate(&" ".repeat(MAX_STORAGE + 1)).is_err());
        let oversized_key = serde_json::to_string(&[("x".repeat(257), 0)]).unwrap();
        assert!(validate(&oversized_key).is_err());
    }

    #[test]
    fn damaged_data_remains_intact() {
        let temp = tempfile::tempdir().unwrap();
        let target = temp.path().join("data.json");
        fs::write(&target, "damaged").unwrap();
        assert!(load(&target).is_err());
        assert_eq!(fs::read_to_string(target).unwrap(), "damaged");
    }
}
