//! 仅接管标准 Homebrew 前缀下、由官方配方安装并链接到 bin 的程序。
use super::Tool;
use std::{
    fs::File,
    io::Read,
    path::{Path, PathBuf},
    process::Command,
};

fn verified(prefix: &Path, tool: Tool, path: &Path) -> Option<PathBuf> {
    let name = tool.name();
    if path != prefix.join("bin").join(name)
        && path != prefix.join("opt").join(name).join("bin").join(name)
    {
        return None;
    }
    let real = path.canonicalize().ok()?;
    let rack = prefix.join("Cellar").join(name);
    let version = real.strip_prefix(&rack).ok()?.iter().next()?;
    let keg = rack.join(version);
    if real != keg.join("bin").join(name) && real != keg.join("libexec/bin").join(name) {
        return None;
    }
    let receipt = keg.join("INSTALL_RECEIPT.json");
    if !receipt.symlink_metadata().ok()?.is_file() {
        return None;
    }
    let mut json = Vec::new();
    File::open(receipt)
        .ok()?
        .take(65_537)
        .read_to_end(&mut json)
        .ok()?;
    let info: serde_json::Value = serde_json::from_slice(&json).ok()?;
    if json.len() > 65_536 || info["source"]["tap"] != "homebrew/core" {
        return None;
    }
    let bin = prefix.join("bin/brew");
    let resolved = bin.canonicalize().ok()?;
    (resolved.is_file() && (resolved == bin || resolved == prefix.join("Homebrew/bin/brew")))
        .then_some(bin)
}

pub(super) fn manager(tool: Tool, path: &Path) -> Option<PathBuf> {
    if !cfg!(target_os = "macos") {
        return None;
    }
    ["/opt/homebrew", "/usr/local"]
        .into_iter()
        .find_map(|prefix| verified(Path::new(prefix), tool, path))
}

pub(super) fn command(tool: Tool, brew: &Path) -> Command {
    let mut cmd = Command::new(brew);
    cmd.env("PATH", "/usr/bin:/bin:/usr/sbin:/sbin")
        .env("NONINTERACTIVE", "1")
        .env("GIT_TERMINAL_PROMPT", "0")
        .env("HOMEBREW_NO_ANALYTICS", "1")
        .env("HOMEBREW_NO_INSTALL_CLEANUP", "1")
        .env("HOMEBREW_NO_INSTALLED_DEPENDENTS_CHECK", "1")
        .args(["upgrade", "--formula", "--no-ask"])
        .arg(format!("homebrew/core/{}", tool.name()));
    cmd
}

#[cfg(test)]
mod tests {
    use super::*;
    use std::{fs, os::unix::fs::symlink};

    #[test]
    fn only_recognizes_link_to_matching_formula_from_core() {
        let tmp = tempfile::tempdir().unwrap();
        let prefix = tmp.path().canonicalize().unwrap();
        let keg = prefix.join("Cellar/yt-dlp/2026.01.01");
        fs::create_dir_all(keg.join("libexec/bin")).unwrap();
        fs::create_dir_all(prefix.join("bin")).unwrap();
        let exe = keg.join("libexec/bin/yt-dlp");
        let path = prefix.join("bin/yt-dlp");
        let brew = prefix.join("bin/brew");
        fs::write(&exe, b"fixture").unwrap();
        fs::write(&brew, b"fixture").unwrap();
        symlink(&exe, &path).unwrap();
        assert!(verified(&prefix, Tool::YtDlp, &path).is_none());
        let receipt = keg.join("INSTALL_RECEIPT.json");
        fs::write(&receipt, br#"{"source":{"tap":"other/tap"}}"#).unwrap();
        assert!(verified(&prefix, Tool::YtDlp, &path).is_none());
        fs::write(&receipt, br#"{"source":{"tap":"homebrew/core"}}"#).unwrap();
        assert_eq!(verified(&prefix, Tool::YtDlp, &path), Some(brew));
        assert!(verified(&prefix, Tool::Ffmpeg, &path).is_none());
    }
}
