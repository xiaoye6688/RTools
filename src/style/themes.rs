//! 配色与明暗分别保存。原生窗口、Iced 控件和自绘区域共用同一组颜色。
use iced::{Color, Theme, color, theme::Palette};
use rtools_store::ColorScheme;
use std::sync::LazyLock;

fn base(scheme: ColorScheme, dark: bool) -> Palette {
    use ColorScheme::*;
    let (background, text, primary) = match (scheme, dark) {
        (Iris, false) => (color!(0xfefeff), color!(0x222338), color!(0x5940c3)),
        (Terra, false) => (color!(0xfffefa), color!(0x322620), color!(0xac4b23)),
        (Mint, false) => (color!(0xfcfffe), color!(0x1b3230), color!(0x067662)),
        (Slate, false) => (color!(0xfdfefe), color!(0x1c2a3e), color!(0x365e9d)),
        (Iris, true) => (color!(0x211f2d), color!(0xf5f2ff), color!(0xbdaaff)),
        (Terra, true) => (color!(0x28221f), color!(0xfff7ef), color!(0xffaf85)),
        (Mint, true) => (color!(0x182724), color!(0xecfaf6), color!(0x74e1c5)),
        (Slate, true) => (color!(0x1b2330), color!(0xeef4fe), color!(0x97c2ff)),
    };
    Palette {
        background,
        text,
        primary,
        ..if dark { Palette::DARK } else { Palette::LIGHT }
    }
}

// 仅构造八次 Iced 的扩展调色板，绘制时复用 Theme 内部的 Arc。
static THEMES: LazyLock<[(ColorScheme, [Theme; 2]); 4]> = LazyLock::new(|| {
    ColorScheme::ALL.map(|scheme| {
        let pair = [false, true]
            .map(|dark| Theme::custom(format!("RTools {scheme:?} {dark}"), base(scheme, dark)));
        (scheme, pair)
    })
});

pub(crate) fn theme(scheme: ColorScheme, dark: bool) -> Theme {
    let (_, pair) = THEMES
        .iter()
        .find(|(key, _)| *key == scheme)
        .expect("每个配色都有深浅两套调色板");
    pair[usize::from(dark)].clone()
}

pub(crate) fn swatch(scheme: ColorScheme, dark: bool) -> Color {
    base(scheme, dark).primary
}

pub(crate) fn window(theme: &Theme) -> iced::theme::Style {
    let mut background = theme.palette().background;
    // iced_winit 绘制输入法预编辑时会强制底色不透明，透明窗口也要保留主题 RGB。
    // macOS 由原生图层裁剪圆角，保留不透明底色以免边缘混入黑色。
    if !cfg!(target_os = "macos") {
        background.a = 0.0;
    }
    iced::theme::Style {
        background_color: background,
        text_color: theme.palette().text,
    }
}

#[derive(Clone, Copy)]
pub(crate) struct Colors {
    pub bg: Color,
    pub fg: Color,
    pub accent: Color,
    pub on_accent: Color,
    pub subtle: Color,
    pub muted: Color,
    pub border: Color,
    pub hover: Color,
    pub selected: Color,
    pub field: Color,
    pub halo: Color,
    pub active_text: Color,
}

/// 预先混成不透明的颜色，避免菜单或选中项叠加时透出底层内容。
pub(super) fn blend(bg: Color, fg: Color, amount: f32) -> Color {
    let channel = |a: f32, b: f32| a + (b - a) * amount;
    Color::from_rgb(
        channel(bg.r, fg.r),
        channel(bg.g, fg.g),
        channel(bg.b, fg.b),
    )
}

pub(crate) fn palette(theme: &Theme) -> Colors {
    let dark = theme.extended_palette().is_dark;
    let Palette {
        background: bg,
        text: fg,
        primary: accent,
        ..
    } = theme.palette();
    Colors {
        bg,
        fg,
        accent,
        on_accent: if dark { bg } else { Color::WHITE },
        subtle: blend(bg, fg, 0.75),
        muted: blend(bg, fg, 0.67),
        border: blend(bg, fg, if dark { 0.15 } else { 0.11 }),
        hover: blend(bg, fg, 0.06),
        selected: blend(bg, accent, if dark { 0.16 } else { 0.10 }),
        field: blend(bg, accent, if dark { 0.05 } else { 0.038 }),
        halo: blend(bg, accent, 0.35),
        active_text: if dark {
            accent
        } else {
            blend(accent, fg, 0.12)
        },
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn ime_preedit_uses_theme_colors_without_changing_window_opacity() {
        for scheme in ColorScheme::ALL {
            for dark in [false, true] {
                let theme = theme(scheme, dark);
                let style = window(&theme);
                let mut background = style.background_color;
                let opacity = if cfg!(target_os = "macos") { 1.0 } else { 0.0 };
                assert_eq!(background.a, opacity);

                // 模拟 iced_winit::window::Preedit::draw 恢复不透明底色。
                background.a = 1.0;
                assert_eq!(background, theme.palette().background);
                assert_eq!(style.text_color, theme.palette().text);
                assert!(style.text_color.relative_contrast(background) >= 4.5);
            }
        }
    }

    #[test]
    fn each_scheme_keeps_text_readable_in_both_modes() {
        for dark in [false, true] {
            let mut accents = Vec::new();
            for scheme in ColorScheme::ALL {
                let theme = theme(scheme, dark);
                assert_eq!(theme.extended_palette().is_dark, dark);
                let p = palette(&theme);
                assert!(!accents.contains(&p.accent));
                accents.push(p.accent);
                assert_eq!(p.accent, swatch(scheme, dark));
                for (fg, bg) in [
                    (p.fg, p.bg),
                    (p.muted, p.field),
                    (p.subtle, p.hover),
                    (p.active_text, p.selected),
                    (p.on_accent, p.accent),
                ] {
                    assert!(
                        fg.relative_contrast(bg) >= 4.5,
                        "{scheme:?} {dark} {fg:?} on {bg:?}"
                    );
                }
            }
        }
    }
}
