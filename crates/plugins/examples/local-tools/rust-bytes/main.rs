use std::io;

fn main() -> io::Result<()> {
    // 测量整个 JSON 包，排除标准输入最后的换行。无需外部 JSON 解析依赖。
    let mut line = String::new();
    io::stdin().read_line(&mut line)?;
    let bytes = line.trim_end_matches(['\r', '\n']).len();
    // 环境变量与输入 JSON 中的 language 一致，不需要额外的解析库。
    let language = std::env::var("RTOOLS_LANGUAGE").unwrap_or_else(|_| "zh-CN".into());
    match language.as_str() {
        "zh-TW" | "zh-Hant" => {
            println!("輸入 JSON 共 {bytes} 位元組，包含欄位名稱和編碼後的內容。")
        }
        tag if tag.starts_with("zh") => {
            println!("输入 JSON 共 {bytes} 字节，包含字段名和编码后的内容。")
        }
        _ => println!("Input JSON contains {bytes} bytes, including keys and encoded data."),
    }
    Ok(())
}
