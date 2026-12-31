//! Local, side-effect-free tools shared by the launcher and workbench.
#![forbid(unsafe_code)]

use rtools_i18n::tr;

mod calculator;
mod codec;
mod color;
mod file_hash;
mod json;
mod numerals;
mod qr;
mod timestamp;
mod units;
pub use calculator::calculate;
pub use color::color_rgba;
pub use file_hash::{FileHashes, file_hashes};
pub use qr::{QR_MAX_EDGE, qr_png, qr_png_for, read_qr_png_or_jpeg};
pub use timestamp::{TimeSummary, timestamp_summary};

/// User-facing mode order. The default is always index zero.
pub fn modes(id: &str) -> &'static [&'static str] {
    match id {
        "calculator" => &["计算", "角度制", "人民币大写", "中文数字"],
        "json-format" => &[
            "格式化",
            "压缩",
            "校验",
            "转义",
            "反转义",
            "按键排序",
            "JSON 路径",
            "TypeScript 接口",
            "Rust 结构体",
            "Go 结构体",
        ],
        "timestamp" => &[
            "自动识别",
            "秒转日期",
            "毫秒转日期",
            "日期转秒",
            "日期转毫秒",
            "世界时钟",
        ],
        "crypto-tool" => &[
            "SHA-256",
            "SHA-512",
            "SHA-1",
            "MD5",
            "Base64 编码",
            "Base64 解码",
            "URL 编码",
            "URL 解码",
            "Hex 编码",
            "Hex 解码",
            "Unicode 编码",
            "Unicode 解码",
            "HMAC-SHA256",
            "HMAC-SHA512",
            "UUID v4",
            "UUID v7",
        ],
        "qr-code" => &["文本 / 网址", "Wi-Fi (WPA/WPA2)", "开放 Wi-Fi"],
        "file-compare" => &["逐行对比", "忽略空白"],
        "color-picker" => &["全部格式", "HEX", "RGB", "HSL", "CMYK", "OKLCH", "对比度"],
        _ => &[],
    }
}

pub fn hint(id: &str) -> &'static str {
    match id {
        "calculator" => "输入算式或换算，如 (2 + 3) × sqrt(16)、5斤转公斤、255 to hex",
        "json-format" => r#"输入 JSON，如 {"name":"RTools","count":3}"#,
        "timestamp" => "输入时间戳或日期，如 2026-12-28 12:00:00，留空使用当前时间",
        "crypto-tool" => "输入要计算摘要或转换编码的文本",
        "qr-code" => "输入文字或网址",
        "file-compare" => "粘贴原始文本",
        "color-picker" => "输入颜色，如 #0D9488、rgb(13,148,136) 或 hsl(175,84%,32%)",
        _ => "",
    }
}

/// The second input holds the other text, display time zone, background color,
/// Wi-Fi password, or HMAC key. Hosts should keep secrets out of history.
pub fn run(id: &str, input: &str, extra: &str, mode: usize) -> Result<String, String> {
    if mode >= modes(id).len() {
        return Err(tr("不支持的工具或模式").into());
    }
    if input.len() > 1_048_576 || extra.len() > 1_048_576 {
        return Err(tr("单段输入不能超过 1 MiB").into());
    }
    match id {
        "calculator" if mode >= 2 => numerals::run(input, mode == 2),
        "calculator" => calculator::run(input, mode == 1),
        "crypto-tool" => codec::run(input, extra, mode),
        "color-picker" => color::run(input, extra, mode),
        "json-format" => json::run(input, mode),
        "timestamp" => timestamp::run(input, extra, mode),
        "qr-code" => qr::summary(input, extra, mode),
        "file-compare" => compare(input, extra, mode == 1),
        _ => Err(tr("不支持的工具").into()),
    }
}

/// Preserve the original content except when the user requests whitespace normalization.
fn compare(before: &str, after: &str, ignore_spaces: bool) -> Result<String, String> {
    use similar::TextDiff;
    use std::time::Duration;

    if [before, after]
        .iter()
        .any(|s| s.lines().take(20_001).count() > 20_000)
    {
        return Err(tr("每段文本最多比较 20,000 行").into());
    }
    let prepare = |s: &str| {
        let text = s.replace("\r\n", "\n");
        if ignore_spaces {
            text.chars()
                .filter(|&c| c == '\n' || !c.is_whitespace())
                .collect()
        } else {
            text
        }
    };
    let (old, new) = (prepare(before), prepare(after));
    if old == new {
        return Ok("两段文本一致".into());
    }
    let diff = TextDiff::configure()
        .timeout(Duration::from_millis(80))
        .diff_lines(&old, &new);
    Ok(diff
        .unified_diff()
        .header(tr("原始文本"), tr("修改后"))
        .to_string())
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn compare_unicode_and_line_endings() {
        let compare = |a, b, mode| run("file-compare", a, b, mode).unwrap();
        assert_eq!(compare("你好\r\n世界", "你好\n世界", 0), "两段文本一致");
        assert_eq!(compare("文字\tabc", "文 字abc", 1), "两段文本一致");
        let diff = compare("开头\n之前\n结尾\n", "开头\n之后\n结尾\n", 0);
        assert!(diff.contains("-之前\n+之后\n"));
        assert!(compare("", "新增", 0).contains("+新增"));
        assert!(compare("移除", "", 0).contains("-移除"));
    }

    #[test]
    fn input_limits_and_unknown_modes() {
        assert!(run("missing", "", "", 0).is_err());
        assert!(run("calculator", "", "", usize::MAX).is_err());
        let huge = "a".repeat(1_048_577);
        assert!(run("crypto-tool", &huge, "", 0).is_err());
        assert!(run("file-compare", "", &huge, 0).is_err());
        assert!(run("file-compare", &"ab\n".repeat(20_001), "", 0).is_err());
    }
}
