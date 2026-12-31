use super::{Event, KeyChord, Launcher, Msg};
use iced::{
    Task,
    keyboard::{
        self, Modifiers,
        key::{Code, Physical},
    },
};

// 物理主键不受输入法和 Shift 符号影响，映射与两个系统的注册表一致。
fn chord(code: Code, mods: Modifiers) -> Option<KeyChord> {
    let key = match code {
        Code::KeyA => b'A',
        Code::KeyB => b'B',
        Code::KeyC => b'C',
        Code::KeyD => b'D',
        Code::KeyE => b'E',
        Code::KeyF => b'F',
        Code::KeyG => b'G',
        Code::KeyH => b'H',
        Code::KeyI => b'I',
        Code::KeyJ => b'J',
        Code::KeyK => b'K',
        Code::KeyL => b'L',
        Code::KeyM => b'M',
        Code::KeyN => b'N',
        Code::KeyO => b'O',
        Code::KeyP => b'P',
        Code::KeyQ => b'Q',
        Code::KeyR => b'R',
        Code::KeyS => b'S',
        Code::KeyT => b'T',
        Code::KeyU => b'U',
        Code::KeyV => b'V',
        Code::KeyW => b'W',
        Code::KeyX => b'X',
        Code::KeyY => b'Y',
        Code::KeyZ => b'Z',
        Code::Digit0 => b'0',
        Code::Digit1 => b'1',
        Code::Digit2 => b'2',
        Code::Digit3 => b'3',
        Code::Digit4 => b'4',
        Code::Digit5 => b'5',
        Code::Digit6 => b'6',
        Code::Digit7 => b'7',
        Code::Digit8 => b'8',
        Code::Digit9 => b'9',
        Code::Space => b' ',
        Code::F1 => 0x70,
        Code::F2 => 0x71,
        Code::F3 => 0x72,
        Code::F4 => 0x73,
        Code::F5 => 0x74,
        Code::F6 => 0x75,
        Code::F7 => 0x76,
        Code::F8 => 0x77,
        Code::F9 => 0x78,
        Code::F10 => 0x79,
        Code::F11 => 0x7a,
        Code::F12 => 0x7b,
        _ => return None,
    };
    Some(KeyChord {
        ctrl: mods.control(),
        alt: mods.alt(),
        shift: mods.shift(),
        meta: mods.logo(),
        key,
    })
}

impl Launcher {
    pub(in crate::launcher) fn record_hotkey(&mut self, event: keyboard::Event) -> Task<Msg> {
        let keyboard::Event::KeyPressed {
            physical_key: Physical::Code(code),
            modifiers,
            repeat: false,
            ..
        } = event
        else {
            return Task::none();
        };
        match code {
            Code::Escape => self.edit_hotkey(Event::Cancel),
            Code::Enter | Code::NumpadEnter if modifiers.is_empty() => {
                self.edit_hotkey(Event::Save)
            }
            _ => chord(code, modifiers)
                .map_or_else(Task::none, |value| self.edit_hotkey(Event::Input(value))),
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn recording_uses_physical_keys_and_rejects_plain_typing() {
        assert_eq!(
            chord(Code::KeyJ, Modifiers::CTRL | Modifiers::SHIFT)
                .unwrap()
                .to_string(),
            "Ctrl+Shift+J"
        );
        assert_eq!(
            chord(Code::Digit2, Modifiers::LOGO).unwrap().to_string(),
            "Meta+2"
        );
        assert_eq!(
            chord(Code::F11, Modifiers::empty()).unwrap().to_string(),
            "F11"
        );
        assert!(!chord(Code::Space, Modifiers::SHIFT).unwrap().valid());
        assert_eq!(chord(Code::ControlLeft, Modifiers::CTRL), None);
    }
}
