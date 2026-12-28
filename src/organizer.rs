//! Native notes and to-dos. The launcher persists the shared state on changes.
use crate::style::{self, BOLD, action, card, glyph, line, palette, pill, secondary, selectable};
use iced::{
    Center, Color, Element, Fill, Task,
    widget::{
        button, checkbox, column, container, operation, row, scrollable, space, text, text_editor,
        text_input,
    },
};
use rtools_store::{Note, State, Todo};
use std::{collections::VecDeque, mem, time::Instant};

const TITLE: &str = "notes.title";
const BODY: &str = "notes.body";
const SEARCH: &str = "notes.search";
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
    pub fn open(&mut self, id: &str, state: &State) -> Task<Msg> {
        self.notes = id == "memo";
        self.deleting = None;
        if self.notes {
            self.search.clear();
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

    fn remove(&mut self, state: &mut State, index: usize) -> bool {
        if self.notes {
            if self.selected != Some(index) || index >= state.notes.len() {
                return false;
            }
            state.notes.remove(index);
            self.select(state, index.min(state.notes.len().saturating_sub(1)));
        } else {
            if index >= state.todos.len() {
                return false;
            }
            state.todos.remove(index);
            // Filters hide rows without changing their indices in the underlying store.
            if let Some((editing, _)) = &mut self.editing {
                if *editing == index {
                    self.editing = None;
                } else if *editing > index {
                    *editing -= 1;
                }
            }
        }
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
            }
            Msg::NewNote => {
                self.selected = None;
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
                if let Some(todo) = state.todos.get(index) {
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
                    if let Some((index, _)) = self.editing.take() {
                        if let Some(todo) = state.todos.get_mut(index) {
                            changed = todo.title != title;
                            todo.title = title;
                        }
                    } else {
                        state.todos.insert(0, Todo { title, done: false });
                        self.draft.clear();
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

// Limit the list preview, not the stored text. Never slice into a UTF-8 code point.
fn preview(value: &str, limit: usize) -> String {
    let mut chars = value.trim().lines().next().unwrap_or_default().chars();
    let mut label: String = chars.by_ref().take(limit).collect();
    if chars.next().is_some() {
        label.push('…');
    }
    label
}

fn matches_note(note: &Note, query: &str) -> bool {
    query.is_empty()
        || note.title.to_lowercase().contains(query)
        || note.body.to_lowercase().contains(query)
}

impl Panel {
    fn delete_action(&self, index: usize) -> Element<'static, Msg> {
        if self.deleting == Some(index) {
            row![
                pill("取消", Msg::CancelDelete),
                action("确认删除", Msg::ConfirmDelete(index)),
            ]
            .align_y(Center)
            .into()
        } else {
            pill("删除", Msg::AskDelete(index))
        }
    }

    fn notes_view<'a>(&'a self, state: &'a State) -> Element<'a, Msg> {
        let query = self.search.trim().to_lowercase();
        let mut list = column![].spacing(3).padding([0, 4]);
        let mut first = None;
        let mut count = 0;
        for (index, note) in state.notes.iter().enumerate() {
            if !matches_note(note, &query) {
                continue;
            }
            first.get_or_insert(index);
            count += 1;
            let title = if note.title.trim().is_empty() {
                "未命名笔记".to_owned()
            } else {
                preview(&note.title, 12)
            };
            let summary = if note.body.trim().is_empty() {
                "暂无正文".to_owned()
            } else {
                preview(&note.body, 14)
            };
            let label = column![
                text(title).font(BOLD).size(13),
                text(summary).style(secondary).size(12),
            ]
            .spacing(5);
            list = list.push(
                button(label)
                    .width(Fill)
                    .padding([10, 9])
                    .style(selectable(self.selected == Some(index)))
                    .on_press(Msg::Select(index)),
            );
        }
        if first.is_none() {
            let hint = if state.notes.is_empty() {
                "在右侧写下第一条笔记"
            } else {
                "没有匹配的笔记"
            };
            list = list.push(
                container(text(hint).style(secondary).size(12))
                    .center_x(Fill)
                    .padding(12),
            );
        }

        let sidebar = column![
            row![
                text(format!("笔记  {count}")).size(14).font(BOLD),
                space().width(Fill),
                button(
                    row![glyph("add", 15), text("新建").size(13)]
                        .align_y(Center)
                        .spacing(3)
                )
                .padding([5, 8])
                .style(style::soft)
                .on_press(Msg::NewNote),
            ]
            .align_y(Center),
            container(
                row![
                    glyph("search", 15),
                    text_input("搜索标题或正文", &self.search)
                        .id(SEARCH)
                        .style(style::search)
                        .size(13)
                        .padding(0)
                        .on_input(Msg::Search)
                        .on_submit_maybe(first.map(Msg::Select)),
                ]
                .spacing(7)
                .align_y(Center)
            )
            .padding([8, 9])
            .style(card),
            scrollable(list).id(LIST).height(Fill),
        ]
        .spacing(9)
        .width(218);

        let current = self.selected.and_then(|index| state.notes.get(index));
        let title = current.map_or("", |note| &note.title);
        let chars = current.map_or(0, |note| note.body.chars().count());
        let footer = row![
            text(format!("Markdown   ·   {chars} 字符"))
                .size(12)
                .style(secondary),
            space().width(Fill),
        ]
        .push((!self.history.undo.is_empty()).then(|| pill("撤销", Msg::Undo)))
        .push((!self.history.redo.is_empty()).then(|| pill("重做", Msg::Redo)))
        .push(self.selected.map(|index| self.delete_action(index)))
        .height(34)
        .align_y(Center);
        let editor = column![
            text_input("标题", title)
                .id(TITLE)
                .font(BOLD)
                .size(19)
                .padding([5, 0])
                .style(style::search)
                .on_input(Msg::Title)
                .on_submit(Msg::FocusBody),
            line(),
            text_editor(&self.body)
                .id(BODY)
                .height(Fill)
                .padding(0)
                .size(15)
                .line_height(text::LineHeight::Relative(1.6))
                .wrapping(text::Wrapping::WordOrGlyph)
                .placeholder("写下想法…")
                .key_binding(key_binding)
                .on_action(Msg::Body)
                .style(|theme, _| {
                    let p = palette(theme);
                    text_editor::Style {
                        background: Color::TRANSPARENT.into(),
                        border: Default::default(),
                        placeholder: p.muted,
                        value: p.fg,
                        selection: Color {
                            a: 0.24,
                            ..style::ACCENT
                        },
                    }
                }),
            line(),
            footer,
        ]
        .spacing(9);

        row![
            sidebar,
            container(editor)
                .padding([10, 16])
                .width(Fill)
                .height(Fill)
                .style(card),
        ]
        .spacing(16)
        .height(Fill)
        .into()
    }

    fn todos_view<'a>(&'a self, state: &'a State) -> Element<'a, Msg> {
        let total = state.todos.len();
        let completed = state.todos.iter().filter(|todo| todo.done).count();
        let tab = |filter, name: &str, count: usize| {
            button(text(format!("{name}  {count}")).size(13))
                .style(selectable(self.filter == filter))
                .padding([7, 12])
                .on_press(Msg::Filter(filter))
        };
        let tabs = row![
            tab(Filter::All, "全部", total),
            tab(Filter::Pending, "待完成", total - completed),
            tab(Filter::Done, "已完成", completed),
        ]
        .align_y(Center)
        .spacing(5);

        let editing = self.editing.is_some();
        let composer = row![
            text_input(
                if editing {
                    "修改事项"
                } else {
                    "添加一件待办事项，按回车确认"
                },
                self.input()
            )
            .id(COMPOSER)
            .size(15)
            .padding([8, 6])
            .style(style::search)
            .on_input(Msg::Input)
            .on_submit(Msg::Submit),
        ]
        .push(editing.then(|| pill("取消", Msg::CancelEdit)))
        .push(
            button(text(if editing { "保存修改" } else { "添加" }).size(13))
                .padding([8, 18])
                .style(style::primary)
                .on_press_maybe((!self.input().trim().is_empty()).then_some(Msg::Submit)),
        )
        .align_y(Center)
        .spacing(5);

        let mut list = column![].spacing(4).padding([0, 6]);
        let mut empty = true;
        for (index, todo) in state.todos.iter().enumerate() {
            if !self.filter.includes(todo) {
                continue;
            }
            empty = false;
            let done = todo.done;
            let check = checkbox(done)
                .label(todo.title.as_str())
                .width(Fill)
                .size(18)
                .text_size(14)
                .spacing(12)
                .on_toggle(move |value| Msg::Toggle(index, value))
                .style(move |theme, status| {
                    let mut style = checkbox::primary(theme, status);
                    if done {
                        style.text_color = Some(palette(theme).muted);
                        style.background = style::ACCENT.into();
                        style.border.color = style::ACCENT;
                        style.icon_color = Color::WHITE;
                    }
                    style
                });
            let task = row![check]
                .push(
                    (!editing && self.deleting != Some(index))
                        .then(|| pill("编辑", Msg::Edit(index))),
                )
                .push(self.delete_action(index))
                .align_y(Center)
                .spacing(5);
            let active = self.editing.as_ref().is_some_and(|(i, _)| *i == index);
            list = list
                .push(
                    container(task)
                        .style(move |theme| {
                            if active {
                                card(theme)
                            } else {
                                container::Style::default()
                            }
                        })
                        .padding([6, 10]),
                )
                .push(line());
        }
        if empty {
            let hint = match self.filter {
                Filter::Done => "还没有完成的事项",
                _ if total > 0 => "待办事项已全部完成",
                _ => "在上方添加第一件待办事项",
            };
            list = list.push(
                container(text(hint).style(secondary).size(14))
                    .center_x(Fill)
                    .padding(24),
            );
        }
        column![
            container(composer).style(card).padding([5, 7]),
            tabs,
            scrollable(list).id(LIST).height(Fill),
        ]
        .height(Fill)
        .spacing(12)
        .into()
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use text_editor::{Action, Edit};

    #[test]
    fn undo_redo_restore_multiline_content_and_are_scoped_to_one_note() {
        let mut panel = Panel::default();
        let mut state = State::default();
        let _ = panel.open("memo", &state);
        let paste = |value: &str| Msg::Body(Action::Edit(Edit::Paste(value.to_owned().into())));
        assert!(panel.update(paste("旧内容\n项目"), &mut state).0);
        let original = state.notes[0].body.clone();
        assert!(!panel.update(Msg::Body(Action::SelectAll), &mut state).0);
        assert!(panel.update(paste("新内容"), &mut state).0);
        assert!(panel.update(Msg::Undo, &mut state).0);
        assert_eq!(state.notes[0].body, original);
        assert_eq!(panel.body.text(), original);
        assert!(panel.update(Msg::Redo, &mut state).0);
        assert_eq!(state.notes[0].body, "新内容");
        assert!(panel.update(Msg::Undo, &mut state).0);
        assert!(panel.update(paste("修改"), &mut state).0);
        assert!(!panel.update(Msg::Redo, &mut state).0);
        assert!(!panel.update(Msg::NewNote, &mut state).0);
        assert!(!panel.update(Msg::Undo, &mut state).0);
        assert!(panel.body.text().is_empty());
    }

    #[test]
    fn notes_are_created_on_first_edit_and_reopened_without_losing_markdown() {
        let mut panel = Panel::default();
        let mut state = State::default();
        let _ = panel.open("memo", &state);
        assert!(!panel.update(Msg::NewNote, &mut state).0);
        assert!(state.notes.is_empty());
        assert!(panel.update(Msg::Title("周报".into()), &mut state).0);
        let body = "# 本周\n- [x] Rust UI\n- [ ] 发布包";
        let paste = Msg::Body(Action::Edit(Edit::Paste(body.to_owned().into())));
        assert!(panel.update(paste, &mut state).0);
        assert!(!panel.update(Msg::Body(Action::SelectAll), &mut state).0);
        assert!(!panel.update(Msg::NewNote, &mut state).0);
        assert!(panel.update(Msg::Title("另一条".into()), &mut state).0);
        assert!(matches_note(&state.notes[1], "rust ui"));
        assert!(matches_note(&state.notes[1], "周报"));
        assert!(!matches_note(&state.notes[0], "周报"));
        assert!(!panel.update(Msg::Select(1), &mut state).0);
        assert_eq!(panel.body.text().replace("\r\n", "\n"), body);
        assert_eq!(preview("整理内容\n下一行", 3), "整理内…");
        let _ = panel.view(&state);
    }

    #[test]
    fn delete_confirmation_is_bound_to_current_note() {
        let mut state = State {
            notes: vec![Note::default(), Note::default()],
            ..Default::default()
        };
        let mut panel = Panel::default();
        let _ = panel.open("memo", &state);
        assert!(!panel.update(Msg::AskDelete(0), &mut state).0);
        assert!(!panel.update(Msg::Select(1), &mut state).0);
        assert!(!panel.update(Msg::ConfirmDelete(0), &mut state).0);
        assert_eq!(state.notes.len(), 2);
        assert!(!panel.update(Msg::AskDelete(1), &mut state).0);
        assert!(panel.update(Msg::ConfirmDelete(1), &mut state).0);
        assert_eq!(panel.selected, Some(0));
        assert!(!panel.update(Msg::AskDelete(0), &mut state).0);
        assert!(panel.update(Msg::ConfirmDelete(0), &mut state).0);
        assert!(panel.selected.is_none() && state.notes.is_empty());
        let _ = panel.view(&state);
    }

    #[test]
    fn task_draft_and_original_indices_survive_filters_and_deletions() {
        let mut panel = Panel::default();
        let mut state = State::default();
        let _ = panel.open("todo", &state);
        for value in ["第二件", "第一件"] {
            assert!(!panel.update(Msg::Input(value.into()), &mut state).0);
            assert!(panel.update(Msg::Submit, &mut state).0);
        }
        assert!(panel.update(Msg::Toggle(0, true), &mut state).0);
        assert!(!panel.update(Msg::Filter(Filter::Pending), &mut state).0);
        assert!(!panel.filter.includes(&state.todos[0]));
        assert!(panel.filter.includes(&state.todos[1]));
        assert!(!panel.update(Msg::Input("新事项".into()), &mut state).0);
        assert!(!panel.update(Msg::Edit(1), &mut state).0);
        assert!(!panel.update(Msg::Input("修改第二件".into()), &mut state).0);
        assert!(!panel.update(Msg::Filter(Filter::Done), &mut state).0);
        assert!(!panel.update(Msg::AskDelete(0), &mut state).0);
        let _ = panel.view(&state);
        assert!(panel.update(Msg::ConfirmDelete(0), &mut state).0);
        assert!(panel.update(Msg::Submit, &mut state).0);
        assert_eq!(state.todos[0].title, "修改第二件");
        assert_eq!(panel.input(), "新事项");
        assert!(panel.update(Msg::Submit, &mut state).0);
        assert_eq!(panel.filter, Filter::All);
        assert_eq!(state.todos[0].title, "新事项");
        assert!(!panel.update(Msg::Input("   ".into()), &mut state).0);
        assert!(!panel.update(Msg::Submit, &mut state).0);
        let _ = panel.view(&state);
    }
}
