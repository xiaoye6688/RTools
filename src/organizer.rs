//! Native notes and to-dos. The launcher persists the shared state on changes.

mod removal;
mod view;

use iced::{
    Element, Task,
    widget::{operation, scrollable, text_editor},
};
use rtools_store::{Note, State, Todo};
use std::{collections::VecDeque, mem, time::Instant};

const TITLE: &str = "notes.title";
const BODY: &str = "notes.body";
pub(crate) const SEARCH: &str = "notes.search";
const COMPOSER: &str = "todos.title";
const LIST: &str = "organizer.list";

#[derive(Clone, Copy, Debug, Default, Eq, PartialEq)]
pub enum Filter {
    #[default]
    All,
    Pending,
    Done,
}

impl Filter {
    fn includes(self, todo: &Todo) -> bool {
        match self {
            Self::All => true,
            Self::Pending => !todo.done,
            Self::Done => todo.done,
        }
    }
}

#[derive(Clone, Debug)]
pub enum Msg {
    Search(String),
    NewNote,
    Select(usize),
    Title(String),
    FocusBody,
    FocusSearch,
    Body(text_editor::Action),
    Undo,
    Redo,
    Filter(Filter),
    Input(String),
    Submit,
    Edit(usize),
    CancelEdit,
    Toggle(usize, bool),
    AskDelete(usize),
    CancelDelete,
    ConfirmDelete(usize),
    UndoDelete,
}

#[derive(Default)]
pub struct Panel {
    notes: bool,
    search: String,
    selected: Option<usize>,
    body: text_editor::Content,
    history: History,
    filter: Filter,
    draft: String,
    editing: Option<(usize, String)>,
    deleting: Option<usize>,
    removed: Option<removal::Removed>,
}

fn scroll_top() -> Task<Msg> {
    operation::snap_to(LIST, scrollable::RelativeOffset::START)
}

struct Snapshot {
    text: String,
    cursor: text_editor::Cursor,
}

#[derive(Default)]
struct History {
    undo: VecDeque<Snapshot>,
    redo: VecDeque<Snapshot>,
    last_insert: Option<Instant>,
}

// Keep history in memory for the current document only, bounded even for large pastes.
fn remember(stack: &mut VecDeque<Snapshot>, text: String, cursor: text_editor::Cursor) {
    stack.push_back(Snapshot { text, cursor });
    while stack.len() > 64 || stack.iter().map(|s| s.text.len()).sum::<usize>() > 4 * 1024 * 1024 {
        stack.pop_front();
    }
}

fn key_binding(press: text_editor::KeyPress) -> Option<text_editor::Binding<Msg>> {
    use text_editor::{Binding, Status};
    if matches!(press.status, Status::Focused { .. })
        && press.modifiers.command()
        && !press.modifiers.alt()
    {
        let message = match press.key.to_latin(press.physical_key) {
            Some('z') if press.modifiers.shift() => Msg::Redo,
            Some('z') => Msg::Undo,
            Some('y') => Msg::Redo,
            Some('f') => Msg::FocusSearch,
            Some('n') => Msg::NewNote,
            _ => return Binding::from_key_press(press),
        };
        return Some(Binding::Custom(message));
    }
    Binding::from_key_press(press)
}

impl Panel {
    pub(crate) fn back_action(&self) -> Option<Msg> {
        if self.deleting.is_some() {
            Some(Msg::CancelDelete)
        } else if !self.search.is_empty() {
            Some(Msg::Search(String::new()))
        } else if !self.notes && self.filter != Filter::All {
            Some(Msg::Filter(Filter::All))
        } else {
            // 输入中的待办可能尚未保存。返回仅收起面板，草稿仍在。
            None
        }
    }

    pub fn open(&mut self, id: &str, state: &State) -> Task<Msg> {
        self.notes = id == "memo";
        self.deleting = None;
        self.removed = None;
        self.search.clear();
        if self.notes {
            if self.selected.is_none_or(|index| index >= state.notes.len()) {
                self.select(state, 0);
            }
            operation::focus(if self.selected.is_some() { BODY } else { TITLE })
        } else {
            operation::focus(COMPOSER)
        }
    }

    fn select(&mut self, state: &State, index: usize) {
        self.history = History::default();
        self.selected = state.notes.get(index).map(|_| index);
        self.body = match state.notes.get(index) {
            Some(note) => text_editor::Content::with_text(&note.body),
            None => text_editor::Content::new(),
        };
    }

    // A new note remains virtual until the first edit. No empty entries on open/back.
    fn note_mut<'a>(&mut self, state: &'a mut State) -> &'a mut Note {
        let index = self.selected.get_or_insert_with(|| {
            self.search.clear();
            self.removed = None;
            state.notes.insert(0, Note::default());
            0
        });
        &mut state.notes[*index]
    }

    fn edit_body(&mut self, state: &mut State, action: text_editor::Action) -> bool {
        use text_editor::{Action, Edit};
        let cursor = self.body.cursor();
        let edit = action.is_edit();
        let typing = matches!(action, Action::Edit(Edit::Insert(_)));
        self.body.perform(action);
        let last = self.history.last_insert.take();
        if !edit {
            return false;
        }
        let text = self.body.text();
        if self.selected.is_none() && text.is_empty() {
            return false;
        }
        let note = self.note_mut(state);
        if note.body == text {
            return false;
        }
        let previous = mem::replace(&mut note.body, text);
        // Consecutive keystrokes should undo together. Pasting, moving or pausing ends a group.
        if !(typing && last.is_some_and(|instant| instant.elapsed().as_millis() < 750)) {
            remember(&mut self.history.undo, previous, cursor);
        }
        self.history.last_insert = typing.then(Instant::now);
        self.history.redo.clear();
        true
    }

    fn restore(&mut self, state: &mut State, redo: bool) -> bool {
        let Some(note) = self.selected.and_then(|index| state.notes.get_mut(index)) else {
            return false;
        };
        let History {
            undo,
            redo: redos,
            last_insert,
        } = &mut self.history;
        let (from, to) = if redo { (redos, undo) } else { (undo, redos) };
        let Some(snapshot) = from.pop_back() else {
            return false;
        };
        *last_insert = None;
        remember(
            to,
            mem::replace(&mut note.body, snapshot.text),
            self.body.cursor(),
        );
        self.body = text_editor::Content::with_text(&note.body);
        self.body.move_to(snapshot.cursor);
        true
    }

    pub fn update(&mut self, msg: Msg, state: &mut State) -> (bool, Task<Msg>) {
        let mut changed = false;
        let mut task = Task::none();
        let pending = self.deleting.take();
        match msg {
            Msg::Search(value) => {
                self.search = value;
                task = scroll_top();
                if self.search.is_empty() {
                    task = Task::batch([task, operation::focus(SEARCH)]);
                }
            }
            Msg::NewNote => {
                self.selected = None;
                self.removed = None;
                self.history = History::default();
                self.search.clear();
                self.body = text_editor::Content::new();
                task = Task::batch([operation::focus(TITLE), scroll_top()]);
            }
            Msg::Select(index) => {
                if state.notes.get(index).is_some() {
                    if self.selected != Some(index) {
                        self.select(state, index);
                    }
                    task = operation::focus(BODY);
                }
            }
            Msg::Title(title) => {
                if self.selected.is_some() || !title.is_empty() {
                    let note = self.note_mut(state);
                    changed = note.title != title;
                    note.title = title;
                }
            }
            Msg::FocusBody => task = operation::focus(BODY),
            Msg::FocusSearch => {
                task = operation::focus(SEARCH).chain(operation::select_all(SEARCH))
            }
            Msg::Body(action) => changed = self.edit_body(state, action),
            Msg::Undo | Msg::Redo => {
                changed = self.restore(state, matches!(msg, Msg::Redo));
                task = operation::focus(BODY);
            }
            Msg::Filter(filter) => {
                self.filter = filter;
                task = scroll_top();
            }
            Msg::Input(value) => {
                if let Some((_, title)) = &mut self.editing {
                    *title = value;
                } else {
                    self.draft = value;
                }
            }
            Msg::Edit(index) => {
                if self.editing.is_none()
                    && let Some(todo) = state.todos.get(index)
                {
                    self.editing = Some((index, todo.title.clone()));
                    task = operation::focus(COMPOSER).chain(operation::select_all(COMPOSER));
                }
            }
            Msg::CancelEdit => {
                self.editing = None;
                task = operation::focus(COMPOSER).chain(operation::move_cursor_to_end(COMPOSER));
            }
            Msg::Submit => {
                let title = self.input().trim().to_owned();
                if !title.is_empty() {
                    if !matches_title(&title, &self.search.trim().to_lowercase()) {
                        self.search.clear();
                    }
                    if let Some((index, _)) = self.editing.take() {
                        if let Some(todo) = state.todos.get_mut(index) {
                            changed = todo.title != title;
                            todo.title = title;
                        }
                    } else {
                        state.todos.insert(0, Todo { title, done: false });
                        self.draft.clear();
                        self.removed = None;
                        if self.filter == Filter::Done {
                            self.filter = Filter::All;
                        }
                        task = scroll_top();
                        changed = true;
                    }
                    task = Task::batch([task, operation::focus(COMPOSER)])
                        .chain(operation::move_cursor_to_end(COMPOSER));
                }
            }
            Msg::Toggle(index, done) => {
                if let Some(todo) = state.todos.get_mut(index) {
                    changed = todo.done != done;
                    todo.done = done;
                }
            }
            Msg::AskDelete(index) => self.deleting = Some(index),
            Msg::CancelDelete => {}
            Msg::ConfirmDelete(index) => {
                if pending == Some(index) {
                    changed = self.remove(state, index);
                }
            }
            Msg::UndoDelete => changed = self.undo_delete(state),
        }
        (changed, task)
    }

    fn input(&self) -> &str {
        self.editing
            .as_ref()
            .map_or(&self.draft, |(_, title)| title)
    }

    pub fn view<'a>(&'a self, state: &'a State) -> Element<'a, Msg> {
        if self.notes {
            self.notes_view(state)
        } else {
            self.todos_view(state)
        }
    }
}

fn matches_note(note: &Note, query: &str) -> bool {
    matches_title(&note.title, query) || note.body.to_lowercase().contains(query)
}

fn matches_title(title: &str, query: &str) -> bool {
    query.is_empty() || title.to_lowercase().contains(query)
}

#[cfg(test)]
mod tests;
