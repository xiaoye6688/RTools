//! 插件市场和已安装插件共用的列表样式。插件脚本只在运行页显式提交后执行。

mod access;
mod browser;
mod details;
mod filters;
mod guide;
mod installed;
mod runner;
mod utools;

use super::{Feed, Msg, Page, Panel, Plugin, Runtime, catalog::State};
use crate::style::{self, BOLD, action, card, glyph, secondary, selectable};
use iced::{
    Center, Element, Fill, Theme,
    widget::{button, column, container, row, text, tooltip},
};
use rtools_i18n::tr;
use rtools_market::Listing;
use std::time::Duration;

const LIMITS: &str = "仅兼容部分声明式 JS 插件。插件可保存自身数据，不能读取其他文件、联网或读取剪贴板，复制需手动确认。";

impl Panel {
    pub fn view(&self) -> Element<'_, Msg> {
        let body = match &self.page {
            Page::Local => match self.importing.as_deref() {
                Some(preview) => self.confirm_import(preview),
                None if self.removing.is_some() => self.confirm_remove(),
                None => self.browser(false),
            },
            Page::Market => self.browser(true),
            Page::ImportGuide => self.import_guide(),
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
                tr("正在读取市场目录…"),
                tr("只获取插件信息，安装前会再次确认。"),
                None,
            )
        } else if market && self.market.is_none() {
            (
                tr("暂时无法连接插件市场"),
                tr("请检查网络后重试。"),
                Some((tr("重新加载"), Msg::Refresh)),
            )
        } else if !market && self.local.is_empty() {
            (
                tr("还没有安装插件"),
                tr(
                    "选择 plugin.json、.upx、.zip，或拖入插件文件夹。支持文本脚本和本地网页，不支持加密包。",
                ),
                Some((tr("浏览插件市场"), Msg::Market)),
            )
        } else if !self.filter.trim().is_empty() {
            (
                tr("没有找到匹配的插件"),
                tr("试试其他关键词。"),
                Some((tr("清空搜索"), Msg::Filter(String::new()))),
            )
        } else if market && !self.category.is_empty() {
            (
                tr("当前分类下没有匹配的插件"),
                tr("切换分类或查看全部分类。"),
                Some((tr("全部分类"), Msg::Category(String::new()))),
            )
        } else if market && self.feed == Feed::Updates && self.offline {
            (
                tr("更新需要连接在线市场"),
                tr("当前使用随附目录，可安装插件，暂时无法检查更新。"),
                Some((tr("重新连接"), Msg::Refresh)),
            )
        } else if market && self.feed == Feed::Updates {
            (
                tr("当前目录中没有可用更新"),
                tr("这里只显示从 RTools 市场安装的插件。"),
                Some((tr("查看全部"), Msg::Feed(Feed::All))),
            )
        } else if market && self.feed == Feed::Featured {
            (
                tr("暂时没有推荐的插件"),
                tr("可以浏览市场中的其他插件。"),
                Some((tr("查看全部"), Msg::Feed(Feed::All))),
            )
        } else if market && self.compatible && self.market.as_ref().is_some_and(|v| !v.is_empty()) {
            (
                tr("没有通过预检的插件"),
                tr("显示全部插件可查看不兼容的原因。"),
                Some((tr("显示全部插件"), Msg::Compatible)),
            )
        } else {
            (tr("市场目录暂时为空"), tr("稍后可刷新重试。"), None)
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

    fn catalog_label(&self) -> &'static str {
        if self.offline {
            tr("RTools · 随附目录")
        } else {
            tr("RTools · 在线目录")
        }
    }
}

// 仅截断列表里的预览，详情和实际操作仍使用原值。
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

fn entry(
    name: &str,
    description: &str,
    by: &str,
    status: &str,
    msg: Option<Msg>,
) -> Element<'static, Msg> {
    let title_text = short(name, 32);
    let subtitle = short(by, 36);
    let preview = short(description, 68);
    let truncated = title_text != name || subtitle != by || preview != description;
    let title = row![
        text(title_text)
            .size(14)
            .font(BOLD)
            .wrapping(text::Wrapping::WordOrGlyph),
        text(subtitle)
            .size(12)
            .style(secondary)
            .wrapping(text::Wrapping::WordOrGlyph),
    ]
    .spacing(9)
    .align_y(Center);
    let mut details = column![title].spacing(4).width(Fill);
    if !preview.is_empty() {
        details = details.push(
            text(preview)
                .size(12)
                .style(secondary)
                .wrapping(text::Wrapping::WordOrGlyph),
        );
    }
    let mut content = row![
        mark(name),
        details,
        text(status.to_owned())
            .size(13)
            .style(|theme: &Theme| iced::widget::text::Style {
                color: Some(style::palette(theme).subtle),
            }),
    ]
    .spacing(11)
    .align_y(Center);
    if msg.is_some() {
        content = content.push(glyph("next", 14));
    }
    let item = button(content)
        .padding([11, 10])
        .style(selectable(false))
        .on_press_maybe(msg)
        .width(Fill);
    if !truncated {
        return item.into();
    }
    tooltip(
        item,
        container(
            text(format!("{name}    {by}\n{description}"))
                .size(13)
                .wrapping(text::Wrapping::WordOrGlyph),
        )
        .max_width(360),
        tooltip::Position::FollowCursor,
    )
    .delay(Duration::from_millis(600))
    .padding(10)
    .gap(8)
    .snap_within_viewport(true)
    .style(card)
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
                    ..theme.palette().primary
                }
                .into(),
            );
            bg.text_color = Some(accent(theme));
            bg.border.width = 0.;
            bg
        })
        .into()
}

fn accent(theme: &Theme) -> iced::Color {
    theme.palette().primary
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
        text(label).size(12).style(secondary).width(110),
        text(value)
            .size(13)
            .width(Fill)
            .wrapping(text::Wrapping::WordOrGlyph)
    ]
    .into()
}
