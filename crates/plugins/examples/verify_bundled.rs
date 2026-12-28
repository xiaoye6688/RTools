//! Explicitly run known ZTools sample plugins with temporary storage. Never
//! invoked by the app, discovery or the default test suite.
use rtools_plugins::{View, discover, render_in, run_worker_if_requested, with_input};
use std::path::{Path, PathBuf};

fn click(
    root: &Path,
    dir: &Path,
    query: &str,
    view: &View,
    index: usize,
    text: Option<&str>,
) -> Result<View, String> {
    let row = view
        .rows
        .get(index)
        .ok_or_else(|| format!("missing row {index}"))?;
    let token = row
        .action
        .as_deref()
        .ok_or_else(|| format!("inactive row {}", row.title))?;
    let action = match text {
        Some(value) if row.editable => with_input(token, value)?,
        None if !row.editable => token.to_owned(),
        _ => return Err(format!("unexpected editable state for {}", row.title)),
    };
    render_in(root, dir, query, Some(&action))
}

fn main() -> Result<(), String> {
    if run_worker_if_requested() {
        return Ok(());
    }
    let path = std::env::args_os()
        .nth(1)
        .map(PathBuf::from)
        .ok_or("Usage: verify_bundled <trusted bundled-plugins directory>")?;
    let plugins = discover(&path);
    let temporary = tempfile::tempdir().map_err(|e| e.to_string())?;
    let root = temporary.path();
    for (id, input) in [
        ("calculator", "1+2"),
        ("timestamp", "1700000000"),
        ("color-picker", "#00ff00"),
        ("crypto-tool", "ZTools"),
        ("json-format", r#"{"name":"ztools"}"#),
        ("qr-code", "ZTools"),
        ("file-compare", ""),
        ("memo", "ZTools"),
        ("todo", "ZTools"),
    ] {
        let dir = &plugins
            .iter()
            .find(|p| p.id == id)
            .ok_or_else(|| format!("missing {id}"))?
            .dir;
        let mut result = render_in(root, dir, input, None)?;
        assert!(result.copy.is_none());
        assert!(!result.rows.is_empty());
        let mut apply = |index, text| -> Result<(), String> {
            result = click(root, dir, input, &result, index, text)?;
            Ok(())
        };
        match id {
            "calculator" | "timestamp" | "color-picker" | "crypto-tool" => {
                let (index, expected) = match id {
                    "calculator" => (0, "3"),
                    "timestamp" => (0, "1700000000"),
                    "color-picker" => (0, "#00FF00"),
                    _ => (6, "WlRvb2xz"),
                };
                apply(index, None)?;
                assert_eq!(result.copy.as_deref(), Some(expected), "{id}");
            }
            "json-format" => {
                apply(2, None)?;
                apply(0, None)?;
                let value = result.copy.ok_or("JSON missing copy action")?;
                assert!(value.contains("\n  \"name\": \"ztools\""));
            }
            "qr-code" => {
                let png = result.image.ok_or("QR code missing PNG")?;
                assert!(png.starts_with(b"\x89PNG\r\n\x1a\n"));
                assert_eq!(&png[16..20], &232u32.to_be_bytes());
                assert!(result.image_copy_allowed);
            }
            "file-compare" => {
                apply(0, None)?;
                apply(0, Some("abc"))?;
                apply(1, Some("abcd"))?;
                apply(2, None)?;
                apply(1, None)?;
                let report = result.copy.ok_or("missing file comparison")?;
                assert!(report.contains("abc") && report.contains("abcd"));
            }
            "memo" | "todo" => {
                apply(0, None)?;
                if id == "memo" {
                    apply(1, Some("正文\n第二行"))?;
                    apply(3, None)?;
                }
                let fresh = render_in(root, dir, "", None)?;
                assert_eq!(
                    fresh.rows.iter().filter(|row| row.title == input).count(),
                    1,
                    "{id} did not persist its new item"
                );
            }
            _ => unreachable!(),
        }
        println!("ok {id}");
    }
    Ok(())
}
