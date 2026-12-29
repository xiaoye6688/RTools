//! RTools 纯文本 WASM 插件。每次调用都创建独立的解释器实例，不提供宿主导入或 WASI。
#![forbid(unsafe_code)]

use rtools_i18n::{tr, trf};
use serde::Deserialize;
use std::fs::{self, File, Metadata};
use std::io::Read;
use std::path::{Path, PathBuf};
use wasmi::{Config, EnforcedLimits, Engine, Linker, Module, Store, StoreLimitsBuilder, TrapCode};

const MAX_MANIFEST: usize = 8 * 1024;
const MAX_MODULE: usize = 2 * 1024 * 1024;
const MAX_MEMORY: usize = 8 * 1024 * 1024;
const MAX_INPUT: usize = 64 * 1024;
const MAX_OUTPUT: usize = 256 * 1024;
const FUEL: u64 = 10_000_000;

#[derive(Clone, Debug)]
pub struct Plugin {
    pub id: String,
    pub name: String,
    pub description: String,
    pub dir: PathBuf,
}

#[derive(Deserialize)]
#[serde(deny_unknown_fields)]
struct Manifest {
    abi: u32,
    id: String,
    name: String,
    #[serde(default)]
    description: String,
}

// 拒绝符号链接，以及 Windows 上的目录联接和其他重解析点。
fn metadata(path: &Path) -> Result<Metadata, String> {
    let meta = fs::symlink_metadata(path).map_err(|_| tr("找不到插件目录或文件"))?;
    #[cfg(windows)]
    {
        use std::os::windows::fs::MetadataExt;
        if meta.file_attributes() & 0x400 != 0 {
            return Err(tr("插件目录和文件不能是重解析点").into());
        }
    }
    if meta.is_symlink() {
        return Err(tr("插件目录和文件不能是符号链接").into());
    }
    Ok(meta)
}

fn check_file(file: &Path, limit: usize) -> Result<(), String> {
    let meta = metadata(file)?;
    if !meta.is_file() || meta.len() == 0 || meta.len() > limit as u64 {
        return Err(trf!("插件文件必须为非空普通文件且不能超过 {} 字节", limit));
    }
    Ok(())
}

fn read_file(file: &Path, limit: usize) -> Result<Vec<u8>, String> {
    check_file(file, limit)?;
    let mut data = Vec::new();
    // 再限制实际读取量，避免检查后文件变大。
    File::open(file)
        .and_then(|f| f.take(limit as u64 + 1).read_to_end(&mut data))
        .map_err(|_| tr("无法读取插件文件"))?;
    if data.len() > limit {
        return Err(tr("插件文件超过大小限制").into());
    }
    Ok(data)
}

fn read_plugin(dir: &Path) -> Result<Plugin, String> {
    if !metadata(dir)?.is_dir() {
        return Err(tr("插件需要独立的子目录").into());
    }
    let bytes = read_file(&dir.join("plugin.json"), MAX_MANIFEST)?;
    let manifest: Manifest =
        serde_json::from_slice(&bytes).map_err(|_| tr("插件清单格式不正确"))?;
    let Manifest {
        id,
        name,
        description,
        abi,
    } = manifest;
    if abi != 1 {
        return Err(tr("仅支持 RTools WASM ABI 1").into());
    }
    if id.is_empty()
        || id.len() > 64
        || !id
            .bytes()
            .all(|b| b.is_ascii_lowercase() || b.is_ascii_digit() || b == b'-' || b == b'_')
        || dir.file_name().and_then(|s| s.to_str()) != Some(&id)
    {
        return Err(tr("插件 ID 无效或与目录名不符").into());
    }
    if name.trim().is_empty()
        || name.chars().count() > 64
        || description.chars().count() > 256
        || name
            .chars()
            .chain(description.chars())
            .any(char::is_control)
    {
        return Err(tr("插件名称或描述无效").into());
    }
    Ok(Plugin {
        id,
        name: name.trim().into(),
        description: description.trim().into(),
        dir: dir.into(),
    })
}

/// 枚举直接子目录。只读取清单和文件元数据，发现插件时不编译、不执行。
pub fn discover(root: &Path) -> Vec<Plugin> {
    if !metadata(root).is_ok_and(|m| m.is_dir()) {
        return Vec::new();
    }
    let Ok(dirs) = fs::read_dir(root) else {
        return Vec::new();
    };
    let mut plugins: Vec<_> = dirs
        .flatten()
        .filter_map(|entry| read_plugin(&entry.path()).ok())
        .filter(|p| check_file(&p.dir.join("plugin.wasm"), MAX_MODULE).is_ok())
        .collect();
    plugins.sort_unstable_by(|a, b| a.id.cmp(&b.id));
    plugins
}

/// 同时发现通用 plugins 里的手动安装和原有 WASM 目录。已占用的旧入口优先，
/// 避免另一份本地副本绕过市场的停用状态。只读目录，不迁移或运行插件。
pub fn discover_installed(shared: &Path, legacy: &Path) -> Vec<Plugin> {
    let mut plugins = discover(legacy);
    plugins.extend(discover(shared).into_iter().filter(|plugin| {
        [
            legacy.join(&plugin.id),
            plugin.dir.join(".ztools-market-v1"),
            plugin.dir.join(".rtools-market-v1"),
        ].iter().all(|path| matches!(path.symlink_metadata(), Err(e) if e.kind() == std::io::ErrorKind::NotFound))
    }));
    plugins.sort_unstable_by(|a, b| a.id.cmp(&b.id));
    plugins
}

/// 使用默认界面语言 zh-CN 执行已选择的插件，其他约束见 [run_localized]。
pub fn run(dir: &Path, input: &str) -> Result<String, String> {
    run_localized(dir, input, "zh-CN")
}

/// 重新检查清单和模块，在新实例中执行文本转换。界面语言由宿主解析为
/// BCP 47 标签，只有导出 rtools_set_language 的插件会收到该标签。
/// 输入、语言、插件格式不符合要求或执行超出资源限制时返回错误。
pub fn run_localized(dir: &Path, input: &str, language: &str) -> Result<String, String> {
    if input.len() > MAX_INPUT {
        return Err(tr("输入不能超过 64 KiB").into());
    }
    if language.len() > 64
        || language
            .split('-')
            .any(|part| part.is_empty() || !part.bytes().all(|b| b.is_ascii_alphanumeric()))
    {
        return Err(tr("插件界面语言标签无效").into());
    }
    read_plugin(dir)?;
    let bytes = read_file(&dir.join("plugin.wasm"), MAX_MODULE)?;
    execute(&bytes, input, language)
}

fn execution_error(error: wasmi::Error) -> String {
    if error.as_trap_code() == Some(TrapCode::OutOfFuel) {
        tr("插件已用完执行预算").to_owned()
    } else {
        trf!("WASM 执行失败（{}）", error)
    }
}

fn execute(bytes: &[u8], input: &str, language: &str) -> Result<String, String> {
    let mut config = Config::default();
    config
        .enforced_limits(EnforcedLimits::strict())
        .wasm_multi_memory(false)
        .set_max_recursion_depth(128)
        .set_max_stack_height(256 * 1024)
        .consume_fuel(true);
    let engine = Engine::new(&config);
    let module = Module::new(&engine, bytes).map_err(|_| tr("模块无效或超出结构限制"))?;
    if module.imports().next().is_some() {
        return Err(tr("纯文本插件不允许导入宿主函数、内存或 WASI").into());
    }
    let limits = StoreLimitsBuilder::new()
        .memory_size(MAX_MEMORY)
        .table_elements(4096)
        .instances(1)
        .memories(1)
        .tables(1)
        .trap_on_grow_failure(true)
        .build();
    let mut store = Store::new(&engine, limits);
    store.limiter(|limits| limits);
    // 在实例化之前设置，确保启动代码、语言设置、输入分配与运算共享同一份预算。
    store.set_fuel(FUEL).map_err(execution_error)?;
    let instance = Linker::new(&engine)
        .instantiate_and_start(&mut store, &module)
        .map_err(execution_error)?;
    let memory = instance
        .get_memory(&store, "memory")
        .ok_or_else(|| tr("插件未导出 memory"))?;
    let alloc = instance
        .get_typed_func::<i32, i32>(&store, "alloc")
        .map_err(|_| tr("插件需要导出 alloc(i32) -> i32"))?;
    let run = instance
        .get_typed_func::<(i32, i32), i64>(&store, "run")
        .map_err(|_| tr("插件需要导出 run(i32, i32) -> i64"))?;

    // 标签只在回调内有效。插件可在下一次 alloc 时复用同一块内存。
    if instance.get_export(&store, "rtools_set_language").is_some() {
        let setter = instance
            .get_typed_func::<(i32, i32), ()>(&store, "rtools_set_language")
            .map_err(|_| tr("插件的 rtools_set_language 需要签名 (i32, i32) -> ()"))?;
        let len = language.len() as i32;
        let ptr = alloc.call(&mut store, len).map_err(execution_error)?;
        memory
            .write(&mut store, ptr as u32 as usize, language.as_bytes())
            .map_err(|_| tr("插件语言地址越界"))?;
        setter
            .call(&mut store, (ptr, len))
            .map_err(execution_error)?;
    }

    let len = input.len() as i32;
    let ptr = alloc.call(&mut store, len).map_err(execution_error)?;
    memory
        .write(&mut store, ptr as u32 as usize, input.as_bytes())
        .map_err(|_| tr("插件输入地址越界"))?;
    let packed = run.call(&mut store, (ptr, len)).map_err(execution_error)? as u64;
    // ABI 1 用高 32 位表示字节偏移、低 32 位表示字节数，允许原地处理。
    let offset = (packed >> 32) as usize;
    let len = packed as u32 as usize;
    if len > MAX_OUTPUT {
        return Err(tr("插件输出超过 256 KiB").into());
    }
    let end = offset
        .checked_add(len)
        .ok_or_else(|| tr("插件输出地址溢出"))?;
    let output = memory
        .data(&store)
        .get(offset..end)
        .ok_or_else(|| tr("插件输出地址越界"))?;
    std::str::from_utf8(output)
        .map(str::to_owned)
        .map_err(|_| tr("插件输出不是 UTF-8 文本").into())
}
