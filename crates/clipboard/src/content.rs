use arboard::{Clipboard, ImageData};
use image::codecs::png::{CompressionType, FilterType, PngEncoder};
use image::{
    DynamicImage, ExtendedColorType, ImageDecoder, ImageEncoder, ImageFormat, ImageReader, Limits,
};
use std::{
    fmt,
    io::Cursor,
    path::{Path, PathBuf},
    sync::Arc,
};

pub(crate) const MAX_TEXT: usize = 1024 * 1024;
pub(crate) const MAX_PNG: usize = 8 * 1024 * 1024;
pub(crate) const MAX_FILES: usize = 128;
const MAX_SIDE: usize = 8192;
const MAX_PIXELS: usize = 16 * 1024 * 1024;

#[derive(Debug, Clone, Copy, Eq, PartialEq)]
pub enum Kind {
    Text,
    Files,
    Image,
}

#[derive(Clone)]
#[cfg_attr(windows, derive(serde::Serialize, serde::Deserialize))]
pub struct Entry {
    pub id: u64,
    /// Compact display caption. Use copy() to restore the complete, original data.
    #[cfg_attr(windows, serde(skip))]
    pub text: String,
    pub pinned: bool,
    data: Arc<Content>,
}

// Avoid inadvertently exposing clipboard text or paths in host debug logs.
impl fmt::Debug for Entry {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        f.debug_struct("Entry")
            .field("id", &self.id)
            .field("pinned", &self.pinned)
            .field("kind", &self.kind())
            .finish_non_exhaustive()
    }
}

impl Entry {
    pub(crate) fn new(id: u64, value: Content) -> Self {
        Self {
            id,
            text: value.caption(),
            pinned: false,
            data: Arc::new(value),
        }
    }

    pub fn kind(&self) -> Kind {
        match &*self.data {
            Content::Text(_) => Kind::Text,
            Content::Files(_) => Kind::Files,
            Content::Image { .. } => Kind::Image,
        }
    }

    pub fn matches(&self, query: &str) -> bool {
        let query = query.trim();
        if query.is_empty() {
            return true;
        }
        // Chinese, numeric and other caseless searches need no full-payload allocation.
        let needle = query.to_lowercase();
        let fold = needle.chars().any(char::is_lowercase);
        let contains = |s: &str| s.contains(&needle) || fold && s.to_lowercase().contains(&needle);
        contains(&self.text)
            || match &*self.data {
                Content::Text(value) => contains(value),
                Content::Files(files) => files.iter().any(|file| contains(&file.to_string_lossy())),
                Content::Image { .. } => false,
            }
    }

    pub fn png(&self) -> Option<&[u8]> {
        if let Content::Image { png, .. } = &*self.data {
            Some(png)
        } else {
            None
        }
    }

    /// Small RGBA preview generated during background capture, never by the UI.
    pub fn thumbnail(&self) -> Option<(u32, u32, &[u8])> {
        if let Content::Image {
            width,
            height,
            thumbnail,
            ..
        } = &*self.data
        {
            let (w, h) = thumbnail_dimensions(*width, *height);
            Some((w as u32, h as u32, thumbnail))
        } else {
            None
        }
    }

    pub fn full_text(&self) -> Option<&str> {
        if let Content::Text(s) = &*self.data {
            Some(s)
        } else {
            None
        }
    }

    pub fn files(&self) -> Option<&[PathBuf]> {
        if let Content::Files(paths) = &*self.data {
            Some(paths)
        } else {
            None
        }
    }

    pub(crate) fn restore(&self) -> Result<(), String> {
        match &*self.data {
            Content::Text(value) => copy_text(value),
            Content::Image { png, .. } => copy_png(png),
            Content::Files(files) => {
                // Preserve an Explorer/Finder copy. Never turn it into a move, or a pasted command.
                if files.iter().any(|p| !p.exists()) {
                    return Err("部分文件已移动或无权访问，未更改剪贴板".into());
                }
                clipboard()?
                    .set()
                    .file_list(files)
                    .map_err(|_| "复制文件列表失败".into())
            }
        }
    }

    pub(crate) fn cost(&self) -> usize {
        self.data.cost()
    }

    pub(crate) fn same_as(&self, value: &Content) -> bool {
        *self.data == *value
    }

    #[cfg(windows)]
    pub(crate) fn rebuild(&mut self) -> bool {
        if self.id == 0 || self.id >= u64::MAX / 2 || !self.data.acceptable() {
            return false;
        }
        self.text = self.data.caption();
        true
    }
}

#[derive(Eq, PartialEq)]
#[cfg_attr(windows, derive(serde::Serialize, serde::Deserialize))]
pub(crate) enum Content {
    Text(String),
    Files(Vec<PathBuf>),
    Image {
        width: usize,
        height: usize,
        png: Vec<u8>,
        thumbnail: Vec<u8>,
    },
}

impl Content {
    pub(crate) fn cost(&self) -> usize {
        match self {
            Self::Text(text) => text.len(),
            Self::Files(files) => files.iter().map(|f| f.as_os_str().len()).sum(),
            Self::Image { png, thumbnail, .. } => png.len() + thumbnail.len(),
        }
    }

    pub(crate) fn acceptable(&self) -> bool {
        match self {
            Self::Text(text) => {
                text.len() <= MAX_TEXT
                    && !text.trim().is_empty()
                    && !text.contains('\0')
                    && !looks_sensitive(text)
            }
            Self::Files(files) => {
                !files.is_empty()
                    && files.len() <= MAX_FILES
                    && self.cost() <= MAX_TEXT
                    && files.iter().all(|p| local_path(p))
            }
            Self::Image {
                width,
                height,
                png,
                thumbnail,
            } => {
                dimensions_allowed(*width, *height)
                    && png.len() <= MAX_PNG
                    && png.starts_with(b"\x89PNG\r\n\x1a\n")
                    && {
                        let (w, h) = thumbnail_dimensions(*width, *height);
                        thumbnail.len() == w * h * 4
                    }
            }
        }
    }

    fn caption(&self) -> String {
        match self {
            Self::Text(text) => preview(text),
            Self::Files(files) => {
                let name = files
                    .first()
                    .and_then(|p| p.file_name())
                    .map(|s| s.to_string_lossy())
                    .unwrap_or_default();
                if files.len() == 1 {
                    format!("文件 · {}", preview(&name))
                } else {
                    format!("{} 个文件 · {}", files.len(), preview(&name))
                }
            }
            Self::Image { width, height, .. } => format!("图片 · {width} × {height}"),
        }
    }
}

fn preview(text: &str) -> String {
    let mut chars = text.trim().chars();
    let mut short: String = chars
        .by_ref()
        .take(160)
        .map(|ch| if ch.is_control() { ' ' } else { ch })
        .collect();
    if chars.next().is_some() {
        short.push('…');
    }
    short
}

fn local_path(path: &Path) -> bool {
    if !path.is_absolute() || path.to_str().is_none() {
        return false;
    }
    #[cfg(windows)]
    {
        use std::path::{Component, Prefix};
        // Avoid network shares, device paths and alternate data streams.
        if !matches!(path.components().next(), Some(Component::Prefix(prefix)) if matches!(prefix.kind(), Prefix::Disk(_)))
        {
            return false;
        }
        if path.to_string_lossy()[2..].contains(':') {
            return false;
        }
    }
    !path.to_string_lossy().contains('\0')
}

/// Skip secret-looking captures entirely, including their previews. This is a
/// heuristic in addition to native exclusion markers, not a secret detector.
fn looks_sensitive(text: &str) -> bool {
    let trimmed = text.trim();
    let head = trimmed[..trimmed.floor_char_boundary(4096.min(trimmed.len()))].to_ascii_lowercase();
    if [
        "-----begin private key",
        "-----begin encrypted private key",
        "-----begin openssh private key",
        "-----begin rsa private key",
        "-----begin ec private key",
        "-----begin pgp private key",
        "authorization: bearer ",
        "authorization: basic ",
        "password=",
        "password:",
        "api_key=",
        "secret_access_key=",
        "otpauth://",
    ]
    .iter()
    .any(|marker| head.contains(marker))
        || ["bearer ", "ghp_", "github_pat_", "sk-", "xoxb-", "xoxp-"]
            .iter()
            .any(|prefix| head.starts_with(prefix))
    {
        return true;
    }
    if (4..=8).contains(&trimmed.len()) && trimmed.bytes().all(|b| b.is_ascii_digit()) {
        return true;
    }
    if !(12..=512).contains(&trimmed.len())
        || !trimmed.is_ascii()
        || trimmed.contains(char::is_whitespace)
        || trimmed.contains("://")
    {
        return false;
    }
    let mut frequencies = [0u16; 128];
    let mut kinds = 0u8;
    for b in trimmed.bytes() {
        frequencies[b as usize] += 1;
        kinds |= match b {
            b'a'..=b'z' => 1,
            b'A'..=b'Z' => 2,
            b'0'..=b'9' => 4,
            _ => 8,
        };
    }
    if kinds.count_ones() < 3 {
        return false;
    }
    let entropy = frequencies
        .into_iter()
        .filter(|n| *n > 0)
        .map(|n| {
            let p = f64::from(n) / trimmed.len() as f64;
            -p * p.log2()
        })
        .sum::<f64>();
    entropy >= 3.6
}

pub(crate) fn dimensions_allowed(width: usize, height: usize) -> bool {
    (1..=MAX_SIDE).contains(&width)
        && (1..=MAX_SIDE).contains(&height)
        && width * height <= MAX_PIXELS
}

fn thumbnail_dimensions(width: usize, height: usize) -> (usize, usize) {
    let scale = (width as f64 / 48.).max(height as f64 / 32.).max(1.);
    (
        (width as f64 / scale).round().max(1.) as usize,
        (height as f64 / scale).round().max(1.) as usize,
    )
}

pub(crate) fn encode_image(image: ImageData<'_>) -> Option<Content> {
    let ImageData {
        width,
        height,
        bytes,
    } = image;
    if !dimensions_allowed(width, height) || bytes.len() != width * height * 4 {
        return None;
    }
    let mut png = Vec::new();
    PngEncoder::new_with_quality(&mut png, CompressionType::Fast, FilterType::Adaptive)
        .write_image(
            &bytes,
            width as u32,
            height as u32,
            ExtendedColorType::Rgba8,
        )
        .ok()?;
    if png.len() > MAX_PNG {
        return None;
    }
    let (w, h) = thumbnail_dimensions(width, height);
    let mut thumbnail = Vec::with_capacity(w * h * 4);
    for y in 0..h {
        for x in 0..w {
            let offset = (y * height / h * width + x * width / w) * 4;
            thumbnail.extend_from_slice(&bytes[offset..offset + 4]);
        }
    }
    Some(Content::Image {
        width,
        height,
        png,
        thumbnail,
    })
}

pub(crate) fn decode_png(data: &[u8]) -> Result<ImageData<'static>, String> {
    if data.len() > MAX_PNG {
        return Err("PNG 超过 8 MiB".into());
    }
    decode_image(data, ImageFormat::Png).ok_or_else(|| "图片无效或过大".into())
}

fn image_limits() -> Limits {
    let mut limits = Limits::default();
    limits.max_image_width = Some(MAX_SIDE as u32);
    limits.max_image_height = Some(MAX_SIDE as u32);
    limits.max_alloc = Some((MAX_PIXELS * 4) as u64);
    limits
}

pub(crate) fn decode_image(data: &[u8], format: ImageFormat) -> Option<ImageData<'static>> {
    let mut reader = ImageReader::with_format(Cursor::new(data), format);
    reader.limits(image_limits());
    decode_pixels(reader.into_decoder().ok()?)
}

#[cfg(windows)]
pub(crate) fn decode_dib(data: &[u8]) -> Option<ImageData<'static>> {
    let decoder =
        image::codecs::bmp::BmpDecoder::new_without_file_header(Cursor::new(data)).ok()?;
    decode_pixels(decoder)
}

fn decode_pixels(mut decoder: impl ImageDecoder) -> Option<ImageData<'static>> {
    let (width, height) = decoder.dimensions();
    let (width, height) = (width as usize, height as usize);
    if !dimensions_allowed(width, height) || decoder.total_bytes() > (MAX_PIXELS * 4) as u64 {
        return None;
    }
    decoder.set_limits(image_limits()).ok()?;
    let rgba = DynamicImage::from_decoder(decoder).ok()?.into_rgba8();
    Some(ImageData {
        width,
        height,
        bytes: rgba.into_raw().into(),
    })
}

pub(crate) fn clipboard() -> Result<Clipboard, String> {
    Clipboard::new().map_err(|_| "系统剪贴板当前不可用".into())
}

pub fn copy_text(text: &str) -> Result<(), String> {
    if text.contains('\0') {
        return Err("文本含有空字符".into());
    }
    clipboard()?
        .set_text(text)
        .map_err(|_| "写入剪贴板失败".into())
}

pub fn read_text() -> Result<String, String> {
    clipboard()?
        .get_text()
        .map_err(|_| "剪贴板中没有可用的文本".into())
}

pub fn copy_png(data: &[u8]) -> Result<(), String> {
    let image = decode_png(data)?;
    clipboard()?
        .set_image(image)
        .map_err(|_| "写入图片失败".into())
}
