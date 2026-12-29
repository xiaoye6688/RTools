//! Shared launcher styling. Colors are selected from the active OS or user theme.
pub(crate) mod pointer;
pub(crate) mod scroll;

use iced::{
    Border, Color, Element, Fill, Font, Theme, color, font,
    widget::{button, container, pick_list, svg, text, text_input},
};

pub const ACCENT: Color = color!(0xe96436);
pub const BOLD: Font = Font {
    weight: font::Weight::Semibold,
    ..FONT
};
#[cfg(target_os = "windows")]
pub const FONT: Font = Font::with_name("Microsoft YaHei UI");
#[cfg(target_os = "macos")]
pub const FONT: Font = Font::with_name("PingFang SC");
#[cfg(not(any(target_os = "macos", windows)))]
pub const FONT: Font = Font::DEFAULT;

#[derive(Clone, Copy)]
pub struct Colors {
    pub bg: Color,
    pub fg: Color,
    pub subtle: Color,
    pub muted: Color,
    pub border: Color,
    pub hover: Color,
    pub selected: Color,
    pub field: Color,
}

pub fn palette(theme: &Theme) -> Colors {
    if theme.extended_palette().is_dark {
        Colors {
            bg: color!(0x242528),
            fg: color!(0xf3f3f6),
            subtle: color!(0xb5b6bd),
            muted: color!(0x989aa4),
            border: color!(0x38393d),
            hover: color!(0x34363b),
            selected: color!(0x44464d),
            field: color!(0x2d2f33),
        }
    } else {
        Colors {
            bg: Color::WHITE,
            fg: color!(0x26282c),
            subtle: color!(0x565964),
            muted: color!(0x787d86),
            border: color!(0xe8e9eb),
            hover: color!(0xf4f5f7),
            selected: color!(0xe9ebf0),
            field: color!(0xf8f9fa),
        }
    }
}

pub fn border(color: Color, radius: f32) -> Border {
    Border {
        color,
        radius: radius.into(),
        width: 1.0,
    }
}

pub fn surface(theme: &Theme) -> container::Style {
    let p = palette(theme);
    container::Style {
        background: Some(p.bg.into()),
        text_color: Some(p.fg),
        border: border(p.border, rtools_desktop::LAUNCHER_RADIUS),
        ..Default::default()
    }
}
pub(crate) fn popup(theme: &Theme) -> container::Style {
    let p = palette(theme);
    let alpha = if theme.extended_palette().is_dark {
        0.44
    } else {
        0.16
    };
    container::Style {
        background: Some(p.bg.into()),
        text_color: Some(p.fg),
        border: border(p.border, 10.),
        shadow: iced::Shadow {
            color: Color::BLACK.scale_alpha(alpha),
            offset: iced::Vector::new(0., 3.),
            blur_radius: 14.,
        },
        ..Default::default()
    }
}

pub fn card(theme: &Theme) -> container::Style {
    let p = palette(theme);
    container::Style {
        background: Some(p.field.into()),
        text_color: Some(p.fg),
        border: border(p.border, 8.),
        ..Default::default()
    }
}

pub(crate) fn picker(theme: &Theme, status: pick_list::Status) -> pick_list::Style {
    let p = palette(theme);
    let outline = match status {
        pick_list::Status::Active => p.border,
        pick_list::Status::Hovered => p.muted,
        pick_list::Status::Opened { .. } => ACCENT,
    };
    pick_list::Style {
        text_color: p.fg,
        placeholder_color: p.muted,
        handle_color: p.subtle,
        background: p.field.into(),
        border: border(outline, 8.0),
    }
}

pub fn secondary(theme: &Theme) -> text::Style {
    text::Style {
        color: Some(palette(theme).muted),
    }
}
pub fn line<'a, M: 'a>() -> Element<'a, M> {
    container(iced::widget::Space::new())
        .width(Fill)
        .height(1)
        .style(|theme: &Theme| container::Style::default().background(palette(theme).border))
        .into()
}
pub fn selectable(selected: bool) -> impl Fn(&Theme, button::Status) -> button::Style {
    move |theme, status| {
        let p = palette(theme);
        let bg = match status {
            button::Status::Pressed => p.selected,
            _ if selected => p.selected,
            button::Status::Hovered => p.hover,
            _ => Color::TRANSPARENT,
        };
        button::Style {
            background: Some(bg.into()),
            text_color: p.fg,
            border: Border::default().rounded(8.),
            ..Default::default()
        }
    }
}
pub fn soft(theme: &Theme, status: button::Status) -> button::Style {
    let p = palette(theme);
    let mut style = selectable(false)(theme, status);
    style.text_color = if status == button::Status::Disabled {
        p.muted
    } else {
        p.subtle
    };
    style
}
pub fn primary(theme: &Theme, status: button::Status) -> button::Style {
    let mut style = selectable(false)(theme, status);
    style.background = Some(
        match status {
            button::Status::Hovered => color!(0xd95928),
            button::Status::Disabled => palette(theme).selected,
            _ => ACCENT,
        }
        .into(),
    );
    style.text_color = if status == button::Status::Disabled {
        palette(theme).subtle
    } else {
        Color::WHITE
    };
    style
}
pub fn search(theme: &Theme, _: text_input::Status) -> text_input::Style {
    let p = palette(theme);
    text_input::Style {
        background: Color::TRANSPARENT.into(),
        border: Border::default(),
        icon: p.subtle,
        placeholder: p.muted,
        value: p.fg,
        selection: Color { a: 0.24, ..ACCENT },
    }
}
pub fn pill<'a, M: Clone + 'a>(label: &'a str, msg: M) -> Element<'a, M> {
    button(text(label).size(13))
        .on_press(msg)
        .padding([6, 10])
        .style(soft)
        .into()
}
pub fn action<'a, M: Clone + 'a>(label: &'a str, msg: M) -> Element<'a, M> {
    button(text(label).size(13))
        .on_press(msg)
        .padding([7, 14])
        .style(primary)
        .into()
}
pub fn key<'a, M: 'a>(label: &'a str) -> Element<'a, M> {
    container(text(label).size(11).style(secondary))
        .padding([2, 6])
        .style(|theme: &Theme| {
            let p = palette(theme);
            container::Style {
                background: Some(p.field.into()),
                border: border(p.border, 4.),
                ..Default::default()
            }
        })
        .into()
}

/// Draw small monochrome controls without depending on the machine's symbol fonts.
pub fn glyph<'a>(name: &str, size: u32) -> svg::Svg<'a> {
    let path = match name {
        "search" => "M21 21l-5.3-5.3M18 10a8 8 0 1 1-16 0a8 8 0 1 1 16 0",
        "pin" => "M9 3h6m-5 0-1 8-3 3v1h12v-1l-3-3-1-8m-2 12v6",
        "open" => "M10 5H5a2 2 0 0 0-2 2v12a2 2 0 0 0 2 2h12a2 2 0 0 0 2-2v-5M14 3h7v7M21 3 10 14",
        "copy" => {
            "M9 8h10a2 2 0 0 1 2 2v9a2 2 0 0 1-2 2H9a2 2 0 0 1-2-2v-9a2 2 0 0 1 2-2ZM3 15V5a2 2 0 0 1 2-2h10"
        }
        "forget" => "M20 10a8.5 8.5 0 1 0-9 10.5M12 7v5l2 1M16 16l5 5m0-5-5 5",
        "first" => "M5 4h14M12 8v12M6 14l6-6 6 6",
        "back" => "M14 5l-7 7 7 7M7 12h14",
        "qr" => "M3 3h7v7H3zM14 3h7v7h-7zM3 14h7v7H3zM14 14h3v3h-3zM21 14v3M14 21h3M21 21h-1",
        "end-process" => "M8 3h8l5 5v8l-5 5H8l-5-5V8zM9 9l6 6m0-6-6 6",
        "close" => "M5 5l14 14M19 5L5 19",
        "grid" => "M3 3h7v7H3z M14 3h7v7h-7z M3 14h7v7H3z M14 14h7v7h-7z",
        "panel" => {
            "M4 4h16a1 1 0 0 1 1 1v14a1 1 0 0 1-1 1H4a1 1 0 0 1-1-1V5a1 1 0 0 1 1-1M3 10h18M10 10v10"
        }
        "edit" => "M14 5l5 5M4 20l5-1L21 7l-4-4L5 15z",
        "translate" => "M3 5h12M9 3v2M5 8c1 4 4 6 7 7M13 5C12 11 7 15 3 17M12 21l5-12 5 12M14 17h6",
        "market" => {
            "M3 10l2-6h14l2 6a3 3 0 0 1-6 0 3 3 0 0 1-6 0 3 3 0 0 1-6 0M5 13v7h14v-7M10 20v-4h4v4"
        }
        "box" => "M12 2l9 5v10l-9 5-9-5V7l9-5zM3 7l9 5 9-5M12 12v10M8 5l9 5",
        "folder" => "M3 6h6l2 2h10v11H3z",
        "settings" => "M4 6h16M4 12h16M4 18h16M9 4v4M16 10v4M8 16v4",
        "add" => "M12 4v16M4 12h16",
        "grip" => "M9 5h.1M15 5h.1M9 12h.1M15 12h.1M9 19h.1M15 19h.1",
        "sort" => "M6 3v18m-4-4 4 4 4-4M14 7l4-4 4 4m-4-4v18",
        "forward" => "M10 5l7 7-7 7M17 12H3",
        "unpin" => "M3 3l18 18M9 3h6m-1 0 1 8 3 3m-8-6-1 3-3 3v1h9m-3 0v6",
        "file" => "M6 3h8l5 5v13H6zM14 3v6h5M9 13h7M9 16h5",
        "next" => "M9 6l6 6-6 6",
        _ => "M4 12h16",
    };
    let data = format!(
        r#"<svg xmlns="http://www.w3.org/2000/svg" width="24" height="24" viewBox="0 0 24 24"><path d="{path}" fill="none" stroke="white" stroke-width="1.7" stroke-linecap="round" stroke-linejoin="round"/></svg>"#
    );
    svg(svg::Handle::from_memory(data.into_bytes()))
        .width(size as f32)
        .height(size as f32)
        .style(|theme: &Theme, _| svg::Style {
            color: Some(palette(theme).subtle),
        })
}

/// 表单输入框与搜索栏共用调色板，并保留可见的键盘焦点。
pub fn field(theme: &Theme, status: text_input::Status) -> text_input::Style {
    let p = palette(theme);
    let edge = match status {
        text_input::Status::Focused { .. } => ACCENT,
        text_input::Status::Hovered => p.muted,
        _ => p.border,
    };
    text_input::Style {
        background: p.field.into(),
        border: border(edge, 8.),
        ..search(theme, status)
    }
}

pub fn danger(theme: &Theme, status: button::Status) -> button::Style {
    let mut style = button::danger(theme, status);
    style.border = style.border.rounded(8.);
    style
}

/// 工具列表中的清除按钮只清空关键词，保留当前的分类和筛选条件。
pub fn clear_search<M: Clone + 'static>(
    query: &str,
    message: M,
) -> Option<button::Button<'static, M>> {
    (!query.is_empty()).then(|| {
        button(glyph("close", 14))
            .padding(3)
            .style(soft)
            .on_press(message)
    })
}
