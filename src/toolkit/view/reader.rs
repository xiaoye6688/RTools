use super::{Msg, Panel, action, heading};
use crate::{style, toolkit::reader::Reader};
use iced::{
    Center, Element, Fill,
    widget::{column, container, row, space, text, text_input},
};
use rtools_i18n::tr;

impl Panel {
    pub(super) fn qr_screenshot(&self) -> Element<'static, Msg> {
        let ready = !self.busy
            && !self.wifi_pending()
            && !self.saving
            && self.save_path.is_none()
            && self.inputs[0].pending.is_none();
        let scan = action("截图识码", Msg::Capture(true))
            .on_press_maybe(ready.then_some(Msg::Capture(true)));
        if self.reader.is_some() {
            scan.style(style::primary).into()
        } else {
            scan.into()
        }
    }

    pub(super) fn reader_view<'a>(&'a self, reader: &'a Reader) -> Element<'a, Msg> {
        let mut path = text_input(tr("拖入 PNG、JPEG 图片，或粘贴完整文件路径"), &reader.path)
            .id("qr-path")
            .padding([9, 12])
            .size(14)
            .style(style::field);
        if !self.busy {
            path = path.on_input(Msg::QrPath).on_submit(Msg::LoadQr);
        }
        let ready = !self.busy && !reader.path.trim().is_empty();
        let mut header = row![heading("识别结果"), space().width(Fill)]
            .align_y(Center)
            .spacing(8);
        if reader.sensitive {
            header = header.push(action(
                if reader.hidden {
                    "显示内容"
                } else {
                    "隐藏内容"
                },
                Msg::RevealQr,
            ));
        } else if self.copy_ready() {
            header = header.push(action("生成二维码", Msg::GenerateQr));
        }
        let content = if reader.hidden {
            container(
                text(tr("识别到 Wi-Fi 配置，内容可能包含密码"))
                    .size(14)
                    .style(style::secondary),
            )
            .center(Fill)
            .style(style::card)
            .into()
        } else {
            self.output_text()
        };
        let footer: Element<'_, Msg> =
            if reader.screenshot.is_some() && self.feedback.is_none() && !self.busy {
                text(tr("点左上角返回，或按 Esc 回到原截图"))
                    .size(13)
                    .style(style::secondary)
                    .into()
            } else {
                self.status()
            };
        let form = column![
            row![
                self.mode_controls(),
                space().width(Fill),
                action("清空", Msg::Clear),
                self.qr_screenshot(),
            ]
            .spacing(8)
            .align_y(Center),
            row![
                path,
                action("识别图片", Msg::LoadQr).on_press_maybe(ready.then_some(Msg::LoadQr))
            ]
            .align_y(Center)
            .spacing(8),
            header.push(self.copy_button()),
            content,
            footer,
        ]
        .spacing(10);
        container(form)
            .padding([9, 14])
            .width(Fill)
            .height(Fill)
            .into()
    }
}
