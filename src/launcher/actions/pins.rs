use crate::launcher::library::{MAX_PINS, Match};
use crate::launcher::{Launcher, Msg, Page};
use iced::Task;
use rtools_i18n::trf;
use rtools_store::Item;

impl Launcher {
    pub(super) fn toggle_pin(&mut self, item: Item) -> Task<Msg> {
        self.pin_drag = None;
        self.pin_hover = None;
        if !item.target.starts_with("copy:") && Match::parse(&item.target).is_none() {
            let editing = self.pin_editor.is_some();
            let state = self
                .pin_editor
                .as_mut()
                .map_or(&mut self.state, |edit| &mut edit.draft);
            // 所有入口共用限制。旧配置可以超过上限，始终允许整理和移除。
            if state.pins.len() >= MAX_PINS && !state.is_pinned(&item.target) {
                self.notice = Some(trf!("最多固定 {} 项，请先取消一个固定项", MAX_PINS));
                return Task::none();
            }
            self.notice = None;
            let home = !editing && self.page == Page::Home && self.query.trim().is_empty();
            let previous = home.then(|| self.library.home(state)[1].range.clone());
            state.toggle_pin(item);
            if editing {
                return self.refresh();
            }
            // 固定区变长或缩短时，保持下方已选工具不变。
            if let Some(previous) = previous {
                let end = previous.start + state.pins.len().min(MAX_PINS);
                if self.selected >= previous.end {
                    self.selected = end + (self.selected - previous.end);
                } else if self.selected >= end {
                    self.selected = end.saturating_sub(1);
                }
            }
            self.persist();
            return Task::batch([self.refresh(), self.focus()]);
        }

        Task::none()
    }

    pub(super) fn hover_pin(&mut self, index: usize, inside: bool) {
        if inside {
            self.pin_hover = Some(index)
        } else if self.pin_hover == Some(index) {
            self.pin_hover = None
        }
        if let Some((start, moved)) = &mut self.pin_drag
            && (*start != index || !inside)
        {
            *moved = true;
        }
    }

    pub(super) fn drop_pin(&mut self, target: Option<usize>) -> Task<Msg> {
        if let (Some((from, moved)), Some(to)) = (self.pin_drag.take(), target) {
            if from == to
                && !moved
                && self.pin_editor.is_none()
                && let Some(item) = self.state.pins.get(to)
            {
                return self.launch(item.clone());
            }
            return self.reorder_pin(from, to);
        }

        Task::none()
    }

    pub(super) fn grab_pin(&mut self, index: usize) -> Task<Msg> {
        if self.pin_editor.is_some() {
            self.selected = index;
        }
        self.pin_drag = Some((index, false));
        self.pin_hover = Some(index);
        Task::none()
    }
}
