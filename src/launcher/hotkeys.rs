//! 全局快捷键的编辑与持久化。只有设置窗口处于编辑状态时才读取按键组合。
mod record;
#[cfg(test)]
mod tests;
mod view;

use super::{Launcher, Msg};
use iced::Task;
use rtools_desktop::{self as desktop, Hotkeys, KeyChord};
use rtools_i18n::tr;
use rtools_store::Settings;

pub(super) use view::search_label;

#[derive(Debug, Copy, Clone, PartialEq, Eq)]
pub(super) enum Target {
    Search,
    Panel,
}

#[derive(Clone, Copy)]
pub(super) enum Event {
    Begin(Target),
    Input(KeyChord),
    Cancel,
    Save,
    Reset(Target),
    ToggleDouble,
}

#[derive(Clone, Copy)]
pub(super) struct Editor {
    target: Target,
    chord: KeyChord,
}

// 空字符串表示沿用旧配置。Windows 原先关闭双击后自动切换到 Ctrl + 空格。
fn default_search(double_alt: bool) -> Option<KeyChord> {
    (cfg!(target_os = "macos") || !double_alt).then_some(KeyChord::SEARCH)
}

pub(super) fn configured(settings: &Settings) -> Hotkeys {
    let mut keys = Hotkeys {
        search: settings
            .search_hotkey
            .parse()
            .ok()
            .or_else(|| default_search(settings.double_alt)),
        panel: settings.panel_hotkey.parse().unwrap_or(KeyChord::PANEL),
        double_alt: settings.double_alt,
    };
    if keys.search == Some(keys.panel) {
        // 外部修改或跨平台迁移造成重复时，保留至少一种可用的唤起方式。
        keys.panel = KeyChord::PANEL;
        keys.search = default_search(keys.double_alt);
    }
    keys
}

fn next_bindings(
    settings: &Settings,
    editor: Option<Editor>,
    event: Event,
) -> Result<Hotkeys, &'static str> {
    let mut keys = configured(settings);
    match event {
        Event::ToggleDouble => {
            keys.double_alt = !keys.double_alt;
            if settings.search_hotkey.parse::<KeyChord>().is_err() {
                keys.search = default_search(keys.double_alt);
            }
        }
        Event::Reset(Target::Search) => keys.search = default_search(keys.double_alt),
        Event::Reset(Target::Panel) => keys.panel = KeyChord::PANEL,
        Event::Save => {
            let editor = editor.ok_or("此工具暂不可用")?;
            if !editor.chord.valid() {
                return Err("请添加组合键，或选择 F1 至 F12");
            }
            match editor.target {
                Target::Search => keys.search = Some(editor.chord),
                Target::Panel => keys.panel = editor.chord,
            }
        }
        _ => return Err("此工具暂不可用"),
    }
    if keys.search == Some(keys.panel) {
        return Err("快捷搜索和超级面板不能使用同一快捷键");
    }
    Ok(keys)
}

impl Launcher {
    pub(super) fn edit_hotkey(&mut self, event: Event) -> Task<Msg> {
        self.notice = None;
        let settings = &mut self.state.settings;
        match event {
            Event::Begin(target) => {
                let keys = configured(settings);
                let chord = match target {
                    Target::Search => keys.search.unwrap_or(KeyChord::SEARCH),
                    Target::Panel => keys.panel,
                };
                self.editing_key = Some(Editor { target, chord });
            }
            Event::Input(value) => {
                if let Some(editor) = &mut self.editing_key {
                    editor.chord = value;
                }
            }
            Event::Cancel => self.editing_key = None,
            Event::Save | Event::Reset(_) | Event::ToggleDouble => {
                let result = next_bindings(settings, self.editing_key, event)
                    .map_err(|reason| tr(reason).to_owned())
                    .and_then(|keys| {
                        if self.smoke.is_none() {
                            desktop::set_hotkeys(keys)?;
                        }
                        Ok(keys)
                    });
                let keys = match result {
                    Ok(keys) => keys,
                    Err(reason) => {
                        self.notice = Some(reason);
                        return Task::none();
                    }
                };
                match (event, self.editing_key) {
                    (Event::Reset(Target::Search), _) => settings.search_hotkey.clear(),
                    (Event::Reset(Target::Panel), _) => settings.panel_hotkey.clear(),
                    (Event::Save, Some(edit)) => match edit.target {
                        Target::Search => settings.search_hotkey = edit.chord.to_string(),
                        Target::Panel => settings.panel_hotkey = edit.chord.to_string(),
                    },
                    (Event::ToggleDouble, _) => settings.double_alt = keys.double_alt,
                    _ => return Task::none(),
                }
                self.editing_key = None;
                self.persist();
            }
        }
        Task::none()
    }
}
