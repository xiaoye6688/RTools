//! 仅调用已安装的 FFmpeg，禁止从当前目录、相对 PATH 或选中文件名解析命令。
use super::Format;
use std::{
    path::Path,
    process::{Command, Stdio},
    sync::atomic::{AtomicBool, Ordering},
    thread,
    time::Duration,
};

// 禁止 HLS、concat、DASH 等二次解析路径或引用外部资源的清单，扩展名仅用于菜单。
const DEMUXERS: &str = concat!(
    "mov,mp4,m4a,3gp,3g2,mj2,matroska,webm,avi,asf,flv,mpeg,mpegts,",
    "mp3,wav,aac,flac,ogg,aiff"
);

pub(super) fn run(
    bin: &Path,
    source: &Path,
    output: &Path,
    format: Format,
    cancel: &AtomicBool,
) -> bool {
    let mut cmd = Command::new(bin);
    cmd.stdin(Stdio::null())
        .stdout(Stdio::null())
        .stderr(Stdio::null())
        .env_remove("FFREPORT")
        .current_dir(bin.parent().expect("FFmpeg 位于已验证的绝对路径"))
        .args([
            "-hide_banner",
            "-loglevel",
            "error",
            "-nostdin",
            "-n",
            "-xerror",
        ])
        .args(["-protocol_whitelist", "file", "-format_whitelist", DEMUXERS])
        .args(["-filter_threads", "2", "-threads", "2", "-i"])
        .arg(source)
        .args(["-map_metadata", "-1", "-map_chapters", "-1"]);
    if format.is_video() {
        // 大写 V 排除附加封面，允许无声视频。奇数尺寸仅补一个边缘像素。
        cmd.args(["-map", "0:V:0", "-map", "0:a:0?"]).args([
            "-vf",
            "pad=ceil(iw/2)*2:ceil(ih/2)*2",
            "-pix_fmt",
            "yuv420p",
        ]);
    } else {
        cmd.args(["-map", "0:a:0", "-vn"]);
    }
    encode(&mut cmd, format);
    cmd.args(["-threads", "2"]).arg(output);
    #[cfg(windows)]
    {
        use std::os::windows::process::CommandExt;
        cmd.creation_flags(0x08000000); // CREATE_NO_WINDOW
    }
    if cancel.load(Ordering::Acquire) {
        return false;
    }
    let Ok(mut child) = cmd.spawn() else {
        return false;
    };
    while !cancel.load(Ordering::Acquire) {
        match child.try_wait() {
            Ok(Some(status)) => return status.success(),
            Ok(None) => thread::sleep(Duration::from_millis(100)),
            Err(_) => break,
        }
    }
    let _ = child.kill();
    let _ = child.wait();
    false
}

fn encode(cmd: &mut Command, format: Format) {
    match format {
        Format::Mp4 | Format::Mov => cmd
            .args(["-c:v", "libx264", "-crf", "20", "-preset", "veryfast"])
            .args(["-c:a", "aac", "-b:a", "192k", "-movflags", "+faststart"]),
        Format::WebM => cmd
            .args([
                "-c:v",
                "libvpx-vp9",
                "-crf",
                "30",
                "-b:v",
                "0",
                "-cpu-used",
                "4",
            ])
            .args(["-c:a", "libopus", "-b:a", "128k"]),
        Format::Mp3 => cmd.args(["-c:a", "libmp3lame", "-q:a", "2", "-ac", "2"]),
        Format::M4a => cmd.args(["-c:a", "aac", "-b:a", "192k"]),
        Format::Wav => cmd.args(["-c:a", "pcm_s16le"]),
        Format::Flac => cmd.args(["-c:a", "flac"]),
    };
}
