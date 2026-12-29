//! 仅供手动安装、逐次授权的本机程序调用。进程限额用于回收资源，不提供系统沙箱。

mod process;
#[cfg(test)]
mod tests;

use crate::{extension::Kind, package};
use rtools_i18n::tr;
use serde_json::Value;
use std::{
    env,
    ffi::OsString,
    fs,
    path::{Path, PathBuf},
    process::Command,
    time::Duration,
};

const INPUT_LIMIT: usize = 32 * 1024 * 1024;
const RUN_LIMIT: Duration = Duration::from_secs(15);
const COMPILE_LIMIT: Duration = Duration::from_secs(45);
const NODE_TS: &str = "TypeScript 需要 Node.js 22.18+、23.6+ 或 24 及以上版本";

/// 在当前用户权限下执行一个已确认的本地插件，可能联网、读写文件或启动程序。
/// 调用方必须先展示风险并获得本次授权，且不得在 UI 线程调用。
/// 标准输入为一行 JSON，成功时返回标准输出。入口不合法、工具缺失、超时或执行失败时返回错误。
pub fn run(dir: &Path, entry: &str, kind: Kind, input: &Value) -> Result<String, String> {
    package::check_file(dir, true)?;
    let dir = fs::canonicalize(dir).map_err(|_| tr("无法打开插件目录"))?;
    let source = package::check_local_entry(&dir, entry)?;
    let extension = source.extension().and_then(|ext| ext.to_str());
    if kind.program().is_none() || !extension.is_some_and(|ext| kind.extensions().contains(&ext)) {
        return Err(tr("本机插件类型与入口扩展名不符").into());
    }
    let mut bytes = serde_json::to_vec(input).map_err(|_| tr("无法编码插件输入"))?;
    if bytes.len() >= INPUT_LIMIT {
        return Err(tr("本机插件输入超过 32 MiB").into());
    }
    bytes.push(b'\n');
    // 以独立环境变量提供语言，方便无 JSON 依赖的 Rust 入口使用。
    let language = crate::session::language_tag(input["language"].as_str().unwrap_or_default());
    let tools = Tools::new(&dir);
    if kind == Kind::Rust {
        return tools.rust(&dir, &source, bytes, language);
    }
    let node = tools
        .resolve("node", &dir)
        .ok_or_else(|| tr("找不到 Node.js，请先安装并加入系统 PATH"))?;
    if kind == Kind::Typescript {
        let mut version = tools.command(&node, &dir);
        version.arg("--version");
        let result = process::capture(version, Vec::new(), Duration::from_secs(5), tr(NODE_TS))?;
        if !supports_typescript(&result) {
            return Err(tr(NODE_TS).into());
        }
    }
    let mut command = tools.command(&node, &dir);
    // Windows canonicalize 产生的扩展路径可能被 Node 的 ESM 解析器拒绝。
    // cwd 已固定为插件目录，使用刚通过逐段校验的相对入口，并阻止选项解析。
    command
        .env("RTOOLS_LANGUAGE", language)
        .arg("--")
        .arg(entry);
    let failure = if kind == Kind::Typescript {
        tr("TypeScript 插件执行失败。请检查入口，仅支持 Node 可直接擦除的类型语法")
    } else {
        tr("Node.js 插件执行失败，请检查入口、模块和本地依赖")
    };
    process::capture(command, bytes, RUN_LIMIT, failure)
}

fn supports_typescript(version: &str) -> bool {
    let mut parts = version.trim().trim_start_matches('v').split('.');
    let mut number = || parts.next().and_then(|part| part.parse::<u32>().ok());
    matches!(
        (number(), number()),
        (Some(22), Some(18..)) | (Some(23), Some(6..)) | (Some(24..), Some(_))
    )
}

/// 只使用绝对路径。跳过插件目录，避免系统在当前目录中解析 node 或 rustc。
struct Tools(Vec<PathBuf>);

impl Tools {
    fn new(dir: &Path) -> Self {
        let mut paths =
            env::split_paths(&env::var_os("PATH").unwrap_or_default()).collect::<Vec<_>>();
        #[cfg(target_os = "macos")]
        paths.extend([
            PathBuf::from("/opt/homebrew/bin"),
            PathBuf::from("/usr/local/bin"),
        ]);
        if let Some(home) = env::home_dir() {
            paths.push(home.join(".cargo").join("bin"));
        }
        Self::from_paths(paths, dir)
    }

    fn from_paths(paths: Vec<PathBuf>, dir: &Path) -> Self {
        Self(
            paths
                .into_iter()
                .filter(|path| path.is_absolute())
                .filter(|path| fs::canonicalize(path).is_ok_and(|p| !p.starts_with(dir)))
                .collect(),
        )
    }

    fn resolve(&self, tool: &str, dir: &Path) -> Option<PathBuf> {
        let executable = format!("{tool}{}", env::consts::EXE_SUFFIX);
        self.0
            .iter()
            .map(|root| root.join(&executable))
            .find(|candidate| {
                // 保留 rustup 等代理程序需要的原始文件名。
                candidate.is_file()
                    && fs::canonicalize(candidate).is_ok_and(|p| !p.starts_with(dir))
            })
    }

    fn command(&self, executable: &Path, cwd: &Path) -> Command {
        let mut command = Command::new(executable);
        command.current_dir(cwd).env_clear();
        command.env(
            "PATH",
            env::join_paths(&self.0).unwrap_or_else(|_| OsString::new()),
        );
        for key in [
            "HOME",
            "USERPROFILE",
            "SYSTEMROOT",
            "WINDIR",
            "SYSTEMDRIVE",
            "TEMP",
            "TMP",
            "TMPDIR",
            "LANG",
        ] {
            if let Some(value) = env::var_os(key) {
                command.env(key, value);
            }
        }
        command
    }

    fn rust(
        &self,
        dir: &Path,
        source: &Path,
        input: Vec<u8>,
        language: &str,
    ) -> Result<String, String> {
        let rustc = self
            .resolve("rustc", dir)
            .ok_or_else(|| tr("未找到 rustc，请先安装 Rust 1.85+ 和链接器"))?;
        let scratch = tempfile::tempdir().map_err(|_| tr("无法创建插件编译临时目录"))?;
        let output = scratch
            .path()
            .join(format!("plugin{}", env::consts::EXE_SUFFIX));
        // 在临时目录调用 rustc，避免误用插件目录的 rust-toolchain.toml 或写入其源码目录。
        let mut compile = self.command(&rustc, scratch.path());
        for key in [
            "RUSTUP_HOME",
            "CARGO_HOME",
            "LIB",
            "LIBPATH",
            "INCLUDE",
            "SDKROOT",
        ] {
            if let Some(value) = env::var_os(key) {
                compile.env(key, value);
            }
        }
        compile
            .env("RUSTUP_AUTO_INSTALL", "0")
            .args([
                "--edition=2024",
                "--crate-name",
                "rtools_plugin",
                "--crate-type=bin",
            ])
            .arg(source)
            .arg("-o")
            .arg(&output);
        process::capture(
            compile,
            Vec::new(),
            COMPILE_LIMIT,
            tr("Rust 编译失败，请检查源码、rustc 1.85+ 和本地链接器"),
        )?;
        let mut command = self.command(&output, dir);
        command.env("RTOOLS_LANGUAGE", language);
        process::capture(command, input, RUN_LIMIT, tr("Rust 插件执行失败"))
    }
}
