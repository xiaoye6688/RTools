use super::{FILTER, INPUT, Installed, Msg, Panel};
use crate::style::{self, BOLD, action, glyph, line, pill, scroll, secondary};
use iced::{
    Center, Element, Fill,
    widget::{Space, button, column, container, row, text, text_editor, text_input},
};
use rtools_i18n::{tr, trf};

impl Panel {
    pub fn view(&self) -> Element<'_, Msg> {
        let body = if let Some(plugin) = self.current() {
            self.runner(plugin)
        } else {
            self.catalog()
        };
        let mut page = column![body].spacing(8).height(Fill);
        if let Some(msg) = &self.notice {
            page = page.push(text(short(msg, 74)).size(13).style(secondary));
        }
        page.into()
    }

    fn catalog(&self) -> Element<'_, Msg> {
        let query = self.filter.trim().to_lowercase();
        let mut matches = self
            .local
            .iter()
            .filter(|p| {
                query.is_empty()
                    || p.item.name.to_lowercase().contains(&query)
                    || p.description.to_lowercase().contains(&query)
                    || p.item.target.contains(&query)
            })
            .peekable();
        let first = matches
            .peek()
            .map(|p| Msg::Select(Some(p.item.target.clone())));
        let top = row![
            text(trf!("本地插件  {}", self.local.len()))
                .size(15)
                .font(BOLD),
            container(
                row![
                    glyph("search", 15),
                    text_input(tr("搜索名称或描述"), &self.filter)
                        .id(FILTER)
                        .on_input(Msg::Filter)
                        .on_submit_maybe(first.clone())
                        .style(style::search)
                        .padding(7)
                        .size(14)
                        .width(Fill),
                    style::clear_search(&self.filter, Msg::Filter(String::new()))
                ]
                .align_y(Center)
            )
            .width(Fill)
            .padding([0, 8])
            .style(style::card),
            pill(tr("打开目录"), Msg::Folder),
            button(
                text(if self.refreshing {
                    tr("刷新中…")
                } else {
                    tr("刷新")
                })
                .size(13)
            )
            .on_press_maybe((!self.refreshing).then_some(Msg::Refresh))
            .style(style::soft)
            .padding(6),
        ]
        .align_y(Center)
        .spacing(8);
        let mut list = column![].spacing(3);
        for p in matches.by_ref().take(self.shown) {
            let label = if p.description.is_empty() {
                &p.item.target
            } else {
                &p.description
            };
            let info = column![
                text(short(&p.item.name, 35)).font(BOLD).size(14),
                text(short(label, 42)).size(12).style(secondary)
            ]
            .spacing(4)
            .width(Fill);
            list = list.push(
                button(
                    row![glyph("grid", 23), info, glyph("next", 16)]
                        .spacing(13)
                        .align_y(Center),
                )
                .width(Fill)
                .style(style::soft)
                .padding([10, 12])
                .on_press(Msg::Select(Some(p.item.target.clone()))),
            );
        }
        if matches.next().is_some() {
            list = list.push(pill(tr("加载更多"), Msg::More));
        }
        let main: Element<Msg> = if first.is_none() {
            let empty = self.local.is_empty();
            container(
                column![
                    glyph("grid", 36),
                    text(if empty {
                        tr("添加第一个 WASM 插件")
                    } else {
                        tr("未找到匹配的插件")
                    })
                    .font(BOLD)
                    .size(18),
                    text(if empty {
                        tr("将含有 plugin.json 和 plugin.wasm 的文件夹放入插件目录，再点击刷新。")
                    } else {
                        tr("可搜索插件名称、标识或描述。")
                    })
                    .size(13)
                    .style(secondary)
                ]
                .spacing(12)
                .align_x(Center),
            )
            .center(Fill)
            .into()
        } else {
            scroll::list(list)
        };
        column![top, line(), main, line(), self.sample_footer()]
            .spacing(10)
            .height(Fill)
            .into()
    }

    fn sample_footer(&self) -> Element<'_, Msg> {
        let sample = self
            .local
            .iter()
            .any(|p| p.item.target == "wasm:ascii-uppercase");
        if self.confirming {
            row![
                text(tr(
                    "在本机插件目录添加「英文转大写」示例？已存在的文件不会被覆盖。"
                ))
                .size(13)
                .width(Fill),
                pill(tr("取消"), Msg::Confirm(false)),
                action(tr("确认添加"), Msg::Install)
            ]
            .spacing(6)
            .align_y(Center)
            .into()
        } else {
            let mut bar = row![
                text(tr("WASM  ·  仅处理手动输入的文本，无法访问网络和文件。"))
                    .size(12)
                    .style(secondary)
                    .width(Fill),
            ]
            .align_y(Center);
            if !sample && !self.refreshing {
                bar = bar.push(action(tr("添加内置示例"), Msg::Confirm(true)));
            }
            bar.into()
        }
    }

    fn runner<'a>(&'a self, plugin: &'a Installed) -> Element<'a, Msg> {
        let top = row![
            pill(tr("全部插件"), Msg::Select(None)),
            Space::new().width(Fill),
            text(short(&plugin.description, 38))
                .size(12)
                .style(secondary)
        ]
        .align_y(Center);
        let editor = text_editor(&self.input)
            .id(INPUT)
            .on_action(Msg::Edit)
            .size(15)
            .placeholder(tr("输入要处理的文本…"))
            .height(126)
            .padding(10);
        let mut actions = row![
            button(
                text(if self.running {
                    tr("运行中…")
                } else {
                    tr("运行")
                })
                .size(13)
            )
            .padding([7, 18])
            .on_press_maybe((!self.running).then_some(Msg::Run))
            .style(style::primary),
            text(tr("输入上限 64 KiB")).size(12).style(secondary),
            Space::new().width(Fill)
        ]
        .spacing(12)
        .align_y(Center);
        if self.output.as_ref().is_some_and(|s| !s.is_empty()) {
            actions = actions.push(pill(tr("复制全部结果"), Msg::Copy));
        }
        let result: Element<Msg> = match self.output.as_deref() {
            None => text(tr("运行结果将在这里显示"))
                .size(14)
                .style(secondary)
                .into(),
            Some("") => text(tr("插件返回了空文本"))
                .size(14)
                .style(secondary)
                .into(),
            Some(value) => scroll::list(
                text(short(value, 8192))
                    .size(14)
                    .width(Fill)
                    .wrapping(text::Wrapping::WordOrGlyph),
            ),
        };
        column![
            top,
            editor,
            actions,
            container(result)
                .padding(12)
                .width(Fill)
                .height(Fill)
                .style(style::card)
        ]
        .spacing(10)
        .height(Fill)
        .into()
    }
}

fn short(value: &str, max: usize) -> String {
    if let Some((i, _)) = value.char_indices().nth(max) {
        format!("{}…", &value[..i])
    } else {
        value.to_owned()
    }
}
