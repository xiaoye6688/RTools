//! 解析隔离自检参数，校验数据目录并选择对应的样例。
use super::{Run, capture, pages::PAGES, search};
#[cfg(feature = "legacy-js")]
use super::{market, utools};
use std::{env, fs, path::PathBuf, process};

// 通过子进程传递隔离配置，不改当前终端的环境，也不允许无效参数回落到日常实例。
fn isolated_dir() -> PathBuf {
    let requested = env::var_os("RTOOLS_DATA_DIR")
        .filter(|v| !v.is_empty())
        .map(PathBuf::from);
    if requested.is_none() || env::var_os("RTOOLS_NO_HOTKEYS").as_deref() != Some("1".as_ref()) {
        let dir = requested.unwrap_or_else(|| {
            env::current_dir()
                .expect("读取运行目录")
                .join("target")
                .join("rtools-smoke")
                .join(format!(
                    "{}-{}",
                    chrono::Local::now().format("%Y%m%d-%H%M%S-%3f"),
                    process::id()
                ))
        });
        let mut child = process::Command::new(env::current_exe().expect("读取当前程序路径"));
        #[cfg(windows)]
        {
            use std::os::windows::process::CommandExt;
            // CREATE_NO_WINDOW，调试版通过隔离子进程运行时也不创建控制台。
            child.creation_flags(0x0800_0000);
        }
        let status = child
            .args(env::args_os().skip(1))
            .env("RTOOLS_DATA_DIR", dir)
            .env("RTOOLS_NO_HOTKEYS", "1")
            .status()
            .expect("启动隔离自检");
        process::exit(status.code().unwrap_or(1));
    }
    let dir = requested.expect("已提供独立数据目录");
    if !dir.is_absolute()
        || fs::create_dir_all(&dir).is_err()
        || !fs::read_dir(&dir).is_ok_and(|mut files| files.next().is_none())
    {
        eprintln!("自检需要可写的空目录和绝对路径，已停止，未启动日常实例。");
        process::exit(2);
    }
    eprintln!("自检截图索引 {}", dir.join("index.html").display());
    dir
}

impl Run {
    pub fn from_env() -> Option<Self> {
        if !env::args_os().any(|arg| arg == "--smoke-test") {
            if env::args_os()
                .skip(1)
                .any(|a| a.to_string_lossy().starts_with("--smoke-"))
            {
                eprintln!("请在专项自检参数前加上 --smoke-test，已停止，未启动日常实例。");
                process::exit(2);
            }
            return None;
        }
        let dir = isolated_dir();
        if env::args_os().any(|a| a == "--smoke-themes") {
            return Some(Self::theme_run(dir));
        }
        if std::env::args().any(|a| a == "--smoke-capture") {
            return Some(Self {
                dir,
                pages: capture::PAGES.to_vec(),
                frame: 0,
                focus: vec![],
            });
        }
        if std::env::args().any(|a| a == "--smoke-language") {
            return Some(Self::language_run(dir));
        }
        if std::env::args().any(|a| a == "--smoke-search") {
            return Some(Self {
                dir,
                pages: search::PAGES.to_vec(),
                frame: 0,
                focus: vec![],
            });
        }
        if std::env::args().any(|a| a == "--smoke-panel") {
            let mut run = Self {
                dir,
                pages: vec![
                    "super-text",
                    "super-auto",
                    "super-result",
                    "super-reuse",
                    "super-consent",
                    "super-activity",
                    "super-retry",
                    "super-files",
                    "super-convert",
                    "super-images",
                    "super-batch",
                    "super-pair",
                    "super-compare",
                    "super-json",
                    "super-format",
                    "super-document",
                    "super-hashes",
                    "super-video",
                    "super-audio",
                    "super-url",
                    "super-formats",
                    "super-empty",
                    "super-settings",
                    "super-update",
                    "super-confirm",
                    "super-models",
                    "super-ai",
                    #[cfg(feature = "legacy-js")]
                    "super-plugin",
                    #[cfg(feature = "legacy-js")]
                    "super-permission",
                ],
                frame: 0,
                focus: vec![],
            };
            if run.offscreen() {
                let empty = run
                    .pages
                    .iter()
                    .position(|&page| page == "super-empty")
                    .unwrap();
                run.pages.splice(
                    empty + 1..empty + 1,
                    [
                        "super-empty-up",
                        "super-compact",
                        "super-compact-dark",
                        "super-grid-key",
                        "super-unconfigured",
                    ],
                );
            }
            return Some(run);
        }
        let mut pages = PAGES.to_vec();
        if std::env::args().any(|a| a == "--smoke-ocr") {
            let pos = pages.iter().position(|&x| x == "ocr").unwrap();
            pages.splice(pos + 1..pos + 1, ["ocr-result", "image-reuse"]);
        }
        if std::env::var("RTOOLS_SMOKE_QUERY").is_ok_and(|q| !q.trim().is_empty()) {
            let pos = pages.iter().position(|&x| x == "query").unwrap();
            pages.splice(pos..pos, ["app-search", "search-menu"]);
        }
        #[cfg(feature = "legacy-js")]
        if std::env::args().any(|a| matches!(a.as_str(), "--smoke-market" | "--smoke-utools")) {
            let pos = pages.iter().position(|&x| x == "workspace-dark").unwrap();
            if std::env::args().any(|a| a == "--smoke-utools") {
                pages.splice(pos..pos, utools::PAGES.iter().copied());
            }
            if std::env::args().any(|a| a == "--smoke-market") {
                pages.splice(pos..pos, market::PAGES.iter().copied());
            }
        }
        Some(Self {
            dir,
            pages,
            frame: 0,
            focus: vec![],
        })
    }
}
