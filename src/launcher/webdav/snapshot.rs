//! 严格列出可跨设备的偏好。不得直接序列化 Settings，也不传图片路径或插件标识。
use crate::launcher::super_panel::{FAVORITES, MAX_TOOLS};
use chrono::{DateTime, Local, Utc};
use rtools_i18n::{languages, tr};
use rtools_store::{ColorScheme, Settings, Surface};
use serde::{Deserialize, Serialize};

pub(super) const MAX_BYTES: u64 = 16 * 1024;
const INVALID: &str = "同步文件无效或版本不受支持，已保留原设置";

#[derive(Clone, Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
pub(super) struct Snapshot {
    format: String,
    saved_at: i64,
    pub(super) prefs: Preferences,
}

#[derive(Clone, PartialEq, Eq, Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
pub(super) struct Preferences {
    pub(super) language: String,
    theme: String,
    scheme: String,
    // 固定顺序为搜索、主窗口、面板、工具窗口。
    effects: [Effect; 4],
    favorites: Vec<String>,
    ffmpeg: bool,
    yt_dlp: bool,
}

#[derive(Clone, PartialEq, Eq, Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
struct Effect {
    window_opacity: u8,
    image_opacity: u8,
    blur: u8,
}

impl Snapshot {
    pub(super) fn encode(prefs: Preferences) -> Result<Vec<u8>, String> {
        prefs.validate()?;
        let data = Self {
            format: "rtools.settings.v1".into(),
            saved_at: Utc::now().timestamp(),
            prefs,
        };
        serde_json::to_vec_pretty(&data).map_err(|_| tr(INVALID).into())
    }

    pub(super) fn decode(data: &[u8]) -> Result<Self, String> {
        if data.len() as u64 > MAX_BYTES {
            return Err(tr(INVALID).into());
        }
        let snapshot: Self = serde_json::from_slice(data).map_err(|_| tr(INVALID))?;
        if snapshot.format != "rtools.settings.v1"
            || !(0..=253402300799).contains(&snapshot.saved_at)
        {
            return Err(tr(INVALID).into());
        }
        snapshot.prefs.validate()?;
        Ok(snapshot)
    }

    pub(super) fn date(&self) -> String {
        DateTime::from_timestamp(self.saved_at, 0)
            .map(|v| v.with_timezone(&Local).format("%Y-%m-%d %H:%M").to_string())
            .unwrap_or_default()
    }
}

impl Preferences {
    pub(super) fn capture(settings: &Settings) -> Self {
        Self {
            language: settings.language.clone(),
            theme: settings.theme.clone(),
            scheme: match settings.color_scheme {
                ColorScheme::Iris => "iris",
                ColorScheme::Terra => "terra",
                ColorScheme::Mint => "mint",
                ColorScheme::Slate => "slate",
            }
            .into(),
            effects: Surface::ALL.map(|surface| {
                let bg = &settings.backgrounds[surface];
                Effect {
                    window_opacity: bg.window_opacity,
                    image_opacity: bg.image_opacity,
                    blur: bg.blur,
                }
            }),
            favorites: settings.super_panel.tools.clone(),
            ffmpeg: settings.super_panel.ffmpeg,
            yt_dlp: settings.super_panel.yt_dlp,
        }
    }

    pub(super) fn language_code(&self) -> Result<&'static str, String> {
        if self.language == "system" {
            return Ok("system");
        }
        languages()
            .find(|(code, _)| *code == self.language)
            .map(|(code, _)| code)
            .ok_or_else(|| tr("请先安装对应语言包，再同步设置").into())
    }

    fn validate(&self) -> Result<(), String> {
        if !matches!(self.theme.as_str(), "light" | "dark" | "system")
            || !matches!(self.scheme.as_str(), "iris" | "terra" | "mint" | "slate")
            || self.language.len() > 32
            || self.language.is_empty()
            || !self
                .language
                .bytes()
                .all(|b| b.is_ascii_alphanumeric() || b == b'-')
            || self.effects.iter().any(|e| {
                !(30..=100).contains(&e.window_opacity) || e.image_opacity > 100 || e.blur > 100
            })
            || self.favorites.len() > MAX_TOOLS
            || self.favorites.iter().enumerate().any(|(i, id)| {
                !FAVORITES.iter().flatten().any(|name| *name == id)
                    || self.favorites[..i].contains(id)
            })
        {
            return Err(tr(INVALID).into());
        }
        Ok(())
    }

    pub(super) fn apply(&self, settings: &mut Settings) {
        settings.language.clone_from(&self.language);
        settings.theme.clone_from(&self.theme);
        settings.color_scheme = match self.scheme.as_str() {
            "terra" => ColorScheme::Terra,
            "mint" => ColorScheme::Mint,
            "slate" => ColorScheme::Slate,
            _ => ColorScheme::Iris,
        };
        for (surface, effect) in Surface::ALL.into_iter().zip(&self.effects) {
            let bg = &mut settings.backgrounds[surface];
            bg.window_opacity = effect.window_opacity;
            bg.image_opacity = effect.image_opacity;
            bg.blur = effect.blur;
        }
        settings.super_panel.tools.clone_from(&self.favorites);
        settings.super_panel.ffmpeg = self.ffmpeg;
        settings.super_panel.yt_dlp = self.yt_dlp;
    }

    pub(super) fn differences(&self, other: &Self) -> String {
        let changes = [
            ("界面语言", self.language != other.language),
            (
                "外观",
                self.theme != other.theme || self.scheme != other.scheme,
            ),
            ("背景与透明度", self.effects != other.effects),
            ("常用工具", self.favorites != other.favorites),
            (
                "可选媒体插件",
                self.ffmpeg != other.ffmpeg || self.yt_dlp != other.yt_dlp,
            ),
        ];
        changes
            .into_iter()
            .filter(|(_, changed)| *changed)
            .map(|(name, _)| tr(name))
            .collect::<Vec<_>>()
            .join(" · ")
    }
}
