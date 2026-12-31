//! 文件模式只列出匹配操作。窗口向上弹出时，把首项放在紧靠指针的一侧。
use super::super::files::{Action, Page, Transfer};
use super::{
    Choice, Event, HEADER, Launcher, Msg, NOTICE, Panel, PanelDirection, Task, glyph, line, scroll,
    secondary, shorten, style, tool_item, wide_panel,
};
use iced::{
    Center, Element, Fill, Theme,
    keyboard::key::Named,
    widget::{
        Column, button, column, container, operation, row, scrollable::AbsoluteOffset, svg, text,
        tooltip,
    },
};
use rtools_i18n::{tr, trf};
use std::sync::atomic::Ordering;

const ROW: u32 = 35;
const MAX_ROWS: usize = 10;
const LIST: &str = "selection-commands";

// 窄面板需同时留出返回、搜索和关闭按钮。优先缩短文件主名，保留常见扩展名。
fn file_label(title: &str, name: &str, units: usize) -> String {
    let width = |s: &str| {
        s.chars()
            .map(|c| if c.is_ascii() { 1 } else { 2 })
            .sum::<usize>()
    };
    let prefix = format!("{title} · ");
    let room = units.saturating_sub(width(&prefix));
    if room < 5 {
        return title.to_owned();
    }
    if width(name) <= room {
        return format!("{prefix}{}", shorten(name, room));
    }
    let (stem, suffix) = name
        .rfind('.')
        .filter(|&i| i > 0 && width(&name[i..]) + 4 <= room)
        .map_or((name, ""), |i| name.split_at(i));
    let compact = shorten(stem, room - width(suffix) - 2);
    format!("{prefix}{compact}{}", shorten(suffix, room))
}

pub(super) fn transfer(job: &Transfer) -> Element<'_, Msg> {
    let label = job.result.as_deref().unwrap_or_else(|| {
        if job.cancel.load(Ordering::Acquire) {
            tr("正在取消…")
        } else {
            job.progress
        }
    });
    let action = if job.result.is_some() {
        "close"
    } else {
        "end-process"
    };
    let stop = super::icon(action, Msg::Super(Event::DismissTransfer(job.ticket)));
    let row = row![scroll::list(text(label).size(12).width(Fill)), stop].align_y(Center);
    container(row).padding([4, 10]).height(NOTICE).into()
}

impl Panel {
    pub(super) fn file_title(&self) -> String {
        let s = &self.session;
        match &s.file_page {
            Page::Hashing => tr("正在计算文件 Hash…").into(),
            Page::Hashes(_) => self.file_heading(tr("文件 Hash")),
            Page::Inspecting => tr("正在解析视频…").into(),
            Page::Online(info) => shorten(&info.title, 30),
            Page::Formats(Action::Video) => tr("视频格式转换").into(),
            Page::Formats(_) => tr("音频格式转换").into(),
            Page::List => self.file_heading(&trf!("已选 {} 项", s.files.len())),
        }
    }

    fn file_heading(&self, title: &str) -> String {
        let Some(path) = self.session.files.first() else {
            return title.to_owned();
        };
        let first = path
            .file_name()
            .unwrap_or(path.as_os_str())
            .to_string_lossy();
        file_label(title, &first, if wide_panel() { 31 } else { 25 })
    }

    fn file_note(&self) -> Option<String> {
        if let Some(note) = &self.session.notice {
            return Some(note.clone());
        }
        match &self.session.file_page {
            Page::Formats(_) => Some(tr("选择格式后在原目录生成新文件").to_owned()),
            Page::Hashes(_) => Some(tr("点击复制校验值，多选时附带文件名").to_owned()),
            Page::Online(info) => {
                let hint = tr("选择格式下载到「下载」目录");
                Some(match info.duration {
                    Some(seconds) => format!("{}:{:02}  ·  {hint}", seconds / 60, seconds % 60),
                    None => hint.into(),
                })
            }
            _ => None,
        }
    }

    fn file_row_height(&self) -> u32 {
        if matches!(self.session.file_page, Page::Hashes(_)) {
            84
        } else {
            ROW
        }
    }

    fn reverse_files(&self, count: usize) -> bool {
        self.direction == PanelDirection::Up && count <= MAX_ROWS
    }

    pub(super) fn file_height(&self, count: usize) -> u32 {
        HEADER
            + 3
            + 8
            + count.min(MAX_ROWS) as u32 * self.file_row_height()
            + u32::from(self.file_note().is_some()) * NOTICE
    }

    pub(in crate::launcher::super_panel) fn file_list_key(
        &mut self,
        len: usize,
        key: Named,
    ) -> Task<Msg> {
        if len == 0 {
            return Task::none();
        }
        let backwards = key == Named::ArrowLeft
            || (key == Named::ArrowUp && !self.reverse_files(len))
            || (key == Named::ArrowDown && self.reverse_files(len));
        let index = match (self.session.highlighted, backwards) {
            (None, false) => 0,
            (None, true) => len - 1,
            (Some(i), true) => (i + len - 1) % len,
            (Some(i), false) => (i + 1) % len,
        };
        self.session.highlighted = Some(index);
        if len <= MAX_ROWS {
            return Task::none();
        }
        let top = index.saturating_sub(MAX_ROWS / 2).min(len - MAX_ROWS);
        operation::scroll_to(
            LIST,
            AbsoluteOffset {
                x: 0.,
                y: (top as u32 * ROW) as f32,
            },
        )
    }
}

impl Launcher {
    pub(super) fn file_view<'a>(
        &'a self,
        mut body: Column<'a, Msg>,
        header: Element<'a, Msg>,
    ) -> Column<'a, Msg> {
        let actions = self.panel_choices();
        let count = actions.len();
        let mut rows = actions
            .into_iter()
            .enumerate()
            .map(|(i, c)| self.file_row(i, c))
            .collect::<Vec<_>>();
        if self.panel.reverse_files(count) {
            rows.reverse();
        }
        let rows = Column::with_children(rows).width(Fill);
        let list: Element<'_, Msg> = if count > MAX_ROWS {
            container(scroll::named(LIST, rows))
                .height(MAX_ROWS as u32 * ROW)
                .into()
        } else {
            rows.into()
        };
        let list = container(list).width(Fill).padding(4);
        if let Some(note) = self.panel.file_note() {
            body = body.push(
                container(scroll::list(
                    text(note).size(12).width(Fill).style(secondary),
                ))
                .height(NOTICE)
                .padding([4, 12]),
            );
        }
        if self.panel.direction == PanelDirection::Up {
            column![scroll::list(body.push(list)), line(), header]
        } else {
            column![header, line(), scroll::list(body.push(list))]
        }
    }

    fn file_row(&self, i: usize, choice: Choice) -> Element<'static, Msg> {
        let row_height = self.panel.file_row_height();
        let selected = self.panel.session.highlighted == Some(i);
        let visual = match &choice.event {
            Event::Tool(id) => self.icon(&tool_item(id), 21),
            Event::Plugin(item, _) => self.icon(item, 21),
            _ => glyph(choice.icon, 19)
                .style(|t: &Theme, _| svg::Style {
                    color: Some(style::palette(t).accent),
                })
                .into(),
        };
        let label = container(
            text(choice.label.clone())
                .size(14)
                .wrapping(text::Wrapping::None),
        )
        .width(Fill)
        .clip(true);
        let mut title = row![container(visual).center_x(23), label]
            .spacing(10)
            .align_y(Center);
        let hash = matches!(choice.event, Event::File(_, Action::Digest(_)));
        if !hash && !choice.hint.is_empty() {
            title = title.push(text(choice.hint.clone()).size(11).style(secondary));
        }
        if matches!(choice.event, Event::File(_, Action::Video | Action::Audio)) {
            title = title.push(glyph("next", 14));
        }
        let mut content = column![title].spacing(3);
        if hash {
            content = content.push(
                container(
                    text(choice.hint)
                        .size(11)
                        .font(iced::Font::MONOSPACE)
                        .wrapping(text::Wrapping::Glyph)
                        .style(secondary),
                )
                .height(44)
                .clip(true),
            );
        }
        let row = button(container(content).center_y(row_height).width(Fill))
            .width(Fill)
            .height(row_height)
            .style(style::selectable(selected))
            .on_press(Msg::Super(choice.event))
            .padding([0, 9]);
        if choice.label.chars().count() > if wide_panel() { 26 } else { 16 } {
            tooltip(
                row,
                container(text(choice.label).size(12)).max_width(240),
                tooltip::Position::Bottom,
            )
            .style(style::popup)
            .into()
        } else {
            row.into()
        }
    }
}

#[test]
fn compact_titles_keep_the_filename_extension() {
    let label = |name| file_label("文件 Hash", name, 25);
    assert_eq!(label("产品说明.pdf"), "文件 Hash · 产品说明.pdf");
    assert_eq!(label("产品说明第三版.pdf"), "文件 Hash · 产品说….pdf");
    assert_eq!(label("旅行\n片.mp4"), "文件 Hash · 旅行 片.mp4");
    assert!(label("a.long.long.tar.gz").ends_with("….gz"));
    assert!(label(".gitignore").ends_with(".gitignore"));
}
