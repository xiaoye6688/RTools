//! 批量转换只预排目标路径，确认后每收到一份结果再启动下一份。
#[cfg(test)]
mod tests;

use super::{Job, Msg, Panel, files, view::format_picker};
use crate::{
    style::{self, BOLD, card, scroll, secondary},
    task::blocking,
};
use iced::{
    Center, Element, Fill, Task,
    widget::{button, column, container, row, space, text},
};
use image::ImageFormat;
use rtools_i18n::{tr, trf};
use std::{
    collections::HashSet,
    path::{Path, PathBuf},
};

#[derive(Clone)]
struct Entry {
    source: PathBuf,
    output: PathBuf,
}

impl Entry {
    fn convert(&self) -> Result<(), String> {
        if self.output.exists() {
            return Err(tr("已有同名文件，已保留").into());
        }
        let bytes = files::read_file(&self.source)?;
        files::export_bytes(&bytes, &self.output, 32768).map(|_| ())
    }
}

pub(super) struct Batch {
    entries: Vec<Entry>,
    target: ImageFormat,
    results: Vec<Result<(), String>>,
}

impl Batch {
    fn plan(paths: Vec<PathBuf>, target: ImageFormat) -> Self {
        // 预留每个源文件名，避免不同后缀同名、以及原图恰好带 -export 的冲突。
        let key = |path: &Path| path.to_string_lossy().to_lowercase();
        let mut used: HashSet<_> = paths.iter().map(|path| key(path)).collect();
        let mut entries = Vec::with_capacity(paths.len());
        for source in paths {
            let mut index = 1;
            let mut output = files::export_path(&source, target, index);
            while !used.insert(key(&output)) {
                index += 1;
                output = files::export_path(&source, target, index);
            }
            entries.push(Entry { source, output });
        }
        Self {
            entries,
            target,
            results: Vec::new(),
        }
    }

    fn summary(&self, idle: bool) -> String {
        let done = self.results.len();
        let total = self.entries.len();
        if !idle {
            return trf!(
                "正在转换第 {} 张，共 {} 张。关闭后将停止后续转换。",
                done + 1,
                total
            );
        }
        if done == 0 {
            return tr("导出至各自的原目录，已有文件会保留。").into();
        }
        let success = self.results.iter().filter(|r| r.is_ok()).count();
        trf!("已导出 {} 张，未导出 {} 张", success, done - success)
    }

    fn list(&self, idle: bool) -> Element<'_, Msg> {
        let mut rows = column![].spacing(9);
        for (index, file) in self.entries.iter().enumerate() {
            let status = match self.results.get(index) {
                Some(Ok(())) => tr("已导出"),
                Some(Err(reason)) => reason,
                None if index == self.results.len() && !idle => tr("转换中…"),
                None => tr("待导出"),
            };
            let label = |path: &Path| {
                text(
                    path.file_name()
                        .unwrap_or_default()
                        .to_string_lossy()
                        .into_owned(),
                )
                .size(14)
                .width(Fill)
                .wrapping(text::Wrapping::WordOrGlyph)
            };
            rows = rows.push(
                row![
                    label(&file.source),
                    text("→").style(secondary),
                    label(&file.output),
                    text(status)
                        .size(12)
                        .width(154)
                        .style(secondary)
                        .wrapping(text::Wrapping::WordOrGlyph)
                ]
                .align_y(Center)
                .spacing(12),
            );
            if index + 1 < self.entries.len() {
                rows = rows.push(style::line());
            }
        }
        container(scroll::list(rows)).padding(12).style(card).into()
    }

    pub(super) fn view(&self, idle: bool) -> Element<'_, Msg> {
        let hint = if files::flatten_alpha(self.target) {
            tr("透明区域将填白")
        } else {
            tr("保留透明背景")
        };
        let title = trf!("批量转换 · {} 张图片", self.entries.len());
        let ready = idle && self.results.is_empty();
        column![
            row![
                text(title).font(BOLD).size(16),
                space().width(Fill),
                text(hint)
                    .size(13)
                    .style(secondary)
                    .wrapping(text::Wrapping::WordOrGlyph),
                format_picker(Some(self.target), idle)
            ]
            .align_y(Center)
            .spacing(12),
            self.list(idle),
            row![
                text(self.summary(idle))
                    .width(Fill)
                    .size(13)
                    .style(secondary),
                button(text(tr("返回单张转换")).size(13))
                    .style(style::soft)
                    .on_press_maybe(idle.then_some(Msg::Clear)),
                button(text(tr("导出新文件")).size(13))
                    .padding([7, 14])
                    .style(style::primary)
                    .on_press_maybe(ready.then_some(Msg::Export))
            ]
            .spacing(10)
            .align_y(Center)
        ]
        .spacing(12)
        .into()
    }
}

impl Panel {
    /// 仅生成预览清单。导出由用户显式触发，关闭面板后旧回执不再推进队列。
    pub(crate) fn convert_batch(&mut self, files: Vec<PathBuf>) -> Task<Msg> {
        if self.job == Some(Job::Exporting) {
            return Task::none();
        }
        self.reset(false);
        let mut target = ImageFormat::Jpeg;
        if !(2..=64).contains(&files.len()) {
            self.notice = tr("请选择 2 至 64 张图片").into();
            return Task::none();
        }
        for path in &files {
            if !path.is_absolute() || !files::can_convert(path) {
                self.notice = tr("请提供 PNG、JPEG、WebP 或 BMP 图片的完整路径").into();
                return Task::none();
            }
            if !matches!(ImageFormat::from_path(path), Ok(ImageFormat::Png)) {
                target = ImageFormat::Png;
            }
        }
        self.batch = Some(Batch::plan(files, target));
        Task::none()
    }

    pub(super) fn update_batch(&mut self, msg: Msg) -> Task<Msg> {
        let Some(batch) = &mut self.batch else {
            return Task::none();
        };
        match msg {
            Msg::BatchExported(token, result)
                if self.token == token && self.job == Some(Job::Exporting) =>
            {
                batch.results.push(result);
            }
            _ if self.job.is_some() => return Task::none(),
            Msg::Format(target) if batch.target != target && files::extension(target).is_some() => {
                let paths = batch
                    .entries
                    .iter()
                    .map(|file| file.source.clone())
                    .collect();
                *batch = Batch::plan(paths, target);
                return Task::none();
            }
            Msg::Clear => {
                self.reset(false);
                return Task::none();
            }
            Msg::Export if batch.results.is_empty() => (),
            _ => return Task::none(),
        }
        let Some(entry) = batch.entries.get(batch.results.len()).cloned() else {
            self.job = None;
            return Task::none();
        };
        self.job = Some(Job::Exporting);
        self.token += 1;
        let token = self.token;
        blocking(
            move || entry.convert(),
            move |result| Msg::BatchExported(token, result),
        )
    }
}
