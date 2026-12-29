//! Reusable plain-text snippets and an offline, searchable emoji picker.
//! The local library is loaded only when opened. No clipboard polling is needed.

mod emoji;
mod view;

use iced::{
    Task,
    widget::{operation, scrollable, text_editor},
};
use serde::{Deserialize, Serialize};
use std::{
    fs::{self, File},
    io::{ErrorKind, Read, Write},
    path::{Path, PathBuf},
};
use tempfile::NamedTempFile;

const QUERY: &str = "snippets.search";
const TITLE: &str = "snippets.title";
const BODY: &str = "snippets.content";
const RESULTS: &str = "snippets.results";
const MAX_SIZE: usize = 4 * 1024 * 1024;
const MAX_ROWS: usize = 1000;

#[derive(Clone, Debug, Default, PartialEq, Eq, Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
struct Snippet {
    title: String,
    body: String,
}

impl Snippet {
    fn matches(&self, query: &str) -> bool {
        query.is_empty()
            || self.title.to_lowercase().contains(query)
            || self.body.to_lowercase().contains(query)
    }

    fn label(&self) -> String {
        preview(
            if self.title.trim().is_empty() {
                &self.body
            } else {
                &self.title
            },
            12,
        )
    }
}

fn preview(s: &str, length: usize) -> String {
    let mut chars = s
        .trim()
        .chars()
        .map(|c| if c.is_control() { ' ' } else { c });
    let mut label: String = chars.by_ref().take(length).collect();
    if chars.next().is_some() {
        label.push('…');
    }
    label
}

fn read_file(path: &Path) -> Result<Option<Vec<u8>>, String> {
    let file = match File::open(path) {
        Ok(file) => file,
        Err(e) if e.kind() == ErrorKind::NotFound => return Ok(None),
        Err(_) => return Err("无法读取 snippets.json，请检查文件权限".into()),
    };
    let mut data = Vec::new();
    file.take(MAX_SIZE as u64 + 1)
        .read_to_end(&mut data)
        .map_err(|_| "读取 snippets.json 失败")?;
    if data.len() > MAX_SIZE {
        return Err("文本库已超出 4 MiB，未覆盖原文件".into());
    }
    Ok(Some(data))
}

#[derive(Default)]
struct Library {
    rows: Vec<Snippet>,
    snapshot: Option<Vec<u8>>,
    path: PathBuf,
}

impl Library {
    fn load(dir: &Path) -> Result<Self, String> {
        let path = dir.join("snippets.json");
        let snapshot = read_file(&path)?;
        let rows: Vec<Snippet> = match &snapshot {
            None => vec![],
            Some(bytes) => {
                serde_json::from_slice(bytes).map_err(|_| "snippets.json 格式异常，未覆盖原文件")?
            }
        };
        if rows.len() > MAX_ROWS {
            return Err("文本库已超出 1000 条，未覆盖原文件".into());
        }
        Ok(Self {
            rows,
            snapshot,
            path,
        })
    }

    // Commit to memory only after a successful flush and atomic rename. A failed
    // write leaves the draft intact and a failed deletion keeps the original row.
    fn replace(&mut self, rows: Vec<Snippet>) -> Result<(), String> {
        if rows.len() > MAX_ROWS {
            return Err("最多保存 1000 条文本".into());
        }
        let bytes = serde_json::to_vec_pretty(&rows).map_err(|_| "文本编码失败")?;
        if bytes.len() > MAX_SIZE {
            return Err("文本库不能超过 4 MiB".into());
        }
        let dir = self.path.parent().ok_or("数据目录无效")?;
        fs::create_dir_all(dir).map_err(|_| "无法创建数据目录")?;
        let mut tmp = NamedTempFile::new_in(dir).map_err(|_| "无法创建临时文件")?;
        tmp.write_all(&bytes)
            .and_then(|()| tmp.as_file().sync_all())
            .map_err(|_| "写入失败，请检查磁盘可用空间")?;
        if read_file(&self.path)? != self.snapshot {
            return Err("文件已被改动，请先复制草稿，取消编辑后重新打开".into());
        }
        tmp.persist(&self.path)
            .map_err(|_| "保存失败，请检查文件权限")?;
        self.snapshot = Some(bytes);
        self.rows = rows;
        Ok(())
    }
}

#[derive(Debug, Clone)]
pub enum Msg {
    Search(String),
    Select(Option<usize>),
    Title(String),
    FocusBody,
    Body(text_editor::Action),
    Save,
    Revert,
    AskDelete,
    ConfirmDelete,
    CancelDelete,
    Copy(Option<usize>),
    Group(usize),
    Symbol(&'static str, &'static str),
    Reload,
}

#[derive(Default)]
pub struct Panel {
    emoji: bool,
    query: String,
    group: usize,
    copied: Option<&'static str>,
    feedback: Option<Result<String, String>>,
    library: Library,
    load_error: Option<String>,
    index: Option<usize>,
    title: String,
    body: text_editor::Content,
    dirty: bool,
    deleting: bool,
}

fn to_top() -> Task<Msg> {
    operation::snap_to(RESULTS, scrollable::RelativeOffset::START)
}

fn shortcut(press: text_editor::KeyPress) -> Option<text_editor::Binding<Msg>> {
    use text_editor::{Binding, Status};
    if matches!(press.status, Status::Focused { .. })
        && press.modifiers.command()
        && !press.modifiers.alt()
        && press.key.to_latin(press.physical_key) == Some('s')
    {
        return Some(Binding::Custom(Msg::Save));
    }
    Binding::from_key_press(press)
}

impl Panel {
    pub fn open(&mut self, id: &str) -> Task<Msg> {
        self.open_in(id, &rtools_store::data_dir())
    }

    fn open_in(&mut self, id: &str, dir: &Path) -> Task<Msg> {
        self.emoji = id == "emoji";
        self.group = 0;
        self.copied = None;
        self.deleting = false;
        self.feedback = None;
        self.query.clear();
        // Hiding the launcher or opening another tool keeps an unsaved draft.
        if !self.emoji && !self.dirty {
            self.reload(dir);
        }
        let empty = self.library.rows.is_empty();
        operation::focus(if !self.emoji && (empty || self.dirty) {
            TITLE
        } else {
            QUERY
        })
    }

    fn reload(&mut self, dir: &Path) {
        match Library::load(dir) {
            Ok(library) => {
                self.load_error = None;
                self.library = library;
                self.select((!self.library.rows.is_empty()).then_some(0));
            }
            Err(error) => self.load_error = Some(error),
        }
    }

    fn select(&mut self, index: Option<usize>) {
        let current = index.and_then(|i| self.library.rows.get(i));
        self.index = index.filter(|_| current.is_some());
        self.title = current.map(|s| s.title.clone()).unwrap_or_default();
        self.body = text_editor::Content::with_text(current.map_or("", |s| s.body.as_str()));
        self.dirty = false;
        self.deleting = false;
    }

    fn refresh_dirty(&mut self) {
        let original = self.index.and_then(|i| self.library.rows.get(i));
        self.dirty = self.title != original.map_or("", |row| row.title.as_str())
            || self.body.text() != original.map_or("", |row| row.body.as_str());
    }

    fn save(&mut self) -> Result<String, String> {
        let draft = Snippet {
            title: self.title.trim().to_owned(),
            body: self.body.text(),
        };
        if draft.body.trim().is_empty() {
            return Err("请先填写正文".into());
        }
        let mut rows = self.library.rows.clone();
        let index = match self.index {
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
        self.query.clear();
        self.select(Some(index));
        Ok("已保存".into())
    }

    fn delete(&mut self) -> Result<String, String> {
        let i = self
            .index
            .filter(|&i| i < self.library.rows.len())
            .ok_or("文本已失效")?;
        let mut rows = self.library.rows.clone();
        rows.remove(i);
        self.library.replace(rows)?;
        self.select(
            self.library
                .rows
                .len()
                .checked_sub(1)
                .map(|last| i.min(last)),
        );
        Ok("已删除".into())
    }

    pub fn update(&mut self, msg: Msg) -> Task<Msg> {
        self.feedback = None;
        if self.load_error.is_some() && !self.emoji {
            if matches!(msg, Msg::Reload) {
                self.reload(&rtools_store::data_dir());
            }
            return Task::none();
        }
        if !matches!(msg, Msg::ConfirmDelete) {
            self.deleting = false;
        }
        match msg {
            Msg::Search(s) => {
                self.query = s;
                self.copied = None;
                if self.emoji {
                    self.group = 0;
                }
                return to_top();
            }
            Msg::Select(index) => {
                if self.dirty {
                    self.feedback = Some(Err("请先保存或取消当前编辑".into()));
                } else {
                    self.select(index);
                    return operation::focus(if index.is_some() { BODY } else { TITLE });
                }
            }
            Msg::Title(s) => {
                self.title = s;
                self.refresh_dirty();
            }
            Msg::FocusBody => return operation::focus(BODY),
            Msg::Body(action) => {
                let edited = action.is_edit();
                self.body.perform(action);
                if edited {
                    self.refresh_dirty();
                }
            }
            Msg::Save if self.dirty => {
                let result = self.save();
                let saved = result.is_ok();
                self.feedback = Some(result);
                if saved {
                    return to_top();
                }
            }
            Msg::Revert => self.select(self.index),
            Msg::AskDelete if !self.dirty && self.index.is_some() => self.deleting = true,
            Msg::ConfirmDelete if self.deleting && !self.dirty => {
                self.deleting = false;
                self.feedback = Some(self.delete());
            }
            Msg::Copy(index) => {
                let body = match index {
                    Some(i) => self
                        .library
                        .rows
                        .get(i)
                        .map(|s| s.body.clone())
                        .unwrap_or_default(),
                    None => self.body.text(),
                };
                if !body.is_empty() {
                    self.feedback =
                        Some(rtools_clipboard::copy_text(&body).map(|()| "已复制正文".into()));
                }
            }
            Msg::Group(index) => {
                self.group = index;
                self.copied = None;
                self.query.clear();
                return to_top();
            }
            Msg::Symbol(symbol, name) => {
                let result = rtools_clipboard::copy_text(symbol);
                self.copied = result.is_ok().then_some(symbol);
                self.feedback = Some(result.map(|()| format!("已复制  ·  {name}")));
            }
            _ => {}
        }
        Task::none()
    }
}

#[cfg(test)]
mod tests;
