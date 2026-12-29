mod manifest;
pub(super) use manifest::{choose_plugin_files, choose_plugin_manifest};

use crate::{gib, hex_color, logical_cores};
use block2::RcBlock;
use dispatch2::DispatchQueue;
use objc2_app_kit::{NSColor, NSColorSampler, NSColorSpace};
use rtools_i18n::{tr, trf};
use std::{
    ffi::CStr,
    fs::{self, DirBuilder, OpenOptions},
    io::Write,
    os::unix::fs::{DirBuilderExt, OpenOptionsExt},
    path::{Path, PathBuf},
    process::Command,
    sync::mpsc,
    time::{Duration, SystemTime},
};

pub(super) fn pick_color() -> Result<String, String> {
    // AppKit 在主线程显示取色器，等待结果的线程必须是后台线程。
    if objc2::MainThreadMarker::new().is_some() {
        return Err(tr("请在后台线程调用取色器").into());
    }
    let (reply, receive) = mpsc::sync_channel(1);
    DispatchQueue::main().exec_async(move || {
        let handler = RcBlock::new(move |color: *mut NSColor| {
            // AppKit 保证回调期间颜色对象有效，取消时指针为空。
            let result = unsafe { color.as_ref() }
                .and_then(|c| c.colorUsingColorSpace(&NSColorSpace::sRGBColorSpace()))
                .map(|c| {
                    let srgb = [c.redComponent(), c.greenComponent(), c.blueComponent()];
                    hex_color(srgb.map(|v| (v.clamp(0., 1.) * 255.).round() as u8))
                })
                .ok_or_else(|| tr("已取消选择").to_owned());
            let _ = reply.try_send(result);
        });
        // 系统在采样结束前保留 sampler 和回调。
        unsafe { NSColorSampler::new().showSamplerWithSelectionHandler(&handler) };
    });
    receive
        .recv_timeout(Duration::from_secs(120))
        .map_err(|_| tr("取色超时，请重试").to_owned())?
}

struct CaptureFile(PathBuf);

impl Drop for CaptureFile {
    fn drop(&mut self) {
        let _ = fs::remove_file(&self.0);
        if let Some(dir) = self.0.parent() {
            let _ = fs::remove_dir(dir);
        }
    }
}

pub(super) fn capture(interactive: bool) -> Result<Vec<u8>, String> {
    // 在私有目录中临时接收系统 PNG，避免覆盖用户剪贴板或桌面截图。
    let id = SystemTime::now()
        .duration_since(SystemTime::UNIX_EPOCH)
        .map_err(|e| e.to_string())?
        .as_nanos();
    let dir = std::env::temp_dir().join(format!("ztools-{}-{id}", std::process::id()));
    DirBuilder::new()
        .mode(0o700)
        .create(&dir)
        .map_err(|e| e.to_string())?;
    let out = CaptureFile(dir.join("capture.png"));
    let mut capture = Command::new("/usr/sbin/screencapture");
    if interactive {
        capture.args(["-i", "-s"]);
    } else {
        // -m 限制为主屏，否则系统会为每台显示器额外生成一个文件。
        capture.arg("-m");
    }
    std::thread::sleep(Duration::from_millis(120));
    let status = capture
        .args(["-x", "-t", "png"])
        .arg(&out.0)
        .status()
        .map_err(|e| e.to_string())?;
    if !status.success() || !out.0.is_file() {
        return Err(tr("截图已取消或缺少屏幕录制权限").into());
    }
    fs::read(&out.0).map_err(|e| e.to_string())
}

const LABEL: &str = "io.github.xiaoye6688.rtools";

fn launch_agent(exe: &Path) -> Result<String, String> {
    let path = exe
        .to_str()
        .filter(|path| exe.is_absolute() && !path.contains(char::is_control))
        .ok_or_else(|| tr("应用路径无效").to_owned())?
        .replace('&', "&amp;")
        .replace('<', "&lt;")
        .replace('>', "&gt;");
    // 路径和参数分开传给 launchd，无命令行解析。
    Ok(format!(
        r#"<?xml version="1.0" encoding="UTF-8"?>
<plist version="1.0">
<dict>
  <key>Label</key><string>{LABEL}</string>
  <key>ProgramArguments</key>
  <array><string>{path}</string><string>--background</string></array>
  <key>RunAtLoad</key><true/>
</dict>
</plist>
"#
    ))
}

fn startup() -> Result<(PathBuf, String), String> {
    let home = std::env::home_dir().ok_or_else(|| tr("用户目录不可用").to_owned())?;
    let file = home
        .join("Library/LaunchAgents")
        .join(format!("{LABEL}.plist"));
    let contents = launch_agent(&std::env::current_exe().map_err(|e| e.to_string())?)?;
    Ok((file, contents))
}

pub fn auto_start_enabled() -> bool {
    startup().is_ok_and(|(file, expected)| fs::read_to_string(file).is_ok_and(|s| s == expected))
}

/// 仅响应用户主动切换。下次登录时由 launchd 读取，无需在当前会话启动新进程。
pub fn set_auto_start(enabled: bool) -> Result<(), String> {
    let (file, expected) = startup()?;
    match fs::read_to_string(&file) {
        Ok(contents) if contents != expected => {
            return Err(tr("已有其他启动配置，请先检查登录项").into());
        }
        Ok(_) if enabled => return Ok(()),
        Ok(_) => return fs::remove_file(file).map_err(|e| e.to_string()),
        Err(e) if e.kind() == std::io::ErrorKind::NotFound => {
            if !enabled {
                return Ok(());
            }
        }
        Err(e) => return Err(e.to_string()),
    }
    fs::create_dir_all(file.parent().ok_or(tr("启动目录无效"))?).map_err(|e| e.to_string())?;
    let mut out = OpenOptions::new()
        .write(true)
        .create_new(true)
        .mode(0o600)
        .open(&file)
        .map_err(|e| e.to_string())?;
    if let Err(e) = out
        .write_all(expected.as_bytes())
        .and_then(|_| out.sync_all())
    {
        let _ = fs::remove_file(file);
        return Err(e.to_string());
    }
    Ok(())
}

fn property(name: &CStr) -> Option<Vec<u8>> {
    let mut buf = vec![0_u8; 512];
    let mut len = buf.len();
    // 只读固定属性，系统最多向缓冲区写入 len 字节。
    let status = unsafe {
        libc::sysctlbyname(
            name.as_ptr(),
            buf.as_mut_ptr().cast(),
            &mut len,
            std::ptr::null_mut(),
            0,
        )
    };
    if status != 0 || len > buf.len() {
        return None;
    }
    buf.truncate(len);
    Some(buf)
}

pub fn system_info() -> String {
    let text = |name: &CStr| {
        property(name)
            .map(|value| {
                String::from_utf8_lossy(&value)
                    .trim_end_matches('\0')
                    .trim()
                    .to_owned()
            })
            .unwrap_or_default()
    };
    let memory = property(c"hw.memsize")
        .and_then(|value| value.try_into().ok())
        .map(u64::from_ne_bytes)
        .map(gib)
        .unwrap_or_else(|| tr("未知").to_owned());
    trf!(
        "macOS {} · {}\n处理器  {} · {} 个逻辑核心\n物理内存  {}",
        text(c"kern.osproductversion"),
        std::env::consts::ARCH,
        text(c"machdep.cpu.brand_string"),
        logical_cores(),
        memory
    )
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn launch_arguments_are_separate_and_xml_escaped() {
        let xml = launch_agent(Path::new("/Applications/工具 & <App>/ZTools")).unwrap();
        assert!(xml.contains("<string>/Applications/工具 &amp; &lt;App&gt;/ZTools</string><string>--background</string>"));
        assert!(launch_agent(Path::new("ZTools")).is_err());
    }
}
