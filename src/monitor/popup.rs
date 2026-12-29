//! The menu is outside the scrolling viewport so it can flip at window edges.
use super::{Msg, Panel, end::Target};
use crate::style::{self, BOLD, pointer::axis, secondary};
use iced::{
    Center, Color, Element, Fill, Point, Size, Theme, color,
    widget::{
        Space, button, column, container, mouse_area, opaque, pin, responsive, row, stack, svg,
        text,
    },
};
use rtools_i18n::tr;

impl Panel {
    /// Keep the base in the same position so opening the menu preserves list scroll.
    pub(crate) fn layer<'a, M: Clone + 'a>(
        &'a self,
        base: Element<'a, M>,
        map: fn(Msg) -> M,
    ) -> Element<'a, M> {
        let mut layers = stack![base];
        if let Some(prompt) = &self.prompt {
            let modal = prompt.menu_at.is_none();
            let backdrop = container(Space::new())
                .width(Fill)
                .height(Fill)
                .style(move |_| {
                    container::Style::default().background(Color::BLACK.scale_alpha(if modal {
                        0.32
                    } else {
                        0.
                    }))
                });
            let outside = mouse_area(backdrop)
                .on_press(Msg::Dismiss)
                .on_middle_press(Msg::Dismiss)
                .on_right_press(Msg::Dismiss)
                .on_scroll(|_| Msg::Dismiss);
            let popup: Element<'_, Msg> = if let Some(at) = prompt.menu_at {
                responsive(move |size| menu(&prompt.target, at, size)).into()
            } else {
                container(opaque(confirmation(&prompt.target, self.ticket)))
                    .center(Fill)
                    .into()
            };
            let overlay: Element<'_, Msg> = stack![outside, popup].width(Fill).height(Fill).into();
            layers = layers.push(overlay.map(map));
        }
        layers.into()
    }
}

fn action_color(theme: &Theme, protected: bool) -> Color {
    if protected {
        style::palette(theme).muted
    } else if theme.extended_palette().is_dark {
        color!(0xff8982)
    } else {
        color!(0xb52424)
    }
}

fn menu(target: &Target, at: Point, size: Size) -> Element<'static, Msg> {
    let width = 220.;
    let height = 75.;
    let protected = target.protected();
    let label = if protected {
        "不可结束此进程"
    } else {
        "结束进程…"
    };
    let end = button(
        row![
            style::glyph("end-process", 16).style(move |theme, _| svg::Style {
                color: Some(action_color(theme, protected)),
            }),
            text(tr(label)).size(14)
        ]
        .spacing(9)
        .align_y(Center),
    )
    .width(Fill)
    .height(34)
    .padding([7, 9])
    .style(move |theme, status| button::Style {
        text_color: action_color(theme, protected),
        ..style::soft(theme, status)
    })
    .on_press_maybe((!protected).then_some(Msg::AskEnd));
    let item = container(
        column![
            container(
                text(format!("PID {}", target.pid))
                    .size(12)
                    .style(secondary)
            )
            .padding([0, 10])
            .center_y(26),
            style::line(),
            end,
        ]
        .spacing(2),
    )
    .width(width)
    .height(height)
    .padding(5)
    .style(style::popup);
    pin(opaque(item))
        .position(Point::new(
            axis(at.x, width, size.width),
            axis(at.y, height, size.height),
        ))
        .into()
}

fn confirmation(target: &Target, ticket: u64) -> Element<'_, Msg> {
    let cancel = button(text(tr("取消")).size(14))
        .padding([8, 18])
        .style(style::soft)
        .on_press(Msg::Dismiss);
    let end = button(text(tr("结束进程")).size(14))
        .padding([8, 18])
        .style(style::danger)
        .on_press(Msg::ConfirmEnd(ticket));
    let identity = container(
        row![
            text(target.name.as_str())
                .size(14)
                .width(Fill)
                .wrapping(text::Wrapping::WordOrGlyph),
            text(format!("PID {}", target.pid))
                .style(secondary)
                .size(13)
        ]
        .spacing(12)
        .align_y(Center),
    )
    .padding(12)
    .width(Fill)
    .style(style::card);
    container(
        column![
            text(tr("确定要结束此进程吗？")).size(18).font(BOLD),
            identity,
            text(tr("未保存的更改可能会丢失。请先保存需要保留的内容。"))
                .size(14)
                .style(secondary),
            row![Space::new().width(Fill), cancel, end]
                .align_y(Center)
                .spacing(8),
        ]
        .spacing(14),
    )
    .padding(20)
    .width(392)
    .style(style::popup)
    .into()
}
