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

fn requested(settings: &Settings) -> (KeyChord, KeyChord) {
    (
        settings.search_hotkey.parse().unwrap_or(KeyChord::SEARCH),
        settings.panel_hotkey.parse().unwrap_or(KeyChord::PANEL),
    )
}

pub(super) fn configured(settings: &Settings) -> Hotkeys {
    let (mut search, mut panel) = requested(settings);
    if search == panel {
        // 旧版 Windows 允许面板使用 Alt + 空格。保留面板绑定及原来的备用搜索键。
        if settings.search_hotkey.is_empty() {
            search = KeyChord {
                ctrl: true,
                alt: false,
                ..KeyChord::SEARCH
            };
        } else {
            panel = KeyChord::PANEL;
            search = KeyChord::SEARCH;
        }
    }
    Hotkeys {
        search: Some(search),
        panel,
        double_alt: settings.double_alt,
    }
}

fn invalid_reason(chord: KeyChord) -> &'static str {
    if chord.clipboard_shortcut() {
        "请保留系统剪贴板快捷键，选择其他组合"
    } else {
        "请添加组合键，或选择 F1 至 F12"
    }
}

fn edit_settings(
    settings: &mut Settings,
    editor: Option<Editor>,
    event: Event,
) -> Result<(), &'static str> {
    let (target, value) = match event {
        Event::ToggleDouble => {
            settings.double_alt = !settings.double_alt;
            return Ok(());
        }
        Event::Reset(target) => (target, String::new()),
        Event::Save => {
            let editor = editor.ok_or("此工具暂不可用")?;
            if !editor.chord.valid() {
                return Err(invalid_reason(editor.chord));
            }
            (editor.target, editor.chord.to_string())
        }
        _ => return Err("此工具暂不可用"),
    };
    // 旧版面板已占用 Alt + 空格时，允许保留原绑定，但不允许新建冲突。
    let keep_legacy_panel = target == Target::Panel
        && settings.search_hotkey.is_empty()
        && settings.panel_hotkey == value;
    match target {
        Target::Search => settings.search_hotkey = value,
        Target::Panel => settings.panel_hotkey = value,
    }
    let (search, panel) = requested(settings);
    if search == panel && !keep_legacy_panel {
        return Err("快捷搜索和超级面板不能使用同一快捷键");
    }
    Ok(())
}

fn apply_bindings(
    settings: &mut Settings,
    editor: Option<Editor>,
    event: Event,
    register: impl FnOnce(Hotkeys) -> Result<(), String>,
) -> Result<(), String> {
    // 修改一项可能重新启用另一项旧绑定。用与启动和设置页一致的规则解析新配置。
    let mut next = settings.clone();
    edit_settings(&mut next, editor, event).map_err(|reason| tr(reason).to_owned())?;
    register(configured(&next))?;
    *settings = next;
    Ok(())
}

impl Launcher {
    pub(super) fn edit_hotkey(&mut self, event: Event) -> Task<Msg> {
        self.notice = None;
        let settings = &mut self.state.settings;
        match event {
            Event::Begin(target) => {
                self.webdav.leave_settings();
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
                let result = apply_bindings(settings, self.editing_key, event, |keys| {
                    if self.smoke.is_none() {
                        desktop::set_hotkeys(keys)?;
                    }
                    Ok(())
                });
                if let Err(reason) = result {
                    self.notice = Some(reason);
                    return Task::none();
                }
                self.editing_key = None;
                self.persist();
            }
        }
        Task::none()
    }
}
