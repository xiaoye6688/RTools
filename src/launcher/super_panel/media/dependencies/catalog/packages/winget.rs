//! 只允许当前用户的已知 WinGet 便携包及 App Installer 专属执行别名。
use super::{FAILED, LIMIT, Tool, tr};
use std::{
    fs,
    os::windows::{fs::MetadataExt, process::CommandExt},
    path::{Path, PathBuf},
    process::{Command, Stdio},
    time::{Duration, Instant},
};
use windows_sys::Win32::Storage::FileSystem::FILE_ATTRIBUTE_REPARSE_POINT;

const SOURCE_SUFFIX: &str = "_Microsoft.Winget.Source_8wekyb3d8bbwe";
const NO_UPDATE: i32 = 0x8a15_002b_u32 as i32; // APPINSTALLER_CLI_ERROR_UPDATE_NOT_APPLICABLE

fn id(tool: Tool) -> &'static str {
    match tool {
        Tool::Ffmpeg => "Gyan.FFmpeg",
        Tool::YtDlp => "yt-dlp.yt-dlp",
    }
}

fn directory(local: &Path, tool: Tool) -> PathBuf {
    local
        .join("Microsoft/WinGet/Packages")
        .join(format!("{}{SOURCE_SUFFIX}", id(tool)))
}

pub(super) fn ordinary(path: &Path) -> bool {
    path.ancestors().all(|entry| {
        entry
            .symlink_metadata()
            .is_ok_and(|m| m.file_attributes() & FILE_ATTRIBUTE_REPARSE_POINT == 0)
    })
}

fn layout(tool: Tool, root: &Path, path: &Path) -> bool {
    let Ok(rel) = path.strip_prefix(root) else {
        return false;
    };
    if rel.file_name().and_then(|n| n.to_str()) != Some(tool.filename()) {
        return false;
    }
    match tool {
        Tool::YtDlp => rel.components().count() == 1,
        Tool::Ffmpeg => {
            rel.components().count() == 3
                && rel.ends_with("bin/ffmpeg.exe")
                && rel
                    .iter()
                    .next()
                    .and_then(|s| s.to_str())
                    .is_some_and(|s| s.starts_with("ffmpeg-") && s.ends_with("-full_build"))
        }
    }
}

pub(super) fn manager(tool: Tool, path: &Path) -> Option<PathBuf> {
    let local = dirs::data_local_dir()?;
    if !layout(tool, &directory(&local, tool), path) || !ordinary(path) {
        return None;
    }
    let dir = local.join("Microsoft/WindowsApps/Microsoft.DesktopAppInstaller_8wekyb3d8bbwe");
    let alias = dir.join("winget.exe");
    let meta = alias.symlink_metadata().ok()?;
    (ordinary(&dir)
        && !meta.is_symlink()
        && meta.len() == 0
        && meta.file_attributes() & FILE_ATTRIBUTE_REPARSE_POINT != 0)
        .then_some(alias)
}

fn replacement(tool: Tool, root: &Path, previous: &Path) -> Option<PathBuf> {
    if tool != Tool::Ffmpeg
        || !layout(tool, root, previous)
        || previous.try_exists().ok()?
        || !ordinary(root)
    {
        return None;
    }
    let mut result = None;
    for item in fs::read_dir(root).ok()? {
        let candidate = item.ok()?.path().join("bin").join(tool.filename());
        if layout(tool, root, &candidate) && candidate.is_file() && ordinary(&candidate) {
            if result.is_some() {
                return None;
            }
            result = Some(candidate);
        }
    }
    result
}

pub(super) fn refreshed(tool: Tool, previous: &Path) -> Option<PathBuf> {
    // PATH 上绝大多数未命中目录与 WinGet 无关，避免每一项都查询系统已知目录。
    if tool != Tool::Ffmpeg
        || !previous.ends_with("bin/ffmpeg.exe")
        || !previous.iter().any(|part| part == "WinGet")
    {
        return None;
    }
    let local = dirs::data_local_dir()?;
    replacement(tool, &directory(&local, tool), previous)
}

pub(super) fn command(tool: Tool, exe: &Path) -> Command {
    let mut command = Command::new(exe);
    command.args([
        "upgrade",
        "--id",
        id(tool),
        "--exact",
        "--source",
        "winget",
        "--scope",
        "user",
        "--silent",
        "--disable-interactivity",
    ]);
    command
}

pub(super) fn run(mut command: Command) -> Result<(), String> {
    // WinGet 用独立 HRESULT 表示已无可用更新。后续始终重新检测实际版本。
    let mut child = command
        .creation_flags(0x08000000)
        .stdin(Stdio::null())
        .stdout(Stdio::null())
        .stderr(Stdio::null())
        .spawn()
        .map_err(|_| tr(FAILED))?;
    let start = Instant::now();
    loop {
        match child.try_wait() {
            Ok(Some(exit)) if exit.success() || exit.code() == Some(NO_UPDATE) => return Ok(()),
            Ok(Some(_)) => return Err(tr(FAILED).into()),
            Ok(None) if start.elapsed() < LIMIT => std::thread::sleep(Duration::from_millis(200)),
            _ => {
                let _ = child.kill();
                let _ = child.wait();
                return Err(tr(FAILED).into());
            }
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn stale_versioned_path_recovers_only_a_unique_sibling_in_the_same_package() {
        let dir = tempfile::tempdir().unwrap();
        let tool = Tool::Ffmpeg;
        let root = directory(dir.path(), tool);
        let file = |version: u8| root.join(format!("ffmpeg-{version}-full_build/bin/ffmpeg.exe"));
        let old = file(7);
        let current = file(8);
        fs::create_dir_all(current.parent().unwrap()).unwrap();
        fs::write(&current, b"new").unwrap();
        assert_eq!(replacement(tool, &root, &old).unwrap(), current);
        assert!(replacement(tool, &root, &dir.path().join("ffmpeg.exe")).is_none());
        assert!(replacement(Tool::YtDlp, &root, &old).is_none());
        fs::create_dir_all(old.parent().unwrap()).unwrap();
        fs::write(&old, b"still here").unwrap();
        assert!(replacement(tool, &root, &old).is_none());
        assert!(replacement(tool, &root, &file(6)).is_none());
    }
}
