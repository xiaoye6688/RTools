use crate::launcher::{Launcher, Msg, context_menu, library::tool_item, pointer};
use crate::style::{self, BOLD, palette, scroll};
use iced::widget::{button, column, container, row, text};
use iced::{Center, Element, Fill};
use rtools_i18n::tr;

impl Launcher {
    pub(in crate::launcher) fn workspace(&self) -> Element<'_, Msg> {
        let mut groups = column![].spacing(18);
        for (title, tools) in [
            (
                tr("日常效率"),
                ["memo", "todo", "calendar", "focus", "calculator"],
            ),
            (
                tr("文本与剪贴板"),
                ["clipboard", "snippets", "emoji", "file-compare", "qr-code"],
            ),
            (
                tr("图像与文件"),
                ["screenshot", "ocr", "image", "color-picker", "archive"],
            ),
            (
                tr("开发与系统"),
                [
                    "json-format",
                    "timestamp",
                    "crypto-tool",
                    "system-info",
                    "monitor",
                ],
            ),
        ] {
            let mut tiles = row![].spacing(10);
            for id in tools {
                let item = tool_item(id);
                let active = self
                    .menu
                    .as_ref()
                    .is_some_and(|m| m.target == context_menu::Target::Workspace(id));
                let tile = column![
                    self.icon(&item, 36),
                    text(item.name).size(14).align_x(Center)
                ]
                .spacing(9)
                .align_x(Center);
                tiles = tiles.push(pointer::target(
                    context_menu::Target::Workspace(id),
                    button(container(tile).center_x(Fill).center_y(88))
                        .style(move |theme, status| {
                            let mut base = style::selectable(active)(theme, status);
                            let p = palette(theme);
                            base.border = style::border(
                                if active || matches!(status, button::Status::Hovered) {
                                    p.accent
                                } else {
                                    p.border
                                },
                                12.,
                            );
                            base
                        })
                        .padding(0)
                        .width(Fill)
                        .on_press(Msg::QuickTool(id)),
                ));
            }
            groups = groups.push(column![text(title).size(15).font(BOLD), tiles].spacing(10));
        }
        scroll::list(groups.padding([2, 4]))
    }
}
