//! 只编译和执行随本仓库提供的示例，不访问用户插件目录。
use std::{fs, path::Path};

fn main() -> Result<(), String> {
    let dir = Path::new(env!("CARGO_MANIFEST_DIR")).join("examples/ascii-uppercase");
    let bytes =
        wat::parse_str(include_str!("ascii-uppercase/plugin.wat")).map_err(|e| e.to_string())?;
    fs::write(dir.join("plugin.wasm"), bytes).map_err(|e| e.to_string())?;
    let input = std::env::args()
        .nth(1)
        .unwrap_or_else(|| "你好，ZTools!".into());
    println!("{}", ztools_wasm::run(&dir, &input)?);
    Ok(())
}
