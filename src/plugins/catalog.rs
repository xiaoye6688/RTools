//! 本地插件目录、启停标记和运行前的状态验证。

use super::Output;
use rtools_plugins::View;
use rtools_store::{Item, data_dir};
use std::{
    fs,
    io::ErrorKind,
    path::{Path, PathBuf},
    sync::Arc,
};

// 市场解包器禁止以点开头的路径。此目录仅由本界面在新安装成功时创建。
pub(super) const MANAGED: &str = ".ztools-market-v1";
pub(super) const DISABLED: &str = "disabled";

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Runtime {
    Js,
    Wasm,
}

impl Runtime {
    pub(super) fn root(self) -> PathBuf {
        data_dir().join(match self {
            Self::Js => "plugins",
            Self::Wasm => "wasm-plugins",
        })
    }

    pub(super) fn label(self) -> &'static str {
        match self {
            Self::Js => "JS",
            Self::Wasm => "WASM",
        }
    }
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub(super) enum State {
    Manual,
    Enabled,
    Disabled,
    Invalid,
}

impl State {
    pub(super) fn available(self) -> bool {
        matches!(self, Self::Manual | Self::Enabled)
    }

    pub(super) fn manageable(self) -> bool {
        matches!(self, Self::Enabled | Self::Disabled)
    }
}

fn plain_dir(path: &Path) -> Result<bool, String> {
    let meta = match fs::symlink_metadata(path) {
        Err(e) if e.kind() == ErrorKind::NotFound => return Ok(false),
        Err(e) => return Err(format!("无法检查插件状态 · {e}")),
        Ok(meta) => meta,
    };
    #[cfg(windows)]
    {
        use std::os::windows::fs::MetadataExt;
        if meta.file_attributes() & 0x400 != 0 {
            return Err("不能通过重解析点管理插件".into());
        }
    }
    if !meta.is_dir() || meta.is_symlink() {
        return Err("插件管理目录无效".into());
    }
    Ok(true)
}

fn check_dir(dir: &Path) -> Result<(), String> {
    if plain_dir(dir.parent().ok_or("插件路径无效")?)? && plain_dir(dir)? {
        Ok(())
    } else {
        Err("插件目录已变化，请刷新".into())
    }
}

pub(super) fn register(dir: &Path) -> Result<(), String> {
    check_dir(dir)?;
    fs::create_dir(dir.join(MANAGED)).map_err(|e| format!("未能创建管理标记 · {e}"))
}

fn managed_state(dir: &Path) -> Result<State, String> {
    check_dir(dir)?;
    let marker = dir.join(MANAGED);
    if !plain_dir(&marker)? {
        Ok(State::Manual)
    } else if plain_dir(&marker.join(DISABLED))? {
        Ok(State::Disabled)
    } else {
        Ok(State::Enabled)
    }
}

#[derive(Debug, Clone)]
pub struct Plugin {
    pub(super) item: Item,
    pub(super) runtime: Runtime,
    pub(super) dir: PathBuf,
    pub(super) description: String,
    pub(super) state: State,
}

impl Plugin {
    // 只增删我们自己的空标记目录。插件本体和独立数据目录一律保留。
    pub(super) fn toggle(&self) -> Result<(), String> {
        if self.runtime != Runtime::Js
            || !self.state.manageable()
            || managed_state(&self.dir)? != self.state
        {
            return Err("插件状态已变化，请刷新".into());
        }
        let flag = self.dir.join(MANAGED).join(DISABLED);
        if self.state == State::Disabled {
            fs::remove_dir(flag)
        } else {
            fs::create_dir(flag)
        }
        .map_err(|e| format!("无法更改插件状态 · {e}"))
    }

    pub(super) fn execute(&self, input: &str, action: Option<&str>) -> Result<Arc<Output>, String> {
        if !self.state.available()
            || (self.runtime == Runtime::Js && managed_state(&self.dir)? != self.state)
        {
            return Err("插件已停用或状态已变化，请刷新".into());
        }
        let view = match self.runtime {
            Runtime::Js => rtools_plugins::render(&self.dir, input, action)?,
            Runtime::Wasm => View {
                copy: Some(rtools_wasm::run(&self.dir, input)?),
                ..View::default()
            },
        };
        Output::new(view)
    }
}

pub(super) fn discover() -> Vec<Plugin> {
    discover_in(&Runtime::Js.root(), &Runtime::Wasm.root())
}

pub(super) fn discover_in(js_root: &Path, wasm_root: &Path) -> Vec<Plugin> {
    let js = rtools_plugins::discover(js_root)
        .into_iter()
        .map(|p| Plugin {
            item: Item {
                name: p.name,
                target: format!("plugin:{}", p.id),
            },
            runtime: Runtime::Js,
            state: managed_state(&p.dir).unwrap_or(State::Invalid),
            dir: p.dir,
            description: p.description,
        });
    let wasm = rtools_wasm::discover(wasm_root)
        .into_iter()
        .map(|p| Plugin {
            item: Item {
                name: p.name,
                target: format!("wasm:{}", p.id),
            },
            runtime: Runtime::Wasm,
            state: State::Manual,
            dir: p.dir,
            description: p.description,
        });
    let mut plugins: Vec<_> = js.chain(wasm).collect();
    plugins.sort_by(|a, b| {
        a.item
            .name
            .cmp(&b.item.name)
            .then(a.item.target.cmp(&b.item.target))
    });
    plugins
}
