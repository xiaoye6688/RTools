//! Windows 和 macOS 共用的搜索结果网格。与首页共用图标、选择样式和右键入口。
use super::{hint, shorten};
use crate::launcher::library::{Match, SEARCH_COLUMNS, tool_item};
use crate::launcher::{Launcher, Msg, context_menu, pointer};
use crate::style::{self, BOLD, selectable};
use iced::widget::{button, column, container, rich_text, row, span, svg, text, tooltip};
use iced::{Center, Color, Element, Fill, color};
use rtools_i18n::tr;
use rtools_store::Item;
use std::{path::Path, time::Duration};

const HEADING: u32 = 28;
const TILE: u32 = 88;
const ICON: u32 = 36;
const SECTION_GAP: u32 = 10;
const ROW_GAP: u32 = 5;
const PAD: u16 = 7;
const NAME_LIMIT: usize = 20;

struct Results<'a> {
    hits: &'a [Item],
    actions: &'a [Item],
}

impl<'a> Results<'a> {
    fn new(items: &'a [Item]) -> Self {
        let at = items
            .iter()
            .position(|i| Match::parse(&i.target).is_some())
            .unwrap_or(items.len());
        let (hits, actions) = items.split_at(at);
        Self { hits, actions }
    }

    fn height(&self) -> u32 {
        // 搜索栏、页脚、分隔线和视图外围留白。
        let chrome = 57 + 37 + 2 + 2 + 6 + 2 * u32::from(PAD);
        let rows = self.hits.len().div_ceil(SEARCH_COLUMNS).max(1) as u32;
        let extra = if self.actions.is_empty() {
            0
        } else {
            SECTION_GAP + HEADING + TILE
        };
        chrome + HEADING + rows * TILE + (rows - 1) * ROW_GAP + extra
    }
}

impl Launcher {
    pub(in crate::launcher) fn result_height(&self) -> u32 {
        Results::new(self.visible_items()).height()
    }

    pub(super) fn result_grid(&self) -> Element<'_, Msg> {
        let Results { hits, actions } = Results::new(self.visible_items());
        let mut results = column![heading(tr("搜索结果"))];
        if hits.is_empty() {
            let status = if self.loading_files || self.apps_loading {
                tr("正在搜索…")
            } else {
                tr("没有匹配的应用、工具或文件，试试拼音首字母或 ext:pdf")
            };
            results = results.push(container(hint(status)).center_x(Fill).center_y(TILE));
        } else {
            for (n, chunk) in hits.chunks(SEARCH_COLUMNS).enumerate() {
                if n > 0 {
                    results = results.push(iced::widget::Space::new().height(ROW_GAP));
                }
                results = results.push(self.result_row(self.offset + n * SEARCH_COLUMNS, chunk));
            }
        }
        let mut body = column![results].spacing(SECTION_GAP);
        if !actions.is_empty() {
            body = body.push(column![
                heading(tr("匹配结果")),
                self.result_row(self.offset + hits.len(), actions)
            ]);
        }
        container(body).padding([PAD, 0]).width(Fill).into()
    }

    fn result_row(&self, start: usize, items: &[Item]) -> Element<'static, Msg> {
        let mut tiles = row![].spacing(4);
        let accent = self.content_theme().palette().primary;
        for (n, item) in items.iter().enumerate() {
            let i = start + n;
            let action = Match::parse(&item.target);
            let icon = match action {
                Some(Match::Files) => {
                    let lens = style::glyph("search", 24).style(|_, _| svg::Style {
                        color: Some(Color::WHITE),
                    });
                    badge(lens.into(), color!(0x2573d7))
                }
                Some(Match::Baidu) => engine("百", color!(0x315df7)),
                Some(Match::Bing) => engine("B", color!(0x008b94)),
                _ => match action.and_then(Match::tool) {
                    Some(id) => self.tile_icon(&tool_item(id), ICON, i == self.selected),
                    None => self.tile_icon(item, ICON, i == self.selected),
                },
            };
            let name = shorten(&item.name, NAME_LIMIT);
            let label = label(
                &name,
                if action.is_some() {
                    ""
                } else {
                    let query = self.query.trim();
                    query.strip_prefix("file: ").unwrap_or(query)
                },
                accent,
            );
            let content = column![icon, container(label).height(35).width(Fill).clip(true)]
                .spacing(6)
                .align_x(Center);
            let tile = button(content)
                .width(88)
                .height(TILE)
                .padding([6, 3])
                .on_press(Msg::Launch(item.clone()))
                .style(selectable(i == self.selected));
            let entry = pointer::target(context_menu::Target::Entry(i), tile);
            let path = Path::new(&item.target).is_absolute();
            if path || name != item.name {
                let detail = if path {
                    format!("{}\n{}", item.name, item.target)
                } else {
                    format!("{} · {}", item.name, self.library.category(item))
                };
                tiles = tiles.push(
                    tooltip(
                        entry,
                        container(text(detail).size(12).wrapping(text::Wrapping::WordOrGlyph))
                            .max_width(450),
                        tooltip::Position::Bottom,
                    )
                    .delay(Duration::from_millis(650))
                    .padding(9)
                    .gap(5)
                    .snap_within_viewport(true)
                    .style(style::card),
                );
            } else {
                tiles = tiles.push(entry);
            }
        }
        tiles.height(TILE).into()
    }
}

fn heading(title: &'static str) -> Element<'static, Msg> {
    container(text(title).size(14).font(BOLD))
        .center_y(HEADING)
        .padding([0, 6])
        .into()
}

fn engine(letter: &'static str, background: Color) -> Element<'static, Msg> {
    badge(
        text(letter).size(21).font(BOLD).color(Color::WHITE).into(),
        background,
    )
}

fn badge(icon: Element<'static, Msg>, background: Color) -> Element<'static, Msg> {
    container(icon)
        .center(ICON)
        .style(move |_| container::Style {
            background: Some(background.into()),
            border: iced::Border::default().rounded(10.),
            ..Default::default()
        })
        .into()
}

fn label(name: &str, query: &str, accent: Color) -> Element<'static, Msg> {
    let Some(at) = highlight(name, query) else {
        return text(name.to_owned())
            .size(13)
            .width(Fill)
            .align_x(Center)
            .into();
    };
    let end = at + query.len();
    rich_text([
        span::<(), iced::Font>(name[..at].to_owned()),
        span(name[at..end].to_owned()).font(BOLD).color(accent),
        span(name[end..].to_owned()),
    ])
    .width(Fill)
    .align_x(Center)
    .size(13)
    .into()
}

fn highlight(name: &str, query: &str) -> Option<usize> {
    if query.is_empty() || query.len() > name.len() {
        return None;
    }
    // ASCII 折叠大小写保持 UTF-8 字节下标；拼音命中时不误标无关字符。
    name.to_ascii_lowercase().find(&query.to_ascii_lowercase())
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn highlight_does_not_slice_into_multibyte_characters() {
        assert_eq!(highlight("腾讯QQ影音", "qq"), Some(6));
        assert_eq!(highlight("QQ影音", "影音"), Some(2));
        assert_eq!(highlight("微信", "wx"), None);
        assert_eq!(highlight("微信", ""), None);
    }
}
