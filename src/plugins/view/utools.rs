//! 本地导入只展示已预检的清单快照，用户确认后才写入插件目录。

use super::{Msg, Panel, Plugin, mark};
use crate::plugins::importing::Import;
use crate::style::{self, BOLD, card, line, pill, scroll, secondary};
use iced::{
    Center, Element, Fill,
    widget::{button, column, container, row, space, text, tooltip},
};
use rtools_i18n::{tr, trf};
use std::time::Duration;

pub(super) const LIMITS: &str =
    "此插件仅支持部分 JS 模块，无法访问系统文件或网络。复制结果需手动确认。";

impl Panel {
    pub(super) fn import_button(&self) -> Element<'_, Msg> {
        let open = button(text(tr("导入 uTools 插件")).size(13))
            .style(style::primary)
            .padding([7, 12])
            .on_press_maybe((!self.local_busy()).then_some(Msg::ImportUtools));
        let help = column![
            text(tr(
                "选择 plugin.json、.upx、.zip，或拖入插件文件夹。支持文本脚本和本地网页，不支持加密包。"
            ))
            .size(13),
            text(tr("仅兼容部分 Node.js 和 Electron 接口。")).size(12).style(secondary),
        ]
        .spacing(6)
        .max_width(300);
        tooltip(open, help, tooltip::Position::Bottom)
            .delay(Duration::from_millis(350))
            .padding(12)
            .gap(6)
            .snap_within_viewport(true)
            .style(card)
            .into()
    }

    pub(super) fn confirm_import<'a>(&'a self, preview: &'a Import) -> Element<'a, Msg> {
        let header = row![
            text(tr("导入 uTools 插件")).size(17).font(BOLD),
            space::horizontal(),
            text(tr("清单预览")).size(12).style(secondary),
        ]
        .align_y(Center);
        let identity = row![
            mark(preview.name()),
            column![
                text(preview.name())
                    .font(BOLD)
                    .size(16)
                    .wrapping(text::Wrapping::WordOrGlyph),
                text(preview.id()).size(12).style(secondary),
            ]
            .spacing(3)
            .width(Fill),
        ]
        .spacing(12)
        .align_y(Center);
        let mut commands = column![
            identity,
            text(trf!("可用功能（{}）", preview.features().len()))
                .size(13)
                .font(BOLD)
        ]
        .spacing(12)
        .padding(4);
        for feature in preview.features() {
            let summary = if feature.explain.is_empty() {
                &feature.code
            } else {
                &feature.explain
            };
            let item = column![
                text(feature.cmds.join("  ·  "))
                    .size(14)
                    .wrapping(text::Wrapping::WordOrGlyph),
                text(summary)
                    .size(12)
                    .style(secondary)
                    .wrapping(text::Wrapping::WordOrGlyph),
            ]
            .spacing(4);
            commands = commands.push(item);
        }
        let footer = row![
            text(tr("请仅导入来源可信的插件。")).size(13).width(Fill),
            pill(tr("取消"), Msg::CancelImport),
            button(text(tr("确认导入")).size(13))
                .style(style::primary)
                .padding([7, 14])
                .on_press_maybe((!self.local_busy()).then_some(Msg::ConfirmImport)),
        ]
        .align_y(Center)
        .spacing(8);
        let limits = match preview {
            Import::Text(_) => LIMITS,
            Import::Web(_) => {
                "本地网页需确认后运行，不提供 Node.js、Electron 或外部网络。关窗时在插件目录保存最多 128 KiB 数据。"
            }
        };
        let body = column![
            header,
            line(),
            scroll::list(commands),
            container(text(tr(limits)).size(13))
                .style(card)
                .padding(12)
                .width(Fill),
            footer,
        ]
        .spacing(12)
        .height(Fill)
        .max_width(620);
        container(body).center_x(Fill).into()
    }
}

pub(super) fn instructions(plugin: &Plugin) -> Element<'_, Msg> {
    let mut content = column![].spacing(10);
    if !plugin.description.is_empty() {
        content = content.push(text(&plugin.description).size(14));
    }
    if !plugin.commands.is_empty() {
        content = content.push(
            container(
                column![
                    text(tr("可用命令")).size(13).font(BOLD),
                    text(plugin.commands.join("  ·  "))
                        .size(14)
                        .wrapping(text::Wrapping::WordOrGlyph),
                ]
                .spacing(6),
            )
            .style(card)
            .padding(12)
            .width(Fill),
        );
    }
    content
        .push(
            text(tr(
                "输入命令后空一格，再输入文本。也可以直接输入文本，有多个功能时再选择。",
            ))
            .size(13),
        )
        .push(
            text(tr("仅在点击运行或按回车后，插件才会收到输入内容。"))
                .size(12)
                .style(secondary),
        )
        .into()
}
