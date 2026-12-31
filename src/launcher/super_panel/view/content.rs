//! 选中内容、译文和与输入匹配的插件。
use super::{ACTION, CONSENT, HEADER, PREVIEW, RESULT, ResultView, icon, option, wide_panel};
use crate::{
    launcher::{
        Launcher, Msg,
        super_panel::{Event, Language, automatic::Action},
        views::shorten,
    },
    style::{self, glyph, line, scroll, secondary},
};
use iced::{
    Center, Element, Fill,
    widget::{button, column, container, mouse_area, pick_list, row, text, tooltip},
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
        let block: Element<'_, Msg> = {
            let source = mouse_area(scroll::list(
                text(input.to_owned())
                    .size(14)
                    .wrapping(text::Wrapping::WordOrGlyph)
                    .width(Fill),
            ))
            .on_double_click(Msg::Super(Event::Copy(false)));
            container(source)
                .height(PREVIEW - 1)
                .padding([6, 0])
                .width(Fill)
                .into()
        };
        container(block).width(Fill).padding([0, 12]).into()
    }

    pub(super) fn translation_consent(&self) -> Element<'_, Msg> {
        let action = |choice| Msg::Super(Event::Auto(self.panel.revision, choice));
        let enable = button(text(tr("开启自动翻译")).size(12))
            .style(style::primary)
            .padding([5, 9])
            .on_press_maybe((!self.panel.draft.saving).then(|| action(Action::Enable)));
        let dismiss = button(text(tr("不再提示")).size(12))
            .style(style::soft)
            .padding([5, 6])
            .on_press_maybe((!self.panel.draft.saving).then(|| action(Action::Dismiss)));
        let buttons = row![
            enable,
            dismiss,
            iced::widget::Space::new().width(Fill),
            icon("settings", Msg::Super(Event::Customize))
        ]
        .spacing(5)
        .align_y(Center);
        let disclosure = text(tr(
            "开启后，本次及以后唤起时会将短选文（≤80 字）通过网址发给 MyMemory。",
        ))
        .size(12)
        .width(Fill)
        .style(secondary);
        let body = column![disclosure, buttons].spacing(3);
        column![
            line(),
            container(body).padding([0, 11]).center_y(CONSENT - 1)
        ]
        .into()
    }

    fn translation_failure<'a>(&self, error: &'a str) -> Element<'a, Msg> {
        let message = tooltip(
            container(text(tr("翻译失败")).size(12).style(secondary)).width(Fill),
            container(text(error).size(12)).max_width(212).padding(5),
            tooltip::Position::Top,
        )
        .style(style::popup);
        let retry = button(text(tr("重试")).size(12))
            .style(style::soft)
            .padding([5, 8])
            .on_press(Msg::Super(Event::Auto(self.panel.revision, Action::Retry)));
        let bar = row![
            glyph("translate", 17),
            message,
            retry,
            icon("settings", Msg::Super(Event::Customize))
        ]
        .spacing(6)
        .align_y(Center);
        column![line(), container(bar).padding([0, 10]).center_y(HEADER - 1)].into()
    }

    pub(super) fn translation_summary(&self) -> Element<'_, Msg> {
        if let Some(error) = &self.panel.session.summary_error {
            return self.translation_failure(error);
        }
        let output = self.panel.session.output.as_deref();
        let preview = output.map_or_else(
            || tr("正在翻译…").to_owned(),
            |value| {
                let first_line = value.split_whitespace().collect::<Vec<_>>().join(" ");
                shorten(&first_line, if wide_panel() { 34 } else { 26 })
            },
        );
        let mut summary = row![
            glyph("translate", 17),
            container(text(preview).size(12).wrapping(text::Wrapping::None))
                .width(Fill)
                .clip(true)
        ]
        .spacing(4)
        .align_y(Center);
        if output.is_some() {
            summary = summary.push(glyph("next", 15));
        }
        let expand = button(summary)
            .style(style::soft)
            .padding([5, 3])
            .width(Fill)
            .on_press_maybe(output.map(|_| Msg::Super(Event::ToggleResult)));
        let mut bar = row![expand].align_y(Center).spacing(4);
        if output.is_some() {
            bar = bar.push(icon("copy", Msg::Super(Event::Copy(true))));
        }
        column![line(), container(bar).padding([0, 7]).center_y(HEADER - 1)].into()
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
            name.to_string()
        };
        let mut header = row![
            container(
                text(title)
                    .size(12)
                    .style(secondary)
                    .wrapping(text::Wrapping::None)
            )
            .width(Fill)
            .clip(true)
        ]
        .align_y(Center)
        .height(27);
        if s.secondary_text().is_some() {
            let reuse = if original {
                option(tr("恢复原文"), "back", Event::RestoreOriginal)
            } else {
                option(tr("用作原文"), "sort", Event::UseTranslation)
            };
            let copy = icon("copy", Msg::Super(Event::Copy(true)));
            header = header.push(reuse).push(
                tooltip(
                    copy,
                    text(s.copy_label(true)).size(12),
                    tooltip::Position::Top,
                )
                .style(style::popup),
            );
        }
        if s.result_view == ResultView::Expanded {
            header = header.push(icon("close", Msg::Super(Event::ToggleResult)));
        }
        let output = text(s.secondary_text().unwrap_or(tr("等待翻译服务返回…")))
            .size(15)
            .wrapping(text::Wrapping::WordOrGlyph)
            .width(Fill);
        let body = mouse_area(scroll::list(output)).on_double_click(Msg::Super(Event::Copy(true)));
        let bottom = if s.result_view == ResultView::Expanded {
            8.
        } else {
            0.
        };
        let card = container(column![header, body].spacing(4))
            .padding([6, 10])
            .style(style::card)
            .height((RESULT - 6) as f32 - bottom);
        container(card)
            .padding(iced::Padding {
                top: 6.,
                left: 12.,
                right: 12.,
                bottom,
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
                    text(trf!("发送到 {}", shorten(&item.name, 18))).size(14)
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
