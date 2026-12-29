use crate::{
    package, runtime,
    session::{Grant, MAX_INPUT, Replay, Reply},
};
use rtools_i18n::{tr, trf};
use serde::{Deserialize, Serialize};
use std::borrow::Cow;
use std::io::{self, Read, Write};
use std::path::{Path, PathBuf};
use std::process::{Command, Stdio};
use std::sync::mpsc;
use std::time::Duration;

const WORKER: &str = "--plugin-worker";
const TIMEOUT: Duration = Duration::from_secs(8);
const MAX_REQUEST: usize = 640 * 1024;
const MAX_REPLY: u64 = 1024 * 1024;
// 4 个 64 KiB 响应最坏需六倍 JSON 转义空间，另预留授权来源列表。
const MAX_NETWORK: usize = 2 * 1024 * 1024;
const MAX_AUTHORIZED: usize = MAX_REQUEST + MAX_INPUT + MAX_NETWORK;

#[derive(Serialize, Deserialize)]
struct Request<'a> {
    dir: PathBuf,
    replay: Replay,
    grant: Option<Cow<'a, Grant>>,
}

#[cfg(windows)]
fn limit_resources() -> Result<(), String> {
    use std::ptr::null;
    use windows_sys::Win32::Foundation::CloseHandle;
    use windows_sys::Win32::System::JobObjects::*;
    use windows_sys::Win32::System::Threading::GetCurrentProcess;

    // SAFETY: The job owns no borrowed data; all pointers are valid during
    // their calls. Closing its last handle keeps limits on the running child.
    unsafe {
        let job = CreateJobObjectW(null(), null());
        if job.is_null() {
            return Err(trf!("创建插件资源限制失败：{}", io::Error::last_os_error()));
        }
        let mut limit = JOBOBJECT_EXTENDED_LIMIT_INFORMATION::default();
        limit.BasicLimitInformation.LimitFlags = JOB_OBJECT_LIMIT_PROCESS_MEMORY
            | JOB_OBJECT_LIMIT_ACTIVE_PROCESS
            | JOB_OBJECT_LIMIT_PROCESS_TIME;
        // Windows expresses per-process user time in 100 ns units.
        limit.BasicLimitInformation.PerProcessUserTimeLimit = 6 * 10_000_000;
        limit.BasicLimitInformation.ActiveProcessLimit = 1;
        limit.ProcessMemoryLimit = 384 * 1024 * 1024;
        let ok = SetInformationJobObject(
            job,
            JobObjectExtendedLimitInformation,
            std::ptr::from_ref(&limit).cast(),
            size_of_val(&limit) as u32,
        ) != 0
            && AssignProcessToJobObject(job, GetCurrentProcess()) != 0;
        let err = io::Error::last_os_error();
        CloseHandle(job);
        if !ok {
            return Err(trf!("设置插件资源限制失败：{}", err));
        }
    }
    Ok(())
}

#[cfg(unix)]
fn limit_resources() -> Result<(), String> {
    // macOS virtual address space reservations are platform-specific. Bound
    // CPU time here and rely on the parent for the wall-clock deadline.
    let limit = libc::rlimit {
        rlim_cur: 6,
        rlim_max: 6,
    };
    // SAFETY: setrlimit copies the limit during this call.
    if unsafe { libc::setrlimit(libc::RLIMIT_CPU, &limit) } != 0 {
        return Err(trf!(
            "设置插件运行时间限制失败：{}",
            io::Error::last_os_error()
        ));
    }
    Ok(())
}

fn execute() -> Result<Reply, String> {
    limit_resources()?;
    // 一次读取有界的输入快照，避免大文件经由 stdin 被逐字节加锁解析。
    let mut bytes = Vec::new();
    io::stdin()
        .lock()
        .take(MAX_AUTHORIZED as u64)
        .read_to_end(&mut bytes)
        .map_err(|_| tr("读取插件输入失败"))?;
    let request: Request<'_> =
        serde_json::from_slice(&bytes).map_err(|_| tr("插件调用参数无效"))?;
    drop(bytes);
    let bundle = package::load(&request.dir)?;
    if let Some(grant) = &request.grant {
        grant.verify(&request.dir)?;
    }
    runtime::run(bundle, &request.replay, request.grant.as_deref())
}

/// Must run before the host initializes its GUI, single-instance lock or OS hooks.
pub fn run_worker_if_requested() -> bool {
    let mut args = std::env::args_os().skip(1);
    if args.next().as_deref() != Some(std::ffi::OsStr::new(WORKER)) {
        return false;
    }
    // 资源限制、输入解析的错误发生在读取会话之前，提前传入本次重放的语言。
    if let Some(tag) = args.next().and_then(|arg| arg.into_string().ok()) {
        rtools_i18n::select(&tag);
    }
    let reply = std::thread::Builder::new()
        .stack_size(12 * 1024 * 1024)
        .spawn(execute)
        .map_err(|e| e.to_string())
        .and_then(|t| t.join().map_err(|_| tr("插件运行异常").to_owned()))
        .and_then(|result| result);
    let _ = serde_json::to_writer(io::stdout().lock(), &reply);
    true
}

pub(super) fn render(dir: &Path, replay: &Replay, grant: Option<&Grant>) -> Result<Reply, String> {
    let max_request = if grant.is_some() {
        MAX_AUTHORIZED
    } else {
        MAX_REQUEST
    };
    let max_reply = if grant.is_some_and(|g| !g.origins.is_empty()) {
        MAX_REPLY + MAX_NETWORK as u64
    } else {
        MAX_REPLY
    };
    let request = serde_json::to_vec(&Request {
        dir: dir.to_owned(),
        replay: replay.clone(),
        grant: grant.map(Cow::Borrowed),
    })
    .map_err(|e| e.to_string())?;
    if request.len() >= max_request {
        return Err(tr("输入或操作历史过长，请重新打开插件").into());
    }
    let mut command = Command::new(std::env::current_exe().map_err(|e| e.to_string())?);
    #[cfg(windows)]
    {
        use std::os::windows::process::CommandExt;
        command.creation_flags(0x08000000); // CREATE_NO_WINDOW
    }
    let mut child = command
        .arg(WORKER)
        .arg(&replay.language)
        .env_clear()
        .stdin(Stdio::piped())
        .stdout(Stdio::piped())
        .stderr(Stdio::null())
        .spawn()
        .map_err(|e| trf!("无法启动插件进程：{}", e))?;
    let mut input = child.stdin.take().expect("piped stdin");
    let output = child.stdout.take().expect("piped stdout");
    // Drain bounded output on a separate thread so a blocked pipe cannot
    // prevent the parent from killing a hung parser, job queue or callback.
    let (tx, rx) = mpsc::sync_channel(1);
    std::thread::spawn(move || {
        let mut reply = Vec::new();
        let _ = input.write_all(&request);
        drop(input);
        let result = output.take(max_reply + 1).read_to_end(&mut reply);
        let _ = tx.send(result.map(|_| reply));
    });
    let result = rx.recv_timeout(TIMEOUT);
    // The worker never emits anything except this one JSON response.
    if child.try_wait().ok().flatten().is_none() {
        let _ = child.kill();
    }
    let _ = child.wait();
    let bytes = result
        .map_err(|_| tr("插件运行超时或中止"))?
        .map_err(|e| e.to_string())?;
    if bytes.len() as u64 > max_reply {
        return Err(tr("插件返回内容超出大小限制").into());
    }
    serde_json::from_slice(&bytes)
        .map_err(|_| tr("插件进程异常终止，可能已达到资源限制").to_owned())?
}
