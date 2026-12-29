//! 编辑、另存与筛选共用同一份草稿。只有文件写入成功后才切换条目。
use super::{Msg, Panel, Snippet, to_top};
use iced::{Task, widget::text_editor};
use rtools_i18n::trf;

impl Panel {
    pub(super) fn select(&mut self, index: Option<usize>) {
        let current = index.and_then(|i| self.library.rows.get(i));
        self.index = index.filter(|_| current.is_some());
        self.title = current.map(|s| s.title.clone()).unwrap_or_default();
        self.body = text_editor::Content::with_text(current.map_or("", |s| s.body.as_str()));
        self.dirty = false;
        self.deleting = false;
    }

    pub(super) fn refresh_dirty(&mut self) {
        let original = self.index.and_then(|i| self.library.rows.get(i));
        self.dirty = self.title != original.map_or("", |row| row.title.as_str())
            || self.body.text() != original.map_or("", |row| row.body.as_str());
    }

    // A hidden selection must not leave an unrelated row in the editor. Never
    // switch away from an unsaved draft just because a filter has changed.
    pub(super) fn match_selection(&mut self, preferred: Option<usize>) {
        if self.dirty || self.emoji {
            return;
        }
        let query = self.query.trim().to_lowercase();
        let rows = &self.library.rows;
        let index = preferred
            .filter(|&i| rows.get(i).is_some_and(|s| s.matches(&query)))
            .or_else(|| rows.iter().position(|s| s.matches(&query)));
        self.select(index);
    }

    fn save(&mut self, as_copy: bool) -> Result<String, String> {
        let mut draft = Snippet {
            title: self.title.trim().to_owned(),
            body: self.body.text(),
        };
        if draft.body.trim().is_empty() {
            return Err("请先填写正文".into());
        }
        let mut rows = self.library.rows.clone();
        if as_copy
            && let Some(original) = self.index.and_then(|i| self.library.rows.get(i))
            && original.title == draft.title
            && !draft.title.is_empty()
        {
            draft.title = trf!("{}（副本）", draft.title);
        }
        let index = match self.index.filter(|_| !as_copy) {
            Some(i) => {
                *rows.get_mut(i).ok_or("原文本已失效")? = draft;
                i
            }
            None => {
                rows.insert(0, draft);
                0
            }
        };
        self.library.replace(rows)?;
        if !self.library.rows[index].matches(&self.query.trim().to_lowercase()) {
            self.query.clear();
        }
        self.select(Some(index));
        Ok(if as_copy {
            "已另存为新文本，原文未变"
        } else {
            "已保存"
        }
        .into())
    }

    pub(super) fn delete(&mut self) -> Result<String, String> {
        let i = self
            .index
            .filter(|&i| i < self.library.rows.len())
            .ok_or("文本已失效")?;
        let mut rows = self.library.rows.clone();
        rows.remove(i);
        self.library.replace(rows)?;
        self.match_selection(
            self.library
                .rows
                .len()
                .checked_sub(1)
                .map(|last| i.min(last)),
        );
        Ok("已删除".into())
    }

    pub(super) fn save_and_refresh(&mut self, as_copy: bool) -> Task<Msg> {
        let result = self.save(as_copy);
        let saved = result.is_ok();
        self.feedback = Some(result);
        if saved { to_top() } else { Task::none() }
    }
}
