//! 导入帮助单独显示，和列表、预览共用同一组导入操作。
use super::{Msg, Panel, back};
use crate::style::{self, BOLD, card, glyph, line, scroll, secondary};
use iced::{
    Center, Element, Fill,
    widget::{button, column, container, row, space, text},
};
use rtools_i18n::tr;

impl Panel {
    pub(super) fn import_guide(&self) -> Element<'_, Msg> {
        let header = row![
            back(tr("返回我的插件")),
            space::horizontal(),
            self.import_button(),
        ]
        .align_y(Center);
        let steps = column![
            text(tr("uTools 导入指南")).size(18).font(BOLD),
            step(
                "1",
                tr("选择插件文件"),
                tr("点右上角选择 plugin.json 或未加密的 .upx、.zip。也可把文件或整个插件文件夹拖到本页。"),
            ),
            step(
                "2",
                tr("核对后确认导入"),
                tr("核对清单中的名称和命令。信任来源后，点「确认导入」。预览不会运行代码。"),
            ),
            step(
                "3",
                tr("打开并运行"),
                tr("在「我的插件」中打开，或在快捷搜索输入插件名或命令。检查输入后再点击运行。"),
            ),
        ]
        .spacing(12);

        let example = row![
            glyph("edit", 19),
            column![
                text(tr("离线示例 · 文本小助手")).size(14).font(BOLD),
                text(tr(
                    "导入后，在快捷搜索输入 convert Hello，打开并运行，第一项应为 HELLO。"
                ))
                .size(13)
                .style(secondary)
                .wrapping(text::Wrapping::WordOrGlyph),
            ]
            .spacing(4)
            .width(Fill),
            button(text(tr("预览示例")).size(13))
                .style(style::primary)
                .padding([7, 12])
                .on_press_maybe((!self.local_busy()).then_some(Msg::PreviewExample)),
        ]
        .spacing(12)
        .align_y(Center);
        let help = column![
            steps,
            container(example).padding(12).style(card).width(Fill),
            text(tr("哪些插件可以导入？")).size(15).font(BOLD),
            note("check", tr("可尝试文本转换、字数统计等脚本，或已构建且资源齐全的离线网页。每个包只能含一个插件。")),
            note("close", tr("不支持加密包、原生模块或联网。依赖系统文件、完整 Node.js 或 Electron 的插件可能无法运行。")),
            text(tr("预检通过不保证所有功能可用。缺少入口文件时，请向作者索取完整的发布包。"))
                .size(12)
                .style(secondary),
        ]
        .spacing(12)
        .width(Fill)
        .max_width(660)
        .padding(4);
        column![header, line(), scroll::list(container(help).center_x(Fill))]
            .spacing(10)
            .height(Fill)
            .into()
    }
}

fn step(number: &'static str, title: &'static str, detail: &'static str) -> Element<'static, Msg> {
    let badge = container(text(number).size(13).font(BOLD).style(style::accent))
        .style(card)
        .center(26);
    row![
        badge,
        column![
            text(title).size(14).font(BOLD),
            text(detail)
                .size(13)
                .wrapping(text::Wrapping::WordOrGlyph)
                .style(secondary),
        ]
        .spacing(3)
        .width(Fill),
    ]
    .spacing(10)
    .into()
}

fn note(icon: &str, value: &'static str) -> Element<'static, Msg> {
    row![
        glyph(icon, 16),
        text(value)
            .size(13)
            .width(Fill)
            .wrapping(text::Wrapping::WordOrGlyph)
    ]
    .spacing(7)
    .into()
}
