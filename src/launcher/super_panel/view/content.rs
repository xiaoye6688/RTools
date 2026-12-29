//! 选中内容、译文和与输入匹配的插件。
use super::{ACTION, PREVIEW, RESULT, editor_style, icon, option};
use crate::{
    launcher::{
        Launcher, Msg,
        super_panel::{Event, INPUT, Language},
        views::shorten,
    },
    style::{self, BOLD, glyph, scroll, secondary},
};
use iced::{
    Center, Element, Fill,
    keyboard::{Key, key::Named},
    widget::{Space, button, column, container, mouse_area, pick_list, row, text, text_editor},
};
use rtools_i18n::{tr, trf};
use rtools_store::Item;

#[derive(Clone, PartialEq)]
struct PluginName(Item);

impl std::fmt::Display for PluginName {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        f.write_str(&shorten(&self.0.name, 28))
    }
}

impl Launcher {
    pub(super) fn selection_preview(&self, input: &str) -> Element<'_, Msg> {
        let s = &self.panel.session;
        let block: Element<'_, Msg> = if let Some(first) = s.files.first() {
            let name = first
                .file_name()
                .unwrap_or(first.as_os_str())
                .to_string_lossy();
            let subtitle = if s.files.len() > 1 {
                s.files
                    .iter()
                    .skip(1)
                    .take(3)
                    .map(|f| f.file_name().unwrap_or(f.as_os_str()).to_string_lossy())
                    .collect::<Vec<_>>()
                    .join(" · ")
            } else {
                first
                    .parent()
                    .unwrap_or(first)
                    .to_string_lossy()
                    .into_owned()
            };
            let summary = column![
                text(shorten(&name, 34)).size(14).font(BOLD),
                text(shorten(&subtitle, 40)).size(12).style(secondary)
            ]
            .spacing(3)
            .width(Fill);
            let row = row![
                glyph("file", 22),
                summary,
                icon("close", Msg::Super(Event::Clear))
            ]
            .spacing(9)
            .align_y(Center);
            container(row)
                .style(style::card)
                .center_y(PREVIEW)
                .padding([0, 10])
                .into()
        } else if s.preview {
            let source = mouse_area(scroll::list(
                text(input.to_owned())
                    .size(14)
                    .wrapping(text::Wrapping::WordOrGlyph)
                    .width(Fill),
            ))
            .on_double_click(Msg::Super(Event::Copy(false)));
            let row = row![
                source,
                option(tr("编辑"), "edit", Event::EditSource),
                icon("close", Msg::Super(Event::Clear))
            ]
            .align_y(Center)
            .spacing(3);
            container(row)
                .style(style::card)
                .height(PREVIEW)
                .padding([9, 8])
                .width(Fill)
                .into()
        } else {
            let editor = text_editor(&s.input)
                .placeholder(tr("输入或粘贴文字，也可以拖入文件"))
                .id(INPUT)
                .height(PREVIEW)
                .size(14)
                .padding(9)
                .style(editor_style)
                .on_action(|action| Msg::Super(Event::Edit(action)))
                .key_binding(|k| {
                    if k.modifiers.command() && matches!(k.key, Key::Named(Named::Enter)) {
                        None
                    } else {
                        text_editor::Binding::from_key_press(k)
                    }
                });
            let mut row = row![editor].align_y(Center).spacing(3);
            if !input.is_empty() {
                row = row.push(icon("close", Msg::Super(Event::Clear)));
            }
            row.into()
        };
        container(block).width(Fill).padding([0, 12]).into()
    }

    pub(super) fn panel_result(&self, input: &str) -> Element<'_, Msg> {
        let s = &self.panel.session;
        let original = s.previous.is_some();
        let title = if original {
            tr("上次原文").to_owned()
        } else if s.translating {
            tr("正在翻译…").to_owned()
        } else {
            let name = Language::from_code(s.language.target(input));
            trf!("译文  ·  {}", name)
        };
        let mut header = row![
            text(title).size(12).style(secondary),
            Space::new().width(Fill)
        ]
        .align_y(Center)
        .height(27);
        if s.secondary_text().is_some() {
            let reuse = if original {
                option(tr("恢复原文"), "back", Event::RestoreOriginal)
            } else {
                option(tr("用作原文"), "sort", Event::UseTranslation)
            };
            header = header
                .push(reuse)
                .push(option(s.copy_label(true), "copy", Event::Copy(true)));
        }
        let output = text(s.secondary_text().unwrap_or(tr("等待翻译服务返回…")))
            .size(15)
            .wrapping(text::Wrapping::WordOrGlyph)
            .width(Fill);
        let body = mouse_area(scroll::list(output)).on_double_click(Msg::Super(Event::Copy(true)));
        let card = container(column![header, body].spacing(4))
            .padding([6, 10])
            .style(style::card)
            .height(RESULT - 6);
        container(card)
            .padding(iced::Padding {
                top: 6.,
                left: 12.,
                right: 12.,
                bottom: 0.,
            })
            .into()
    }

    pub(super) fn panel_plugins(&self, input: &str, plugins: Vec<Item>) -> Element<'_, Msg> {
        let revision = self.panel.revision;
        let preferred = plugins
            .iter()
            .find(|i| self.library.matches_command(&i.target, input))
            .or_else(|| (plugins.len() == 1).then(|| &plugins[0]));
        if let Some(item) = preferred {
            return button(
                row![
                    glyph("grid", 18),
                    text(trf!("发送到 {}", shorten(&item.name, 28))).size(14)
                ]
                .spacing(12)
                .align_y(Center),
            )
            .padding([6, 12])
            .style(style::selectable(false))
            .height(ACTION)
            .width(Fill)
            .on_press(Msg::Super(Event::Plugin(item.clone(), revision)))
            .into();
        }
        let picker = pick_list(
            plugins.into_iter().map(PluginName).collect::<Vec<_>>(),
            None::<PluginName>,
            move |p| Msg::Super(Event::Plugin(p.0, revision)),
        )
        .style(super::super::settings::picker)
        .placeholder(tr("发送到插件"))
        .padding(6)
        .width(Fill)
        .text_size(13);
        container(picker)
            .padding([0, 8])
            .center_y(ACTION)
            .width(Fill)
            .into()
    }
}
