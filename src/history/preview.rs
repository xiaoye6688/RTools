//! 图片解码、文件有效性和显式保留副本都在后台执行。预览本身不写剪贴板。
use super::{Msg, PREVIEW, Panel, Selection, cards};
use crate::{
    style::{self, BOLD, action, glyph, pill, scroll, secondary},
    task,
};
use iced::{
    Center, Element, Fill, Task,
    widget::{button, column, container, image, rich_text, row, span, text},
};
use rtools_clipboard::{Entry, History, Kind, SavedImage};
use rtools_i18n::tr;
use std::path::PathBuf;

#[derive(Clone, Debug)]
pub enum Content {
    Image(image::Handle),
    Files(Vec<bool>),
}

pub(super) fn load(history: &History, id: u64, generation: u64) -> Task<Msg> {
    let Some(entry) = history.entries().iter().find(|e| e.id == id) else {
        return Task::none();
    };
    if entry.kind() == Kind::Text {
        return Task::none();
    }
    let entry = entry.clone();
    task::blocking(
        move || {
            if let Some(availability) = entry.file_availability() {
                return Ok(Content::Files(availability));
            }
            let (w, h, rgba) = entry.image_preview()?;
            Ok(Content::Image(image::Handle::from_rgba(w, h, rgba)))
        },
        move |result| Msg::Loaded(id, generation, result),
    )
}

impl Panel {
    pub(super) fn keep_image(&mut self, history: &History, id: u64) -> Task<Msg> {
        if self.saving || self.selection != Selection::Preview(id) || history.is_sample() {
            return Task::none();
        }
        let Some(path) = history
            .entries()
            .iter()
            .find(|e| e.id == id)
            .and_then(Entry::image_file)
            .map(ToOwned::to_owned)
        else {
            self.feedback = Some(tr("文件记录已失效").to_owned());
            return Task::none();
        };
        self.saving = true;
        let generation = self.generation;
        self.feedback = Some(tr("正在保留图片副本…").to_owned());
        task::blocking(
            move || {
                let bytes = rtools_utilities::read_selected_file(&path, 8 * 1024 * 1024)?;
                SavedImage::from_bytes(&bytes)
            },
            move |result| Msg::ImageSaved(id, generation, result),
        )
    }

    pub(super) fn detail<'a>(&'a self, entry: Option<&'a Entry>) -> Element<'a, Msg> {
        let back = cards::control(glyph("back", 17), tr("返回"), Msg::Cancel);
        let Some(entry) = entry else {
            return container(
                row![back, text(tr("这条记录已失效"))]
                    .align_y(Center)
                    .spacing(10),
            )
            .center(Fill)
            .style(cards::surface)
            .into();
        };
        let (title, copy) = match entry.kind() {
            Kind::Text => (tr("文本预览"), tr("复制全文")),
            Kind::Files => (tr("文件路径"), tr("复制文件")),
            Kind::Image => (tr("图片预览"), tr("复制图片")),
        };
        let mut header = row![back, text(title).size(14).font(BOLD).width(Fill)]
            .align_y(Center)
            .spacing(7);
        if entry.kind() == Kind::Files {
            header = header.push(pill(tr("复制路径"), Msg::CopyPaths(entry.id)));
        }
        let content = column![
            header.push(action(copy, Msg::Copy(entry.id))),
            style::line(),
            self.body(entry),
        ]
        .spacing(8);
        container(content)
            .style(cards::surface)
            .width(Fill)
            .height(Fill)
            .padding([10, 14])
            .into()
    }

    fn body<'a>(&'a self, entry: &'a Entry) -> Element<'a, Msg> {
        if let Some(value) = entry.full_text() {
            let (body, truncated) = bounded(value.chars());
            let content = text(body).size(14).wrapping(text::Wrapping::WordOrGlyph);
            return column![scroll::named(PREVIEW, content)]
                .push(truncated.then(truncation_warning))
                .spacing(4)
                .into();
        }
        match &self.preview {
            Some(Ok(Content::Image(handle))) => column![
                image(handle.clone())
                    .width(Fill)
                    .height(Fill)
                    .content_fit(iced::ContentFit::Contain),
                text(entry.preview()).size(12).style(secondary),
            ]
            .align_x(Center)
            .spacing(4)
            .into(),
            Some(Ok(Content::Files(flags))) => {
                let list = paths(entry.files().unwrap_or_default(), flags);
                let keep = (entry.image_file().is_some() && flags == &[true]).then(|| {
                    button(text(tr("保留图片副本")).size(13))
                        .style(style::soft)
                        .padding([5, 7])
                        .on_press_maybe((!self.saving).then_some(Msg::KeepImage(entry.id)))
                });
                column![scroll::named(PREVIEW, list)]
                    .push(keep)
                    .spacing(4)
                    .into()
            }
            Some(Err(error)) => container(text(error).size(13)).center(Fill).into(),
            None => container(text(tr("正在加载预览…")).style(secondary).size(13))
                .center(Fill)
                .into(),
        }
    }
}

fn truncation_warning() -> Element<'static, Msg> {
    text(tr("预览前 4096 字符，复制时保留完整内容"))
        .size(12)
        .style(secondary)
        .into()
}

fn paths<'a>(paths: &'a [PathBuf], flags: &[bool]) -> Element<'a, Msg> {
    let mut budget = 4096;
    let mut listing = column![].spacing(7);
    for (index, path) in paths.iter().enumerate() {
        let mut chars = path.to_str().unwrap_or(tr("无法显示路径")).chars();
        let value: String = chars.by_ref().take(budget).collect();
        budget -= value.chars().count();
        let invalid = flags.get(index) == Some(&false);
        let label = rich_text([span::<(), _>(value).strikethrough(invalid)])
            .width(Fill)
            .size(14)
            .wrapping(text::Wrapping::WordOrGlyph);
        let item = row![glyph("file", 16), label]
            .push(invalid.then(|| text(tr("文件不可用")).size(12).style(secondary)))
            .spacing(8)
            .align_y(Center);
        listing = listing.push(item);
        if chars.next().is_some() || budget == 0 && index + 1 < paths.len() {
            listing = listing.push(truncation_warning());
            break;
        }
    }
    listing.into()
}

fn bounded(mut chars: impl Iterator<Item = char>) -> (String, bool) {
    let body = chars.by_ref().take(4096).collect();
    (body, chars.next().is_some())
}

#[test]
fn preview_preserves_newlines_and_reports_truncation_at_character_boundaries() {
    assert_eq!(bounded("一\n二".chars()), ("一\n二".to_string(), false));
    let exact = "👋".repeat(4096);
    assert_eq!(bounded(exact.chars()), (exact.clone(), false));
    assert_eq!(bounded(exact.chars().chain(['尾'])), (exact, true));
}
