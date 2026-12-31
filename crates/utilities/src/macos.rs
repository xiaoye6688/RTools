mod manifest;
mod startup;
pub(super) use manifest::{
    choose_background_image, choose_plugin_files, choose_plugin_manifest, choose_search_folder,
    choose_settings_file,
};
pub(super) use startup::write_auto_start;
pub use startup::{auto_start_status, open_login_settings};

use crate::{ScreenFrame, frame::MAX_PIXELS, gib, hex_color, logical_cores};
use block2::RcBlock;
use dispatch2::DispatchQueue;
use objc2_app_kit::{NSColor, NSColorSampler, NSColorSpace};
use rtools_i18n::{tr, trf};
use std::{
    ffi::CStr,
    fs::{self, DirBuilder},
    io::{BufReader, Read},
    os::unix::fs::DirBuilderExt,
    path::PathBuf,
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

enum Target {
    Selection,
    Main,
    Display(usize),
}

fn take(target: Target) -> Result<CaptureFile, String> {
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
    match target {
        Target::Selection => capture.args(["-i", "-s"]),
        Target::Main => capture.arg("-m"),
        // 从 1 起按系统列举顺序选屏，不能把 CGDirectDisplayID 当成序号。
        Target::Display(index) => capture.arg("-D").arg(index.max(1).to_string()),
    };
    std::thread::sleep(Duration::from_millis(120));
    let status = capture
        .args(["-x", "-t", "png"])
        .arg(&out.0)
        .status()
        .map_err(|e| e.to_string())?;
    if !status.success() || !out.0.is_file() {
        return Err(tr("截图已取消或缺少屏幕录制权限").into());
    }
    Ok(out)
}

// 除原始 RGBA 大小外允许 PNG 容器和压缩块有少量额外开销。
const MAX_PNG: u64 = (MAX_PIXELS * 4 + 4 * 1024 * 1024) as u64;

pub(super) fn capture(interactive: bool) -> Result<Vec<u8>, String> {
    let out = take(if interactive {
        Target::Selection
    } else {
        Target::Main
    })?;
    let mut png = Vec::new();
    fs::File::open(&out.0)
        .and_then(|f| f.take(MAX_PNG + 1).read_to_end(&mut png))
        .map_err(|e| e.to_string())?;
    if png.len() as u64 > MAX_PNG {
        return Err(tr("虚拟桌面尺寸过大，请减少显示器数量或分辨率").into());
    }
    Ok(png)
}

pub(super) fn capture_frame(display: usize) -> Result<ScreenFrame, String> {
    let out = take(Target::Display(display))?;
    let file = fs::File::open(&out.0).map_err(|e| e.to_string())?;
    if file.metadata().map_err(|e| e.to_string())?.len() > MAX_PNG {
        return Err(tr("虚拟桌面尺寸过大，请减少显示器数量或分辨率").into());
    }
    // 保留原图分辨率，Retina 的像素和 AppKit 的逻辑点由显示层按实际比例换算。
    ScreenFrame::read_png(BufReader::new(file))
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
