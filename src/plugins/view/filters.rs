//! 两个插件来源共用搜索框。RTools 支持分类与推荐，兼容市场保留预检筛选。

use super::{Feed, Msg, Panel, Source, accent, short};
use crate::{
    plugins::SEARCH,
    style::{self, BOLD, card, glyph, secondary, selectable},
};
use iced::{
    Center, Element, Theme,
    widget::{button, checkbox, container, pick_list, row, space, text, text_input},
};
use std::{collections::BTreeSet, fmt};

impl Panel {
    pub(super) fn browser_toolbar(&self, market: bool) -> Element<'_, Msg> {
        let placeholder = if market {
            "搜索名称、作者或描述"
        } else {
            "搜索本地插件"
        };
        let search = container(
            row![
                glyph("search", 15),
                text_input(placeholder, &self.filter)
                    .id(SEARCH)
                    .on_input(Msg::Filter)
                    .style(style::search)
                    .size(13)
                    .padding([6, 0]),
            ]
            .spacing(7)
            .align_y(Center),
        )
        .padding([1, 9])
        .width(214)
        .style(card);
        let heading: Element<'_, Msg> = if market {
            let source = |label: &'static str, src| {
                let active = self.source == src;
                button(
                    text(label)
                        .size(14)
                        .font(if active { BOLD } else { style::FONT }),
                )
                .padding([7, 12])
                .style(move |theme, status| {
                    let mut base = selectable(false)(theme, status);
                    if active {
                        base.background = Some(
                            iced::Color {
                                a: 0.12,
                                ..style::ACCENT
                            }
                            .into(),
                        );
                        base.text_color = accent(theme);
                    }
                    base
                })
                .on_press_maybe((!active && !self.busy()).then_some(Msg::Source(src)))
            };
            row![
                source("RTools 市场", Source::RTools),
                source("ZTools 兼容", Source::ZTools)
            ]
            .spacing(5)
            .into()
        } else {
            text(format!("已安装 {} 个插件", self.local.len()))
                .size(14)
                .font(BOLD)
                .into()
        };
        let loading = if market {
            self.listing
        } else {
            self.refreshing
        };
        row![
            heading,
            space::horizontal(),
            search,
            button(text(if loading { "刷新中…" } else { "刷新" }).size(13))
                .style(style::soft)
                .padding([7, 10])
                .on_press_maybe((!self.busy()).then_some(Msg::Refresh)),
        ]
        .spacing(6)
        .align_y(Center)
        .into()
    }

    pub(super) fn market_filters(&self) -> Element<'_, Msg> {
        let compatible = checkbox(self.compatible)
            .label("仅看通过预检")
            .size(15)
            .text_size(12)
            .on_toggle(|_| Msg::Compatible);
        if self.source == Source::ZTools {
            return row![
                text("兼容部分 ZTools V2 声明式插件")
                    .size(13)
                    .style(secondary),
                space::horizontal(),
                compatible,
            ]
            .align_y(Center)
            .padding([5, 0])
            .into();
        }
        let tab = |label: &'static str, feed| {
            let active = self.feed == feed;
            button(text(label).size(13))
                .padding([6, 10])
                .style(selectable(active))
                .on_press_maybe((!active).then_some(Msg::Feed(feed)))
        };
        row![
            tab("全部", Feed::All),
            tab("推荐", Feed::Featured),
            tab("最新", Feed::Latest),
            tab("可更新", Feed::Updates),
            space::horizontal(),
            self.categories(),
            space::horizontal().width(6),
            compatible,
        ]
        .align_y(Center)
        .spacing(5)
        .into()
    }

    fn categories(&self) -> Element<'_, Msg> {
        let values = self
            .market
            .iter()
            .flatten()
            .filter(|item| item.source == self.source)
            .map(|item| item.category.as_str())
            .filter(|name| !name.is_empty())
            .collect::<BTreeSet<_>>();
        let options = std::iter::once(Category(""))
            .chain(values.into_iter().map(Category))
            .collect::<Vec<_>>();
        pick_list(options, Some(Category(&self.category)), |choice| {
            Msg::Category(choice.0.to_owned())
        })
        .width(142)
        .padding([6, 9])
        .text_size(13)
        .style(|theme: &Theme, status| {
            let p = style::palette(theme);
            let border = match status {
                pick_list::Status::Active => p.border,
                pick_list::Status::Hovered => p.muted,
                pick_list::Status::Opened { .. } => style::ACCENT,
            };
            pick_list::Style {
                text_color: p.fg,
                placeholder_color: p.muted,
                handle_color: p.subtle,
                background: p.field.into(),
                border: style::border(border, 8.),
            }
        })
        .into()
    }
}

#[derive(Clone, Copy, PartialEq)]
struct Category<'a>(&'a str);

impl fmt::Display for Category<'_> {
    fn fmt(&self, formatter: &mut fmt::Formatter<'_>) -> fmt::Result {
        if self.0.is_empty() {
            formatter.write_str("全部分类")
        } else {
            formatter.write_str(&short(self.0, 14))
        }
    }
}
