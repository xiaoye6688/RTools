use super::{Filter, LIST, Msg, Panel, SEARCH, Selection, cards};
use crate::style::{self, BOLD, action, card, glyph, palette, pill, scroll, secondary, selectable};
use iced::{
    Center, Element, Fill, Theme,
    widget::{
        button, column, container, opaque, responsive, row, stack, text, text_input, tooltip,
    },
};
use rtools_clipboard::{Entry, History, Kind};
use rtools_i18n::tr;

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
                    text(tr("开启后可搜索、收藏和复制文本、图片及文件。")).size(14),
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
            return clear_confirmation(history);
        }
        let results = Results::search(history, &self.query, self.filter);
        let mut body = stack![self.list(history, &results.entries)];
        // 列表保留在底层，关闭预览后回到相同的滚动位置。
        if let Selection::Preview(id) = self.selection {
            let entry = history.entries().iter().find(|e| e.id == id);
            body = body.push(opaque(self.detail(entry)));
        }
        let hint = match self.selection {
            Selection::Preview(_) => tr("Enter 复制当前记录 · Esc 返回列表"),
            Selection::Remove(_) => tr("系统剪贴板和原始文件不会受到影响。"),
            _ => tr("点击记录预览 · Enter 复制第一条结果"),
        };
        let status = history
            .last_error()
            .or(self.feedback.as_deref())
            .unwrap_or(hint);
        column![
            self.toolbar(history, &results.entries),
            filters(self.filter, results.counts),
            container(body)
                .width(Fill)
                .height(Fill)
                .padding(9)
                .style(well),
            text(status).size(12).style(secondary),
        ]
        .spacing(6)
        .height(Fill)
        .width(Fill)
        .into()
    }

    fn list<'a>(&self, history: &History, entries: &[&'a Entry]) -> Element<'a, Msg> {
        if entries.is_empty() {
            let hint = if history.entries().is_empty() {
                tr("开启后新复制的内容会显示在这里")
            } else if self.filter == Filter::Pinned && self.query.trim().is_empty() {
                tr("点击记录右侧的星标，即可在这里找到它")
            } else {
                tr("没有匹配的记录，试试其他关键词或类型")
            };
            return container(text(hint).size(14).style(secondary))
                .center(Fill)
                .into();
        }
        let now = chrono::Local::now();
        let list = column(entries.iter().map(|e| {
            let thumbnail = self.thumbnails.as_ref().and_then(|map| map.get(&e.id));
            cards::item(e, self.selection, now, thumbnail.cloned())
        }))
        .spacing(7);
        scroll::named(LIST, list)
    }

    fn toolbar(&self, history: &History, entries: &[&Entry]) -> Element<'_, Msg> {
        let search = text_input(tr("搜索文本、文件名或路径"), &self.query)
            .id(SEARCH)
            .size(15)
            .style(style::search)
            .padding([6, 6])
            .width(Fill)
            .on_input(Msg::Search)
            .on_submit_maybe(self.submit(history, entries));
        let trailing = if self.query.is_empty() {
            style::key(if cfg!(target_os = "macos") {
                "⌘ F"
            } else {
                "Ctrl F"
            })
        } else {
            cards::control(glyph("close", 15), tr("清空搜索"), Msg::ClearSearch)
        };
        let field = container(row![glyph("search", 17), search, trailing].align_y(Center))
            .width(Fill)
            .padding([2, 9])
            .style(card);
        row![field]
            .push(
                (!history.entries().is_empty() || history.last_error().is_some())
                    .then(|| cards::control(glyph("forget", 18), tr("清空历史"), Msg::AskClear)),
            )
            .align_y(Center)
            .spacing(7)
            .into()
    }

    fn submit(&self, history: &History, entries: &[&Entry]) -> Option<Msg> {
        match self.selection {
            Selection::Preview(_) => self.preview_copy(history),
            Selection::None => entries.first().map(|e| Msg::Copy(e.id)),
            Selection::Remove(_) | Selection::Clear => None,
        }
    }
}

const TABS: [Filter; 5] = [
    Filter::All,
    Filter::Type(Kind::Text),
    Filter::Type(Kind::Image),
    Filter::Type(Kind::Files),
    Filter::Pinned,
];

struct Results<'a> {
    entries: Vec<&'a Entry>,
    counts: [usize; TABS.len()],
}

impl<'a> Results<'a> {
    fn search(history: &'a History, query: &str, filter: Filter) -> Self {
        // 搜索只扫描一次正文；各分类数量都以当前关键词为准。
        let mut counts = [0; TABS.len()];
        let mut entries = Vec::new();
        for entry in history.entries().iter().filter(|e| e.matches(query)) {
            for (i, tab) in TABS.iter().enumerate() {
                counts[i] += usize::from(tab.accepts(entry));
            }
            if filter.accepts(entry) {
                entries.push(entry);
            }
        }
        Self { entries, counts }
    }
}

fn filters(active: Filter, counts: [usize; TABS.len()]) -> Element<'static, Msg> {
    container(responsive(move |size| {
        let labels = [tr("全部"), tr("文本"), tr("图像"), tr("文件"), tr("收藏")];
        let mut tabs = row![].spacing(3).align_y(Center);
        for (i, tab) in TABS.into_iter().enumerate() {
            let selected = active == tab;
            let label = labels[i];
            let show_label = size.width >= 610.;
            let title = show_label.then(|| {
                text(label)
                    .size(13)
                    .font(if selected { BOLD } else { style::FONT })
            });
            let content = row![cards::tab_icon(tab)]
                .push(title)
                .push(badge(counts[i], selected))
                .spacing(5)
                .align_y(Center);
            let control = button(container(content).center_x(Fill))
                .style(selectable(selected))
                .padding([6, 1])
                .width(Fill)
                .on_press(Msg::Filter(tab));
            if !show_label {
                tabs = tabs.push(
                    container(
                        tooltip(control, text(label).size(12), tooltip::Position::Bottom)
                            .style(style::popup),
                    )
                    .width(Fill),
                );
            } else {
                tabs = tabs.push(control);
            }
        }
        tabs.into()
    }))
    .height(32)
    .width(Fill)
    .into()
}

fn badge(count: usize, active: bool) -> Element<'static, Msg> {
    container(text(count.to_string()).size(11).font(BOLD).center())
        .padding([2, 7])
        .style(move |theme: &Theme| {
            let p = palette(theme);
            let (bg, fg) = if active {
                (p.accent, p.on_accent)
            } else {
                (p.hover, p.muted)
            };
            container::Style::default()
                .background(bg)
                .color(fg)
                .border(iced::Border::default().rounded(10.))
        })
        .into()
}

fn well(theme: &Theme) -> container::Style {
    let p = palette(theme);
    container::Style::default()
        .background(p.field)
        .border(iced::Border::default().rounded(12.))
}

fn clear_confirmation(history: &History) -> Element<'static, Msg> {
    let keep = history.entries().iter().any(|entry| entry.pinned)
        && history.entries().iter().any(|entry| !entry.pinned);
    let controls = row![pill(tr("取消"), Msg::Cancel)]
        .push(keep.then(|| action(tr("仅清空未收藏"), Msg::ClearUnpinned)))
        .push(
            button(text(tr("清空全部")).size(13))
                .style(style::danger)
                .padding([7, 12])
                .on_press(Msg::ConfirmClear),
        )
        .align_y(Center)
        .spacing(8);
    container(
        column![
            text(tr("清空所有剪贴板历史？")).font(BOLD).size(19),
            text(tr("清空全部会同时删除收藏，此操作无法撤销。")).size(14),
            text(tr("系统剪贴板和原始文件不会受到影响。"))
                .size(13)
                .style(secondary),
            controls,
        ]
        .spacing(14)
        .max_width(460),
    )
    .center(Fill)
    .into()
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn badge_counts_apply_search_before_the_current_tab() {
        let history = History::sample();
        let all = Results::search(&history, "", Filter::Pinned);
        assert_eq!(all.counts, [6, 3, 1, 2, 2]);
        assert_eq!(all.entries.len(), 2);
        let urls = Results::search(&history, "HTTPS://", Filter::Pinned);
        assert_eq!(urls.counts, [1, 1, 0, 0, 0]);
        assert!(urls.entries.is_empty());
    }

    #[test]
    fn enter_targets_the_preview_and_never_falls_back_during_confirmation() {
        let mut history = History::sample();
        let mut panel = Panel::default();
        let _ = panel.update(Msg::Preview(2), Some(&mut history));
        let first = &history.entries()[0];
        assert!(matches!(
            panel.submit(&history, &[first]),
            Some(Msg::Copy(2))
        ));
        assert!(history.remove(2));
        assert!(panel.submit(&history, &[&history.entries()[0]]).is_none());
        let _ = panel.update(Msg::AskRemove(1), Some(&mut history));
        assert!(panel.submit(&history, &[&history.entries()[0]]).is_none());
    }
}
