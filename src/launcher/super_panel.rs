//! 超级面板占用原快捷窗，先在前台应用中读取一次选区，再把焦点交给 RTools。
mod dispatch;
mod preferences;
mod reuse;
mod settings;
mod smoke;
#[cfg(test)]
mod tests;
pub(super) mod translation;
mod view;

use super::{Launcher, Msg, Page, Section, library::tool_item, links};
use crate::task::blocking;
use iced::{
    Task,
    keyboard::{Key, Modifiers, key::Named},
    widget::{operation, text_editor},
};
use rtools_desktop::{self as desktop, PanelTrigger, Selection};
use rtools_store::{Item, Translator};
use std::{
    path::PathBuf,
    sync::{
        Arc,
        atomic::{AtomicBool, Ordering},
    },
};
use translation::{Language, Service};

const INPUT: &str = "super-panel-text";
const MAX_TEXT: usize = 64 * 1024;
const MAX_TOOLS: usize = 5;

pub(super) fn trigger(id: &str) -> PanelTrigger {
    match id {
        "middle" => PanelTrigger::Middle,
        "hold" => PanelTrigger::RightHold,
        _ => PanelTrigger::Off,
    }
}

#[derive(Clone)]
pub(super) enum Event {
    Selected(u64, Result<Selection, String>),
    EditSource,
    Edit(text_editor::Action),
    Paste,
    Clear,
    Translate,
    Translated(u64, Result<String, String>),
    UseTranslation,
    RestoreOriginal,
    Copy(bool),
    Tool(&'static str),
    Plugin(Item),
    Reveal,
    Web,
    Language(Language),
    Configure(preferences::Change),
}

// 文本、译文和密钥都不能随 Iced 的消息调试输出。
impl std::fmt::Debug for Event {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        f.debug_tuple("PanelEvent")
            .field(&std::mem::discriminant(self))
            .finish()
    }
}

#[derive(Default)]
struct Session {
    input: text_editor::Content,
    preview: bool,
    files: Vec<PathBuf>,
    language: Language,
    reading: bool,
    translating: bool,
    output: Option<String>,
    previous: Option<reuse::Original>,
    notice: Option<String>,
    cancelled: Arc<AtomicBool>,
}

pub(super) struct Panel {
    session: Session,
    revision: u64,
    draft: preferences::Draft,
}

impl Panel {
    pub(super) fn new(settings: &Translator) -> Self {
        Self {
            session: Session::default(),
            revision: 0,
            draft: preferences::Draft::new(settings),
        }
    }

    pub(super) fn input(&self) -> String {
        self.session.input.text()
    }

    pub(super) fn reveal_error(&mut self, error: String) {
        self.session.notice = Some(error);
    }

    pub(super) fn size(&self, has_tools: bool) -> (u32, u32) {
        let s = &self.session;
        let base = if s.files.is_empty() { 286 } else { 240 };
        let feedback = if s.notice.is_some() { 42 } else { 0 };
        let output = if s.secondary_text().is_some() || s.translating {
            116
        } else {
            0
        };
        (
            484,
            base + feedback + output - if has_tools { 0 } else { 72 },
        )
    }

    fn invalidate(&mut self) {
        self.revision = self.revision.wrapping_add(1);
        self.session.cancelled.store(true, Ordering::Release);
        self.session.reading = false;
        self.session.translating = false;
        self.session.output = None;
        self.session.previous = None;
        self.session.notice = None;
    }

    pub(super) fn clear(&mut self) {
        self.invalidate();
        self.session = Session::default();
    }

    fn replace(&mut self, selected: Result<Selection, String>, language: Language) {
        self.clear();
        let s = &mut self.session;
        s.language = language;
        match selected {
            Ok(Selection::Text(t)) if t.len() > MAX_TEXT => {
                s.notice = Some("原文超过 64 KiB，请缩短选区".into())
            }
            Ok(Selection::Text(t)) => {
                s.preview = !t.trim().is_empty();
                s.input = text_editor::Content::with_text(&t);
                s.input
                    .perform(text_editor::Action::Move(text_editor::Motion::DocumentEnd));
            }
            Ok(Selection::Files(files)) => s.files = files,
            Ok(Selection::Empty) => (),
            Err(error) => s.notice = Some(error),
        }
    }

    fn edit(&mut self, action: text_editor::Action) {
        if let text_editor::Action::Edit(edit) = &action {
            let current = &self.session.input;
            let insert = match edit {
                text_editor::Edit::Paste(text) => text.len(),
                text_editor::Edit::Insert(c) => c.len_utf8(),
                text_editor::Edit::Enter => 1,
                _ => 0,
            };
            if insert
                + current
                    .text()
                    .len()
                    .saturating_sub(current.selection().map_or(0, |x| x.len()))
                > MAX_TEXT
            {
                self.session.notice = Some("面板最多输入 64 KiB".into());
                return;
            }
            self.invalidate();
        }
        self.session.input.perform(action);
    }
}

fn should_translate(
    settings: &Translator,
    external: bool,
    selected: &Result<Selection, String>,
) -> bool {
    external
        && settings.automatic
        && !Service::from(settings).web(settings)
        && matches!(selected, Ok(Selection::Text(text)) if !text.trim().is_empty())
}

impl Launcher {
    pub(super) fn request_panel(&mut self) -> Task<Msg> {
        if self.panel.session.reading || (self.visible && self.page == Page::Super) {
            self.hide();
            return Task::none();
        }
        if self.visible || self.smoke.is_some() {
            return self.manual_panel();
        }
        self.panel.clear();
        self.panel.session.reading = true;
        let revision = self.panel.revision;
        blocking(desktop::read_selection, move |result| {
            Msg::Super(Event::Selected(revision, result))
        })
    }

    pub(super) fn manual_panel(&mut self) -> Task<Msg> {
        let selection = translation::after_command(&self.query)
            .map_or(Selection::Empty, |s| Selection::Text(s.to_owned()));
        self.present_panel(Ok(selection), false)
    }

    pub(super) fn present_panel(
        &mut self,
        selected: Result<Selection, String>,
        external: bool,
    ) -> Task<Msg> {
        let _ = self.navigate(Page::Super);
        let config = &self.state.settings.super_panel.translator;
        let auto = self.smoke.is_none() && should_translate(config, external, &selected);
        self.panel
            .replace(selected, Language::from_code(&config.target));
        let focus = if self.panel.session.files.is_empty() && !self.panel.session.preview {
            operation::focus(INPUT)
        } else {
            Task::none()
        };
        let request = if auto {
            self.translate(true)
        } else {
            Task::none()
        };
        let show = self.show();
        Task::batch([show, focus, request])
    }

    pub(super) fn panel_action(&mut self, event: Event) -> Task<Msg> {
        match event {
            Event::Selected(rev, selection) => {
                if self.panel.revision == rev
                    && self.panel.session.reading
                    && !self.capturing
                    && !self.visible
                {
                    return self.present_panel(selection, true);
                }
            }
            Event::Configure(change) => return self.configure_panel(change),
            _ if !self.visible || self.page != Page::Super => (),
            Event::EditSource => {
                self.panel.session.preview = false;
                return operation::focus(INPUT);
            }
            Event::Edit(action) => self.panel.edit(action),
            Event::Clear => {
                let language = self.panel.session.language;
                self.panel.replace(Ok(Selection::Empty), language);
                return operation::focus(INPUT);
            }
            Event::Paste => {
                if self.panel.paste(rtools_clipboard::read_text()) {
                    return operation::focus(INPUT);
                }
            }
            Event::UseTranslation => self.panel.use_translation(),
            Event::RestoreOriginal => {
                if self.panel.restore_original() && !self.panel.session.preview {
                    return operation::focus(INPUT);
                }
            }
            Event::Translate => return self.translate(false),
            Event::Translated(rev, result) => self.panel.finish(rev, result),
            Event::Language(language) => self.panel.change_language(language),
            Event::Copy(result) => self.copy_selection(result),
            Event::Tool(id) => return self.panel_tool(id),
            Event::Plugin(plugin) => return self.panel_plugin(plugin),
            Event::Reveal => return self.reveal_selection(),
            Event::Web => return self.search_selection(),
        }
        Task::none()
    }

    pub(super) fn panel_key(&mut self, key: Key, mods: Modifiers) -> Task<Msg> {
        match key.as_ref() {
            Key::Named(Named::Escape) => self.hide(),
            Key::Named(Named::Enter) if mods.command() => return self.translate(false),
            Key::Character("v") if mods.command() && self.panel.session.preview => {
                return self.panel_action(Event::Paste);
            }
            Key::Character(",") if mods.command() => {
                return self.open_section(Section::Super, None);
            }
            _ => (),
        }
        Task::none()
    }
}
