//! 用户同意后才在工作线程读取文件或等待框选。所有运行方式共用同一份输入格式。
use base64::{Engine, prelude::BASE64_STANDARD};
use rtools_i18n::tr;
use rtools_utilities::{MAX_INPUT_BYTES, MAX_INPUT_FILES, read_selected_file, screenshot_region};
use serde_json::{Value, json};
use std::path::PathBuf;

pub(super) use rtools_utilities::choose_plugin_files as choose;

/// 仅在本机程序明确申请路径并获准后使用。大视频等文件不经过 JSON 编码。
pub(super) fn with_paths(query: &str, files: &[PathBuf], capture: bool) -> Result<Value, String> {
    if files.len() > MAX_INPUT_FILES {
        return Err(tr("一次最多选择 64 个文件").into());
    }
    let mut items = Vec::with_capacity(files.len());
    for file in files {
        let size = rtools_utilities::selected_file_size(file)?;
        let path = file.to_str().ok_or_else(|| tr("文件路径无法编码"))?;
        let name = file
            .file_name()
            .and_then(|n| n.to_str())
            .ok_or_else(|| tr("无效的文件名"))?;
        let extension = file
            .extension()
            .and_then(|v| v.to_str())
            .unwrap_or_default()
            .to_ascii_lowercase();
        items.push(json!({ "name": name, "path": path, "extension": extension, "size": size }));
    }
    let mut value = prepare(query, &[], capture)?;
    value["files"] = Value::Array(items);
    Ok(value)
}

pub(super) fn prepare(query: &str, files: &[PathBuf], capture: bool) -> Result<Value, String> {
    prepare_with(query, files, capture.then_some(screenshot_region))
}

fn prepare_with(
    query: &str,
    files: &[PathBuf],
    capture: Option<impl FnOnce() -> Result<Vec<u8>, String>>,
) -> Result<Value, String> {
    if query.len() > 96 * 1024 {
        return Err(tr("插件输入超过 96 KiB").into());
    }
    if files.len() > MAX_INPUT_FILES {
        return Err(tr("一次最多选择 64 个文件").into());
    }
    let mut remaining = MAX_INPUT_BYTES;
    let mut inputs = Vec::with_capacity(files.len());
    for path in files {
        let name = path
            .file_name()
            .ok_or_else(|| tr("无效的文件名"))?
            .to_string_lossy();
        let extension = path
            .extension()
            .unwrap_or_default()
            .to_string_lossy()
            .to_ascii_lowercase();
        let bytes = read_selected_file(path, remaining)?;
        remaining -= bytes.len();
        inputs.push(attachment(&name, &extension, &bytes));
    }
    let mut payload = json!({"query": query, "screenshot": null});
    payload["files"] = Value::Array(inputs);
    if let Some(capture) = capture {
        if remaining == 0 {
            return Err(tr("文件和截图合计不能超过 8 MiB").into());
        }
        let image = capture()?;
        if image.len() > remaining {
            return Err(tr("文件和截图合计不能超过 8 MiB，请缩小截图区域").into());
        }
        payload["screenshot"] = attachment("screenshot.png", "png", &image);
    }
    Ok(payload)
}

fn attachment(name: &str, extension: &str, bytes: &[u8]) -> Value {
    let mut data = json!({"name": name, "extension": extension, "size": bytes.len()});
    data["base64"] = Value::String(BASE64_STANDARD.encode(bytes));
    data
}

#[cfg(test)]
mod tests {
    use super::*;
    use std::fs;

    fn file(dir: &tempfile::TempDir) -> PathBuf {
        // 临时目录可能使用短路径或链接。模拟文件选择器返回的普通绝对路径。
        let root = dir.path().canonicalize().unwrap();
        #[cfg(windows)]
        let root = std::path::Path::new(root.to_str().unwrap().strip_prefix(r"\\?\").unwrap());
        root.join("图 1.JpG")
    }

    #[test]
    fn paths_do_not_materialize_video_contents() {
        let dir = tempfile::tempdir().unwrap();
        let path = file(&dir).with_extension("MP4");
        fs::File::create_new(&path)
            .unwrap()
            .set_len(12 * 1024 * 1024)
            .unwrap();
        let files = [path];
        assert!(prepare("", &files, false).is_err());
        let payload = with_paths("", &files, false).unwrap();
        assert_eq!(payload["files"][0]["extension"], "mp4");
        assert!(payload["files"][0].get("base64").is_none());
        assert_eq!(payload["files"][0]["size"], 12 * 1024 * 1024);
        assert!(payload.to_string().len() < 4096);
    }

    #[test]
    fn payload_has_only_file_names_and_binary_data() {
        let dir = tempfile::tempdir().unwrap();
        let path = file(&dir);
        fs::write(&path, [255, 0, 1]).unwrap();
        let result = prepare("查询", &[path], false).unwrap();
        assert_eq!(
            result,
            json!({
                "query": "查询",
                "files": [{"name": "图 1.JpG", "extension": "jpg", "size": 3, "base64": "/wAB"}],
                "screenshot": null
            })
        );
    }

    #[test]
    fn region_requires_success_and_shares_the_budget_with_files() {
        let image = prepare_with("", &[], Some(|| Ok(vec![1, 2]))).unwrap();
        assert_eq!(
            image["screenshot"],
            json!({
                "name": "screenshot.png", "extension": "png", "size": 2, "base64": "AQI="
            })
        );
        let canceled = prepare_with("", &[], Some(|| Err("已取消".into())));
        assert_eq!(canceled.unwrap_err(), "已取消");
        let dir = tempfile::tempdir().unwrap();
        let path = file(&dir);
        fs::write(&path, [1]).unwrap();
        let over = prepare_with("", &[path], Some(|| Ok(vec![0; MAX_INPUT_BYTES])));
        assert!(over.unwrap_err().contains("8 MiB"));
    }

    #[test]
    fn invalid_inputs_stop_before_capture() {
        let never = || -> Result<Vec<u8>, String> { panic!("意外发起截图") };
        let files = vec![PathBuf::from("missing"); MAX_INPUT_FILES + 1];
        let err = prepare_with("", &files, Some(never)).unwrap_err();
        assert!(err.contains("64"));
        assert!(prepare_with("", &files[..1], Some(never)).is_err());
        assert!(prepare_with(&"x".repeat(96 * 1024 + 1), &[], Some(never)).is_err());
    }
}
