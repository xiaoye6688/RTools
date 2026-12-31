use super::window;
use serde::{Deserialize, Serialize};
use serde_json::Value;
use std::{
    io::{self, Read, Write},
    path::{Path, PathBuf},
    process::{Command, Stdio},
    thread,
    time::Duration,
};

const WORKER: &str = "--rtools-webview-worker";
const SMOKE: &str = "--smoke-webview";
const MAX_REQUEST: usize = 24 * 1024 * 1024;

#[derive(Serialize, Deserialize)]
pub(super) struct Request {
    pub dir: PathBuf,
    pub entry: String,
    pub title: String,
    pub input: Value,
    pub origins: Vec<String>,
    pub size: (u32, u32),
    pub profile: PathBuf,
    pub smoke: bool,
}

pub(super) fn run_if_requested() -> bool {
    let Some(arg) = std::env::args_os().nth(1) else {
        return false;
    };
    if arg == SMOKE {
        if let Err(error) = smoke() {
            eprintln!("自定义窗口自检失败，{error}");
            std::process::exit(1);
        }
        println!("自定义窗口自检通过");
        return true;
    }
    if arg != WORKER {
        return false;
    }
    let result = read_request().and_then(run);
    let _ = serde_json::to_writer(io::stdout().lock(), &result);
    true
}

fn read_request() -> Result<Request, String> {
    // 使用长度前缀，主进程在整个窗口生命周期内保持管道打开。内容不进入命令行。
    let mut stdin = io::stdin().lock();
    let mut header = [0u8; 4];
    stdin
        .read_exact(&mut header)
        .map_err(|_| "缺少网页插件请求")?;
    let len = u32::from_le_bytes(header) as usize;
    if len > MAX_REQUEST {
        return Err("网页插件输入过大".into());
    }
    let mut request = vec![0; len];
    stdin
        .read_exact(&mut request)
        .map_err(|_| "网页插件输入不完整")?;
    serde_json::from_slice(&request).map_err(|_| "网页插件请求格式错误".into())
}

fn run(request: Request) -> Result<bool, String> {
    // 父进程意外关闭时也结束网页子进程。此后不再有合法的 stdin 消息。
    thread::Builder::new()
        .spawn(|| {
            let _ = io::stdin().read_exact(&mut [0]);
            std::process::exit(0);
        })
        .map_err(|_| "无法监视网页窗口生命周期")?;
    if request.smoke {
        thread::spawn(|| {
            thread::sleep(Duration::from_secs(25));
            std::process::exit(1);
        });
    }
    window::run(request)
}

pub(super) fn open(
    dir: &Path,
    entry: &str,
    title: &str,
    input: &Value,
    origins: &[String],
    size: (u32, u32),
) -> Result<bool, String> {
    launch(Request {
        dir: dir.to_owned(),
        entry: entry.into(),
        title: title.into(),
        input: input.clone(),
        origins: origins.to_vec(),
        size,
        profile: PathBuf::new(),
        smoke: false,
    })
}

fn launch(mut request: Request) -> Result<bool, String> {
    let profile = tempfile::tempdir().map_err(|_| "无法创建临时网页数据目录")?;
    request.profile = profile.path().to_path_buf();
    let result = invoke(request);
    // WebView2 的浏览器进程退出后才会释放最后几个文件句柄。
    #[cfg(windows)]
    for _ in 0..10 {
        if std::fs::remove_dir_all(profile.path()).is_ok() {
            break;
        }
        thread::sleep(Duration::from_millis(100));
    }
    result
}

fn invoke(request: Request) -> Result<bool, String> {
    let bytes = serde_json::to_vec(&request).map_err(|_| "无法编码网页插件参数")?;
    // 选中文件和截图可能占用数 MiB，无需等到窗口关闭才释放这份副本。
    drop(request);
    if bytes.len() > MAX_REQUEST {
        return Err("网页插件输入过大".into());
    }
    let mut command = Command::new(std::env::current_exe().map_err(|_| "找不到网页运行器")?);
    #[cfg(windows)]
    {
        use std::os::windows::process::CommandExt;
        command.creation_flags(0x08000000); // CREATE_NO_WINDOW，避免弹出控制台。
    }
    let mut child = command
        .arg(WORKER)
        .stdin(Stdio::piped())
        .stdout(Stdio::piped())
        .stderr(Stdio::null())
        .spawn()
        .map_err(|_| "无法启动网页插件窗口")?;
    let mut pipe = child.stdin.take().expect("请求管道已创建");
    if pipe
        .write_all(&(bytes.len() as u32).to_le_bytes())
        .and_then(|_| pipe.write_all(&bytes))
        .is_err()
    {
        let _ = child.kill();
        let _ = child.wait();
        return Err("发送网页窗口参数失败".into());
    }
    drop(bytes);
    let output = child
        .wait_with_output()
        .map_err(|_| "无法等待网页插件退出")?;
    drop(pipe);
    if !output.status.success() {
        return Err("网页窗口意外终止，请检查系统网页运行环境".into());
    }
    serde_json::from_slice(&output.stdout).map_err(|_| "网页窗口未正常返回".to_owned())?
}

/// 仅使用此处的合成页面，验证真实系统引擎加载外部脚本、样式、输入与固定请求。
fn smoke() -> Result<(), String> {
    let dir = tempfile::tempdir().map_err(|_| "无法创建自检目录")?;
    let html = r#"<!doctype html><meta charset="utf-8"><title>RTools 自检</title>
        <link rel="stylesheet" href="test.css"><body>RTools<script src="test.js"></script>"#;
    let js = r#"window.onload = async () => {
        let denied = false;
        try { await fetch("data:text/plain,blocked"); } catch { denied = true; }
        if (denied && getComputedStyle(document.body).color === "rgb(1, 2, 3)"
            && window.rtools.getLanguage() === "ja-JP" && window.rtools.input.language === "ja-JP"
            && window.rtools.input.query === "测试🐈") window.rtools.requestPin();
        window.rtools.close();
    };"#;
    for (file, contents) in [
        ("index.html", html),
        ("test.js", js),
        ("test.css", "body { color: rgb(1,2,3) }"),
    ] {
        std::fs::write(dir.path().join(file), contents).map_err(|_| "无法写入自检页面")?;
    }
    let pin = launch(Request {
        dir: dir.path().to_owned(),
        entry: "index.html".into(),
        title: "自定义插件自检".into(),
        input: serde_json::json!({"query": "测试🐈", "language": "ja-JP"}),
        origins: vec![],
        size: (520, 360),
        profile: PathBuf::new(),
        smoke: true,
    })?;
    if !pin {
        return Err("网页未通过资源或权限验证".into());
    }
    smoke_imported_page()
}

// 使用合成插件验证真实 HTML 导入与事件传递；不读取已装插件或显示窗口。
fn smoke_imported_page() -> Result<(), String> {
    let temp = tempfile::tempdir().map_err(|_| "无法创建自检目录")?;
    let src = temp.path().join("sample");
    let write_error = |_| "无法写入自检页面";
    std::fs::create_dir(&src).map_err(write_error)?;
    let manifest = serde_json::json!({
        "main": "index.html",
        "preload": "preload.js",
        "features": [{"code":"count", "cmds":[{"type":"over", "label":"统计"}]}]
    });
    let html = r#"<!doctype html><meta charset="utf-8"><body><script>
        utools.onPluginReady(() => { window.initialized = true; });
        window.onload = async () => {
            try {
                const action = window.received;
                if (action?.code !== "count" || action.type !== "over" ||
                    action.payload !== "Hello 世界" || utools.getLanguage() !== "zh-CN" ||
                    utools.copyText("preview only") || utools.getAppName() !== "RTools" ||
                    utools.getWindowType() !== "detach" || utools.isDev() || !utools.getAppVersion()) return;
                const { db, dbStorage } = utools;
                if (window.rtools.input.first) {
                    if (db.get("list") || dbStorage.getItem("count")) return;
                    const result = db.put({ _id: "list", data: ["ok"] });
                    if (!result.ok || !db.put({ _id: "list", data: [] }).error) return;
                    dbStorage.setItem("count", 1);
                    let denied = false;
                    try { dbStorage.setItem("count", "x".repeat(140000)); } catch { denied = true; }
                    if (!denied || dbStorage.getItem("count") !== 1) return;
                } else {
                    const doc = await db.promises.get("list");
                    if (doc?.data[0] !== "ok" || dbStorage.getItem("count") !== 1) return;
                    if (!db.remove(doc).ok || db.get("list")) return;
                }
                window.rtools.requestPin();
            } finally { window.rtools.close(); }
        };
    </script>"#;
    let js =
        "utools.onPluginEnter(action => { if (window.initialized) window.received = action; });";
    std::fs::write(src.join("plugin.json"), manifest.to_string()).map_err(write_error)?;
    std::fs::write(src.join("index.html"), html).map_err(write_error)?;
    std::fs::write(src.join("preload.js"), js).map_err(write_error)?;
    let preview = crate::plugins::importing::web::preview(&src)?;
    let dir = preview.install(&temp.path().join("plugins"))?;
    for first in [true, false] {
        let pin = launch(Request {
            dir: dir.clone(),
            entry: "index.html".into(),
            title: "uTools 网页自检".into(),
            input: serde_json::json!({"query": "统计 Hello 世界", "language": "zh-CN", "first":first}),
            origins: vec![],
            size: (520, 360),
            profile: PathBuf::new(),
            smoke: true,
        })?;
        if !pin {
            return Err("网页未通过资源或权限验证".into());
        }
    }
    Ok(())
}
