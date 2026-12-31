use qrcode::{Color, QrCode};
use rtools_i18n::{tr, trf};
use std::borrow::Cow;

mod read;
pub use read::{MAX_EDGE as QR_MAX_EDGE, read_qr_png_or_jpeg};

// ZXing Wi-Fi network format. Escaping prevents embedded separators from
// introducing other fields while preserving spaces and Unicode verbatim.
fn wifi_field(text: &str) -> String {
    let mut out = String::new();
    for c in text.chars() {
        if matches!(c, '\\' | ';' | ',' | '"' | ':') {
            out.push('\\');
        }
        out.push(c);
    }
    out
}

fn payload<'a>(input: &'a str, extra: &str, mode: usize) -> Result<Cow<'a, str>, String> {
    if mode == 0 {
        return Ok(Cow::Borrowed(input));
    }
    if input.is_empty() || input.len() > 32 || input.contains(['\0', '\n', '\r']) {
        return Err(tr("请输入 1 到 32 字节的 Wi-Fi 名称").into());
    }
    let ssid = wifi_field(input);
    match mode {
        1 => {
            if extra.is_empty() || extra.len() > 64 || extra.contains(['\0', '\n', '\r']) {
                return Err(tr("请输入有效的 Wi-Fi 密码").into());
            }
            Ok(format!("WIFI:T:WPA;S:{ssid};P:{};;", wifi_field(extra)).into())
        }
        2 => Ok(format!("WIFI:T:nopass;S:{ssid};;").into()),
        _ => Err(tr("不支持的二维码模式").into()),
    }
}

fn encode(text: &str) -> Result<QrCode, String> {
    if text.is_empty() {
        return Err(tr("输入要生成二维码的内容").into());
    }
    // QR version 40-M cannot represent more than 5596 numeric digits.
    if text.len() > 5596 {
        return Err(tr("内容超出二维码容量").into());
    }
    QrCode::new(text.as_bytes()).map_err(|_| tr("内容超出二维码容量").into())
}

pub(crate) fn summary(input: &str, extra: &str, mode: usize) -> Result<String, String> {
    let text = payload(input, extra, mode)?;
    let size = encode(&text)?.width();
    if mode == 1 {
        return Ok(tr("Wi-Fi 二维码包含密码，请仅分享给可信的人").into());
    }
    Ok(trf!(
        "二维码已生成 · {} 字节 · {} × {} 模块",
        text.len(),
        size,
        size
    ))
}

/// Generate the PNG for a mode returned by modes("qr-code").
pub fn qr_png_for(input: &str, extra: &str, mode: usize) -> Result<Vec<u8>, String> {
    qr_png(&payload(input, extra, mode)?)
}

/// Use whole pixels per module plus a four-module quiet zone for reliable scanning.
pub fn qr_png(text: &str) -> Result<Vec<u8>, String> {
    const MARGIN: usize = 4;
    let code = encode(text)?;
    let modules = code.width();
    let scale = 1024 / (modules + 2 * MARGIN);
    let size = (modules + 2 * MARGIN) * scale;
    let mut pixels = vec![255; size * size];
    for y in 0..modules {
        for x in 0..modules {
            if code[(x, y)] == Color::Dark {
                let start = (y + MARGIN) * scale * size + (x + MARGIN) * scale;
                for offset in 0..scale {
                    let index = start + offset * size;
                    pixels[index..index + scale].fill(0);
                }
            }
        }
    }

    let mut data = Vec::new();
    let mut encoder = png::Encoder::new(&mut data, size as u32, size as u32);
    encoder.set_color(png::ColorType::Grayscale);
    encoder.set_depth(png::BitDepth::Eight);
    encoder.set_compression(png::Compression::Fast);
    {
        let mut writer = encoder.write_header().map_err(|e| e.to_string())?;
        writer
            .write_image_data(&pixels)
            .map_err(|e| e.to_string())?;
        writer.finish().map_err(|e| e.to_string())?;
    }
    Ok(data)
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn wifi_fields() {
        let text = payload(r#"房间";P:#"#, r#"a\b,c;d:"#, 1).unwrap();
        assert_eq!(text, r#"WIFI:T:WPA;S:房间\"\;P\:#;P:a\\b\,c\;d\:;;"#);
        assert_eq!(
            payload("Cafe", "ignored", 2).unwrap(),
            "WIFI:T:nopass;S:Cafe;;"
        );
        assert!(payload("Cafe", "", 1).is_err());
        assert!(payload(&"a".repeat(33), "a", 1).is_err());
        assert!(!summary("Cafe", "12345678", 1).unwrap().contains("12345678"));
    }

    #[test]
    fn png_preserves_every_module_and_quiet_zone() {
        let png = qr_png_for("中文/🙂", "", 0).unwrap();
        let expected = QrCode::new("中文/🙂").unwrap();
        let mut reader = png::Decoder::new(std::io::Cursor::new(png))
            .read_info()
            .unwrap();
        let mut pixels = vec![0; reader.output_buffer_size().unwrap()];
        let frame = reader.next_frame(&mut pixels).unwrap();
        assert_eq!(frame.color_type, png::ColorType::Grayscale);
        assert_eq!(frame.width, frame.height);
        let size = frame.width as usize;
        let modules = expected.width() + 8;
        let scale = size / modules;
        assert_eq!(scale * modules, size);
        for (row, line) in pixels.chunks_exact(size).enumerate() {
            let y = row / scale;
            for (x, chunk) in line.chunks_exact(scale).enumerate() {
                let inner = 4..modules - 4;
                let dark = inner.contains(&x)
                    && inner.contains(&y)
                    && expected[(x - 4, y - 4)] == Color::Dark;
                assert!(chunk.iter().all(|&b| b == if dark { 0 } else { 255 }));
            }
        }
    }

    #[test]
    fn rejects_oversize_and_empty_codes() {
        assert!(qr_png("").is_err());
        assert!(qr_png(&"a".repeat(6000)).is_err());
        assert!(qr_png(&"汉".repeat(1200)).is_err());
    }
}
