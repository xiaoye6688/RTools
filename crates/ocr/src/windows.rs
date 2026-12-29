use image::GrayImage;
use rtools_i18n::{tr, trf};
use windows::{
    Foundation::Rect,
    Graphics::Imaging::{BitmapPixelFormat, SoftwareBitmap},
    Media::Ocr::{OcrEngine, OcrLine},
    Security::Cryptography::CryptographicBuffer,
    Win32::{
        Foundation::RPC_E_CHANGED_MODE,
        System::WinRT::{RO_INIT_MULTITHREADED, RoInitialize, RoUninitialize},
    },
    core::Error,
};

// Only uninitialize the apartment when this call acquired a reference.
struct Apartment;
impl Drop for Apartment {
    fn drop(&mut self) {
        // SAFETY: creation and destruction occur on the same worker thread.
        unsafe { RoUninitialize() }
    }
}

fn failure(error: Error) -> String {
    trf!(
        "Windows 文字识别失败（{}），请检查系统 OCR 语言包",
        error.code()
    )
}

// Some language packs report a word per Chinese character or capital letter.
// Join only fragments with a small horizontal gap. Preserve the engine's order
// and whitespace when its tokenization doesn't match the reported words.
fn restore_spacing(original: &str, words: &[(String, Rect)]) -> String {
    if !original.split(' ').eq(words.iter().map(|p| p.0.as_str())) {
        return original.to_owned();
    }
    let mut text = String::with_capacity(original.len());
    for (i, (word, rect)) in words.iter().enumerate() {
        if i > 0 {
            let (previous, prev) = &words[i - 1];
            let height = rect.Height.min(prev.Height);
            let gap = rect.X - (prev.X + prev.Width);
            let fragment = |s: &str| s.chars().count() == 1;
            let upper = |s: &str| !s.is_empty() && s.chars().all(|c| c.is_ascii_uppercase());
            let han = |s: &str| s.chars().all(|c| matches!(c, '\u{3400}'..='\u{9fff}'));
            let narrow_gap = height > 0.
                && rect.X > prev.X
                && (rect.Y - prev.Y).abs() < height * 0.5
                && gap < height * 0.14;
            let part = (fragment(previous) || fragment(word))
                && ((upper(previous) && upper(word)) || (han(previous) && han(word)));
            if !(narrow_gap && part) {
                text.push(' ');
            }
        }
        text.push_str(word);
    }
    text
}

fn read_line(line: &OcrLine) -> windows::core::Result<String> {
    let raw = line.Text()?.to_string();
    if !raw.contains(' ') {
        return Ok(raw);
    }
    let words = line.Words()?;
    let mut parts = Vec::new();
    for i in 0..words.Size()? {
        let word = words.GetAt(i)?;
        parts.push((word.Text()?.to_string(), word.BoundingRect()?));
    }
    Ok(restore_spacing(&raw, &parts))
}

pub(super) fn read(gray: GrayImage) -> Result<Vec<String>, String> {
    // SAFETY: synchronous function, matching the successful call via RAII.
    let _apartment = match unsafe { RoInitialize(RO_INIT_MULTITHREADED) } {
        Ok(()) => Some(Apartment),
        Err(e) if e.code() == RPC_E_CHANGED_MODE => None,
        Err(e) => return Err(failure(e)),
    };
    let engine = OcrEngine::TryCreateFromUserProfileLanguages()
        .map_err(|_| tr("没有可用的 Windows OCR 语言包，请在系统语言选项中安装文字识别功能"))?;
    let max = OcrEngine::MaxImageDimension().map_err(failure)?;
    if max == 0 {
        return Err(tr("Windows 文字识别引擎不可用").into());
    }
    let large = gray.width().max(gray.height());
    let raster = if large > max {
        let scale = |value| (u64::from(value) * u64::from(max) / u64::from(large)).max(1) as u32;
        image::imageops::resize(
            &gray,
            scale(gray.width()),
            scale(gray.height()),
            image::imageops::FilterType::Triangle,
        )
    } else {
        gray
    };
    let buffer = CryptographicBuffer::CreateFromByteArray(raster.as_raw()).map_err(failure)?;
    let bitmap = SoftwareBitmap::CreateCopyFromBuffer(
        &buffer,
        BitmapPixelFormat::Gray8,
        raster.width() as i32,
        raster.height() as i32,
    )
    .map_err(failure)?;
    let result = engine
        .RecognizeAsync(&bitmap)
        .map_err(failure)?
        .get()
        .map_err(failure)?;
    let lines = result.Lines().map_err(failure)?;
    (0..lines.Size().map_err(failure)?)
        .map(|index| {
            let line = lines.GetAt(index).map_err(failure)?;
            read_line(&line)
                .or_else(|_| line.Text().map(|s| s.to_string()))
                .map_err(failure)
        })
        .collect()
}

#[cfg(test)]
#[test]
fn fixes_letter_fragments_but_preserves_word_gaps() {
    let part = |s: &str, x: f32| {
        (
            s.to_owned(),
            Rect {
                X: x,
                Y: 0.,
                Width: 20.,
                Height: 30.,
            },
        )
    };
    let words = [
        part("O", 0.),
        part("C", 22.),
        part("R", 44.),
        part("NOW", 88.),
    ];
    assert_eq!(restore_spacing("O C R NOW", &words), "OCR NOW");
    assert_eq!(restore_spacing("O C R   NOW", &words), "O C R   NOW");
    assert_eq!(
        restore_spacing("中 文", &[part("中", 0.), part("文", 21.)]),
        "中文"
    );
    assert_eq!(
        restore_spacing("I am", &[part("I", 0.), part("am", 21.)]),
        "I am"
    );
    assert_eq!(
        restore_spacing("X Y", &[part("X", 0.), part("Y", 32.)]),
        "X Y"
    );
}
