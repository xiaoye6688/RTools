//! 目录索引始终指向未排序的数据。筛选和排序都不改变详情页、安装操作绑定的条目。

use super::{Feed, Listing, Msg, Panel, Source, State, entry, same_source};
use crate::{
    plugins::LIST,
    style::{self, glyph, line, pill, secondary},
};
use iced::{
    Center, Element, Fill,
    widget::{button, column, container, row, scrollable, space, text},
};

impl Panel {
    pub(super) fn browser(&self, market: bool) -> Element<'_, Msg> {
        let (count, body) = self.plugin_list(market);
        let (filters, footer) = if market {
            (self.market_filters(), self.market_footer(count))
        } else {
            (self.update_settings(), self.local_footer())
        };
        column![
            self.browser_toolbar(market),
            filters,
            line(),
            body,
            line(),
            footer
        ]
        .spacing(9)
        .height(Fill)
        .into()
    }

    fn market_footer(&self, count: usize) -> Element<'_, Msg> {
        let origin = if self.listing {
            "正在读取目录…"
        } else {
            self.source_name()
        };
        row![
            text(format!("{count} 个结果    ·    {origin}"))
                .size(12)
                .style(secondary),
            space::horizontal(),
            button(
                row![text("如何发布插件").size(13), glyph("open", 14)]
                    .spacing(6)
                    .align_y(Center)
            )
            .padding([6, 9])
            .style(style::soft)
            .on_press(Msg::Publish),
        ]
        .align_y(Center)
        .into()
    }

    fn plugin_list(&self, market: bool) -> (usize, Element<'_, Msg>) {
        let keyword = self.filter.trim().to_lowercase();
        let mut list = column![].spacing(3);
        // 搜索整个目录，只为当前批次创建控件。
        let count = if market {
            let items = self.market_results(&keyword);
            let count = items.len();
            for (index, item) in items.into_iter().take(self.shown) {
                list = list.push(self.market_entry(index, item));
            }
            count
        } else {
            let mut count = 0;
            for p in &self.local {
                if matches_query(&keyword, &[&p.item.name, &p.item.target, &p.description]) {
                    count += 1;
                    if count <= self.shown {
                        list = list.push(self.local_entry(p));
                    }
                }
            }
            count
        };
        if count > self.shown {
            list = list.push(
                container(pill("加载更多", Msg::More))
                    .center_x(Fill)
                    .padding(8),
            );
        }
        let body: Element<'_, Msg> = if count == 0 {
            self.empty(market)
        } else {
            scrollable(list.padding([0, 9]))
                .id(LIST)
                .height(Fill)
                .width(Fill)
                .into()
        };
        (count, body)
    }

    fn market_results(&self, query: &str) -> Vec<(usize, &Listing)> {
        let mut items: Vec<_> = self
            .market
            .iter()
            .flatten()
            .enumerate()
            .filter(|(_, item)| {
                item.source == self.source
                    && (!self.compatible || item.compatibility().is_ok())
                    && (self.category.is_empty() || self.category == item.category)
                    && matches_query(
                        query,
                        &[
                            &item.name,
                            &item.id,
                            &item.author,
                            &item.description,
                            &item.category,
                        ],
                    )
                    && match self.feed {
                        Feed::All | Feed::Latest => true,
                        Feed::Featured => item.featured,
                        Feed::Updates => self.update_available(item),
                    }
            })
            .collect();
        // 已核准目录按上架时间倒序。仅在“全部”中把推荐项稳定地排到前面。
        if self.feed == Feed::All {
            items.sort_by_key(|(_, item)| !item.featured);
        }
        items
    }

    fn market_entry(&self, index: usize, item: &Listing) -> Element<'static, Msg> {
        let status = if self.installing.as_ref() == Some(&item.id) {
            "处理中…"
        } else if let Some(plugin) = self.local_plugin(item) {
            if plugin.state == State::Invalid {
                "状态异常"
            } else if !same_source(plugin, item) {
                "其他来源"
            } else if self.update_available(item) {
                "可更新"
            } else if plugin.state.available() {
                "已安装"
            } else {
                "已停用"
            }
        } else if item.compatibility().is_err() {
            "不兼容"
        } else {
            "查看详情"
        };
        let author = if item.author.is_empty() {
            &item.id
        } else {
            &item.author
        };
        let by = if item.source == Source::RTools {
            let badge = if item.featured { "推荐 · " } else { "" };
            format!("{badge}{} · {author} · v{}", item.category, item.version)
        } else {
            format!("{author} · v{}", item.version)
        };
        entry(
            &item.name,
            &item.description,
            &by,
            status,
            (!self.listing).then_some(Msg::Details(index)),
        )
    }
}

fn matches_query(query: &str, fields: &[&str]) -> bool {
    query.is_empty() || fields.iter().any(|s| s.to_lowercase().contains(query))
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::plugins::Page;

    // 同一目录内的两个推荐项保留原顺序，详情索引必须指向原始清单。
    #[test]
    fn filtering_never_reassigns_the_details_index() {
        let mut panel = Panel::with_plugins(vec![]);
        let mut seed = rtools_market::bundled().unwrap().remove(0);
        seed.category = "转换".into();
        seed.featured = false;
        let mut pick = seed.clone();
        pick.category = "文本".into();
        pick.author = "ExampleAuthor".into();
        pick.featured = true;
        let mut other = pick.clone();
        other.source = Source::ZTools;
        panel.market = Some(vec![seed, pick.clone(), other, pick]);
        panel.page = Page::Market;
        panel.source = Source::RTools;
        panel.offline = true;
        let indices = |panel: &Panel, q: &str| {
            panel
                .market_results(q)
                .into_iter()
                .map(|(i, _)| i)
                .collect::<Vec<_>>()
        };
        panel.feed = Feed::All;
        assert_eq!(indices(&panel, ""), [1, 3, 0]);
        panel.feed = Feed::Latest;
        assert_eq!(indices(&panel, ""), [0, 1, 3]);
        panel.feed = Feed::Featured;
        assert_eq!(indices(&panel, "exampleauthor"), [1, 3]);
        panel.category = "转换".into();
        assert!(indices(&panel, "").is_empty());
        let _ = panel.view();
        panel.category.clear();
        panel.feed = Feed::Updates;
        assert!(indices(&panel, "").is_empty());
        let _ = panel.view();
        panel.feed = Feed::All;
        panel.source = Source::ZTools;
        panel.offline = false;
        assert_eq!(indices(&panel, ""), [2]);
        let _ = panel.view();
    }
}
