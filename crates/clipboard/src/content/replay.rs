//! 文件状态检查只提供预览，执行复制时再次检查并保留有效路径的原始次序。
use super::{Content, Entry, clipboard, copy_png, copy_text};
use rtools_i18n::{tr, trf};
use std::path::PathBuf;

impl Entry {
    /// 后台检查文件是否仍可访问，不打开内容。结果与原路径一一对应。
    pub fn file_availability(&self) -> Option<Vec<bool>> {
        let paths = self.files()?;
        Some(if self.sample {
            (0..paths.len()).map(|i| i != 1).collect()
        } else {
            paths.iter().map(|p| p.exists()).collect()
        })
    }

    pub(crate) fn restore(&self) -> Result<String, String> {
        if self.sample {
            return Err(tr("剪贴板记录不存在").into());
        }
        match &*self.data {
            Content::Text(value) => copy_text(value)?,
            Content::Image { png, .. } => copy_png(png)?,
            Content::Files(files) => {
                return restore_files(files, |valid| {
                    clipboard()?
                        .set()
                        .file_list(valid)
                        .map_err(|_| tr("复制文件列表失败").into())
                });
            }
        }
        Ok(tr("已复制到系统剪贴板").into())
    }
}

pub(crate) fn restore_files(
    files: &[PathBuf],
    write: impl FnOnce(&[PathBuf]) -> Result<(), String>,
) -> Result<String, String> {
    let valid: Vec<_> = files.iter().filter(|path| path.exists()).cloned().collect();
    let missing = files.len() - valid.len();
    if valid.is_empty() {
        return Err(trf!("{} 项均已失效，剪贴板未更改", missing));
    }
    write(&valid)?;
    Ok(if missing == 0 {
        tr("已复制到系统剪贴板").into()
    } else {
        trf!("已复制 {} 项，跳过 {} 项失效文件", valid.len(), missing)
    })
}
