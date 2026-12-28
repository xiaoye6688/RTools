//! 本地剪贴板历史。监听状态由主程序控制，打开面板不会自行开始记录。
use crate::style::{self, BOLD, action, card, glyph, line, pill, secondary, selectable};
use iced::{
    Center, Element, Fill, Task,
    widget::{button, column, container, operation, row, scrollable, space, text, text_input},
};
use rtools_clipboard::{Entry, History, Kind};

const SEARCH: &str = "clipboard-search";
const LIST: &str = "clipboard-results";
#[cfg(windows)]
const STORAGE: &str = "历史使用当前 Windows 账户加密保存在本机。";
#[cfg(not(windows))]
const STORAGE: &str = "历史仅保存在内存中，关闭记录或退出后清除。";

#[derive(Clone, Copy, Debug, Default, Eq, PartialEq)]
pub enum Filter {
    #[default]
    All,
    Pinned,
    Type(Kind),
}

impl Filter {
    fn accepts(self, entry: &Entry) -> bool {
        match self {
            Self::All => true,
            Self::Pinned => entry.pinned,
            Self::Type(kind) => entry.kind() == kind,
        }
    }
}

#[derive(Clone, Debug)]
pub enum Msg {
    Enable,
    Search(String),
    Filter(Filter),
    Copy(u64),
    Pin(u64),
    Remove(u64),
    AskClear,
    Cancel,
    ConfirmClear,
}

#[derive(Default)]
pub struct Panel {
    query: String,
    filter: Filter,
    confirming: bool,
    feedback: Option<String>,
}

impl Panel {
    pub fn open(&mut self) -> Task<Msg> {
        *self = Self::default();
        focus_start()
    }

    pub fn update(&mut self, msg: Msg, history: Option<&mut History>) -> Task<Msg> {
        let Some(history) = history else {
            return Task::none();
        };
        self.feedback = None;
        match msg {
            Msg::Enable => return self.open(),
            Msg::Search(query) => {
                self.query = query;
                return operation::snap_to(LIST, scrollable::RelativeOffset::START);
            }
            Msg::Filter(filter) => {
                self.filter = filter;
                return focus_start();
            }
            Msg::Copy(id) => {
                self.feedback = Some(match history.copy(id) {
                    Ok(()) => "已复制到系统剪贴板".into(),
                    Err(error) => error,
                });
            }
            Msg::Pin(id) => {
                if history.toggle_pin(id) {
                    return focus_start();
                }
            }
            Msg::Remove(id) => {
                if history.remove(id) {
                    self.feedback = Some("已移除这条记录".into());
                }
            }
            Msg::AskClear => self.confirming = true,
            Msg::Cancel => {
                self.confirming = false;
                return operation::focus(SEARCH);
            }
            Msg::ConfirmClear if self.confirming => {
                history.clear();
                *self = Self::default();
                self.feedback = Some("已清空本地历史，系统剪贴板内容未变".into());
                return focus_start();
            }
            Msg::ConfirmClear => {}
        }
        Task::none()
    }

    pub fn view<'a>(&'a self, history: Option<&'a History>) -> Element<'a, Msg> {
        let Some(history) = history else {
            return container(
                column![
                text("记录之后复制的内容").font(BOLD).size(19),
                text("开启后可以搜索、固定和重新复制文本、图片及本地文件路径。").size(14),
                text(STORAGE).size(13).style(secondary),
                text("会跳过带有隐私标记的内容，但无法识别所有密码和敏感信息。可在设置中关闭记录。")
                    .size(13).style(secondary),
                action("开启剪贴板历史", Msg::Enable)
            ]
                .spacing(14)
                .max_width(454),
            )
            .center_x(Fill)
            .center_y(Fill)
            .into();
        };
        if self.confirming {
            return container(
                column![
                    text("清空所有剪贴板历史？").font(BOLD).size(19),
                    text("所有记录都会移除，包括已固定的内容。此操作无法撤销。").size(14),
                    text("系统剪贴板和原始文件不会受到影响。")
                        .size(13)
                        .style(secondary),
                    row![
                        pill("取消", Msg::Cancel),
                        action("确认清空", Msg::ConfirmClear)
                    ]
                    .align_y(Center)
                    .spacing(8),
                ]
                .spacing(14),
            )
            .center_x(Fill)
            .center_y(Fill)
            .into();
        }

        let entries: Vec<_> = history
            .entries()
            .iter()
            .filter(|entry| self.filter.accepts(entry) && entry.matches(&self.query))
            .collect();
        let mut search = text_input("搜索文本、文件名或路径", &self.query)
            .id(SEARCH)
            .size(15)
            .style(style::search)
            .padding([6, 8])
            .width(Fill)
            .on_input(Msg::Search);
        if let Some(first) = entries.first() {
            search = search.on_submit(Msg::Copy(first.id));
        }
        let mut toolbar = row![glyph("search", 18), search].spacing(4).align_y(Center);
        if !self.query.is_empty() {
            toolbar = toolbar.push(pill("重置", Msg::Search(String::new())));
        }
        if !history.entries().is_empty() || history.last_error().is_some() {
            toolbar = toolbar.push(pill("清空历史", Msg::AskClear));
        }

        let mut filters = row![].spacing(3).align_y(Center);
        for (label, value) in [
            ("全部", Filter::All),
            ("已固定", Filter::Pinned),
            ("文本", Filter::Type(Kind::Text)),
            ("图片", Filter::Type(Kind::Image)),
            ("文件", Filter::Type(Kind::Files)),
        ] {
            filters = filters.push(
                button(text(label).size(13))
                    .style(selectable(self.filter == value))
                    .padding([5, 11])
                    .on_press(Msg::Filter(value)),
            );
        }
        filters = filters.push(space().width(Fill)).push(
            text(format!("{} 条", entries.len()))
                .size(12)
                .style(secondary),
        );

        let body: Element<'a, Msg> = if entries.is_empty() {
            let hint = if history.entries().is_empty() {
                "开启后新复制的内容会显示在这里"
            } else if self.filter == Filter::Pinned && self.query.trim().is_empty() {
                "点击记录右侧的「固定」，即可在这里找到它"
            } else {
                "没有匹配的记录，试试其他关键词或类型"
            };
            container(text(hint).size(14).style(secondary))
                .center_x(Fill)
                .center_y(Fill)
                .into()
        } else {
            let list = column(entries.into_iter().map(entry_row))
                .spacing(2)
                .padding([0, 10]);
            scrollable(list).id(LIST).height(Fill).width(Fill).into()
        };

        let status = history
            .last_error()
            .or(self.feedback.as_deref())
            .unwrap_or("点击记录可复制，按 Enter 复制第一条结果");
        column![
            container(toolbar).width(Fill).padding([4, 10]).style(card),
            filters,
            body,
            line(),
            text(status).size(12).style(secondary),
        ]
        .spacing(8)
        .padding([10, 16])
        .height(Fill)
        .width(Fill)
        .into()
    }
}

fn focus_start() -> Task<Msg> {
    Task::batch([
        operation::focus(SEARCH),
        operation::snap_to(LIST, scrollable::RelativeOffset::START),
    ])
}

fn entry_row(entry: &Entry) -> Element<'_, Msg> {
    let kind = match entry.kind() {
        Kind::Text => "文本",
        Kind::Files => "文件",
        Kind::Image => "图片",
    };
    let label: Element<'_, Msg> = if let Some((w, h, pixels)) = entry.thumbnail() {
        let handle = iced::widget::image::Handle::from_rgba(w, h, pixels.to_vec());
        iced::widget::image(handle).width(38).height(24).into()
    } else {
        container(text(kind).size(11).style(secondary))
            .style(card)
            .padding([3, 7])
            .into()
    };
    let caption = container(
        text(entry.text.as_str())
            .size(14)
            .wrapping(text::Wrapping::None)
            .width(Fill),
    )
    .clip(true)
    .width(Fill);
    let content = row![label, caption, text("复制").size(12).style(secondary)]
        .align_y(Center)
        .spacing(10);
    let copy = button(content)
        .width(Fill)
        .padding([7, 9])
        .on_press(Msg::Copy(entry.id))
        .style(selectable(false));
    let pin = button(
        text(if entry.pinned {
            "取消固定"
        } else {
            "固定"
        })
        .size(12),
    )
    .style(selectable(entry.pinned))
    .padding([6, 9])
    .on_press(Msg::Pin(entry.id));
    row![copy, pin, pill("移除", Msg::Remove(entry.id))]
        .spacing(3)
        .align_y(Center)
        .into()
}
