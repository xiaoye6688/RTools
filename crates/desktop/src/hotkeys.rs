//! 两个系统共用相同的组合键值。序列化与语言、平台按键名称无关。
use std::{fmt, str::FromStr};

/// 主键只接受大写 ASCII 字母、数字、空格和 F1 到 F12（0x70 到 0x7B）。
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct KeyChord {
    pub ctrl: bool,
    pub alt: bool,
    pub shift: bool,
    pub meta: bool,
    pub key: u8,
}

impl KeyChord {
    /// 默认搜索组合键，Windows 为 Alt + 空格，macOS 为 Option + 空格。
    pub const SEARCH: Self = Self {
        ctrl: false,
        alt: true,
        shift: false,
        meta: false,
        key: b' ',
    };
    /// 与输入法的单独空格组合区分开的面板默认键。
    pub const PANEL: Self = Self {
        ctrl: false,
        alt: true,
        shift: true,
        meta: false,
        key: b' ',
    };

    /// 全局热键不能占用系统的复制、剪切、粘贴与剪贴板历史。
    pub fn clipboard_shortcut(self) -> bool {
        if self.alt || self.shift || self.ctrl == self.meta {
            return false;
        }
        if cfg!(target_os = "macos") {
            self.meta && matches!(self.key, b'C' | b'X' | b'V')
        } else {
            (self.ctrl && matches!(self.key, b'C' | b'X' | b'V')) || (self.meta && self.key == b'V')
        }
    }

    /// 防止全局快捷键截走普通输入，包括只按 Shift 的大写字母。
    pub fn valid(self) -> bool {
        if self.clipboard_shortcut() {
            return false;
        }
        match self.key {
            b'A'..=b'Z' | b'0'..=b'9' | b' ' => self.ctrl || self.alt || self.meta,
            0x70..=0x7b => true,
            _ => false,
        }
    }
}

impl fmt::Display for KeyChord {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        for (used, label) in [
            (self.ctrl, "Ctrl+"),
            (self.alt, "Alt+"),
            (self.shift, "Shift+"),
            (self.meta, "Meta+"),
        ] {
            if used {
                f.write_str(label)?;
            }
        }
        match self.key {
            b' ' => f.write_str("Space"),
            0x70..=0x7b => write!(f, "F{}", self.key - 0x6f),
            key => write!(f, "{}", key as char),
        }
    }
}

impl FromStr for KeyChord {
    type Err = ();

    fn from_str(value: &str) -> Result<Self, ()> {
        let mut parts = value.split('+');
        let key = match parts.next_back().ok_or(())? {
            "Space" => b' ',
            single if single.len() == 1 && single.as_bytes()[0].is_ascii_alphanumeric() => {
                single.as_bytes()[0]
            }
            function => {
                let number = function
                    .strip_prefix('F')
                    .ok_or(())?
                    .parse::<u8>()
                    .map_err(|_| ())?;
                if !(1..=12).contains(&number) {
                    return Err(());
                }
                0x6f + number
            }
        };
        let mut chord = Self {
            ctrl: false,
            alt: false,
            shift: false,
            meta: false,
            key,
        };
        for part in parts {
            let modifier = match part {
                "Ctrl" => &mut chord.ctrl,
                "Alt" => &mut chord.alt,
                "Shift" => &mut chord.shift,
                "Meta" => &mut chord.meta,
                _ => return Err(()),
            };
            if *modifier {
                return Err(());
            }
            *modifier = true;
        }
        (chord.valid() && chord.to_string() == value)
            .then_some(chord)
            .ok_or(())
    }
}

/// 搜索组合键、双击 Alt / Option 和超级面板组合键可独立启用。
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct Hotkeys {
    pub search: Option<KeyChord>,
    pub panel: KeyChord,
    pub double_alt: bool,
}

impl Default for Hotkeys {
    fn default() -> Self {
        Self {
            search: Some(KeyChord::SEARCH),
            panel: KeyChord::PANEL,
            double_alt: false,
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn system_clipboard_chords_cannot_be_registered_from_saved_settings() {
        for key in ['C', 'X', 'V'] {
            let modifier = if cfg!(target_os = "macos") {
                "Meta"
            } else {
                "Ctrl"
            };
            assert!(format!("{modifier}+{key}").parse::<KeyChord>().is_err());
            assert!(
                format!("{modifier}+Shift+{key}")
                    .parse::<KeyChord>()
                    .is_ok()
            );
        }
        assert!("Meta+V".parse::<KeyChord>().is_err());
    }

    #[test]
    fn chords_round_trip_without_capturing_typing_or_ambiguous_keys() {
        for source in [
            "Ctrl+K",
            "Alt+Shift+Space",
            "Ctrl+Alt+Shift+Meta+9",
            "F1",
            "Meta+F12",
        ] {
            assert_eq!(source.parse::<KeyChord>().unwrap().to_string(), source);
        }
        for invalid in [
            "",
            "K",
            "Shift+K",
            "Space",
            "F0",
            "F13",
            "F01",
            "Alt+p",
            "Ctrl+Ctrl+A",
            "Ctrl+Alt",
            "Ctrl+AB",
        ] {
            assert!(invalid.parse::<KeyChord>().is_err(), "{invalid}");
        }
    }
}
