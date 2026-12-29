use super::super::{INPUT_IDS, wifi::Read};
use super::{Msg, Panel, heading};
use crate::style;
use iced::{
    Center, Element, Fill,
    widget::{button, column, row, space, text, text_input},
};
use rtools_i18n::tr;

impl Panel {
    pub(super) fn wifi_fields(&self) -> Element<'_, Msg> {
        let name = self.inputs[0].content.text();
        let mut form = column![
            self.wifi_label("网络名称", Read::Network),
            text_input(tr("输入 Wi-Fi 名称（SSID）"), &name)
                .id(INPUT_IDS[0])
                .size(14)
                .padding([10, 12])
                .style(style::field)
                .on_input(Msg::NetworkName)
                .on_submit(if self.mode == 1 {
                    Msg::Tab(false)
                } else {
                    Msg::Run
                }),
        ]
        .spacing(6)
        .width(Fill);
        let hint = if self.mode == 1 {
            form = form
                .push(space().height(6))
                .push(self.wifi_label("Wi-Fi 密码", Read::Password))
                .push(
                    text_input(tr("输入密码，或从系统读取"), &self.extra)
                        .secure(true)
                        .size(14)
                        .padding([10, 12])
                        .style(style::field)
                        .on_input(Msg::Extra)
                        .on_submit(Msg::Run),
                );
            "只读取当前网络，可能需要系统授权。也可手动填写。"
        } else {
            "仅适用于无需密码即可连接的开放网络。"
        };
        form.push(space().height(4))
            .push(text(tr(hint)).size(13).style(style::secondary))
            .into()
    }

    fn wifi_label(&self, title: &'static str, request: Read) -> Element<'static, Msg> {
        let (label, message) = if request == Read::Password {
            ("读取密码", Msg::ReadPassword)
        } else {
            ("使用当前 Wi-Fi", Msg::ReadNetwork)
        };
        let loading = self.wifi.pending == Some(request)
            || (request == Read::Network && self.wifi.pending == Some(Read::Automatic));
        let label = if loading {
            "读取中…"
        } else if request == Read::Password && self.wifi.system_password {
            "已从系统填入"
        } else {
            label
        };
        let control = button(text(tr(label)).size(13))
            .padding([6, 9])
            .style(button::subtle)
            .on_press_maybe(self.can_read_wifi(request).then_some(message));
        row![heading(title), space().width(Fill), control]
            .align_y(Center)
            .into()
    }
}
