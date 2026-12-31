//! 识别工具所属的安装渠道。只读发现，用户核对路径后才可执行固定的更新命令。
#[cfg(unix)]
mod brew;
#[cfg(windows)]
mod pip;
#[cfg(test)]
mod tests;
#[cfg(windows)]
mod winget;

use super::{Tool, installed, online};
use rtools_i18n::tr;
use std::{
    fs::File,
    io::Read,
    path::{Component, Path, PathBuf},
    process::Command,
    sync::atomic::AtomicBool,
    time::Duration,
};

const FAILED: &str = "包管理器未能完成更新，请在原安装渠道检查版本";
const LIMIT: Duration = Duration::from_secs(15 * 60);

#[derive(Debug, Clone, PartialEq, Eq)]
pub(super) enum Routing {
    Direct,
    Managed(Package),
    Blocked,
}

#[derive(Debug, Clone, PartialEq, Eq)]
pub(super) struct Package {
    tool: Tool,
    target: PathBuf,
    manager: Manager,
}

#[derive(Debug, Clone, PartialEq, Eq)]
enum Manager {
    #[cfg(windows)]
    WinGet(PathBuf),
    #[cfg(windows)]
    Pip(PathBuf),
    #[cfg(unix)]
    Brew(PathBuf),
}

fn reserved(path: &Path) -> bool {
    path.iter().any(|part| {
        let name = part.to_string_lossy().to_ascii_lowercase();
        matches!(
            name.as_str(),
            "winget"
                | "windowsapps"
                | "chocolatey"
                | "scoop"
                | "shims"
                | "pipx"
                | "scripts"
                | "site-packages"
                | "venv"
                | ".venv"
                | ".virtualenvs"
                | ".pyenv"
                | "anaconda3"
                | "miniconda3"
                | "cellar"
                | "homebrew"
                | "caskroom"
                | "macports"
        ) || name.ends_with(".app")
    }) || ["/usr/bin", "/opt/local", "/System", "/Library/Apple"]
        .iter()
        .any(|prefix| path.starts_with(prefix))
}

/// 仅对已确认的已安装包执行定向升级。未知链接、包管理器目录和脚本不得按单文件覆盖。
pub(super) fn route(tool: Tool, path: &Path) -> Routing {
    if !installed::local(path)
        || path.file_name().and_then(|n| n.to_str()) != Some(tool.filename())
        || path.components().any(|c| matches!(c, Component::ParentDir))
        || !path.is_file()
    {
        return Routing::Blocked;
    }
    #[cfg(windows)]
    let manager = winget::manager(tool, path)
        .map(Manager::WinGet)
        .or_else(|| pip::interpreter(tool, path).map(Manager::Pip));
    #[cfg(unix)]
    let manager = brew::manager(tool, path).map(Manager::Brew);
    if let Some(manager) = manager {
        return Routing::Managed(Package {
            tool,
            target: path.into(),
            manager,
        });
    }
    let Ok(resolved) = path.canonicalize() else {
        return Routing::Blocked;
    };
    if reserved(path)
        || reserved(&resolved)
        || !path.symlink_metadata().is_ok_and(|m| m.is_file())
        || path.parent().and_then(Path::parent).is_some_and(|root| {
            root.join("pyvenv.cfg").exists() || root.join("conda-meta").exists()
        })
    {
        return Routing::Blocked;
    }
    // 例如用户目录下 pip 创建的 Python 入口脚本，切勿用另一种分发方式覆盖。
    let mut header = [0; 2];
    if File::open(path)
        .and_then(|mut f| f.read_exact(&mut header))
        .is_err()
        || header == *b"#!"
    {
        return Routing::Blocked;
    }
    Routing::Direct
}

#[cfg(windows)]
pub(in crate::launcher::super_panel::media) fn refreshed(
    tool: Tool,
    previous: &Path,
) -> Option<PathBuf> {
    winget::refreshed(tool, previous)
}

impl Package {
    pub(super) fn name(&self) -> &'static str {
        match self.manager {
            #[cfg(windows)]
            Manager::WinGet(_) => "WinGet",
            #[cfg(windows)]
            Manager::Pip(_) => "pip",
            #[cfg(unix)]
            Manager::Brew(_) => "Homebrew",
        }
    }

    /// 已有路径优先。WinGet 的版本目录消失后只能在原包下寻找唯一的新程序。
    pub(super) fn target(&self) -> Option<PathBuf> {
        #[cfg(windows)]
        let path = if matches!(self.manager, Manager::WinGet(_)) && !self.target.is_file() {
            refreshed(self.tool, &self.target)?
        } else {
            self.target.clone()
        };
        #[cfg(unix)]
        let path = self.target.clone();
        // 包管理器更新完再确认一次渠道。禁止探测期间被换成链接或陌生脚本的文件。
        match route(self.tool, &path) {
            Routing::Managed(next) if next.manager == self.manager => Some(path),
            _ => None,
        }
    }

    fn command(&self) -> Command {
        match &self.manager {
            #[cfg(windows)]
            Manager::WinGet(path) => winget::command(self.tool, path),
            #[cfg(windows)]
            Manager::Pip(path) => pip::command(path),
            #[cfg(unix)]
            Manager::Brew(path) => brew::command(self.tool, path),
        }
    }

    pub(super) fn update(&self) -> Result<(), String> {
        if route(self.tool, &self.target) != Routing::Managed(self.clone()) {
            return Err(tr(FAILED).into());
        }
        let cwd = tempfile::tempdir().map_err(|_| tr(FAILED))?;
        let mut cmd = self.command();
        cmd.current_dir(cwd.path());
        #[cfg(windows)]
        if matches!(self.manager, Manager::WinGet(_)) {
            return winget::run(cmd);
        }
        online::process::run(cmd, &AtomicBool::new(false), LIMIT, FAILED).map(|_| ())
    }
}
