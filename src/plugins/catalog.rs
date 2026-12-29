//! 本地插件目录、启停标记和运行前的状态验证。

use super::Output;
use rtools_market::{
    Runtime,
    managed::{self, Receipt},
};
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

pub(super) fn root(runtime: Runtime) -> PathBuf {
    data_dir().join(match runtime {
        Runtime::Js => "plugins",
        Runtime::Wasm => "wasm-plugins",
    })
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

fn status(dir: &Path, runtime: Runtime, id: &str) -> Result<(State, Option<Receipt>), String> {
    check_dir(dir)?;
    let receipt = managed::receipt(dir)?;
    let legacy = runtime == Runtime::Js && plain_dir(&dir.join(MANAGED))?;
    let marker = match &receipt {
        Some(r) if !legacy && r.id == id && r.runtime == runtime => managed::MARKER,
        Some(_) => return Err("插件安装来源冲突".into()),
        None if legacy => MANAGED,
        None => return Ok((State::Manual, None)),
    };
    let state = if plain_dir(&dir.join(marker).join(DISABLED))? {
        State::Disabled
    } else {
        State::Enabled
    };
    Ok((state, receipt))
}

#[derive(Debug, Clone)]
pub struct Plugin {
    pub(super) item: Item,
    pub(super) runtime: Runtime,
    pub(super) dir: PathBuf,
    pub(super) description: String,
    pub(super) state: State,
    pub(super) receipt: Option<Receipt>,
}

impl Plugin {
    fn new(runtime: Runtime, dir: PathBuf, id: String, name: String, description: String) -> Self {
        let (state, receipt) = status(&dir, runtime, &id).unwrap_or((State::Invalid, None));
        let prefix = match runtime {
            Runtime::Js => "plugin",
            Runtime::Wasm => "wasm",
        };
        Self {
            item: Item {
                name,
                target: format!("{prefix}:{id}"),
            },
            runtime,
            dir,
            description,
            state,
            receipt,
        }
    }

    fn unchanged(&self) -> Result<bool, String> {
        let id = self.item.target.split_once(':').ok_or("插件 ID 无效")?.1;
        let (state, receipt) = status(&self.dir, self.runtime, id)?;
        Ok(self.state == state && self.receipt == receipt)
    }

    pub(super) fn toggle(&self) -> Result<(), String> {
        if !self.state.manageable() || !self.unchanged()? {
            return Err("插件状态已变化，请刷新".into());
        }
        let marker = if self.receipt.is_some() {
            managed::MARKER
        } else {
            MANAGED
        };
        let flag = self.dir.join(marker).join(DISABLED);
        if self.state == State::Disabled {
            fs::remove_dir(flag)
        } else {
            fs::create_dir(flag)
        }
        .map_err(|e| format!("无法更改插件状态 · {e}"))
    }

    pub(super) fn execute(&self, input: &str, action: Option<&str>) -> Result<Arc<Output>, String> {
        if !self.state.available()
            || !self.unchanged()?
            || (self.receipt.is_some() && managed::inspect(&self.dir)? != self.receipt)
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
    discover_in(&root(Runtime::Js), &root(Runtime::Wasm))
}

pub(super) fn recover() -> Result<(), String> {
    for runtime in [Runtime::Js, Runtime::Wasm] {
        managed::recover(&root(runtime))?;
    }
    Ok(())
}

pub(super) fn discover_in(js_root: &Path, wasm_root: &Path) -> Vec<Plugin> {
    let js = rtools_plugins::discover(js_root)
        .into_iter()
        .map(|p| Plugin::new(Runtime::Js, p.dir, p.id, p.name, p.description));
    let wasm = rtools_wasm::discover(wasm_root)
        .into_iter()
        .map(|p| Plugin::new(Runtime::Wasm, p.dir, p.id, p.name, p.description));
    let mut plugins: Vec<_> = js.chain(wasm).collect();
    plugins.sort_by(|a, b| {
        a.item
            .name
            .cmp(&b.item.name)
            .then(a.item.target.cmp(&b.item.target))
    });
    plugins
}
