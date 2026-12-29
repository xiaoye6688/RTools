mod browser;
mod runner;

use super::{Msg, Page, Panel, Runtime, catalog::State};
use crate::style::{self, BOLD, action, card, glyph, line, pill, secondary, selectable};
use iced::{
    Center, Element, Fill,
    widget::{button, column, container, row, scrollable, space, text},
};
use rtools_market::Listing;

const LIMITS: &str = "仅兼容部分声明式 JS 插件。插件可保存自身数据，不能读取其他文件、联网或读取剪贴板，复制需手动确认。";

impl Panel {
    pub fn view(&self) -> Element<'_, Msg> {
        let body = match &self.page {
            Page::Local => self.browser(false),
            Page::Market => self.browser(true),
            Page::Runner(plugin) => self.runner_view(plugin),
            Page::Details(index) => match self.listing(*index) {
                Some(item) => self.details(item),
                None => self.browser(true),
            },
        };
        let mut content = column![body].spacing(8).height(Fill);
        if let Some(message) = &self.message {
            content = content.push(
                container(text(short(message, 180)).size(12))
                    .width(Fill)
                    .padding([6, 10])
                    .style(card),
            );
        }
        content.width(Fill).into()
    }

    fn empty(&self, market: bool) -> Element<'_, Msg> {
        let (title, hint, cta) = if market && self.listing {
            (
                "正在读取市场目录…",
                "只获取插件信息，安装前会再次确认。",
                None,
            )
        } else if market && self.market.is_none() {
            (
                "暂时无法连接插件市场",
                "请检查网络后重试。",
                Some(("重新加载", Msg::Refresh)),
            )
        } else if !market && self.local.is_empty() {
            (
                "还没有安装插件",
                "从市场选择兼容插件，或把本地插件放入下方对应目录。",
                Some(("浏览插件市场", Msg::Market)),
            )
        } else if market && self.compatible && self.filter.trim().is_empty() {
            (
                "没有通过预检的插件",
                "当前仅支持部分声明式 JS 插件。",
                Some(("显示全部插件", Msg::Compatible)),
            )
        } else if !self.filter.trim().is_empty() {
            (
                "没有找到匹配的插件",
                "试试其他关键词。",
                Some(("清空搜索", Msg::Filter(String::new()))),
            )
        } else {
            ("市场目录暂时为空", "稍后可刷新重试。", None)
        };
        let mut body = column![
            container(glyph(
                if self.filter.is_empty() {
                    "grid"
                } else {
                    "search"
                },
                26
            ))
            .padding(12)
            .style(card),
            text(title).size(17).font(BOLD),
            text(hint).size(13).style(secondary),
        ]
        .align_x(Center)
        .spacing(12);
        if let Some((label, msg)) = cta {
            body = body.push(action(label, msg));
        }
        container(body).center(Fill).into()
    }

    fn details<'a>(&'a self, item: &'a Listing) -> Element<'a, Msg> {
        let header = row![
            back("插件市场"),
            space::horizontal(),
            text("安装前请核对来源与权限").style(secondary).size(12)
        ]
        .align_y(Center);
        let identity = row![
            mark(&item.name),
            column![
                text(short(&item.name, 56)).font(BOLD).size(17),
                text(format!(
                    "{}    ·    {}    ·    {}",
                    item.id,
                    item.version,
                    if item.author.is_empty() {
                        "未提供作者"
                    } else {
                        &item.author
                    }
                ))
                .style(secondary)
                .size(12)
            ]
            .spacing(3)
        ]
        .align_y(Center)
        .spacing(12);
        let rights = if item.permissions.is_empty() {
            if item.compatibility().is_ok() {
                "无"
            } else {
                "未列出"
            }
            .to_owned()
        } else {
            item.permissions.join("、")
        };
        let mut facts = column![
            fact(
                "下载来源",
                item.download_url()
                    .unwrap_or("cdn.ztools.cn  ·  无兼容安装包")
            ),
            fact("声明权限", rights),
        ]
        .spacing(8);
        if let Some(size) = item.download_size() {
            facts = facts.push(fact(
                "安装包",
                format!(
                    "{} KB    ·    安装前复核目录并校验 SHA-256",
                    size.div_ceil(1024)
                ),
            ));
        }
        let mut body = column![
            identity,
            container(facts).style(card).width(Fill).padding(12),
            text(LIMITS).size(13),
        ]
        .spacing(12)
        .padding([0, 12]);
        if let Err(reason) = item.compatibility() {
            body = body.push(text(format!("不兼容 · {reason}")).size(13).font(BOLD));
        }
        body = body.push(text(&item.description).size(13).style(secondary));
        let control: Element<'_, Msg> = if let Some(plugin) = self.local_plugin(&item.id) {
            match plugin.state {
                State::Disabled => action("启用插件", Msg::Toggle(plugin.dir.clone())),
                State::Invalid => action("检查已安装插件", Msg::Installed),
                _ => action("打开插件", Msg::Open(plugin.item.target.clone())),
            }
        } else {
            let label = if self.installing.as_ref() == Some(&item.id) {
                "安装中…"
            } else if item.compatibility().is_err() {
                "暂不支持安装"
            } else {
                "确认安装"
            };
            button(text(label).size(13))
                .padding([7, 14])
                .style(style::primary)
                .on_press_maybe(self.can_install(item).then_some(Msg::Install))
                .into()
        };
        let footer = row![
            text("只安装你信任的插件，已有目录不会被覆盖。")
                .size(12)
                .style(secondary),
            space::horizontal(),
            pill("返回市场", Msg::Back),
            control
        ]
        .spacing(8)
        .align_y(Center);
        column![
            header,
            line(),
            scrollable(body).height(Fill).width(Fill),
            line(),
            footer
        ]
        .height(Fill)
        .spacing(9)
        .into()
    }
}

fn short(value: &str, width: usize) -> String {
    let mut used = 0;
    let mut out = String::new();
    for c in value.trim().chars() {
        used += if c.is_ascii() { 1 } else { 2 };
        if used > width {
            out.push('…');
            break;
        }
        out.push(if c.is_control() { ' ' } else { c });
    }
    out
}

fn entry(name: &str, description: &str, by: &str, status: &str, msg: Msg) -> Element<'static, Msg> {
    let title = row![
        text(short(name, 34)).size(14).font(BOLD),
        text(short(by, 22)).size(12).style(secondary),
    ]
    .spacing(9)
    .align_y(Center);
    let mut details = column![title].spacing(3).width(Fill);
    if !description.is_empty() {
        details = details.push(text(short(description, 74)).size(12).style(secondary));
    }
    button(
        row![
            mark(name),
            details,
            text(status.to_owned())
                .size(13)
                .style(|theme| iced::widget::text::Style {
                    color: Some(style::palette(theme).subtle),
                }),
            glyph("next", 14)
        ]
        .spacing(11)
        .align_y(Center),
    )
    .padding([9, 10])
    .style(selectable(false))
    .on_press(msg)
    .width(Fill)
    .into()
}

fn mark(name: &str) -> Element<'static, Msg> {
    let letter = name
        .trim()
        .chars()
        .next()
        .unwrap_or('·')
        .to_ascii_uppercase();
    container(text(letter.to_string()).font(BOLD).size(17))
        .center(36)
        .style(|theme| {
            let mut bg = card(theme);
            bg.background = Some(
                iced::Color {
                    a: 0.12,
                    ..style::ACCENT
                }
                .into(),
            );
            bg.text_color = Some(if theme.extended_palette().is_dark {
                iced::color!(0xffad88)
            } else {
                iced::color!(0xae431b)
            });
            bg.border.width = 0.;
            bg
        })
        .into()
}

fn folder(runtime: Runtime) -> Element<'static, Msg> {
    button(
        row![
            glyph("folder", 15),
            text(format!("{} 目录", runtime.label())).size(12)
        ]
        .spacing(5)
        .align_y(Center),
    )
    .padding([6, 10])
    .style(style::soft)
    .on_press(Msg::Folder(runtime))
    .into()
}

fn back(label: &str) -> Element<'_, Msg> {
    button(
        row![glyph("back", 16), text(label).size(13)]
            .align_y(Center)
            .spacing(5),
    )
    .padding([6, 8])
    .style(style::soft)
    .on_press(Msg::Back)
    .into()
}

fn fact<'a>(label: &'a str, value: impl iced::widget::text::IntoFragment<'a>) -> Element<'a, Msg> {
    row![
        text(label).size(12).style(secondary).width(74),
        text(value).size(13).width(Fill)
    ]
    .into()
}
