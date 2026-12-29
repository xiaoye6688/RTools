//! 本地插件目录、启停标记和运行前的状态验证。

use rtools_i18n::{tr, trf};
use rtools_market::{
    Runtime,
    managed::{self, Receipt},
};
use rtools_plugins::extension::Extension;
use rtools_store::{Item, data_dir};
use std::{
    fs,
    io::ErrorKind,
    path::{Path, PathBuf},
};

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
        Err(e) => return Err(trf!("无法检查插件状态 · {}", e)),
        Ok(meta) => meta,
    };
    #[cfg(windows)]
    {
        use std::os::windows::fs::MetadataExt;
        if meta.file_attributes() & 0x400 != 0 {
            return Err(tr("不能通过重解析点管理插件").into());
        }
    }
    if !meta.is_dir() || meta.is_symlink() {
        return Err(tr("插件管理目录无效").into());
    }
    Ok(true)
}

fn check_dir(dir: &Path) -> Result<(), String> {
    if plain_dir(dir.parent().ok_or_else(|| tr("插件路径无效"))?)? && plain_dir(dir)? {
        Ok(())
    } else {
        Err(tr("插件目录已变化，请刷新").into())
    }
}

fn status(dir: &Path, runtime: Runtime, id: &str) -> Result<(State, Option<Receipt>), String> {
    check_dir(dir)?;
    let receipt = managed::receipt(dir)?;
    match &receipt {
        Some(r) if r.id == id && r.runtime == runtime => (),
        Some(_) => return Err(tr("插件安装来源冲突").into()),
        None => return Ok((State::Manual, None)),
    }
    let state = if plain_dir(&dir.join(managed::MARKER).join(DISABLED))? {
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
    pub(super) utools: bool,
    pub(super) commands: Vec<String>,
    pub(super) extension: Extension,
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
            utools: false,
            commands: Vec::new(),
            extension: Extension::default(),
        }
    }

    fn unchanged(&self) -> Result<bool, String> {
        let id = self
            .item
            .target
            .split_once(':')
            .ok_or_else(|| tr("插件 ID 无效"))?
            .1;
        let (state, receipt) = status(&self.dir, self.runtime, id)?;
        Ok(self.state == state && self.receipt == receipt)
    }

    pub(super) fn toggle(&self) -> Result<(), String> {
        if !self.state.manageable() || !self.unchanged()? {
            return Err(tr("插件状态已变化，请刷新").into());
        }
        let flag = self.dir.join(managed::MARKER).join(DISABLED);
        if self.state == State::Disabled {
            fs::remove_dir(flag)
        } else {
            fs::create_dir(flag)
        }
        .map_err(|e| trf!("无法更改插件状态 · {}", e))
    }

    pub(super) fn verify(&self) -> Result<(), String> {
        if !self.state.available()
            || !self.unchanged()?
            || (self.receipt.is_some() && managed::inspect(&self.dir)? != self.receipt)
        {
            return Err(tr("插件已停用或状态已变化，请刷新").into());
        }
        if self.runtime == Runtime::Js {
            let (_, id) = self
                .item
                .target
                .split_once(':')
                .ok_or_else(|| tr("插件 ID 无效"))?;
            self.extension.verify(&self.dir, id)?;
            if self.state != State::Manual && self.extension.local_only() {
                return Err(tr("扩展权限仅限手动安装的本地插件").into());
            }
        }
        Ok(())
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
        // 旧市场安装不再注册，连同停用标记和用户数据留在原处。
        .filter(|p| {
            matches!(
                p.dir.join(".ztools-market-v1").symlink_metadata(),
                Err(e) if e.kind()==ErrorKind::NotFound
            )
        })
        .map(|p| {
            let mut plugin = Plugin::new(Runtime::Js, p.dir, p.id, p.name, p.description);
            plugin.utools = !p.commands.is_empty();
            plugin.commands = if plugin.utools {
                p.commands
            } else {
                p.extension.commands.clone()
            };
            plugin.extension = p.extension;
            if plugin.state != State::Manual && plugin.extension.local_only() {
                plugin.state = State::Invalid;
            }
            plugin
        });
    let wasm = rtools_wasm::discover_installed(js_root, wasm_root)
        .into_iter()
        .map(|p| Plugin::new(Runtime::Wasm, p.dir, p.id, p.name, p.description));
    let mut plugins: Vec<_> = js.chain(wasm).collect();
    // 固定项只保存类型和 ID。同一入口的多个副本可能拥有不同的本机权限。
    let mut counts = std::collections::HashMap::new();
    for p in &plugins {
        *counts.entry(p.item.target.clone()).or_insert(0) += 1;
    }
    for p in &mut plugins {
        if counts[&p.item.target] > 1 {
            p.state = State::Invalid;
            p.description = tr("插件 ID 冲突，请移除重复副本或更改本地插件 ID 后刷新。").into();
        }
    }
    plugins.sort_by(|a, b| {
        a.item
            .name
            .cmp(&b.item.name)
            .then(a.item.target.cmp(&b.item.target))
    });
    plugins
}
