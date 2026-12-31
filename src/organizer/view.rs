use super::{
    BODY, COMPOSER, Filter, LIST, Msg, Panel, SEARCH, TITLE, key_binding, matches_note,
    matches_title,
};
use crate::style::{self, BOLD, card, glyph, line, palette, pill, scroll, secondary, selectable};
use iced::widget::{
    button, checkbox, column, container, row, space, text, text_editor, text_input,
};
use iced::{Center, Color, Element, Fill};
use rtools_i18n::{tr, trf};
use rtools_store::State;

// Limit the list preview, not the stored text. Never slice into a UTF-8 code point.
pub(super) fn preview(value: &str, limit: usize) -> String {
    let mut chars = value.trim().lines().next().unwrap_or_default().chars();
    let mut label: String = chars.by_ref().take(limit).collect();
    if chars.next().is_some() {
        label.push('…');
    }
    label
}

impl Panel {
    fn search_box(&self, hint: &'static str, submit: Option<Msg>) -> Element<'_, Msg> {
        let input = text_input(hint, &self.search)
            .id(SEARCH)
            .style(style::search)
            .size(13)
            .padding(0)
            .on_input(Msg::Search)
            .on_submit_maybe(submit);
        let clear = (!self.search.is_empty()).then(|| {
            button(glyph("close", 15))
                .style(style::soft)
                .padding(0)
                .on_press(Msg::Search(String::new()))
        });
        container(
            row![glyph("search", 15), input]
                .push(clear)
                .spacing(7)
                .align_y(Center),
        )
        .padding([8, 9])
        .style(card)
        .into()
    }

    fn delete_action(&self, index: usize) -> Element<'static, Msg> {
        if self.deleting == Some(index) {
            row![
                pill(tr("取消"), Msg::CancelDelete),
                button(text(tr("确认删除")).size(13))
                    .padding([7, 14])
                    .style(style::danger)
                    .on_press(Msg::ConfirmDelete(index)),
            ]
            .align_y(Center)
            .into()
        } else {
            pill(tr("删除"), Msg::AskDelete(index))
        }
    }

    fn note_list<'a>(&'a self, state: &'a State) -> Element<'a, Msg> {
        let query = self.search.trim().to_lowercase();
        let mut list = column![].spacing(3);
        let mut first = None;
        let mut count = 0;
        for (index, note) in state.notes.iter().enumerate() {
            if !matches_note(note, &query) {
                continue;
            }
            first.get_or_insert(index);
            count += 1;
            let title = if note.title.trim().is_empty() {
                tr("未命名便签").to_owned()
            } else {
                preview(&note.title, 12)
            };
            let summary = if note.body.trim().is_empty() {
                tr("暂无正文").to_owned()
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
                "在右侧写下第一条便签"
            } else {
                "没有匹配的便签"
            };
            list = list.push(
                container(text(tr(hint)).style(secondary).size(12))
                    .center_x(Fill)
                    .padding(12),
            );
        }

        column![
            row![
                text(trf!("便签  {}", count)).size(14).font(BOLD),
                space().width(Fill),
                button(
                    row![glyph("add", 15), text(tr("新建")).size(13)]
                        .align_y(Center)
                        .spacing(3)
                )
                .padding([5, 8])
                .style(style::soft)
                .on_press(Msg::NewNote),
            ]
            .align_y(Center),
            self.search_box(tr("搜索标题或正文"), first.map(Msg::Select)),
        ]
        .push(self.removed.as_ref().map(|_| {
            row![
                text(tr("便签已删除")).style(secondary).size(12),
                space().width(Fill),
                pill(tr("撤销删除"), Msg::UndoDelete)
            ]
            .align_y(Center)
        }))
        .push(scroll::named(LIST, list))
        .spacing(9)
        .width(218)
        .into()
    }

    pub(super) fn notes_view<'a>(&'a self, state: &'a State) -> Element<'a, Msg> {
        let current = self.selected.and_then(|index| state.notes.get(index));
        let title = current.map_or("", |note| &note.title);
        let chars = current.map_or(0, |note| note.body.chars().count());
        let footer = row![
            text(trf!("Markdown   ·   {} 字符", chars))
                .size(12)
                .style(secondary)
                .width(Fill),
        ]
        .push((!self.history.undo.is_empty()).then(|| pill(tr("撤销"), Msg::Undo)))
        .push((!self.history.redo.is_empty()).then(|| pill(tr("重做"), Msg::Redo)))
        .push(self.selected.map(|index| self.delete_action(index)))
        .height(34)
        .align_y(Center);
        let editor = column![
            text_input(tr("标题"), title)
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
                .placeholder(tr("写下想法…"))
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
                            ..p.accent
                        },
                    }
                }),
            line(),
            footer,
        ]
        .spacing(9);

        row![
            self.note_list(state),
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

    fn todo_filters(&self, total: usize, completed: usize) -> Element<'_, Msg> {
        let tab = |filter, name: &str, count: usize| {
            button(text(format!("{name}  {count}")).size(13))
                .style(selectable(self.filter == filter))
                .padding([7, 12])
                .on_press(Msg::Filter(filter))
        };
        row![
            tab(Filter::All, tr("全部"), total),
            tab(Filter::Pending, tr("待完成"), total - completed),
            tab(Filter::Done, tr("已完成"), completed),
        ]
        .push(
            self.removed
                .as_ref()
                .map(|_| pill(tr("撤销删除"), Msg::UndoDelete)),
        )
        .push(space().width(Fill))
        .push(container(self.search_box(tr("搜索待办"), None)).width(202))
        .align_y(Center)
        .spacing(5)
        .into()
    }

    pub(super) fn todos_view<'a>(&'a self, state: &'a State) -> Element<'a, Msg> {
        let editing = self.editing.is_some();
        let composer = row![
            text_input(
                if editing {
                    tr("修改事项")
                } else {
                    tr("添加一件待办事项，按回车确认")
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
        .push(editing.then(|| pill(tr("取消"), Msg::CancelEdit)))
        .push(
            button(text(tr(if editing { "保存修改" } else { "添加" })).size(13))
                .padding([8, 18])
                .style(style::primary)
                .on_press_maybe((!self.input().trim().is_empty()).then_some(Msg::Submit)),
        )
        .align_y(Center)
        .spacing(5);

        let mut list = column![].spacing(4);
        let query = self.search.trim().to_lowercase();
        let mut total = 0;
        let mut completed = 0;
        let mut empty = true;
        for (index, todo) in state.todos.iter().enumerate() {
            if !matches_title(&todo.title, &query) {
                continue;
            }
            total += 1;
            completed += usize::from(todo.done);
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
                        style.background = palette(theme).accent.into();
                        style.border.color = palette(theme).accent;
                        style.icon_color = palette(theme).on_accent;
                    }
                    style
                });
            let active = self.editing.as_ref().is_some_and(|(i, _)| *i == index);
            let task = row![check]
                .push(
                    (!editing && self.deleting != Some(index))
                        .then(|| pill(tr("编辑"), Msg::Edit(index))),
                )
                .push((!active).then(|| self.delete_action(index)))
                .align_y(Center)
                .spacing(5);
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
                _ if !query.is_empty() => "当前列表没有匹配的待办",
                Filter::Done => "还没有完成的事项",
                _ if total > 0 => "待办事项已全部完成",
                _ => "在上方添加第一件待办事项",
            };
            list = list.push(
                container(text(tr(hint)).style(secondary).size(14))
                    .center_x(Fill)
                    .padding(24),
            );
        }
        column![
            container(composer).style(card).padding([5, 7]),
            self.todo_filters(total, completed),
            scroll::named(LIST, list),
        ]
        .height(Fill)
        .spacing(12)
        .into()
    }
}
