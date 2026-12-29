use super::{Msg, Panel, Runtime, State, entry, folder};
use crate::{
    plugins::{LIST, SEARCH},
    style::{self, card, glyph, line, pill, secondary, selectable},
};
use iced::{
    Center, Element, Fill,
    widget::{button, column, container, row, scrollable, space, text, text_input},
};

impl Panel {
    pub(super) fn browser(&self, market: bool) -> Element<'_, Msg> {
        let toolbar = self.browser_toolbar(market);
        let (count, body) = self.plugin_list(market);
        let footer = if market {
            row![
                text(format!("{count} 个结果   ·   来源  cdn.ztools.cn"))
                    .size(12)
                    .style(secondary),
                space::horizontal(),
                text("安装前请核对来源和权限").size(12).style(secondary),
            ]
        } else {
            row![
                text("每个插件使用独立目录，放入后点击刷新")
                    .size(12)
                    .style(secondary),
                space::horizontal(),
                folder(Runtime::Js),
                folder(Runtime::Wasm),
            ]
        }
        .spacing(6)
        .align_y(Center);
        column![toolbar, line(), body, line(), footer]
            .spacing(7)
            .height(Fill)
            .into()
    }

    fn browser_toolbar(&self, market: bool) -> Element<'_, Msg> {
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
        let busy = if market {
            self.listing
        } else {
            self.refreshing
        };
        // 主窗口侧栏已经区分市场和本地，工具栏只保留当前列表的筛选操作。
        let filter: Element<'_, Msg> = if market {
            let choice = |label, active| {
                button(text(label).size(14))
                    .padding([7, 14])
                    .style(selectable(active))
                    .on_press_maybe((!active).then_some(Msg::Compatible))
            };
            row![
                choice("通过预检", self.compatible),
                choice("全部插件", !self.compatible)
            ]
            .spacing(6)
            .into()
        } else {
            text(format!("已安装 {} 个插件", self.local.len()))
                .size(14)
                .style(secondary)
                .into()
        };
        row![
            filter,
            space::horizontal(),
            search,
            button(text(if busy { "刷新中" } else { "刷新" }).size(13))
                .style(style::soft)
                .padding([7, 10])
                .on_press_maybe(
                    (!busy && (market || self.installing.is_none())).then_some(Msg::Refresh)
                ),
        ]
        .spacing(6)
        .align_y(Center)
        .into()
    }

    fn plugin_list(&self, market: bool) -> (usize, Element<'_, Msg>) {
        let keyword = self.filter.trim().to_lowercase();
        let mut list = column![].spacing(2);
        let mut count = 0;
        // 市场可能包含几千个条目。搜索覆盖整个目录，只为当前批次创建控件。
        if market {
            for (index, item) in self.market.iter().flatten().enumerate() {
                let ok = item.download_url().is_some();
                if (self.compatible && !ok)
                    || !matches_query(
                        &keyword,
                        &[&item.name, &item.id, &item.author, &item.description],
                    )
                {
                    continue;
                }
                count += 1;
                if count > self.shown {
                    continue;
                }
                let status = if let Some(plugin) = self.local_plugin(&item.id) {
                    if plugin.state.available() {
                        "已安装"
                    } else {
                        "已停用"
                    }
                } else if self.installing.as_ref() == Some(&item.id) {
                    "安装中"
                } else if ok {
                    "查看详情"
                } else {
                    "不兼容"
                };
                let author = if item.author.is_empty() {
                    &item.id
                } else {
                    &item.author
                };
                list = list.push(entry(
                    &item.name,
                    &item.description,
                    author,
                    status,
                    Msg::Details(index),
                ));
            }
        } else {
            for p in &self.local {
                if !matches_query(&keyword, &[&p.item.name, &p.item.target, &p.description]) {
                    continue;
                }
                count += 1;
                if count > self.shown {
                    continue;
                }
                let status = match p.state {
                    State::Disabled => "已停用",
                    State::Invalid => "状态异常",
                    _ => "打开",
                };
                let mut item = row![entry(
                    &p.item.name,
                    &p.description,
                    p.runtime.label(),
                    status,
                    Msg::Open(p.item.target.clone()),
                )]
                .align_y(Center)
                .spacing(5);
                if p.state.manageable() {
                    let label = if p.state == State::Disabled {
                        "启用"
                    } else {
                        "停用"
                    };
                    item = item.push(
                        button(text(label).size(13))
                            .padding([6, 10])
                            .style(style::soft)
                            .on_press_maybe(
                                (!self.refreshing
                                    && self.installing.is_none()
                                    && !self.runner.busy)
                                    .then(|| Msg::Toggle(p.dir.clone())),
                            ),
                    );
                }
                list = list.push(item);
            }
        }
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
}

fn matches_query(query: &str, fields: &[&str]) -> bool {
    query.is_empty() || fields.iter().any(|s| s.to_lowercase().contains(query))
}

// 只截断列表预览。完整的输入、操作令牌与待复制内容始终原样传递。
