//! Parse common CSS color syntax. Internal channels are unpremultiplied sRGB, in [0, 1].
use rtools_i18n::{tr, trf};

type Rgb = [f64; 3];

#[derive(Clone, Copy)]
struct Color {
    rgb: Rgb,
    alpha: f64,
}

fn number(s: &str) -> Option<f64> {
    s.parse().ok().filter(|x: &f64| x.is_finite())
}

fn channel(s: &str, scale: f64) -> Option<f64> {
    let value = match s.strip_suffix('%') {
        Some(percent) => number(percent)? / 100.0,
        None => number(s)? / scale,
    };
    (0.0..=1.0).contains(&value).then_some(value)
}

fn angle(text: &str) -> Option<f64> {
    let degrees = if let Some(s) = text.strip_suffix("turn") {
        number(s)?.rem_euclid(1.0) * 360.0
    } else if let Some(s) = text.strip_suffix("grad") {
        number(s)?.rem_euclid(400.0) * 0.9
    } else if let Some(s) = text.strip_suffix("rad") {
        number(s)?.rem_euclid(std::f64::consts::TAU).to_degrees()
    } else {
        number(
            text.strip_suffix("deg")
                .or_else(|| text.strip_suffix('°'))
                .unwrap_or(text),
        )?
    };
    Some(degrees.rem_euclid(360.0))
}

fn parse(input: &str) -> Option<Color> {
    if input.len() > 256 {
        return None;
    }
    let text = input.trim().to_ascii_lowercase();
    let hex = text.strip_prefix('#').unwrap_or(&text);
    if hex.bytes().all(|b| b.is_ascii_hexdigit()) && matches!(hex.len(), 3 | 4 | 6 | 8) {
        let width = if hex.len() <= 4 { 1 } else { 2 };
        let mut rgba = [1.0; 4];
        for (i, bytes) in hex.as_bytes().chunks_exact(width).enumerate() {
            let byte = u8::from_str_radix(std::str::from_utf8(bytes).ok()?, 16).ok()?;
            rgba[i] = f64::from(byte) / if width == 1 { 15.0 } else { 255.0 };
        }
        return Some(Color {
            rgb: [rgba[0], rgba[1], rgba[2]],
            alpha: rgba[3],
        });
    }
    let (name, content) = match text.split_once('(') {
        Some((name, s)) => (name.trim(), s.strip_suffix(')')?),
        None => ("rgb", text.as_str()),
    };
    if content
        .split([',', '/', '，'])
        .any(|part| part.trim().is_empty())
    {
        return None;
    }
    let list = content.replace([',', '/', '，'], " ");
    let cells: Vec<_> = list.split_whitespace().collect();
    let parts = if name == "cmyk" { 4 } else { 3 };
    if let Some((values, alpha)) = content.split_once('/')
        && (values.replace([',', '，'], " ").split_whitespace().count() != parts
            || alpha.split_whitespace().count() != 1
            || alpha.contains('/'))
    {
        return None;
    }
    if !(parts..=parts + 1).contains(&cells.len()) {
        return None;
    }
    let alpha = if cells.len() > parts {
        channel(cells[parts], 1.0)?
    } else {
        1.0
    };
    let rgb = match name {
        "rgb" | "rgba" => [
            channel(cells[0], 255.0)?,
            channel(cells[1], 255.0)?,
            channel(cells[2], 255.0)?,
        ],
        "hsl" | "hsla" => {
            let h = angle(cells[0])? / 30.0;
            let s = channel(cells[1], 100.0)?;
            let l = channel(cells[2], 100.0)?;
            let a = s * l.min(1.0 - l);
            [0.0, 8.0, 4.0].map(|n| {
                let k = (n + h) % 12.0;
                l - a * (k - 3.0).min(9.0 - k).clamp(-1.0, 1.0)
            })
        }
        "cmyk" => {
            let k = channel(cells[3], 100.0)?;
            let rgb = |i: usize| Some((1.0 - channel(cells[i], 100.0)?) * (1.0 - k));
            [rgb(0)?, rgb(1)?, rgb(2)?]
        }
        "oklch" => {
            let lightness = channel(cells[0], 1.0)?;
            // CSS Color 4 uses 0.4 for 100% chroma in OKLCH.
            let chroma = channel(cells[1], 1.0)? * if cells[1].ends_with('%') { 0.4 } else { 1.0 };
            let hue = angle(cells[2])?.to_radians();
            from_oklab(lightness, chroma * hue.cos(), chroma * hue.sin())
        }
        _ => return None,
    };
    Some(Color { rgb, alpha })
}

fn byte(channel: f64) -> u8 {
    (channel * 255.0).round() as u8
}

/// Handy for the native workbench swatch and for copying color samples.
pub fn color_rgba(input: &str) -> Option<[u8; 4]> {
    let color = parse(input)?;
    let [r, g, b] = color.rgb.map(byte);
    Some([r, g, b, byte(color.alpha)])
}

fn linear(v: f64) -> f64 {
    if v <= 0.04045 {
        v / 12.92
    } else {
        ((v + 0.055) / 1.055).powf(2.4)
    }
}

fn srgb(v: f64) -> f64 {
    let v = v.clamp(0.0, 1.0);
    if v <= 0.0031308 {
        12.92 * v
    } else {
        1.055 * v.powf(1.0 / 2.4) - 0.055
    }
}

// Matrices and transfer functions from https://bottosson.github.io/posts/oklab/
fn from_oklab(lightness: f64, a: f64, b: f64) -> Rgb {
    let l = (lightness + 0.3963377774 * a + 0.2158037573 * b).powi(3);
    let m = (lightness - 0.1055613458 * a - 0.0638541728 * b).powi(3);
    let s = (lightness - 0.0894841775 * a - 1.2914855480 * b).powi(3);
    [
        4.0767416621 * l - 3.3077115913 * m + 0.2309699292 * s,
        -1.2684380046 * l + 2.6097574011 * m - 0.3413193965 * s,
        -0.0041960863 * l - 0.7034186147 * m + 1.7076147010 * s,
    ]
    .map(srgb)
}

fn to_oklch(rgb: Rgb) -> [f64; 3] {
    let [r, g, b] = rgb.map(linear);
    let l = (0.4122214708 * r + 0.5363325363 * g + 0.0514459929 * b).cbrt();
    let m = (0.2119034982 * r + 0.6806995451 * g + 0.1073969566 * b).cbrt();
    let s = (0.0883024619 * r + 0.2817188376 * g + 0.6299787005 * b).cbrt();
    let lightness = 0.2104542553 * l + 0.7936177850 * m - 0.0040720468 * s;
    let a = 1.9779984951 * l - 2.4285922050 * m + 0.4505937099 * s;
    let b = 0.0259040371 * l + 0.7827717662 * m - 0.8086757660 * s;
    let c = a.hypot(b);
    let h = if c < 1e-6 {
        0.0
    } else {
        b.atan2(a).to_degrees().rem_euclid(360.0)
    };
    [lightness * 100.0, c, h]
}

fn hsl([r, g, b]: Rgb) -> [f64; 3] {
    let max = r.max(g).max(b);
    let min = r.min(g).min(b);
    let delta = max - min;
    let l = (min + max) / 2.0;
    if delta == 0.0 || l == 0.0 || l == 1.0 {
        return [0.0, 0.0, l * 100.0];
    }
    let h = if max == r {
        (g - b) / delta
    } else if max == g {
        (b - r) / delta + 2.0
    } else {
        (r - g) / delta + 4.0
    };
    let saturation = (delta / (2.0 * l.min(1.0 - l))).clamp(0.0, 1.0);
    [h.rem_euclid(6.0) * 60.0, saturation * 100.0, l * 100.0]
}

fn cmyk(rgb: Rgb) -> [f64; 4] {
    let max = rgb[0].max(rgb[1]).max(rgb[2]);
    if max == 0.0 {
        return [0.0, 0.0, 0.0, 100.0];
    }
    let [c, m, y] = rgb.map(|v| (1.0 - v / max) * 100.0);
    [c, m, y, (1.0 - max) * 100.0]
}

fn composite(color: Color, background: Rgb) -> Rgb {
    std::array::from_fn(|i| color.rgb[i] * color.alpha + background[i] * (1.0 - color.alpha))
}

// WCAG 2.2 for normal text. Evaluate thresholds on the unrounded ratio.
fn contrast(fg: Color, bg: Color) -> String {
    let luminance = |rgb: Rgb| {
        let [r, g, b] = rgb.map(linear);
        0.2126 * r + 0.7152 * g + 0.0722 * b
    };
    let background = composite(bg, [1.0; 3]);
    let a = luminance(composite(fg, background));
    let b = luminance(background);
    let ratio = (a.max(b) + 0.05) / (a.min(b) + 0.05);
    let level = if ratio >= 7.0 {
        "AAA"
    } else if ratio >= 4.5 {
        "AA"
    } else {
        tr("未达 AA")
    };
    let large = if ratio >= 3.0 {
        tr("通过")
    } else {
        tr("未通过")
    };
    trf!(
        "对比度 {}:1\n普通文本 {}  ·  大号文本 AA {}",
        format_args!("{ratio:.2}"),
        level,
        large
    )
}

pub(crate) fn run(input: &str, extra: &str, mode: usize) -> Result<String, String> {
    let color = parse(input).ok_or_else(|| tr("请输入有效的 HEX、RGB、HSL、CMYK 或 OKLCH 颜色"))?;
    if mode == 6 {
        let bg = parse(if extra.trim().is_empty() {
            "#fff"
        } else {
            extra
        })
        .ok_or_else(|| tr("请检查背景颜色"))?;
        return Ok(contrast(color, bg));
    }
    let [r, g, b] = color.rgb.map(byte);
    let [h, s, l] = hsl(color.rgb);
    let [c, m, y, k] = cmyk(color.rgb);
    let [lightness, chroma, hue] = to_oklch(color.rgb);
    let (hex_alpha, alpha) = if color.alpha == 1.0 {
        (String::new(), String::new())
    } else {
        (
            format!("{:02X}", byte(color.alpha)),
            format!(" / {:.4}", color.alpha),
        )
    };
    let values = [
        format!("#{r:02X}{g:02X}{b:02X}{hex_alpha}"),
        format!("rgb({r} {g} {b}{alpha})"),
        format!("hsl({h:.2} {s:.2}% {l:.2}%{alpha})"),
        format!("cmyk({c:.2}% {m:.2}% {y:.2}% {k:.2}%{alpha})"),
        format!("oklch({lightness:.3}% {chroma:.5} {hue:.2}{alpha})"),
    ];
    if mode == 0 {
        Ok(values.join("\n"))
    } else {
        Ok(values[mode - 1].clone())
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn conversion() {
        assert_eq!(color_rgba("#f008"), Some([255, 0, 0, 136]));
        assert_eq!(color_rgba("rgba(0, 0, 100%, 0.5)"), Some([0, 0, 255, 128]));
        assert_eq!(color_rgba("hsl(-120deg 100% 50%)"), Some([0, 0, 255, 255]));
        assert_eq!(
            color_rgba("hsl(0.5turn 100% 50%)"),
            Some([0, 255, 255, 255])
        );
        assert_eq!(
            color_rgba("oklch(50% 25% 250)"),
            color_rgba("oklch(.5 .1 250)")
        );
        assert_eq!(color_rgba("cmyk(100%,0%,100%,0%)"), Some([0, 255, 0, 255]));
        assert_eq!(
            color_rgba("oklch(62.796% .25768 29.23)"),
            Some([255, 0, 0, 255])
        );
        for name in ["#fff", "#000", "#0059A1", "#0D9488de", "#00FF00", "#FF00FF"] {
            for value in run(name, "", 0).unwrap().lines() {
                assert_eq!(color_rgba(value), color_rgba(name), "{name} as {value}");
            }
        }
        assert!(run("#000", "#fff", 6).unwrap().contains("21.00:1"));
        assert!(run("#0000", "#fff", 6).unwrap().contains("1.00:1"));
        for input in [
            "rgb(1 2 300)",
            "#1122aa66dd",
            "rgb(NaN 2 1)",
            "rgb(1 2)",
            "##abc",
            "rgb(1,2,3,-1)",
            "rgb(1,,2,3)",
            "rgb(1 / 2 / 3)",
            "hsl(30degdeg 100% 50%)",
        ] {
            assert_eq!(color_rgba(input), None, "{input}");
        }
    }
}
