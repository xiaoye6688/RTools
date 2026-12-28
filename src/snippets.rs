//! Reusable plain-text snippets and an offline, searchable emoji picker.
//! The local library is loaded only when opened. No clipboard polling is needed.
use crate::style::{self, BOLD, action, card, glyph, line, pill, secondary, selectable};
use iced::{
    Center, Color, Element, Fill, Font, Task,
    widget::{
        button, column, container, operation, row, scrollable, space, text, text_editor, text_input,
    },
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

    pub fn view(&self) -> Element<'_, Msg> {
        if self.emoji {
            return self.emoji_view();
        }
        if let Some(reason) = &self.load_error {
            return container(
                column![
                    text("无法载入常用文本").font(BOLD).size(17),
                    text(reason).size(13).style(secondary),
                    action("重新加载", Msg::Reload)
                ]
                .spacing(14)
                .align_x(Center),
            )
            .center(Fill)
            .into();
        }
        self.text_view()
    }

    fn search(&self, placeholder: &'static str, submit: Option<Msg>) -> Element<'_, Msg> {
        container(
            row![
                glyph("search", 15),
                text_input(placeholder, &self.query)
                    .id(QUERY)
                    .style(style::search)
                    .size(13)
                    .padding(0)
                    .on_input(Msg::Search)
                    .on_submit_maybe(submit),
            ]
            .spacing(7)
            .align_y(Center),
        )
        .padding([9, 10])
        .style(card)
        .into()
    }

    fn status<'a>(&'a self, fallback: &'a str) -> Element<'a, Msg> {
        match &self.feedback {
            Some(Err(e)) => text(e).size(12).color(style::ACCENT).into(),
            Some(Ok(msg)) => text(msg).size(12).font(BOLD).into(),
            None => text(fallback).size(12).style(secondary).into(),
        }
    }

    fn text_view(&self) -> Element<'_, Msg> {
        let query = self.query.trim().to_lowercase();
        let mut first = None;
        let mut list = column![].spacing(3).padding([0, 4]);
        for (i, s) in self
            .library
            .rows
            .iter()
            .enumerate()
            .filter(|(_, s)| s.matches(&query))
        {
            first.get_or_insert(i);
            list = list.push(
                row![
                    button(
                        column![
                            text(s.label()).size(13).font(BOLD),
                            text(preview(&s.body, 14)).size(12).style(secondary)
                        ]
                        .spacing(4)
                    )
                    .width(Fill)
                    .padding([9, 8])
                    .style(selectable(self.index == Some(i)))
                    .on_press(Msg::Select(Some(i))),
                    pill("复制", Msg::Copy(Some(i)))
                ]
                .align_y(Center)
                .spacing(2),
            );
        }
        if first.is_none() {
            let label = if self.library.rows.is_empty() {
                "在右侧添加第一条文本"
            } else {
                "没有匹配的文本"
            };
            list = list.push(
                container(text(label).size(12).style(secondary))
                    .center_x(Fill)
                    .padding(12),
            );
        }
        let sidebar = column![
            row![
                text(format!("文本库  {}", self.library.rows.len()))
                    .font(BOLD)
                    .size(14),
                space().width(Fill),
                button(
                    row![glyph("add", 15), text("新建").size(13)]
                        .align_y(Center)
                        .spacing(4)
                )
                .padding([5, 8])
                .style(style::soft)
                .on_press(Msg::Select(None))
            ]
            .align_y(Center),
            self.search("搜索标题或正文", first.map(|i| Msg::Copy(Some(i)))),
            scrollable(list).id(RESULTS).height(Fill),
        ]
        .spacing(9)
        .width(255);

        let controls: Element<Msg> = if self.deleting {
            row![
                text("确定删除这条文本？").size(13),
                space().width(Fill),
                pill("取消", Msg::CancelDelete),
                action("确认删除", Msg::ConfirmDelete)
            ]
            .spacing(5)
            .align_y(Center)
            .into()
        } else {
            row![
                text(if self.dirty {
                    "未保存"
                } else if self.index.is_some() {
                    "已保存"
                } else {
                    "新文本"
                })
                .style(secondary)
                .size(12),
                space().width(Fill)
            ]
            .push(self.dirty.then(|| pill("取消编辑", Msg::Revert)))
            .push((self.index.is_some() && !self.dirty).then(|| pill("删除", Msg::AskDelete)))
            .push(
                button(text("复制正文").size(13))
                    .padding([6, 10])
                    .style(style::soft)
                    .on_press_maybe((!self.body.is_empty()).then_some(Msg::Copy(None))),
            )
            .push(
                button(text("保存").size(13))
                    .padding([7, 14])
                    .style(style::primary)
                    .on_press_maybe(self.dirty.then_some(Msg::Save)),
            )
            .spacing(5)
            .align_y(Center)
            .into()
        };
        let editor = container(
            column![
                text_input("标题（可选）", &self.title)
                    .id(TITLE)
                    .font(BOLD)
                    .size(17)
                    .padding([4, 0])
                    .style(style::search)
                    .on_input(Msg::Title)
                    .on_submit(Msg::FocusBody),
                line(),
                text_editor(&self.body)
                    .id(BODY)
                    .height(Fill)
                    .padding(0)
                    .size(15)
                    .placeholder("输入常用回复、模板或多行文本…")
                    .line_height(text::LineHeight::Relative(1.55))
                    .wrapping(text::Wrapping::WordOrGlyph)
                    .key_binding(shortcut)
                    .on_action(Msg::Body)
                    .style(|theme, _| {
                        let colors = style::palette(theme);
                        text_editor::Style {
                            background: Color::TRANSPARENT.into(),
                            border: Default::default(),
                            placeholder: colors.muted,
                            value: colors.fg,
                            selection: Color {
                                a: 0.24,
                                ..style::ACCENT
                            },
                        }
                    }),
                line(),
                controls
            ]
            .spacing(11),
        )
        .padding(16)
        .width(Fill)
        .height(Fill)
        .style(card);
        column![
            row![sidebar, editor].spacing(13).height(Fill),
            self.status(if cfg!(target_os = "macos") {
                "搜索后回车复制首项  ·  正文中按 ⌘ S 保存  ·  本机明文存储，请勿存放密码"
            } else {
                "搜索后回车复制首项  ·  正文中按 Ctrl + S 保存  ·  本机明文存储，请勿存放密码"
            })
        ]
        .spacing(10)
        .height(Fill)
        .into()
    }

    fn emoji_view(&self) -> Element<'_, Msg> {
        let matches = find_symbols(self.group, &self.query);
        let mut tabs = row![].spacing(4).align_y(Center);
        for (index, name) in std::iter::once("全部")
            .chain(GROUPS.iter().map(|g| g.0))
            .enumerate()
        {
            tabs = tabs.push(
                button(text(name).size(13))
                    .padding([6, 10])
                    .style(selectable(self.group == index))
                    .on_press(Msg::Group(index)),
            );
        }
        let mut grid = column![].spacing(4);
        if matches.is_empty() {
            grid = grid.push(
                container(
                    text("未找到表情，试试“开心”或“点赞”")
                        .size(14)
                        .style(secondary),
                )
                .center_x(Fill)
                .padding(30),
            );
        }
        for chunk in matches.chunks(10) {
            let mut tiles = row![].spacing(4);
            for &(symbol, name) in chunk {
                tiles = tiles.push(
                    button(
                        container(
                            column![
                                text(symbol).font(emoji_font()).size(25),
                                text(name).size(11).style(secondary)
                            ]
                            .spacing(2)
                            .align_x(Center),
                        )
                        .center_x(Fill),
                    )
                    .width(67)
                    .height(60)
                    .padding([4, 2])
                    .style(selectable(self.copied == Some(symbol)))
                    .on_press(Msg::Symbol(symbol, name)),
                );
            }
            grid = grid.push(tiles);
        }
        let first = matches
            .first()
            .map(|&(symbol, name)| Msg::Symbol(symbol, name));
        column![
            self.search("搜索表情、中文名称或分类", first),
            tabs,
            scrollable(grid).height(Fill).id(RESULTS),
            line(),
            row![
                self.status("点击复制表情  ·  回车复制第一项"),
                space().width(Fill),
                text(format!("{} 个表情", matches.len()))
                    .size(12)
                    .style(secondary)
            ]
            .align_y(Center),
        ]
        .spacing(10)
        .height(Fill)
        .into()
    }
}

fn emoji_font() -> Font {
    if cfg!(windows) {
        Font::with_name("Segoe UI Emoji")
    } else if cfg!(target_os = "macos") {
        Font::with_name("Apple Color Emoji")
    } else {
        Font::with_name("Noto Color Emoji")
    }
}

type Symbol = (&'static str, &'static str);
type Group = (&'static str, &'static [&'static str]);

// One record is a full Unicode sequence, followed by its label and search aliases.
// Keep variation selectors and joined characters intact when copying.
fn find_symbols(group: usize, query: &str) -> Vec<Symbol> {
    let query = query.trim().to_lowercase();
    let mut found = vec![];
    for (i, &(name, entries)) in GROUPS.iter().enumerate() {
        if group != 0 && group != i + 1 {
            continue;
        }
        for entry in entries {
            if (entry.contains(&query) || name.contains(&query))
                && let Some((symbol, labels)) = entry.split_once(' ')
            {
                found.push((symbol, labels.split(' ').next().unwrap_or(labels)));
            }
        }
    }
    found
}

const GROUPS: &[Group] = &[
    (
        "笑脸",
        &[
            "😀 开心 微笑 happy",
            "😄 大笑 哈哈",
            "😁 露齿笑 开心",
            "😂 笑哭 lol",
            "🤣 狂笑 哈哈哈",
            "😊 害羞 微笑",
            "😃 笑脸 开心",
            "🙂 微笑 礼貌",
            "😉 眨眼",
            "🥰 喜欢 爱心",
            "😍 花痴 爱心",
            "😘 飞吻 亲亲",
            "😎 酷 墨镜",
            "😋 好吃 美味",
            "🥳 庆祝 生日",
            "🤔 思考 疑问",
            "🤗 拥抱 抱抱",
            "🤭 偷笑",
            "🤫 嘘 安静",
            "🥺 可怜 拜托",
            "😭 大哭 伤心",
            "😢 难过 哭",
            "🙃 倒脸 无语",
            "😅 尴尬 汗",
            "🙄 白眼",
            "😳 脸红",
            "😮 惊讶",
            "🤯 爆炸 震惊",
            "😡 生气 愤怒",
            "😱 惊恐",
            "🥱 哈欠 困",
            "😴 睡觉 晚安",
            "🤤 流口水",
            "😇 天使",
            "🤓 眼镜",
            "🥶 寒冷",
            "🥵 炎热",
            "😷 口罩 生病",
            "🤧 喷嚏 感冒",
            "🤡 小丑",
        ],
    ),
    (
        "手势",
        &[
            "👍 点赞 赞 同意 好 like",
            "👎 踩 反对",
            "👌 没问题 好 ok",
            "✌️ 胜利 耶",
            "🤝 握手 合作",
            "👏 鼓掌 欢迎",
            "🙏 感谢 谢谢 祈祷",
            "💪 加油 肌肉",
            "👋 挥手 再见 你好 hi",
            "🙌 举手 欢呼",
            "🤞 好运",
            "✊ 拳头 加油",
            "🤜 碰拳",
            "🤟 爱你",
            "✍️ 写字 签名",
            "👀 眼睛 关注",
            "👉 向右 右边",
            "👈 向左 左边",
            "👆 向上 上面",
            "👇 向下 下面",
        ],
    ),
    (
        "爱心",
        &[
            "❤️ 红心 爱心 love",
            "🧡 橙心 爱心",
            "💛 黄心 爱心",
            "💚 绿心 爱心",
            "💙 蓝心 爱心",
            "💜 紫心 爱心",
            "🖤 黑心 爱心",
            "🤍 白心 爱心",
            "🤎 棕心 爱心",
            "💔 心碎 伤心",
            "💕 两颗心 爱心",
            "💞 旋转心 爱心",
            "💓 心跳 爱心",
            "💗 心动 爱心",
            "💖 闪亮心 爱心",
            "💘 中箭 爱情",
            "💌 情书",
            "💐 鲜花 花束",
            "🌹 玫瑰 花",
            "💋 唇印 亲吻",
        ],
    ),
    (
        "自然",
        &[
            "🐱 猫咪 宠物 cat",
            "🐶 小狗 宠物 dog",
            "🐰 兔子",
            "🐼 熊猫",
            "🐻 小熊",
            "🦊 狐狸",
            "🐯 老虎",
            "🦁 狮子",
            "🐵 猴子",
            "🐷 小猪",
            "🐣 小鸡 孵化",
            "🐧 企鹅",
            "🐦 小鸟",
            "🐥 小鸡",
            "🐴 马",
            "🐮 奶牛",
            "🐝 蜜蜂",
            "🦋 蝴蝶",
            "🐬 海豚",
            "🐳 鲸鱼",
            "🌞 太阳 晴天",
            "🌙 月亮 晚安",
            "⭐ 星星 收藏",
            "🌈 彩虹",
            "⛅ 多云 天气",
            "☔ 下雨 雨伞",
            "❄️ 雪花 冬天",
            "⚡ 闪电",
            "🔥 火焰 热门",
            "🌊 海浪",
            "🌱 发芽 种子",
            "🌿 绿叶",
            "🍀 幸运 草",
            "🌵 仙人掌",
            "🌳 树木",
            "🍁 枫叶 秋天",
            "🌸 樱花",
            "🌻 向日葵",
            "🌷 郁金香",
            "🌎 地球 世界",
        ],
    ),
    (
        "美食",
        &[
            "🍎 苹果 水果",
            "🍊 橙子 水果",
            "🍋 柠檬 水果",
            "🍉 西瓜 水果",
            "🍌 香蕉 水果",
            "🍇 葡萄 水果",
            "🍓 草莓 水果",
            "🍒 樱桃 水果",
            "🍑 桃子 水果",
            "🥑 牛油果 水果",
            "🍕 披萨",
            "🍔 汉堡",
            "🍟 薯条",
            "🍗 鸡腿",
            "🍜 面条 拉面",
            "🍚 米饭",
            "🍣 寿司",
            "🥟 饺子",
            "🍞 面包",
            "🥚 鸡蛋",
            "🎂 生日蛋糕 庆祝",
            "🍰 蛋糕 甜点",
            "🍭 棒棒糖",
            "🍫 巧克力",
            "🍦 冰淇淋",
            "☕ 咖啡 coffee",
            "🍵 茶 饮料",
            "🧋 奶茶 饮料",
            "🍻 干杯 啤酒",
            "🥂 庆祝 干杯",
        ],
    ),
    (
        "活动",
        &[
            "🎉 庆祝 恭喜 礼花 祝贺",
            "🎊 彩带 庆祝",
            "🎁 礼物 生日",
            "🎈 气球",
            "🎆 烟花 新年",
            "🧧 红包 春节",
            "🎄 圣诞树 圣诞节",
            "🎃 南瓜 万圣节",
            "🏆 奖杯 冠军",
            "🥇 金牌 第一",
            "⚽ 足球 运动",
            "🏀 篮球 运动",
            "🎾 网球 运动",
            "🏸 羽毛球 运动",
            "🚴 骑车 运动",
            "🏃 跑步 运动",
            "🎮 游戏 手柄",
            "🎲 骰子",
            "🎯 目标",
            "🎨 绘画 艺术",
            "🎵 音符 音乐",
            "🎤 话筒 音乐",
            "🎸 吉他 音乐",
            "🎧 耳机 音乐",
            "🎬 电影",
            "🏠 家 房子",
            "🚗 汽车 出行",
            "🚄 高铁 火车",
            "✈️ 飞机 旅行",
            "🚀 火箭 发射 上线",
        ],
    ),
    (
        "物件",
        &[
            "💻 电脑 笔记本",
            "📱 手机 电话",
            "📷 相机 拍照",
            "🔋 电池 电量",
            "🖥️ 显示器 电脑",
            "⌨️ 键盘",
            "🖱️ 鼠标",
            "🛠️ 工具 维修",
            "⚙️ 设置 齿轮",
            "🐛 虫子 bug",
            "📁 文件夹 目录",
            "📂 打开目录 文件夹",
            "📄 文档 文件",
            "📚 书籍 学习",
            "📝 笔记 记录",
            "✏️ 铅笔 编辑",
            "📌 固定 图钉",
            "🔗 链接 网址",
            "📎 附件 回形针",
            "🗑️ 回收站 删除",
            "📅 日历 日期",
            "⏰ 闹钟 时间",
            "⌛ 沙漏 等待",
            "📞 电话",
            "📧 邮件 信封",
            "📢 通知 喇叭",
            "🔔 铃铛 提醒",
            "💡 灵感 灯泡",
            "🔍 搜索 查找",
            "🔒 锁定",
        ],
    ),
    (
        "符号",
        &[
            "✅ 完成 正确 对勾 通过 ok",
            "❌ 错误 叉号 失败",
            "⚠️ 警告 注意",
            "❗ 感叹号 重要",
            "❓ 问号 疑问",
            "⭕ 圆圈",
            "⛔ 禁止 停止",
            "💯 满分 完美",
            "✨ 闪亮 星星",
            "💬 消息 聊天",
            "🔴 红色 圆点",
            "🟠 橙色 圆点",
            "🟡 黄色 圆点",
            "🟢 绿色 圆点",
            "🔵 蓝色 圆点",
            "🟣 紫色 圆点",
            "⚫ 黑色 圆点",
            "⚪ 白色 圆点",
            "🔺 三角 向上",
            "🔻 三角 向下",
            "⬆️ 向上 箭头",
            "⬇️ 向下 箭头",
            "⬅️ 向左 箭头",
            "➡️ 向右 箭头",
            "🔄 刷新 循环",
            "▶️ 播放",
            "⏸️ 暂停",
            "⏹️ 停止",
            "➕ 加号 新增",
            "➖ 减号 减少",
        ],
    ),
];

#[cfg(test)]
mod tests {
    use super::*;
    use tempfile::tempdir;

    fn change(panel: &mut Panel, msg: Msg) {
        let _ = panel.update(msg);
    }

    fn type_body(panel: &mut Panel, value: &str) {
        change(
            panel,
            Msg::Body(text_editor::Action::Edit(text_editor::Edit::Paste(
                std::sync::Arc::new(value.to_owned()),
            ))),
        );
    }

    #[test]
    fn snippets_survive_edit_search_and_delete_only_on_confirmation() {
        let tmp = tempdir().unwrap();
        let mut panel = Panel::default();
        panel.reload(tmp.path());
        assert!(!tmp.path().join("snippets.json").exists());
        change(&mut panel, Msg::Title("给客户".into()));
        type_body(&mut panel, "第一行\n第二行 Rust");
        change(&mut panel, Msg::Save);
        let persisted = Library::load(tmp.path()).unwrap();
        assert_eq!(persisted.rows[0].body, "第一行\n第二行 Rust");
        assert!(persisted.rows[0].matches("rust"));
        assert!(persisted.rows[0].matches("客户"));
        assert!(!persisted.rows[0].matches("java"));
        change(&mut panel, Msg::Title("新标题".into()));
        change(&mut panel, Msg::Save);
        assert_eq!(Library::load(tmp.path()).unwrap().rows[0].title, "新标题");
        change(&mut panel, Msg::ConfirmDelete);
        change(&mut panel, Msg::AskDelete);
        change(&mut panel, Msg::CancelDelete);
        assert_eq!(Library::load(tmp.path()).unwrap().rows.len(), 1);
        change(&mut panel, Msg::AskDelete);
        change(&mut panel, Msg::ConfirmDelete);
        assert!(Library::load(tmp.path()).unwrap().rows.is_empty());
    }

    #[test]
    fn external_changes_and_broken_json_never_destroy_drafts_or_files() {
        let tmp = tempdir().unwrap();
        let mut panel = Panel::default();
        panel.reload(tmp.path());
        type_body(&mut panel, "未保存");
        change(&mut panel, Msg::Select(None));
        assert_eq!(panel.body.text(), "未保存");
        let file = tmp.path().join("snippets.json");
        fs::write(&file, b"{invalid").unwrap();
        change(&mut panel, Msg::Save);
        assert!(panel.feedback.as_ref().unwrap().is_err());
        assert!(panel.dirty);
        assert_eq!(panel.body.text(), "未保存");
        assert_eq!(fs::read(&file).unwrap(), b"{invalid");
        let mut second = Panel::default();
        second.reload(tmp.path());
        assert!(second.load_error.is_some());
        change(&mut second, Msg::Save);
        assert_eq!(fs::read(&file).unwrap(), b"{invalid");
    }

    #[test]
    fn switching_tools_keeps_the_draft_and_a_failed_delete_keeps_the_row() {
        let tmp = tempdir().unwrap();
        let mut panel = Panel::default();
        panel.reload(tmp.path());
        type_body(&mut panel, "正文草稿");
        let _ = panel.open_in("emoji", tmp.path());
        assert!(panel.dirty);
        assert_eq!(panel.body.text(), "正文草稿");
        let _ = panel.open_in("snippets", tmp.path());
        assert_eq!(panel.library.path, tmp.path().join("snippets.json"));
        change(&mut panel, Msg::Save);
        let file = tmp.path().join("snippets.json");
        fs::write(&file, b"[]").unwrap();
        change(&mut panel, Msg::AskDelete);
        change(&mut panel, Msg::ConfirmDelete);
        assert!(panel.feedback.as_ref().unwrap().is_err());
        assert_eq!(panel.library.rows[0].body, "正文草稿");
        assert_eq!(fs::read(file).unwrap(), b"[]");
    }

    #[test]
    fn oversized_data_leaves_previous_version_intact() {
        let tmp = tempdir().unwrap();
        let mut db = Library::load(tmp.path()).unwrap();
        db.replace(vec![Snippet {
            title: "".into(),
            body: "ok".into(),
        }])
        .unwrap();
        let prior = db.snapshot.clone();
        assert!(
            db.replace(vec![Snippet {
                title: "".into(),
                body: "a".repeat(MAX_SIZE)
            }])
            .is_err()
        );
        assert_eq!(read_file(&db.path).unwrap(), prior);
        assert_eq!(db.rows[0].body, "ok");
    }

    #[test]
    fn search_by_alias_category_and_whole_unicode_sequence() {
        let all = find_symbols(0, "");
        assert!(all.len() >= 200);
        assert_eq!(
            all.iter()
                .map(|p| p.0)
                .collect::<std::collections::HashSet<_>>()
                .len(),
            all.len()
        );
        assert_eq!(find_symbols(0, "点赞"), vec![("👍", "点赞")]);
        assert_eq!(find_symbols(0, "❤️"), vec![("❤️", "红心")]);
        assert!(find_symbols(0, "手势").contains(&("✌️", "胜利")));
        assert!(find_symbols(2, "咖啡").is_empty());
        assert_eq!(find_symbols(0, "COFFEE"), vec![("☕", "咖啡")]);
    }
}
