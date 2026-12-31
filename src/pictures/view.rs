use super::{
    Job, Msg, Panel, clean_path,
    files::{can_convert, flatten_alpha, target_size},
};
use crate::style::{self, BOLD, card, pill, scroll, secondary};
use iced::{
    Center, Element, Fill, Theme,
    widget::{button, column, container, image as view_image, row, space, text, text_input},
};
use image::ImageFormat;
use rtools_i18n::{tr, trf};

fn subtle(theme: &Theme, status: button::Status) -> button::Style {
    let mut button = style::soft(theme, status);
    if status == button::Status::Disabled {
        button.text_color = style::palette(theme).muted.scale_alpha(0.7);
    }
    button
}

impl Panel {
    pub fn view(&self) -> Element<'_, Msg> {
        let idle = self.job.is_none();
        if let Some(batch) = &self.batch {
            return batch.view(idle);
        }
        let load = idle && !self.path.trim().is_empty();
        let clear = idle && (self.preview.is_some() || !self.path.is_empty());
        let input = row![
            text_input(tr("拖入图片，或粘贴完整文件路径"), &self.path)
                .size(14)
                .padding(9)
                .style(style::field)
                .on_input_maybe(idle.then_some(Msg::Path))
                .on_submit_maybe(load.then_some(Msg::Load)),
            button(text(tr("打开")).size(13))
                .style(subtle)
                .on_press_maybe(load.then_some(Msg::Load)),
            button(text(tr("清空")).size(13))
                .style(subtle)
                .on_press_maybe(clear.then_some(Msg::Clear)),
            button(text(tr("区域截图")).size(13))
                .padding([7, 14])
                .style(style::primary)
                .on_press_maybe(idle.then_some(Msg::Capture)),
        ]
        .spacing(6)
        .align_y(Center);
        let mode = |ocr, label| {
            button(text(label).size(14).center())
                .width(Fill)
                .padding([6, 10])
                .style(style::selectable(self.ocr == ocr))
                .on_press_maybe((idle && self.ocr != ocr).then_some(Msg::Switch))
        };
        let tabs =
            container(row![mode(true, tr("文字识别")), mode(false, tr("图片转换"))].spacing(3))
                .padding(3)
                .style(card);
        let body = if self.ocr {
            self.recognition()
        } else {
            self.conversion()
        };
        let panel = column![tabs, body].spacing(12);
        column![
            input,
            row![
                container(self.preview_image())
                    .center_x(308)
                    .center_y(Fill)
                    .padding(12)
                    .style(card),
                container(panel).padding([0, 8]).width(Fill).height(Fill)
            ]
            .spacing(10)
            .height(Fill),
            text(self.status())
                .size(13)
                .style(secondary)
                .wrapping(text::Wrapping::WordOrGlyph),
        ]
        .spacing(12)
        .into()
    }

    fn status(&self) -> &str {
        match self.job {
            Some(Job::Loading(_)) => tr("正在读取图片…"),
            Some(Job::Exporting) => tr("正在导出新文件…"),
            _ if !self.notice.is_empty() => &self.notice,
            _ if self.ocr && !self.ocr_error.is_empty() && !self.result.is_empty() => {
                &self.ocr_error
            }
            _ if self.ocr => tr("图片仅在本机识别，不会上传。"),
            _ => tr("按比例缩小，不放大原图。导出时不会覆盖已有文件。"),
        }
    }

    fn preview_image(&self) -> Element<'_, Msg> {
        if let Some(p) = &self.preview {
            column![
                container(view_image(p.handle.clone()).width(Fill).height(Fill)).center(Fill),
                text(format!(
                    "{} × {}   ·   {:.1} KiB",
                    p.size.0,
                    p.size.1,
                    p.source.len() as f32 / 1024.
                ))
                .style(secondary)
                .size(12)
            ]
            .align_x(Center)
            .spacing(12)
            .into()
        } else {
            column![
                style::glyph("file", 32),
                text(tr("拖入图片或使用区域截图")).size(14).style(secondary),
                text(tr("PNG / JPEG / WebP / BMP · 最大 32 MiB"))
                    .size(12)
                    .align_x(Center)
                    .wrapping(text::Wrapping::WordOrGlyph)
                    .style(secondary)
            ]
            .spacing(8)
            .align_x(Center)
            .into()
        }
    }

    fn recognition(&self) -> Element<'_, Msg> {
        let mut heading = row![text(tr("识别结果")).size(15).font(BOLD).width(Fill)]
            .spacing(4)
            .align_y(Center);
        if self.job.is_none() && self.preview.is_some() && !self.recognizing {
            heading = heading.push(pill(tr("重新识别"), Msg::Recognize));
            if !self.result.is_empty() {
                heading = heading.push(style::action(tr("复制文字"), Msg::Copy));
            }
        }
        let content = if matches!(self.job, Some(Job::Loading(_))) {
            tr("正在读取图片…")
        } else if self.recognizing {
            tr("正在本机识别文字，首次使用可能需要一些时间…")
        } else if !self.result.is_empty() {
            &self.result
        } else if !self.ocr_error.is_empty() {
            &self.ocr_error
        } else {
            tr("拖入图片或点击「区域截图」，识别结果会自动显示在这里。")
        };
        column![
            heading,
            scroll::list(
                text(content)
                    .size(14)
                    .width(Fill)
                    .wrapping(text::Wrapping::WordOrGlyph)
            )
        ]
        .spacing(12)
        .into()
    }

    fn conversion(&self) -> Element<'_, Msg> {
        let ready = self.job.is_none() && self.preview.is_some();
        let path = clean_path(&self.out);
        let selected = ImageFormat::from_path(&path).ok();
        let hint = if self.preview.is_none() {
            tr("载入后可选择格式")
        } else if selected.is_some_and(flatten_alpha) {
            tr("透明区域将填白")
        } else if can_convert(&path) {
            tr("保留透明背景")
        } else {
            tr("请选择格式")
        };
        let size = match (&self.preview, self.max_edge()) {
            (Some(p), Some(max)) => {
                let (w, h) = target_size(p.size, max);
                trf!("输出 {} × {} 像素", w, h)
            }
            (Some(_), None) => tr("请输入 1 至 32768 的整数").into(),
            _ => tr("请先载入图片").into(),
        };
        let export = ready && self.max_edge().is_some() && !self.out.trim().is_empty();
        column![
            row![
                format_picker(selected, ready),
                text(hint)
                    .width(Fill)
                    .style(secondary)
                    .size(12)
                    .wrapping(text::Wrapping::WordOrGlyph),
            ]
            .spacing(10)
            .align_y(Center),
            row![
                text(tr("最长边（像素）")).size(14).font(BOLD),
                space().width(Fill),
                button(text(tr("恢复原尺寸")).size(13))
                    .style(subtle)
                    .on_press_maybe(ready.then_some(Msg::OriginalSize)),
            ]
            .align_y(Center),
            text_input(tr("1 至 32768"), &self.max)
                .size(14)
                .padding(8)
                .style(style::field)
                .on_input_maybe(ready.then_some(Msg::Size)),
            text(tr("另存为")).size(14).font(BOLD),
            text_input(tr("完整路径和新文件名"), &self.out)
                .size(13)
                .padding(8)
                .style(style::field)
                .on_input_maybe(ready.then_some(Msg::Output))
                .on_submit_maybe(export.then_some(Msg::Export)),
            row![
                text(size).style(secondary).size(13).width(Fill),
                button(text(tr("导出新文件")).size(13))
                    .padding([7, 14])
                    .style(style::primary)
                    .on_press_maybe(export.then_some(Msg::Export)),
            ]
            .align_y(Center)
        ]
        .spacing(12)
        .into()
    }
}

pub(super) fn format_picker(selected: Option<ImageFormat>, ready: bool) -> Element<'static, Msg> {
    let format = |value, label: &'static str| {
        button(text(label).size(13))
            .padding([5, 8])
            .style(style::selectable(selected == Some(value)))
            .on_press_maybe(ready.then_some(Msg::Format(value)))
    };
    container(
        row![
            format(ImageFormat::Png, "PNG"),
            format(ImageFormat::Jpeg, "JPG"),
            format(ImageFormat::WebP, "WebP"),
            format(ImageFormat::Bmp, "BMP")
        ]
        .spacing(3),
    )
    .padding(3)
    .style(card)
    .into()
}
