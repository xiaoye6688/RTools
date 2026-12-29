//! 显式验证已解压的两个可信 RTools 示例。不会自动执行投稿目录中的代码。
use rtools_plugins::{discover, render_in, run_worker_if_requested};
use std::path::PathBuf;

fn main() -> Result<(), String> {
    if run_worker_if_requested() {
        return Ok(());
    }
    let root = std::env::args_os()
        .nth(1)
        .map(PathBuf::from)
        .ok_or("请传入已核对的随附 JS 插件解压目录")?;
    let plugins = discover(&root);
    let find = |id: &str| {
        plugins
            .iter()
            .find(|p| p.id == id)
            .ok_or_else(|| format!("缺少 {id}"))
    };
    let storage = tempfile::tempdir().map_err(|e| e.to_string())?;
    let stats = render_in(storage.path(), &find("text-stats")?.dir, "Hello 世界", None)?;
    assert_eq!(
        stats
            .rows
            .iter()
            .map(|row| row.subtitle.as_str())
            .collect::<Vec<_>>(),
        ["8", "7", "2", "1"]
    );
    let tags = &find("tag-dedupe")?.dir;
    let input = "苹果，香蕉，苹果";
    let preview = render_in(storage.path(), tags, input, None)?;
    assert!(preview.copy.is_none());
    let action = preview
        .rows
        .first()
        .and_then(|r| r.action.as_deref())
        .ok_or("缺少准备复制操作")?;
    let selected = render_in(storage.path(), tags, input, Some(action))?;
    assert_eq!(selected.copy.as_deref(), Some("苹果，香蕉"));
    println!("随附 JS 插件验证通过");
    Ok(())
}
