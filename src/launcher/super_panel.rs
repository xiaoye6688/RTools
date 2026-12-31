//! 超级面板占用原快捷窗，先在前台应用中读取一次选区，再把焦点交给 RTools。
mod dispatch;
mod menu;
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
use rtools_i18n::tr;
use rtools_store::{Item, Translator};
use std::{
    path::PathBuf,
    sync::{
        Arc,
        atomic::{AtomicBool, Ordering},
    },
};
use translation::{Language, Service, TranslationMode};

const INPUT: &str = "super-panel-text";
const MAX_TEXT: usize = 64 * 1024;
const MAX_TOOLS: usize = 5;

pub(super) fn trigger(id: &str) -> PanelTrigger {
    match id {
        "middle" => PanelTrigger::Middle,
        "middle-hold" => PanelTrigger::MiddleHold,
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
    QuickTranslate,
    Translated(u64, Result<String, String>),
    ToggleResult,
    UseTranslation,
    RestoreOriginal,
    Copy(bool),
    Tool(&'static str),
    Plugin(Item, u64),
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

#[derive(Clone, Copy, Default, PartialEq, Eq)]
enum ResultView {
    #[default]
    Inline,
    Summary,
    Expanded,
}

#[derive(Default)]
struct Session {
    input: text_editor::Content,
    preview: bool,
    highlighted: Option<usize>,
    files: Vec<PathBuf>,
    with_folder: bool,
    language: Language,
    reading: bool,
    translating: bool,
    result_view: ResultView,
    output: Option<String>,
    previous: Option<reuse::Original>,
    notice: Option<String>,
    cancelled: Arc<AtomicBool>,
}

pub(super) struct Panel {
    pub(super) direction: desktop::PanelDirection,
    session: Session,
    revision: u64,
    // 编辑文字或切换译文会改变 revision，但不会重新显示浮窗。
    #[cfg(windows)]
    pub(super) opening: u64,
    draft: preferences::Draft,
}

impl Panel {
    pub(super) fn new(settings: &Translator) -> Self {
        Self {
            direction: desktop::PanelDirection::default(),
            session: Session::default(),
            revision: 0,
            #[cfg(windows)]
            opening: 0,
            draft: preferences::Draft::new(settings),
        }
    }

    pub(super) fn input(&self) -> String {
        self.session.input.text()
    }

    pub(super) fn reveal_error(&mut self, error: String) {
        self.session.notice = Some(error);
    }

    fn invalidate(&mut self) {
        self.revision = self.revision.wrapping_add(1);
        self.session.cancelled.store(true, Ordering::Release);
        self.session.reading = false;
        self.session.translating = false;
        self.session.result_view = ResultView::Inline;
        self.session.output = None;
        self.session.previous = None;
        self.session.notice = None;
        self.session.highlighted = None;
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
                s.notice = Some(tr("原文超过 64 KiB，请缩短选区").into())
            }
            Ok(Selection::Text(t)) => {
                s.preview = !t.trim().is_empty();
                s.input = text_editor::Content::with_text(&t);
                s.input
                    .perform(text_editor::Action::Move(text_editor::Motion::DocumentEnd));
            }
            Ok(Selection::Files(files)) => s.files = files,
            Ok(Selection::WithFolder(files)) => {
                s.files = files;
                s.with_folder = true;
            }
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
                self.session.notice = Some(tr("面板最多输入 64 KiB").into());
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
        && matches!(selected, Ok(Selection::Text(text)) if text.len() <= MAX_TEXT && !text.trim().is_empty())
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
        // Windows 有来源的触发走 panel_from。没有来源时不能再读取后来切换到的前台。
        #[cfg(windows)]
        return self.present_panel(Ok(Selection::Empty), false);
        #[cfg(not(windows))]
        self.read_panel_selection(desktop::read_selection)
    }

    #[cfg(windows)]
    pub(super) fn panel_from(&mut self, source: desktop::SelectionSource) -> Task<Msg> {
        if self.smoke.is_some() || self.panel.session.reading {
            return self.request_panel();
        }
        // 触发时前台是外部应用。遗留的置顶窗口不能把这次请求变成手动输入。
        if self.visible {
            self.hide();
        }
        self.read_panel_selection(move || source.read())
    }

    fn read_panel_selection(
        &mut self,
        read: impl FnOnce() -> Result<Selection, String> + Send + 'static,
    ) -> Task<Msg> {
        self.panel.clear();
        self.panel.session.reading = true;
        let revision = self.panel.revision;
        blocking(read, move |result| {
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
            self.translate(TranslationMode::Automatic)
        } else {
            Task::none()
        };
        let show = self.show();
        Task::batch([show, focus, request, self.load_icons()])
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
                self.panel.session.highlighted = None;
                // 进入编辑时先恢复常规布局，避免首个按键清空译文时重排控件并丢失焦点。
                self.panel.session.result_view = ResultView::Inline;
                return operation::focus(INPUT);
            }
            Event::Edit(action) => self.panel.edit(action),
            Event::Clear => {
                let language = self.panel.session.language;
                self.panel.replace(Ok(Selection::Empty), language);
                return Task::batch([operation::focus(INPUT), self.load_icons()]);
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
            Event::Translate => return self.translate(TranslationMode::Configured),
            Event::QuickTranslate => return self.translate(TranslationMode::Quick),
            Event::Translated(rev, result) => self.panel.finish(rev, result),
            Event::ToggleResult => self.panel.toggle_result(),
            Event::Language(language) => self.panel.change_language(language),
            Event::Copy(result) => self.copy_selection(result),
            Event::Tool(id) => return self.panel_tool(id),
            Event::Plugin(plugin, revision) if revision == self.panel.revision => {
                return self.panel_plugin(plugin);
            }
            Event::Plugin(..) => (),
            Event::Reveal => return self.reveal_selection(),
            Event::Web => return self.search_selection(),
        }
        Task::none()
    }

    pub(super) fn panel_key(&mut self, key: Key, mods: Modifiers) -> Task<Msg> {
        match key.as_ref() {
            Key::Named(Named::Escape) => self.hide(),
            Key::Named(Named::Enter) if mods.command() => {
                return self.panel_action(Event::Translate);
            }
            Key::Character("v") if mods.command() && self.panel.session.preview => {
                return self.panel_action(Event::Paste);
            }
            Key::Character(",") if mods.command() => {
                return self.open_section(Section::Super, None);
            }
            Key::Named(named) if mods.is_empty() => return self.panel_menu_key(named),
            _ => (),
        }
        Task::none()
    }
}
