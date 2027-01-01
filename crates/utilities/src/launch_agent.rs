//! 用户级 LaunchAgent 文件。保持已有格式，在临时目录内也能测试完整的读写过程。
use rtools_i18n::tr;
use std::{
    fs::{self, File},
    io::{ErrorKind, Read, Write},
    path::{Path, PathBuf},
};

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

pub(crate) struct LaunchAgent {
    pub file: PathBuf,
    contents: String,
}

impl LaunchAgent {
    pub fn new(home: &Path, exe: &Path) -> Result<Self, String> {
        if !home.is_absolute() {
            return Err(tr("用户目录不可用").into());
        }
        Ok(Self {
            file: home
                .join("Library/LaunchAgents")
                .join(format!("{LABEL}.plist")),
            contents: launch_agent(exe)?,
        })
    }

    pub fn registered(&self) -> Result<bool, String> {
        let meta = match self.file.symlink_metadata() {
            Err(e) if e.kind() == ErrorKind::NotFound => return Ok(false),
            other => other.map_err(|e| e.to_string())?,
        };
        let conflict = tr("已有其他启动配置，请先检查登录项");
        if !meta.is_file() || meta.len() != self.contents.len() as u64 {
            return Err(conflict.into());
        }
        let mut data = Vec::new();
        File::open(&self.file)
            .and_then(|f| f.take(meta.len() + 1).read_to_end(&mut data))
            .map_err(|e| e.to_string())?;
        if data != self.contents.as_bytes() {
            return Err(conflict.into());
        }
        Ok(true)
    }

    pub fn write(&self, enabled: bool) -> Result<(), String> {
        if self.registered()? == enabled {
            return Ok(());
        }
        if !enabled {
            return fs::remove_file(&self.file).map_err(|e| e.to_string());
        }
        let dir = self.file.parent().ok_or(tr("启动目录无效"))?;
        fs::create_dir_all(dir).map_err(|e| e.to_string())?;
        // 同目录私有临时文件写完整后才发布。并发创建的同名配置不能被覆盖。
        let mut out = tempfile::NamedTempFile::new_in(dir).map_err(|e| e.to_string())?;
        out.write_all(self.contents.as_bytes())
            .and_then(|_| out.as_file().sync_all())
            .map_err(|e| e.to_string())?;
        out.persist_noclobber(&self.file)
            .map_err(|e| e.error.to_string())?;
        Ok(())
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn launch_arguments_are_separate_and_xml_escaped() {
        let path = std::env::temp_dir().join("工具 & <App>").join("RTools");
        let xml = launch_agent(&path).unwrap();
        assert!(xml.contains("工具 &amp; &lt;App&gt;"));
        assert!(xml.contains("RTools</string><string>--background</string>"));
        assert!(launch_agent(Path::new("RTools")).is_err());
    }

    #[test]
    fn settings_only_add_and_remove_our_exact_plist() {
        let root = tempfile::tempdir().unwrap();
        let home = root.path();
        let agent = LaunchAgent::new(home, &home.join("RTools 启动")).unwrap();
        assert_eq!(agent.registered(), Ok(false));
        assert!(!home.join("Library").exists());
        agent.write(true).unwrap();
        agent.write(true).unwrap();
        assert_eq!(agent.registered(), Ok(true));
        assert!(
            agent
                .file
                .ends_with("Library/LaunchAgents/io.github.xiaoye6688.rtools.plist")
        );
        #[cfg(unix)]
        {
            use std::os::unix::fs::PermissionsExt;
            assert_eq!(
                agent.file.metadata().unwrap().permissions().mode() & 0o077,
                0
            );
        }

        let other = LaunchAgent::new(home, &home.join("RTools 其他")).unwrap();
        assert!(other.registered().is_err());
        assert!(other.write(true).is_err());
        assert!(other.write(false).is_err());
        assert_eq!(agent.registered(), Ok(true));
        agent.write(false).unwrap();
        agent.write(false).unwrap();
        assert_eq!(agent.registered(), Ok(false));

        fs::write(&agent.file, [0xff, 0xf0]).unwrap();
        assert!(agent.write(true).is_err());
        assert!(agent.write(false).is_err());
        assert_eq!(fs::read(&agent.file).unwrap(), [0xff, 0xf0]);
    }

    #[test]
    #[cfg(unix)]
    fn symlink_to_matching_plist_is_left_alone() {
        let root = tempfile::tempdir().unwrap();
        let agent = LaunchAgent::new(root.path(), &root.path().join("rtools")).unwrap();
        agent.write(true).unwrap();
        let saved = root.path().join("other.plist");
        fs::rename(&agent.file, &saved).unwrap();
        std::os::unix::fs::symlink(&saved, &agent.file).unwrap();
        assert!(agent.write(false).is_err());
        assert!(agent.file.is_symlink());
        assert!(saved.is_file());
    }
}
