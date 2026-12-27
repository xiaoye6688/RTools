use super::{Apartment, allowed, system, system_dir, windows_dir};
use windows::{
    Win32::{
        Foundation::SIZE,
        Graphics::Gdi::{
            BITMAP, BITMAPINFO, BITMAPINFOHEADER, DIB_RGB_COLORS, DeleteObject, GetDC, GetDIBits,
            GetObjectW, HBITMAP, ReleaseDC,
        },
        UI::Shell::{IShellItemImageFactory, SHCreateItemFromParsingName, SIIGBF_ICONONLY},
    },
    core::HSTRING,
};

pub fn icon_png(target: &str, size: u32) -> Option<Vec<u8>> {
    if !allowed(target) {
        return None;
    }
    let _com = Apartment::init()?;
    let value = icon_source(target);
    let side = size as i32;
    // ICONONLY deliberately suppresses document/video thumbnail generation.
    let bitmap = unsafe {
        let factory: IShellItemImageFactory = SHCreateItemFromParsingName(&value, None).ok()?;
        factory
            .GetImage(SIZE { cx: side, cy: side }, SIIGBF_ICONONLY)
            .ok()?
    };
    if bitmap.is_invalid() {
        return None;
    }
    let pixels = read_pixels(bitmap);
    unsafe {
        let _ = DeleteObject(bitmap.into());
    }
    let (width, height, rgba) = pixels?;
    encode_png(width, height, &rgba)
}

fn icon_source(target: &str) -> HSTRING {
    let file = match target {
        // Namespace CLSIDs also work before Explorer resolves localized shell aliases.
        "shell:ControlPanelFolder" => {
            return HSTRING::from("::{26EE0668-A00A-44D7-9371-BEB064C98683}");
        }
        "shell:MyComputerFolder" => {
            return HSTRING::from("::{20D04FE0-3AEA-1069-A2D8-08002B30309D}");
        }
        system::ENVIRONMENT => "sysdm.cpl",
        "ms-settings:display" => "desk.cpl",
        "ms-settings:dateandtime" => "timedate.cpl",
        "ms-settings:regionlanguage" => "intl.cpl",
        "ms-settings:appsfeatures" => "appwiz.cpl",
        "ms-settings:windowsdefender" => "SecurityHealthSystray.exe",
        "ms-settings:remotedesktop" => "mstsc.exe",
        _ if target.starts_with("ms-settings:") => "",
        _ => return HSTRING::from(target),
    };
    let path = system_dir().join(file);
    if !file.is_empty() && path.is_file() {
        HSTRING::from(path.as_os_str())
    } else {
        HSTRING::from(
            windows_dir()
                .join(r"ImmersiveControlPanel\SystemSettings.exe")
                .as_os_str(),
        )
    }
}

fn read_pixels(bitmap: HBITMAP) -> Option<(u32, u32, Vec<u8>)> {
    let mut meta = BITMAP::default();
    let n = unsafe {
        GetObjectW(
            bitmap.into(),
            size_of::<BITMAP>() as i32,
            Some((&raw mut meta).cast()),
        )
    };
    let width = meta.bmWidth;
    let height = meta.bmHeight;
    if n == 0 || !(1..=1024).contains(&width) || !(1..=1024).contains(&height) {
        return None;
    }
    // Request top-down, 32-bit BGRA. The allocation matches the bounded dimensions above.
    let mut info = BITMAPINFO {
        bmiHeader: BITMAPINFOHEADER {
            biSize: size_of::<BITMAPINFOHEADER>() as u32,
            biWidth: width,
            biHeight: -height,
            biPlanes: 1,
            biBitCount: 32,
            ..Default::default()
        },
        ..Default::default()
    };
    let mut pixels = vec![0; (width * height * 4) as usize];
    let rows = unsafe {
        let dc = GetDC(None);
        if dc.is_invalid() {
            return None;
        }
        let rows = GetDIBits(
            dc,
            bitmap,
            0,
            height as u32,
            Some(pixels.as_mut_ptr().cast()),
            &mut info,
            DIB_RGB_COLORS,
        );
        ReleaseDC(None, dc);
        rows
    };
    if rows != height {
        return None;
    }
    to_rgba(&mut pixels);
    Some((width as u32, height as u32, pixels))
}

fn to_rgba(pixels: &mut [u8]) {
    let (pixels, _) = pixels.as_chunks_mut::<4>();
    let alpha_present = pixels.iter().any(|p| p[3] != 0);
    for p in pixels {
        p.swap(0, 2);
        if !alpha_present {
            p[3] = 255;
        } else if (1..255).contains(&p[3]) {
            // Shell bitmaps use premultiplied alpha, while PNG stores straight RGBA.
            let a = u32::from(p[3]);
            for c in &mut p[..3] {
                *c = ((u32::from(*c) * 255 + a / 2) / a).min(255) as u8;
            }
        }
    }
}

fn encode_png(width: u32, height: u32, rgba: &[u8]) -> Option<Vec<u8>> {
    let mut bytes = Vec::new();
    let mut encoder = png::Encoder::new(&mut bytes, width, height);
    encoder.set_color(png::ColorType::Rgba);
    encoder.set_depth(png::BitDepth::Eight);
    encoder.set_compression(png::Compression::Fast);
    let mut writer = encoder.write_header().ok()?;
    writer.write_image_data(rgba).ok()?;
    writer.finish().ok()?;
    Some(bytes)
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn shell_pixels_keep_transparency_and_channel_order() {
        let mut pixels = [32, 64, 96, 128, 0, 0, 0, 0, 3, 2, 1, 255];
        to_rgba(&mut pixels);
        assert_eq!(pixels, [191, 128, 64, 128, 0, 0, 0, 0, 1, 2, 3, 255]);
        let png = encode_png(3, 1, &pixels).unwrap();
        assert_eq!(&png[..8], b"\x89PNG\r\n\x1a\n");
        assert_eq!(&png[16..24], &[0, 0, 0, 3, 0, 0, 0, 1]);
    }

    #[test]
    fn legacy_bitmap_without_alpha_is_opaque() {
        let mut pixels = [10, 20, 30, 0];
        to_rgba(&mut pixels);
        assert_eq!(pixels, [30, 20, 10, 255]);
    }
}
