//! 管道读写独立推进，子进程即使拒绝读入或持续输出也不能阻塞超时处理。

#[cfg(unix)]
mod unix;
#[cfg(unix)]
use unix as platform;
#[cfg(windows)]
mod windows;
#[cfg(windows)]
use windows as platform;

use rtools_i18n::{tr, trf};
use std::{
    io::{Read, Write},
    process::{Child, ChildStdout, Command, Stdio},
    sync::mpsc::{self, RecvTimeoutError},
    thread,
    time::{Duration, Instant},
};

const MAX_OUTPUT: u64 = 1024 * 1024;
const POLL: Duration = Duration::from_millis(15);
const IO_ERROR: &str = "无法读取插件输出";
const TOO_LARGE: &str = "插件输出超过 1 MiB";

pub(super) fn capture(
    mut command: Command,
    input: Vec<u8>,
    timeout: Duration,
    failure: &str,
) -> Result<String, String> {
    command
        .stdin(Stdio::piped())
        .stdout(Stdio::piped())
        .stderr(Stdio::null());
    platform::prepare(&mut command);
    let mut child = command
        .spawn()
        .map_err(|_| trf!("无法启动程序。{}", failure))?;
    let result = collect(&mut child, input, timeout, failure);
    if child.try_wait().ok().flatten().is_none() {
        let _ = child.kill();
        let _ = child.wait();
    }
    result
}

fn read_output(output: ChildStdout) -> Result<String, String> {
    let mut bytes = Vec::new();
    output
        .take(MAX_OUTPUT + 1)
        .read_to_end(&mut bytes)
        .map_err(|_| tr(IO_ERROR))?;
    if bytes.len() as u64 > MAX_OUTPUT {
        return Err(tr(TOO_LARGE).into());
    }
    String::from_utf8(bytes).map_err(|_| tr("插件输出需要使用 UTF-8 编码").into())
}

fn collect(
    child: &mut Child,
    input: Vec<u8>,
    timeout: Duration,
    failure: &str,
) -> Result<String, String> {
    let group = platform::attach(child)?;
    let deadline = Instant::now() + timeout;
    let mut stdin = child.stdin.take().ok_or_else(|| tr("无法写入插件输入"))?;
    let stdout = child.stdout.take().ok_or_else(|| tr(IO_ERROR))?;
    let (send, receive) = mpsc::sync_channel(1);
    thread::Builder::new()
        .spawn(move || {
            let _ = send.send(read_output(stdout));
        })
        .map_err(|_| tr(IO_ERROR))?;
    thread::Builder::new()
        .spawn(move || {
            // 允许无需参数的插件主动关闭输入端。
            let _ = stdin.write_all(&input);
        })
        .map_err(|_| tr("无法发送插件输入"))?;

    let mut output = None;
    let mut group = Some(group);
    loop {
        let remaining = deadline.saturating_duration_since(Instant::now());
        if remaining.is_zero() {
            return Err(trf!("程序运行超时（{} 秒）", timeout.as_secs()));
        }
        let wait = remaining.min(POLL);
        if output.is_none() {
            match receive.recv_timeout(wait) {
                Ok(text) => output = Some(text?),
                Err(RecvTimeoutError::Disconnected) => return Err(tr(IO_ERROR).into()),
                Err(RecvTimeoutError::Timeout) => {}
            }
        } else {
            thread::sleep(wait);
        }
        if let Some(status) = child.try_wait().map_err(|_| failure)? {
            // 主程序退出后立即清理持有输出管道的后代，再等待管道读到 EOF。
            drop(group.take());
            if !status.success() {
                return Err(failure.into());
            }
            if let Some(text) = output {
                return Ok(text);
            }
        }
    }
}
