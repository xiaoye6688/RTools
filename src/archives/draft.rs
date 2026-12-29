//! 每个方向各保留一份输入、目标和完成结果。这里只处理路径文本，不读写文件。
use super::{MAX_INPUTS, is_zip};
use rtools_i18n::tr;
use std::path::{Path, PathBuf};

#[derive(Default)]
pub(super) struct Draft {
    pub sources: Vec<PathBuf>,
    pub source: String,
    pub output: String,
    pub manual_output: bool,
    pub result: Option<Result<String, String>>,
}

impl Draft {
    pub fn empty(&self) -> bool {
        self.sources.is_empty() && self.source.is_empty() && self.output.is_empty()
    }

    fn typed_path(&self) -> &Path {
        Path::new(self.source.trim().trim_matches('"'))
    }

    pub fn single_zip(&self) -> Option<&Path> {
        let typed = self.typed_path();
        match self.sources.as_slice() {
            [] if typed.is_absolute() && is_zip(typed) => Some(typed),
            [path] if is_zip(path) && self.source.trim().is_empty() => Some(path),
            _ => None,
        }
    }

    pub fn transfer_path(&self, unpack: bool) -> Option<&Path> {
        if matches!(self.result, Some(Ok(_))) {
            Some(Path::new(&self.output))
        } else if !unpack {
            self.single_zip()
        } else {
            None
        }
    }

    pub fn suggest(&mut self, unpack: bool) {
        if self.manual_output {
            return;
        }
        self.output = self.sources.first().map_or_else(String::new, |first| {
            let stem = first.file_stem().unwrap_or_default().to_string_lossy();
            let name = if unpack {
                format!("{stem}_解压")
            } else if self.sources.len() > 1 {
                format!("{stem} 等 {} 项.zip", self.sources.len())
            } else if is_zip(first) {
                format!("{stem}_压缩.zip")
            } else {
                format!("{stem}.zip")
            };
            first.with_file_name(name).to_string_lossy().into_owned()
        });
    }

    pub fn add(&mut self, path: PathBuf, unpack: bool) -> Result<(), String> {
        if !path.is_absolute() || path.file_name().is_none() || path.to_str().is_none() {
            return Err(tr("请提供文件或文件夹的完整路径，不能直接选择磁盘根目录").into());
        }
        if self.sources.contains(&path) {
            return Err(tr("已添加过这个路径").into());
        }
        if unpack && !is_zip(&path) {
            return Err(tr("解压需要一个 .zip 文件。如需打包，请切换到「压缩为 ZIP」").into());
        }
        if unpack && !self.sources.is_empty() {
            return Err(tr("每次只解压一个 ZIP 文件。请先移除当前文件，再添加新文件").into());
        }
        if self.sources.len() >= MAX_INPUTS {
            return Err(tr("一次最多选择 128 项，可改为拖入所在文件夹").into());
        }
        self.sources.push(path);
        self.suggest(unpack);
        Ok(())
    }

    pub fn add_typed(&mut self, unpack: bool) -> Result<(), String> {
        self.add(self.typed_path().to_owned(), unpack)?;
        self.source.clear();
        Ok(())
    }

    pub fn review(&mut self, unpack: bool) -> Result<(), String> {
        if !self.source.trim().is_empty() {
            self.add_typed(unpack)?;
        }
        self.output = self.output.trim().trim_matches('"').to_owned();
        if self.output.is_empty() {
            self.manual_output = false;
            self.suggest(unpack);
        }
        let target = Path::new(&self.output);
        if self.sources.is_empty() {
            return Err(if unpack {
                tr("请先添加一个 ZIP 文件")
            } else {
                tr("请先添加来源文件或文件夹")
            }
            .into());
        }
        if !target.is_absolute() || target.file_name().is_none() {
            return Err(tr("请填写新文件或新目录的完整路径").into());
        }
        if self.sources.iter().any(|source| source == target) {
            return Err(tr("输出位置不能与来源相同，请换一个名称").into());
        }
        if !unpack && !is_zip(target) {
            return Err(tr("新压缩包的文件名应以 .zip 结尾").into());
        }
        Ok(())
    }
}
