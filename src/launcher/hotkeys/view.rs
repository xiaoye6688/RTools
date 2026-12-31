use super::{Event, KeyChord, Launcher, Msg, Settings, Target, configured};
use crate::style::{self, BOLD, action, pill, secondary};
use iced::{
    Center, Element, Fill,
    widget::{Space, button, column, container, pick_list, row, text, toggler},
};
use rtools_i18n::tr;

const ALT: &str = if cfg!(target_os = "macos") {
    "Option"
} else {
    "Alt"
};
const META: &str = if cfg!(target_os = "macos") {
    "Command"
} else {
    "Win"
};

#[derive(Clone, Copy, PartialEq, Eq)]
struct MainKey(u8);

impl std::fmt::Display for MainKey {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        match self.0 {
            b' ' => f.write_str(tr("空格")),
            0x70..=0x7b => write!(f, "F{}", self.0 - 0x6f),
            k => write!(f, "{}", k as char),
        }
    }
}

fn label(chord: KeyChord) -> String {
    let mut parts = Vec::new();
    for (active, label) in [
        (chord.ctrl, "Ctrl"),
        (chord.alt, ALT),
        (chord.shift, "Shift"),
        (chord.meta, META),
    ] {
        if active {
            parts.push(label);
        }
    }
    let key = MainKey(chord.key).to_string();
    parts.push(&key);
    parts.join(" + ")
}

pub(in crate::launcher) fn search_label(settings: &Settings) -> String {
    configured(settings)
        .search
        .map_or_else(|| tr("双击 Alt").to_owned(), label)
}

fn binding(target: Target, value: String, custom: bool) -> Element<'static, Msg> {
    let mut actions = row![style::key(value)].spacing(4).align_y(Center);
    actions = actions.push(pill(tr("自定义"), Msg::Hotkey(Event::Begin(target))));
    if custom {
        actions = actions.push(pill(tr("恢复默认"), Msg::Hotkey(Event::Reset(target))));
    }
    actions.into()
}

impl Launcher {
    pub(in crate::launcher) fn panel_binding(&self) -> Element<'static, Msg> {
        let settings = &self.state.settings;
        binding(
            Target::Panel,
            label(configured(settings).panel),
            !settings.panel_hotkey.is_empty(),
        )
    }

    pub(in crate::launcher) fn hotkey_settings(&self) -> Element<'static, Msg> {
        let s = &self.state.settings;
        let search = binding(Target::Search, search_label(s), !s.search_hotkey.is_empty());
        let row_for = |name: &'static str, actions: Element<'static, Msg>| {
            container(
                row![text(tr(name)).size(14), Space::new().width(Fill), actions].align_y(Center),
            )
            .center_y(34)
        };
        let double = if cfg!(target_os = "macos") {
            tr("双击 Option 唤起  ·  需要输入监控权限")
        } else {
            tr("双击 Alt 唤起")
        };
        let mut shortcut = row![text(double).size(14)].spacing(12).align_y(Center);
        if cfg!(windows) && s.search_hotkey.is_empty() && s.double_alt {
            shortcut = shortcut.push(text(tr("关闭后使用 Ctrl + 空格")).size(12).style(secondary));
        }
        let toggle = toggler(s.double_alt)
            .on_toggle(|_| Msg::Hotkey(Event::ToggleDouble))
            .size(20);
        column![
            row_for("搜索快捷键", search),
            row_for("面板快捷键", self.panel_binding()),
            container(shortcut.push(Space::new().width(Fill)).push(toggle)).center_y(34),
        ]
        .spacing(1)
        .into()
    }

    pub(in crate::launcher) fn hotkey_editor(&self) -> Element<'static, Msg> {
        let edit = self.editing_key.expect("快捷键编辑页仅在按键编辑期间显示");
        let chord = edit.chord;
        let title = match edit.target {
            Target::Search => tr("搜索快捷键"),
            Target::Panel => tr("面板快捷键"),
        };
        let mut controls = row![].spacing(6).align_y(Center);
        for (name, active, changed) in [
            (
                "Ctrl",
                chord.ctrl,
                KeyChord {
                    ctrl: !chord.ctrl,
                    ..chord
                },
            ),
            (
                ALT,
                chord.alt,
                KeyChord {
                    alt: !chord.alt,
                    ..chord
                },
            ),
            (
                "Shift",
                chord.shift,
                KeyChord {
                    shift: !chord.shift,
                    ..chord
                },
            ),
            (
                META,
                chord.meta,
                KeyChord {
                    meta: !chord.meta,
                    ..chord
                },
            ),
        ] {
            controls = controls.push(
                button(text(name).size(14))
                    .padding([8, 12])
                    .style(style::selectable(active))
                    .on_press(Msg::Hotkey(Event::Input(changed))),
            );
        }
        let choices = std::iter::once(b' ')
            .chain(b'A'..=b'Z')
            .chain(b'0'..=b'9')
            .chain(0x70..=0x7b)
            .map(MainKey)
            .collect::<Vec<_>>();
        controls = controls.push(text("+").style(secondary)).push(
            pick_list(choices, Some(MainKey(chord.key)), move |key| {
                Msg::Hotkey(Event::Input(KeyChord {
                    key: key.0,
                    ..chord
                }))
            })
            .padding([8, 12])
            .text_size(14)
            .width(125)
            .style(style::picker),
        );
        let mut body = column![
            text(title).font(BOLD).size(17),
            text(tr("按下组合键，或点选下方按键。Enter 保存，Esc 取消。"))
                .size(13)
                .style(secondary),
            container(text(label(chord)).font(BOLD).size(22))
                .center_x(Fill)
                .center_y(72),
            container(controls).center_x(Fill),
        ]
        .spacing(14);
        if !chord.valid() {
            body = body.push(
                text(tr("请添加组合键，或选择 F1 至 F12"))
                    .size(13)
                    .style(text::danger),
            );
        }
        let buttons = row![
            pill(tr("恢复默认"), Msg::Hotkey(Event::Reset(edit.target))),
            Space::new().width(Fill),
            pill(tr("取消"), Msg::Hotkey(Event::Cancel)),
            action(tr("保存"), Msg::Hotkey(Event::Save))
        ]
        .spacing(8)
        .align_y(Center);
        container(body.push(style::line()).push(buttons))
            .padding(20)
            .width(Fill)
            .style(style::card)
            .into()
    }
}
