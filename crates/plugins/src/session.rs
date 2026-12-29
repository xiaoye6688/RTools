//! Host-owned storage and bounded interaction replay. The child never knows
//! the storage root or a file name. An action is scoped to one rendered view.
use crate::{View, network, package, worker};
use rtools_i18n::{tr, trf};
use serde::{Deserialize, Serialize};
use serde_json::Value;
use sha2::{Digest, Sha256};
use std::{
    collections::VecDeque,
    fs,
    io::{Read, Write},
    path::{Path, PathBuf},
    sync::{Arc, Mutex},
    time::{SystemTime, UNIX_EPOCH},
};

const MAX_STORAGE: usize = 128 * 1024;
const MAX_SESSIONS: usize = 12;
pub(super) const MAX_INPUT: usize = 12 * 1024 * 1024;
const MAX_RETAINED: usize = 2 * MAX_INPUT;
const MAX_ACTIONS: usize = 16;
const MAX_FIELD: usize = 32 * 1024;
const EXPIRED: &str = "插件会话已变化，请重新运行插件";
const BAD_STORAGE: &str = "插件数据格式错误或超限，原数据已保留";

#[derive(Serialize, Deserialize, Clone)]
pub(super) struct Replay {
    pub plugin_id: String,
    pub script_version: Option<String>,
    pub query: String,
    pub language: String,
    pub steps: Vec<(usize, Option<String>)>,
    pub initial: String,
    pub clock: u64,
    pub random: Vec<String>,
    pub network: network::Log,
}

#[derive(Serialize, Deserialize)]
pub(super) struct Reply {
    pub view: View,
    pub storage: Option<String>,
    pub script_version: String,
    pub random: Vec<String>,
    pub network: network::Log,
}

// 只保留用户确认时提供的副本。后续动作不接受新路径，也不重新读取源文件。
#[derive(Clone, Serialize, Deserialize)]
pub(super) struct Grant {
    pub input: Value,
    pub origins: Vec<String>,
    #[serde(skip)]
    size: usize,
}

type Authorization<'a> = Option<(&'a Value, &'a [String])>;

pub(super) struct Options<'a> {
    pub language: &'a str,
    pub authorization: Authorization<'a>,
}

// 宿主提供语言标记，保留其大小写供翻译表精确查找。这里只检查形状和上限。
pub(super) fn language_tag(language: &str) -> &str {
    let mut parts = language.split('-');
    if language.len() <= 63
        && parts.next().is_some_and(|part| {
            (2..=8).contains(&part.len()) && part.bytes().all(|c| c.is_ascii_alphabetic())
        })
        && parts.all(|part| {
            (1..=8).contains(&part.len()) && part.bytes().all(|c| c.is_ascii_alphanumeric())
        })
    {
        language
    } else {
        crate::DEFAULT_LANGUAGE
    }
}

impl Grant {
    fn new((input, origins): (&Value, &[String])) -> Result<Arc<Self>, String> {
        let size = serde_json::to_vec(input).map_err(|_| tr(EXPIRED))?.len();
        if size > MAX_INPUT || origins.len() > 64 || origins.iter().any(|s| s.len() > 2048) {
            return Err(tr("插件文件、截图或授权列表超过限制").into());
        }
        Ok(Arc::new(Self {
            input: input.clone(),
            origins: origins.to_owned(),
            size,
        }))
    }

    pub(super) fn verify(&self, dir: &Path) -> Result<(), String> {
        let (_, profile) = package::profile(dir)?;
        let files = &self.input["files"];
        let has_files = !files.is_null() && !files.as_array().is_some_and(Vec::is_empty);
        if (has_files && !profile.files)
            || (!self.input["screenshot"].is_null() && !profile.screenshot)
            || !self
                .origins
                .iter()
                .all(|origin| profile.origins.contains(origin))
        {
            return Err(tr("本次授权超出插件声明的权限").into());
        }
        Ok(())
    }
}

#[derive(Clone)]
struct Session {
    path: PathBuf,
    revision: [u8; 32],
    replay: Replay,
    grant: Option<Arc<Grant>>,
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
        return Err(tr("单个输入框最多支持 32 KiB 文本").into());
    }
    let mut token: Token = serde_json::from_str(action).map_err(|_| tr(EXPIRED))?;
    token.input = Some(input.to_owned());
    serde_json::to_string(&token).map_err(|e| e.to_string())
}

fn validate(storage: &str) -> Result<(), String> {
    if storage.len() > MAX_STORAGE {
        return Err(tr(BAD_STORAGE).into());
    }
    let entries: Vec<(String, serde_json::Value)> =
        serde_json::from_str(storage).map_err(|_| tr(BAD_STORAGE))?;
    if entries.len() > 256 || entries.iter().any(|(key, _)| key.len() > 256) {
        return Err(tr(BAD_STORAGE).into());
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
        .map_err(|e| trf!("读取插件数据失败：{}", e))?;
    validate(&data)?;
    Ok(data)
}

fn save(session: &mut Session, data: &str) -> Result<(), String> {
    validate(data)?;
    let root = session.path.parent().ok_or(tr(BAD_STORAGE))?;
    package::check_file(root, true)?;
    let current = load(&session.path)?;
    if session.revision != <[u8; 32]>::from(Sha256::digest(current.as_bytes())) {
        return Err(tr("插件数据已被更新，请重新运行插件后再操作").into());
    }
    if current != data {
        let mut temporary = tempfile::NamedTempFile::new_in(root).map_err(|e| e.to_string())?;
        temporary
            .write_all(data.as_bytes())
            .and_then(|_| temporary.as_file().sync_all())
            .map_err(|e| trf!("保存插件数据失败：{}", e))?;
        temporary
            .persist(&session.path)
            .map_err(|e| trf!("替换插件数据失败：{}", e))?;
        session.revision = Sha256::digest(data.as_bytes()).into();
    }
    Ok(())
}

fn resume(
    path: &Path,
    query: &str,
    action: &str,
    authorization: Authorization<'_>,
) -> Result<Session, String> {
    let token: Token = serde_json::from_str(action).map_err(|_| tr(EXPIRED))?;
    let mut sessions = SESSIONS.lock().map_err(|_| tr(EXPIRED))?;
    let position = sessions
        .iter()
        .position(|(id, _)| *id == token.session)
        .ok_or(tr(EXPIRED))?;
    let session = &sessions[position].1;
    match (session.grant.as_deref(), authorization) {
        (None, None) => {}
        (Some(grant), Some((Value::Null, origins))) if grant.origins == origins => {}
        _ => return Err(tr(EXPIRED).into()),
    }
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
        return Err(tr(EXPIRED).into());
    }
    // 网络动作只能提交一次，即使进程超时也不能用旧令牌重试写入。
    let mut session = if session
        .grant
        .as_ref()
        .is_some_and(|g| !g.origins.is_empty())
    {
        sessions.remove(position).ok_or(tr(EXPIRED))?.1
    } else {
        session.clone()
    };
    session.replay.steps.push((token.index, token.input));
    Ok(session)
}

fn attach_actions(view: &mut View, id: u64, session: &mut Session) -> Result<(), String> {
    session.actions.clear();
    let complete = session.replay.steps.len() == MAX_ACTIONS;
    if complete {
        view.notice = tr("已达到本次操作上限，请重新运行插件").into();
    }
    for row in &mut view.rows {
        if complete {
            row.action = None;
            row.editable = false;
        } else if let Some(index) = &row.action {
            let index = index.parse().map_err(|_| tr(EXPIRED))?;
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

fn publish(mut session: Session, mut reply: Reply, action: bool) -> Result<View, String> {
    if reply.random.len() > 256 || reply.random.iter().map(String::len).sum::<usize>() > 96 * 1024 {
        return Err(tr("插件会话超出资源限制").into());
    }
    session.replay.script_version = Some(reply.script_version);
    session.replay.random = reply.random;
    session.replay.network = reply.network;
    let mut bytes = [0u8; 8];
    getrandom::fill(&mut bytes).map_err(|e| e.to_string())?;
    let id = u64::from_le_bytes(bytes);
    attach_actions(&mut reply.view, id, &mut session)?;
    // 只串行化持久化与结果提交，不在网络和脚本执行期间持锁。
    let mut sessions = SESSIONS.lock().map_err(|_| tr(EXPIRED))?;
    if action && let Some(data) = reply.storage {
        save(&mut session, &data)?;
    }
    if !session.actions.is_empty() {
        sessions.push_back((id, session));
        // 额外限制跨插件保留的大文件。共享同一份快照的旧页面也计入预算。
        while sessions.len() > MAX_SESSIONS
            || sessions
                .iter()
                .filter_map(|(_, s)| s.grant.as_ref().map(|g| g.size))
                .sum::<usize>()
                > MAX_RETAINED
        {
            sessions.pop_front();
        }
    }
    Ok(reply.view)
}

pub(super) fn render(
    root: &Path,
    dir: &Path,
    query: &str,
    action: Option<&str>,
    options: Options<'_>,
) -> Result<View, String> {
    if query.len() > 96 * 1024 {
        return Err(tr("插件输入超过 96 KiB").into());
    }
    let plugin_id = package::identity(dir)?;
    let dir = fs::canonicalize(dir).map_err(|e| e.to_string())?;
    fs::create_dir_all(root).map_err(|e| trf!("创建插件数据目录失败：{}", e))?;
    package::check_file(root, true)?;
    // Distinct installations with the same manifest id do not share data.
    let key = Sha256::new()
        .chain_update(dir.as_os_str().as_encoded_bytes())
        .chain_update([0])
        .chain_update(plugin_id.as_bytes())
        .finalize();
    let path = root.join(format!("{key:x}.json"));
    let session = if let Some(action) = action {
        resume(&path, query, action, options.authorization)?
    } else {
        let initial = load(&path)?;
        Session {
            path,
            grant: options.authorization.map(Grant::new).transpose()?,
            revision: Sha256::digest(initial.as_bytes()).into(),
            replay: Replay {
                plugin_id,
                initial,
                query: query.into(),
                language: language_tag(options.language).into(),
                steps: Vec::new(),
                clock: SystemTime::now()
                    .duration_since(UNIX_EPOCH)
                    .unwrap_or_default()
                    .as_millis() as u64,
                script_version: None,
                random: Vec::new(),
                network: network::Log::default(),
            },
            actions: Vec::new(),
        }
    };
    let reply = worker::render(&dir, &session.replay, session.grant.as_deref())?;
    publish(session, reply, action.is_some())
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn language_tags_keep_case_and_reject_malformed_input() {
        for valid in ["en", "zh-Hant-TW", "es-419", "de-DE-u-co-phonebk"] {
            assert_eq!(language_tag(valid), valid);
        }
        for invalid in ["", "en_US", "x", "zh--CN", "en-123456789", "en-\n"] {
            assert_eq!(language_tag(invalid), "zh-CN");
        }
        assert_eq!(language_tag(&format!("en{}", "-DE".repeat(21))), "zh-CN");
    }

    #[test]
    fn authorized_payload_is_bounded_before_spawning_a_worker() {
        let data = Value::String("x".repeat(MAX_INPUT));
        assert!(Grant::new((&data, &[])).is_err());
    }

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
