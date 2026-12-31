//! Windows pip 的 yt-dlp.exe 是入口启动器。必须由安装此包的同一解释器更新。
use super::{Tool, winget::ordinary};
use base64::{Engine, engine::general_purpose::URL_SAFE_NO_PAD};
use sha2::{Digest, Sha256};
use std::{
    fs::{self, File},
    io::Read,
    path::{Path, PathBuf},
    process::Command,
};
use winreg::{
    RegKey,
    enums::{HKEY_CURRENT_USER, HKEY_LOCAL_MACHINE, KEY_READ, KEY_WOW64_32KEY, KEY_WOW64_64KEY},
};

fn registered(exe: &Path) -> bool {
    for hive in [HKEY_CURRENT_USER, HKEY_LOCAL_MACHINE] {
        for view in [KEY_WOW64_64KEY, KEY_WOW64_32KEY] {
            let root = RegKey::predef(hive);
            let Ok(python) =
                root.open_subkey_with_flags(r"SOFTWARE\Python\PythonCore", KEY_READ | view)
            else {
                continue;
            };
            for key in python.enum_keys().take(64).flatten() {
                let Ok(install) =
                    python.open_subkey_with_flags(format!(r"{key}\InstallPath"), KEY_READ | view)
                else {
                    continue;
                };
                if let Ok(path) = install.get_value::<std::ffi::OsString, _>("ExecutablePath")
                    && Path::new(&path) == exe
                {
                    return true;
                }
            }
        }
    }
    false
}

fn limited(path: &Path, limit: u64) -> Option<Vec<u8>> {
    let mut bytes = Vec::new();
    if !ordinary(path) || !path.is_file() {
        return None;
    }
    File::open(path)
        .ok()?
        .take(limit + 1)
        .read_to_end(&mut bytes)
        .ok()?;
    (bytes.len() as u64 <= limit).then_some(bytes)
}

fn owns_launcher(site: &Path, path: &Path) -> Option<bool> {
    let mut package = None;
    for item in fs::read_dir(site).ok()? {
        let item = item.ok()?;
        let name = item.file_name();
        let name = name.to_string_lossy();
        if name.starts_with("yt_dlp-") && name.ends_with(".dist-info") {
            if package.is_some() {
                return None;
            }
            package = Some(item.path());
        }
    }
    let package = package?;
    if package.join("direct_url.json").try_exists().ok()?
        || std::str::from_utf8(&limited(&package.join("INSTALLER"), 128)?)
            .ok()?
            .trim()
            != "pip"
    {
        return None;
    }
    // RECORD 绑定此 Python 环境中的已安装脚本，避免覆盖后放进 Scripts 的同名程序。
    let launcher = limited(path, 1024 * 1024)?;
    let hash = URL_SAFE_NO_PAD.encode(Sha256::digest(&launcher));
    let expected = format!("../../Scripts/yt-dlp.exe,sha256={hash},{}", launcher.len());
    let record = limited(&package.join("RECORD"), 2 * 1024 * 1024)?;
    Some(
        std::str::from_utf8(&record)
            .ok()?
            .lines()
            .any(|line| line == expected),
    )
}

pub(super) fn interpreter(tool: Tool, path: &Path) -> Option<PathBuf> {
    if tool != Tool::YtDlp || !path.ends_with("Scripts/yt-dlp.exe") {
        return None;
    }
    let root = path.parent()?.parent()?;
    let exe = root.join("python.exe");
    let site = root.join("Lib/site-packages");
    if !registered(&exe)
        || !ordinary(&exe)
        || !exe.is_file()
        || root.join("pyvenv.cfg").try_exists().ok()?
        || root.join("conda-meta").try_exists().ok()?
        || !ordinary(&site.join("pip/__main__.py"))
        || !owns_launcher(&site, path)?
    {
        return None;
    }
    Some(exe)
}

pub(super) fn command(exe: &Path) -> Command {
    let mut cmd = Command::new(exe);
    cmd.env("PIP_CONFIG_FILE", "nul").args([
        "-I",
        "-m",
        "pip",
        "--isolated",
        "--disable-pip-version-check",
        "--no-input",
        "install",
        "--upgrade",
        "--only-binary=:all:",
        "--no-deps",
        "yt-dlp",
    ]);
    cmd
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn pip_must_own_the_exact_launcher_and_must_not_be_a_direct_url_install() {
        let dir = tempfile::tempdir().unwrap();
        let path = dir.path().join("Scripts/yt-dlp.exe");
        let site = dir.path().join("Lib/site-packages");
        let dist = site.join("yt_dlp-1.0.dist-info");
        fs::create_dir_all(path.parent().unwrap()).unwrap();
        fs::create_dir_all(&dist).unwrap();
        fs::write(&path, b"launcher").unwrap();
        fs::write(dist.join("INSTALLER"), "pip\n").unwrap();
        let digest = URL_SAFE_NO_PAD.encode(Sha256::digest(b"launcher"));
        let record = format!("../../Scripts/yt-dlp.exe,sha256={digest},8\r\n");
        fs::write(dist.join("RECORD"), record).unwrap();
        assert_eq!(owns_launcher(&site, &path), Some(true));
        fs::write(&path, b"replaced").unwrap();
        assert_eq!(owns_launcher(&site, &path), Some(false));
        fs::write(dist.join("direct_url.json"), "{}").unwrap();
        assert!(owns_launcher(&site, &path).is_none());
    }
}
