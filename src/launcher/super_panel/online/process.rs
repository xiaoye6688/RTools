//! 命令行只传用户确认的单条链接。避免交互式登录、执行本机配置和加载浏览器凭据。
use super::{MISSING, active, media};
use rtools_i18n::{tr, trf};
use std::{
    io::Read,
    path::Path,
    process::{Child, Command, Stdio},
    sync::{atomic::AtomicBool, mpsc},
    thread,
    time::{Duration, Instant},
};

const MAX_OUTPUT: u64 = 8 * 1024 * 1024;
const POLL: Duration = Duration::from_millis(80);

pub(super) fn command(dir: &Path) -> Result<Command, String> {
    let bin = media::find_tool("yt-dlp").ok_or_else(|| tr(MISSING))?;
    let mut cmd = Command::new(bin);
    cmd.current_dir(dir)
        .env("YTDLP_NO_PLUGINS", "1")
        .env_remove("PYTHONPATH")
        .env_remove("FFREPORT")
        .args([
            "--ignore-config",
            "--no-plugin-dirs",
            "--no-exec",
            "--no-cache-dir",
            "--no-cookies",
            "--no-cookies-from-browser",
            "--xff",
            "never",
            "--no-playlist",
            "--flat-playlist",
            "--playlist-items",
            "1",
            "--no-wait-for-video",
            "--match-filters",
            "availability=?public & !is_live & !has_drm",
            "--encoding",
            "utf-8",
            "--quiet",
            "--no-warnings",
            "--no-progress",
            "--abort-on-error",
            "--socket-timeout",
            "12",
            "--retries",
            "1",
            "--fragment-retries",
            "1",
            "--extractor-retries",
            "1",
            "--downloader",
            "native",
            "--fixup",
            "never",
        ]);
    Ok(cmd)
}

pub(in crate::launcher::super_panel) fn run(
    mut cmd: Command,
    cancel: &AtomicBool,
    timeout: Duration,
    failure: &'static str,
) -> Result<Vec<u8>, String> {
    active(cancel)?;
    cmd.stdin(Stdio::null())
        .stdout(Stdio::piped())
        .stderr(Stdio::null());
    #[cfg(windows)]
    {
        use std::os::windows::process::CommandExt;
        cmd.creation_flags(0x08000000); // CREATE_NO_WINDOW
    }
    #[cfg(unix)]
    {
        use std::os::unix::process::CommandExt;
        cmd.process_group(0);
    }
    let mut child = cmd.spawn().map_err(|_| tr(failure))?;
    let result = collect(&mut child, cancel, timeout, failure);
    if child.try_wait().ok().flatten().is_none() {
        stop(&mut child);
    }
    result
}

fn collect(
    child: &mut Child,
    cancel: &AtomicBool,
    timeout: Duration,
    failure: &'static str,
) -> Result<Vec<u8>, String> {
    let start = Instant::now();
    let pipe = child.stdout.take().ok_or_else(|| tr(failure))?;
    let (send, receive) = mpsc::sync_channel(1);
    thread::Builder::new()
        .spawn(move || {
            let mut data = Vec::new();
            let result = pipe
                .take(MAX_OUTPUT + 1)
                .read_to_end(&mut data)
                .map(|_| data);
            let _ = send.send(result);
        })
        .map_err(|_| tr(failure))?;
    let mut output = None;
    loop {
        active(cancel)?;
        if start.elapsed() >= timeout {
            return Err(trf!("程序运行超时（{} 秒）", timeout.as_secs()));
        }
        if output.is_none() {
            match receive.recv_timeout(POLL) {
                Ok(Ok(bytes)) if bytes.len() as u64 <= MAX_OUTPUT => output = Some(bytes),
                Err(mpsc::RecvTimeoutError::Timeout) => {}
                _ => return Err(tr(failure).into()),
            }
        } else {
            thread::sleep(POLL);
        }
        if let Some(status) = child.try_wait().map_err(|_| tr(failure))? {
            if !status.success() {
                return Err(tr(failure).into());
            }
            if let Some(bytes) = output {
                return Ok(bytes);
            }
        }
    }
}

// Windows 的 pip 启动器和合并时的 FFmpeg 可能仍持有临时文件。只结束本次启动的进程树。
fn stop(child: &mut Child) {
    #[cfg(windows)]
    {
        use std::os::windows::process::CommandExt;
        if let Some(root) = std::env::var_os("SystemRoot").filter(|p| Path::new(p).is_absolute()) {
            let mut cmd = Command::new(Path::new(&root).join(r"System32\taskkill.exe"));
            cmd.creation_flags(0x08000000)
                .args(["/T", "/F", "/PID"])
                .arg(child.id().to_string());
            terminate(cmd);
        }
    }
    #[cfg(unix)]
    {
        let mut cmd = Command::new("/bin/kill");
        cmd.arg("-KILL").arg(format!("-{}", child.id()));
        terminate(cmd);
    }
    let _ = child.kill();
    let _ = child.wait();
}

#[cfg(any(windows, unix))]
fn terminate(mut cmd: Command) {
    let Ok(mut helper) = cmd
        .stdin(Stdio::null())
        .stdout(Stdio::null())
        .stderr(Stdio::null())
        .spawn()
    else {
        return;
    };
    for _ in 0..40 {
        if !matches!(helper.try_wait(), Ok(None)) {
            return;
        }
        thread::sleep(Duration::from_millis(50));
    }
    let _ = helper.kill();
    let _ = helper.wait();
}
