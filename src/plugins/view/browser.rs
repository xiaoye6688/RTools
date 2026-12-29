//! 目录索引始终指向未排序的数据。筛选和排序都不改变详情页、安装操作绑定的条目。

use super::{Feed, Listing, Msg, Panel, Plugin, State, entry};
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
            self.catalog_label()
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
                if matches_local(&keyword, p) {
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
                (!self.compatible || item.compatibility().is_ok())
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
            } else if plugin.receipt.is_none() {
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
        let badge = if item.featured { "推荐 · " } else { "" };
        let by = format!("{badge}{} · {author} · v{}", item.category, item.version);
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

fn matches_local(query: &str, plugin: &Plugin) -> bool {
    matches_query(
        query,
        &[&plugin.item.name, &plugin.item.target, &plugin.description],
    ) || (plugin.utools
        && ("utools".contains(query)
            || plugin
                .commands
                .iter()
                .any(|cmd| cmd.to_lowercase().contains(query))))
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::plugins::{Page, catalog::discover_in};
    use std::{fs, sync::Arc};

    // 同一目录内的两个推荐项保留原顺序，详情索引必须指向原始清单。
    #[test]
    fn filtering_never_reassigns_the_details_index() {
        let mut panel = Panel::with_plugins(vec![]);
        let mut seed = rtools_market::bundled().unwrap().remove(0);
        seed.category = "转换".into();
        seed.featured = false;
        let mut pick = seed.clone();
        pick.id = "featured".into();
        pick.category = "文本".into();
        pick.author = "ExampleAuthor".into();
        pick.featured = true;
        let mut newest = pick.clone();
        newest.id = "newest".into();
        panel.market = Some(vec![seed, newest, pick]);
        panel.page = Page::Market;
        panel.offline = true;
        let indices = |panel: &Panel, q: &str| {
            panel
                .market_results(q)
                .into_iter()
                .map(|(i, _)| i)
                .collect::<Vec<_>>()
        };
        panel.feed = Feed::All;
        assert_eq!(indices(&panel, ""), [1, 2, 0]);
        assert_eq!(indices(&panel, "newest"), [1]);
        panel.feed = Feed::Latest;
        assert_eq!(indices(&panel, ""), [0, 1, 2]);
        panel.feed = Feed::Featured;
        assert_eq!(indices(&panel, "exampleauthor"), [1, 2]);
        panel.category = "转换".into();
        assert!(indices(&panel, "").is_empty());
        let _ = panel.view();
        panel.category.clear();
        panel.feed = Feed::Updates;
        assert!(indices(&panel, "").is_empty());
        let _ = panel.view();
    }

    #[test]
    fn utools_preview_is_read_only_and_local_search_finds_commands() {
        let scratch = tempfile::tempdir().unwrap();
        let folder = scratch.path();
        let scripts = folder.join("plugins");
        fs::write(
            folder.join("plugin.json"),
            r#"{"name":"文字处理","preload":"preload.js","features":[{"code":"upper","cmds":["大写","UpperCase"]}]}"#,
        ).unwrap();
        // 预览、发现和打开运行界面都不应执行这个脚本。
        fs::write(
            folder.join("preload.js"),
            "throw new Error('do not execute');",
        )
        .unwrap();
        let preview = Arc::new(rtools_plugins::utools::preview(folder).unwrap());
        let mut panel = Panel::with_plugins(vec![]);
        panel.importing = Some(preview.clone());
        let _ = panel.view();
        let _ = panel.update(Msg::CancelImport);
        assert!(panel.importing.is_none() && panel.local.is_empty());
        assert!(!scripts.exists());

        preview.install(&scripts).unwrap();
        let mut installed = Panel::with_plugins(discover_in(&scripts, &folder.join("wasm")));
        let item = &installed.local[0];
        assert!(item.utools && item.receipt.is_none());
        assert!(matches_local("大写", item));
        assert!(matches_local("uppercase", item));
        assert!(!matches_local("lowercase", item));
        let target = item.item.target.clone();
        let _ = installed.open(Some(&target));
        let _ = installed.view();
        assert!(!installed.runner.busy && installed.runner.result.is_none());
    }
}
