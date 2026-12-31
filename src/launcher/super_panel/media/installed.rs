//! 在后台从系统绝对路径查找已安装的可选媒体工具，不接受任意可执行文件。
use std::{
    env,
    path::{Path, PathBuf},
};

pub(super) fn local(path: &Path) -> bool {
    #[cfg(windows)]
    {
        use std::path::{Component, Prefix};
        if !matches!(
            path.components().next(),
            Some(Component::Prefix(p)) if matches!(p.kind(), Prefix::Disk(_) | Prefix::VerbatimDisk(_))
        ) {
            return false;
        }
    }
    path.is_absolute()
}

pub(in super::super) fn find_tool(name: &str) -> Option<PathBuf> {
    if !matches!(name, "ffmpeg" | "yt-dlp") {
        return None;
    }
    let path = env::var_os("PATH").unwrap_or_default();
    let dirs = env::split_paths(&path);
    // Finder 启动的应用通常不继承交互式 shell 配置的 Homebrew 路径。
    #[cfg(target_os = "macos")]
    let dirs =
        dirs.chain(["/opt/homebrew/bin", "/usr/local/bin", "/opt/local/bin"].map(PathBuf::from));
    locate(name, dirs, &env::current_dir().ok()?.canonicalize().ok()?)
}

fn locate(tool: &str, dirs: impl Iterator<Item = PathBuf>, cwd: &Path) -> Option<PathBuf> {
    let name = format!("{tool}{}", env::consts::EXE_SUFFIX);
    for dir in dirs.filter(|dir| local(dir)) {
        let candidate = dir.join(&name);
        if !candidate.is_file() || !dir.canonicalize().is_ok_and(|path| path != cwd) {
            continue;
        }
        #[cfg(unix)]
        {
            use std::os::unix::fs::PermissionsExt;
            if !candidate
                .metadata()
                .is_ok_and(|m| m.permissions().mode() & 0o111 != 0)
            {
                continue;
            }
        }
        return Some(candidate);
    }
    None
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn ignores_relative_directories_and_the_working_directory() {
        let root = tempfile::tempdir().unwrap();
        let name = format!("ffmpeg{}", env::consts::EXE_SUFFIX);
        std::fs::write(root.path().join(name), []).unwrap();
        let candidates = [PathBuf::from("."), root.path().to_owned()];
        assert!(find_tool("../ffmpeg").is_none());
        assert!(
            locate(
                "ffmpeg",
                candidates.into_iter(),
                &root.path().canonicalize().unwrap()
            )
            .is_none()
        );
    }
}
