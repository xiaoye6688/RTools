use super::MAX_INPUT;
use rtools_i18n::{tr, trf};
use std::{
    fs::File,
    io::{Read, Write},
    path::PathBuf,
};

pub(super) fn save_png(path: &str, bytes: &[u8]) -> Result<String, String> {
    save_png_path(PathBuf::from(path.trim().trim_matches('"')), bytes)
}

/// 保存原始 PNG 数据，保留系统对话框提供的原生路径，拒绝覆盖已有文件。
pub(crate) fn save_png_path(mut path: PathBuf, bytes: &[u8]) -> Result<String, String> {
    if !path.is_absolute() || path.file_name().is_none() {
        return Err(tr("请输入完整的文件路径和文件名").into());
    }
    if path.extension().is_none() {
        path.set_extension("png");
    }
    if !path
        .extension()
        .is_some_and(|s| s.eq_ignore_ascii_case("png"))
    {
        return Err(tr("请使用 .png 文件名").into());
    }
    // create_new atomically rejects both existing files and dangling symlinks.
    let mut file = File::create_new(&path).map_err(|error| match error.kind() {
        std::io::ErrorKind::AlreadyExists => tr("文件已存在，请更换文件名"),
        std::io::ErrorKind::NotFound => tr("目录不存在，请检查保存路径"),
        _ => tr("无法创建文件，请检查目录权限"),
    })?;
    file.write_all(bytes)
        .map_err(|_| tr("图片未完整写入，请检查可用空间"))?;
    Ok(trf!("已保存到 {}", path.display()))
}

pub(super) fn read_file(path: PathBuf) -> Result<String, String> {
    if !path.is_file() {
        return Err(tr("请拖入普通文本文件").into());
    }
    let file = File::open(path).map_err(|_| tr("无法打开文件，请检查文件权限").to_owned())?;
    read_text(file)
}

pub(super) fn read_text(reader: impl Read) -> Result<String, String> {
    let mut bytes = Vec::new();
    reader
        .take(MAX_INPUT as u64 + 1)
        .read_to_end(&mut bytes)
        .map_err(|_| tr("无法读取文件，请检查文件权限").to_owned())?;
    if bytes.len() > MAX_INPUT {
        return Err(tr("文件不能超过 1 MiB").into());
    }
    if bytes.contains(&0) {
        return Err(tr("无法作为文本打开，请选择 UTF-8 文本文件").into());
    }
    let content = bytes.strip_prefix(&[0xef, 0xbb, 0xbf]).unwrap_or(&bytes);
    std::str::from_utf8(content)
        .map(str::to_owned)
        .map_err(|_| tr("请选择 UTF-8 编码的文本文件").into())
}
