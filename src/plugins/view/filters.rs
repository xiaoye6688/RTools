//! 市场和本地插件共用搜索框，市场支持分类、推荐和兼容性筛选。

use super::{Feed, Msg, Panel, short};
use crate::{
    plugins::SEARCH,
    style::{self, BOLD, card, glyph, selectable},
};
use iced::{
    Center, Element, Fill, Theme,
    widget::{button, checkbox, container, pick_list, row, space, text, text_input},
};
use rtools_i18n::{tr, trf};
use std::{collections::BTreeSet, fmt};

impl Panel {
    pub(super) fn browser_toolbar(&self, market: bool) -> Element<'_, Msg> {
        let placeholder = if market {
            tr("搜索名称、作者或描述")
        } else {
            tr("搜索插件或命令")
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
            .push(style::clear_search(
                &self.filter,
                Msg::Filter(String::new()),
            ))
            .spacing(7)
            .align_y(Center),
        )
        .padding([1, 9])
        .width(Fill)
        .style(card);
        let heading = if market {
            trf!("共 {} 个插件", self.market.as_ref().map_or(0, Vec::len))
        } else {
            trf!("已安装 {} 个插件", self.local.len())
        };
        let loading = if market {
            self.listing
        } else {
            self.refreshing
        };
        row![
            text(heading).size(14).font(BOLD),
            search,
            button(
                text(if loading {
                    tr("刷新中…")
                } else {
                    tr("刷新")
                })
                .size(13)
            )
            .style(style::soft)
            .padding([7, 10])
            .on_press_maybe((!self.busy()).then_some(Msg::Refresh)),
        ]
        .push((!market).then(|| {
            button(text(tr("导入指南")).size(13))
                .padding([7, 8])
                .style(style::selectable(true))
                .on_press_maybe((!self.previewing).then_some(Msg::ImportGuide))
        }))
        .push(self.import_button())
        .spacing(6)
        .align_y(Center)
        .into()
    }

    pub(super) fn market_filters(&self) -> Element<'_, Msg> {
        let compatible = checkbox(self.compatible)
            .label(tr("仅看通过预检"))
            .size(15)
            .text_size(12)
            .on_toggle(|_| Msg::Compatible);
        let tab = |label: &'static str, feed| {
            let active = self.feed == feed;
            button(text(label).size(13))
                .padding([6, 10])
                .style(selectable(active))
                .on_press_maybe((!active).then_some(Msg::Feed(feed)))
        };
        row![
            tab(tr("全部"), Feed::All),
            tab(tr("推荐"), Feed::Featured),
            tab(tr("最新"), Feed::Latest),
            tab(tr("可更新"), Feed::Updates),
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
                pick_list::Status::Opened { .. } => p.accent,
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
            formatter.write_str(tr("全部分类"))
        } else {
            formatter.write_str(&short(self.0, 14))
        }
    }
}
