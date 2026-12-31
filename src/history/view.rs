use super::{Filter, LIST, Msg, PREVIEW, Panel, SEARCH, Selection};
use crate::style::{self, BOLD, action, card, glyph, line, pill, scroll, secondary, selectable};
use iced::{
    Center, Element, Fill,
    widget::{button, column, container, row, space, text, text_input},
};
use rtools_clipboard::{Entry, History, Kind};
use rtools_i18n::{tr, trf};

#[cfg(windows)]
const STORAGE: &str = "历史使用当前 Windows 账户加密保存在本机。";
#[cfg(not(windows))]
const STORAGE: &str = "历史仅保存在内存中，关闭记录或退出后清除。";

impl Panel {
    pub fn view<'a>(&'a self, history: Option<&'a History>) -> Element<'a, Msg> {
        let Some(history) = history else {
            return container(
                column![
                    text(tr("记录之后复制的内容")).font(BOLD).size(19),
                    text(tr("开启后可以搜索、固定和重新复制文本、图片及本地文件路径。")).size(14),
                    text(tr(STORAGE)).size(13).style(secondary),
                    text(tr("会跳过带有隐私标记的内容，但无法识别所有密码和敏感信息。可在设置中关闭记录。"))
                        .size(13)
                        .style(secondary),
                    action(tr("开启剪贴板历史"), Msg::Enable)
                ]
                .spacing(14)
                .max_width(454),
            )
            .center_x(Fill)
            .center_y(Fill)
            .into();
        };
        if self.selection == Selection::Clear {
            return container(
                column![
                    text(tr("清空所有剪贴板历史？")).font(BOLD).size(19),
                    text(tr("所有记录都会移除，包括已固定的内容。此操作无法撤销。")).size(14),
                    text(tr("系统剪贴板和原始文件不会受到影响。"))
                        .size(13)
                        .style(secondary),
                    row![
                        pill(tr("取消"), Msg::Cancel),
                        action(tr("确认清空"), Msg::ConfirmClear)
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
        let mut search = text_input(tr("搜索文本、文件名或路径"), &self.query)
            .id(SEARCH)
            .size(15)
            .style(style::search)
            .padding([6, 8])
            .width(Fill)
            .on_input(Msg::Search);
        // 预览期间即使新增记录改变了第一项，回车也只能复制正在查看的内容。
        match self.selection {
            Selection::Preview(_) => search = search.on_submit_maybe(self.preview_copy(history)),
            Selection::None if !entries.is_empty() => {
                search = search.on_submit(Msg::Copy(entries[0].id))
            }
            _ => {}
        }
        let mut toolbar = row![glyph("search", 18), search]
            .push((!self.query.is_empty()).then(|| {
                button(glyph("close", 15))
                    .style(style::soft)
                    .padding(5)
                    .on_press(Msg::ClearSearch)
            }))
            .spacing(4)
            .align_y(Center);
        if !history.entries().is_empty() || history.last_error().is_some() {
            toolbar = toolbar.push(pill(tr("清空历史"), Msg::AskClear));
        }

        let preview = match self.selection {
            Selection::Preview(id) => entries.iter().find(|e| e.id == id).map(|e| detail(e)),
            _ => None,
        };
        let filters = self.filters(entries.len());
        let body: Element<'a, Msg> = if entries.is_empty() {
            let hint = if history.entries().is_empty() {
                tr("开启后新复制的内容会显示在这里")
            } else if self.filter == Filter::Pinned && self.query.trim().is_empty() {
                tr("点击记录右侧的「固定」，即可在这里找到它")
            } else {
                tr("没有匹配的记录，试试其他关键词或类型")
            };
            container(text(hint).size(14).style(secondary))
                .center_x(Fill)
                .center_y(Fill)
                .into()
        } else {
            let list = column(entries.into_iter().map(|e| entry_row(e, self.selection)))
                .spacing(2)
                .padding([0, 4]);
            scroll::named(LIST, list)
        };

        let status = history
            .last_error()
            .or(self.feedback.as_deref())
            .unwrap_or(tr("点击记录可复制，按 Enter 复制第一条结果"));
        column![
            container(toolbar).width(Fill).padding([4, 10]).style(card),
            filters,
            body,
        ]
        .push(preview)
        .push(line())
        .push(text(status).size(12).style(secondary))
        .spacing(8)
        .padding([10, 16])
        .height(Fill)
        .width(Fill)
        .into()
    }

    fn filters(&self, count: usize) -> Element<'static, Msg> {
        let mut filters = row![].spacing(3).align_y(Center);
        for (label, value) in [
            (tr("全部"), Filter::All),
            (tr("已固定"), Filter::Pinned),
            (tr("文本"), Filter::Type(Kind::Text)),
            (tr("图片"), Filter::Type(Kind::Image)),
            (tr("文件"), Filter::Type(Kind::Files)),
        ] {
            filters = filters.push(
                button(text(label).size(13))
                    .style(selectable(self.filter == value))
                    .padding([5, 11])
                    .on_press(Msg::Filter(value)),
            );
        }
        filters
            .push(space().width(Fill))
            .push(text(trf!("{} 条", count)).size(12).style(secondary))
            .into()
    }
}

fn entry_row(entry: &Entry, selection: Selection) -> Element<'_, Msg> {
    let viewing = selection == Selection::Preview(entry.id);
    let kind = match entry.kind() {
        Kind::Text => tr("文本"),
        Kind::Files => tr("文件"),
        Kind::Image => tr("图片"),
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
        text(entry.preview())
            .size(14)
            .wrapping(text::Wrapping::None)
            .width(Fill),
    )
    .clip(true)
    .width(Fill);
    let content = row![label, caption, text(tr("复制")).size(12).style(secondary)]
        .align_y(Center)
        .spacing(10);
    let copy = button(content)
        .width(Fill)
        .padding([7, 9])
        .on_press(Msg::Copy(entry.id))
        .style(selectable(viewing));
    if selection == Selection::Remove(entry.id) {
        return row![
            copy,
            pill(tr("确认移除"), Msg::ConfirmRemove(entry.id)),
            pill(tr("取消"), Msg::Cancel)
        ]
        .spacing(3)
        .align_y(Center)
        .into();
    }
    let pin = button(
        text(if entry.pinned {
            tr("取消固定")
        } else {
            tr("固定")
        })
        .size(12),
    )
    .style(selectable(entry.pinned))
    .padding([6, 9])
    .on_press(Msg::Pin(entry.id));
    row![copy]
        .push((entry.kind() != Kind::Image).then(|| {
            if viewing {
                pill(tr("收起"), Msg::Cancel)
            } else {
                pill(tr("预览"), Msg::Preview(entry.id))
            }
        }))
        .push(pin)
        .push(pill(tr("移除"), Msg::AskRemove(entry.id)))
        .spacing(3)
        .align_y(Center)
        .into()
}

// 只显示用户选中的记录，勿在绘制过程中复制整段大文本或解码图片。
fn detail(entry: &Entry) -> Element<'static, Msg> {
    let (body, truncated) = if let Some(paths) = entry.files() {
        bounded(paths.iter().flat_map(|path| {
            path.to_str()
                .unwrap_or(tr("无法显示路径"))
                .chars()
                .chain(['\n'])
        }))
    } else {
        bounded(entry.full_text().unwrap_or_default().chars())
    };
    let title = match (entry.kind(), truncated) {
        (_, true) => tr("预览前 4096 字符，复制时保留完整内容"),
        (Kind::Files, _) => tr("文件路径"),
        _ => tr("文本预览"),
    };
    let heading = row![text(title).size(12).style(secondary).width(Fill)]
        .push(
            entry
                .files()
                .map(|_| pill(tr("复制路径"), Msg::CopyPaths(entry.id))),
        )
        .push(pill(
            if entry.kind() == Kind::Files {
                tr("复制文件")
            } else {
                tr("复制全文")
            },
            Msg::Copy(entry.id),
        ))
        .push(pill(tr("收起"), Msg::Cancel))
        .align_y(Center);
    let content = text(body).size(13).wrapping(text::Wrapping::WordOrGlyph);
    container(column![heading, scroll::named(PREVIEW, content)].spacing(4))
        .height(132)
        .padding([6, 12])
        .style(card)
        .into()
}

fn bounded(mut chars: impl Iterator<Item = char>) -> (String, bool) {
    let body = chars.by_ref().take(4096).collect();
    (body, chars.next().is_some())
}

#[test]
fn preview_preserves_newlines_and_reports_truncation_at_character_boundaries() {
    assert_eq!(bounded("一\n二".chars()), ("一\n二".to_string(), false));
    let exact = "👋".repeat(4096);
    assert_eq!(bounded(exact.chars()), (exact.clone(), false));
    assert_eq!(bounded(exact.chars().chain(['尾'])), (exact, true));
}
