//! 仅在当前面板保留一次删除。索引始终指向完整列表，与筛选结果的位置无关。
use super::{Filter, Note, Panel, State, Todo, matches_note, matches_title};

pub(super) enum Removed {
    Note(usize, Note),
    Todo(usize, Todo),
}

impl Panel {
    pub(super) fn remove(&mut self, state: &mut State, index: usize) -> bool {
        if self.notes {
            if self.selected != Some(index) || index >= state.notes.len() {
                return false;
            }
            self.removed = Some(Removed::Note(index, state.notes.remove(index)));
            let query = self.search.trim().to_lowercase();
            let next = (index..state.notes.len())
                .chain((0..index).rev())
                .find(|&i| matches_note(&state.notes[i], &query));
            self.select(state, next.unwrap_or(state.notes.len()));
        } else {
            if index >= state.todos.len() || self.editing.as_ref().is_some_and(|(i, _)| *i == index)
            {
                return false;
            }
            self.removed = Some(Removed::Todo(index, state.todos.remove(index)));
            if let Some((editing, _)) = &mut self.editing
                && *editing > index
            {
                *editing -= 1;
            }
        }
        true
    }

    pub(super) fn undo_delete(&mut self, state: &mut State) -> bool {
        let query = self.search.trim().to_lowercase();
        match self.removed.take() {
            Some(Removed::Note(index, note)) if self.notes && index <= state.notes.len() => {
                if !matches_note(&note, &query) {
                    self.search.clear();
                }
                state.notes.insert(index, note);
                self.select(state, index);
            }
            Some(Removed::Todo(index, todo)) if !self.notes && index <= state.todos.len() => {
                if !matches_title(&todo.title, &query) {
                    self.search.clear();
                }
                if !self.filter.includes(&todo) {
                    self.filter = Filter::All;
                }
                state.todos.insert(index, todo);
                if let Some((editing, _)) = &mut self.editing
                    && *editing >= index
                {
                    *editing += 1;
                }
            }
            _ => return false,
        }
        true
    }
}
