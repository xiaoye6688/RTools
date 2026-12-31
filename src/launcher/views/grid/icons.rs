//! 内置工具沿用同一份 SVG，应用和插件的图标不参与配色。
use crate::launcher::Msg;
use crate::style;
use iced::widget::{container, svg};
use iced::{Border, Color, Element, Theme, color};
use rtools_builtin::{TOOLS, Tool};
use rtools_store::ColorScheme;
use std::collections::HashMap;
use std::sync::LazyLock;

// 仅提取随程序编译的工具图标。保留原始视口、缩放、许可和路径。
fn foreground(bytes: &[u8]) -> Option<Vec<u8>> {
    let source = std::str::from_utf8(bytes).ok()?;
    let (head, rest) = source.split_once("<rect ")?;
    let (plate, glyph) = rest.split_once("/>")?;
    plate
        .contains("url(#bg)")
        .then(|| [head, glyph].concat().into_bytes())
}

// 调色在绘制时完成，切换明暗模式无需重新生成 SVG。
static GLYPHS: LazyLock<HashMap<&str, svg::Handle>> = LazyLock::new(|| {
    TOOLS
        .iter()
        .filter_map(|tool| Some((tool.id, svg::Handle::from_memory(foreground(tool.icon)?))))
        .collect()
});

fn ink(id: &str, dark: bool) -> Color {
    let (light, night) = match id {
        "calculator" | "clipboard" => (color!(0x1958ca), color!(0x91bcff)),
        "memo" | "todo" | "archive" | "json-format" | "emoji" => {
            (color!(0xa45108), color!(0xffbc79))
        }
        "qr-code" | "super-panel" | "ocr" => (color!(0x6140bf), color!(0xbca9ff)),
        "image" | "plugins" => (color!(0x8838b5), color!(0xdaa3fa)),
        "color-picker" => (color!(0xac2a79), color!(0xf8a3d5)),
        "timestamp" | "crypto-tool" | "system-info" | "monitor" => {
            (color!(0x007263), color!(0x74dac4))
        }
        "screenshot" | "focus" => (color!(0xc23d2b), color!(0xffa293)),
        "calendar" => (color!(0xbc3250), color!(0xff9db4)),
        "file-compare" | "snippets" => (color!(0x394fc3), color!(0xa7b6ff)),
        _ => (color!(0x526079), color!(0xb4c4db)),
    };
    if dark { night } else { light }
}

pub(super) fn tool(
    tool: &'static Tool,
    size: u32,
    scheme: ColorScheme,
    selected: bool,
) -> Element<'static, Msg> {
    let side = size as f32;
    if !matches!(scheme, ColorScheme::Terra)
        && let Some(glyph) = GLYPHS.get(tool.id)
    {
        let mono = matches!(scheme, ColorScheme::Slate);
        let mark = svg(glyph.clone())
            .width(side)
            .height(side)
            .style(move |theme: &Theme, _| {
                let color = if selected {
                    style::palette(theme).on_accent
                } else if mono {
                    style::palette(theme).fg
                } else {
                    ink(tool.id, theme.extended_palette().is_dark)
                };
                svg::Style { color: Some(color) }
            });
        return container(mark)
            .style(move |theme: &Theme| {
                let dark = theme.extended_palette().is_dark;
                let tint = if selected || mono {
                    style::palette(theme).accent
                } else {
                    ink(tool.id, dark)
                };
                let background = Color {
                    a: if selected {
                        1.0
                    } else if dark {
                        0.15
                    } else {
                        0.11
                    },
                    ..tint
                };
                container::Style {
                    background: Some(background.into()),
                    border: Border::default().rounded(side * (60.0 / 256.0)),
                    ..Default::default()
                }
            })
            .into();
    }
    // 陶土橙和未提供独立前景的资源保留原彩。
    svg(svg::Handle::from_memory(tool.icon))
        .width(side)
        .height(side)
        .into()
}

#[cfg(test)]
mod tests {
    use super::*;
    use resvg::{
        tiny_skia::{Pixmap, Transform},
        usvg::{Options, Tree},
    };

    #[test]
    fn every_builtin_has_a_visible_foreground_without_a_solid_plate() {
        for tool in TOOLS {
            let bytes = foreground(tool.icon).expect(tool.id);
            let svg = Tree::from_data(&bytes, &Options::default()).expect(tool.id);
            for side in [19, 36] {
                let mut frame = Pixmap::new(side, side).unwrap();
                let scale = side as f32 / svg.size().width();
                resvg::render(
                    &svg,
                    Transform::from_scale(scale, scale),
                    &mut frame.as_mut(),
                );
                let (pixels, _) = frame.data().as_chunks::<4>();
                let visible = pixels.iter().filter(|p| p[3] > 127).count();
                assert!(
                    visible > pixels.len() / 20 && visible < pixels.len() / 2,
                    "{} @ {side}: {visible} pixels",
                    tool.id
                );
            }
        }
    }
}
