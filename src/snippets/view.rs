use super::{BODY, Msg, Panel, QUERY, RESULTS, TITLE, preview, shortcut};
use crate::style::{self, BOLD, action, card, glyph, line, pill, scroll, secondary, selectable};
use iced::widget::{button, column, container, row, space, text, text_editor, text_input};
use iced::{Center, Color, Element, Fill, Font};
use rtools_i18n::{tr, trf};

use super::emoji::{GROUPS, find_symbols};

fn emoji_font() -> Font {
    if cfg!(windows) {
        Font::with_name("Segoe UI Emoji")
    } else if cfg!(target_os = "macos") {
        Font::with_name("Apple Color Emoji")
    } else {
        Font::with_name("Noto Color Emoji")
    }
}

impl Panel {
    pub fn view(&self) -> Element<'_, Msg> {
        if self.emoji {
            return self.emoji_view();
        }
        if let Some(reason) = &self.load_error {
            return container(
                column![
                    text(tr("无法载入常用文本")).font(BOLD).size(17),
                    text(tr(reason)).size(13).style(secondary),
                    action(tr("重新加载"), Msg::Reload)
                ]
                .spacing(14)
                .align_x(Center),
            )
            .center(Fill)
            .into();
        }
        self.text_view()
    }

    fn search(&self, placeholder: &'static str, submit: Option<Msg>) -> Element<'_, Msg> {
        container(
            row![
                glyph("search", 15),
                text_input(placeholder, &self.query)
                    .id(QUERY)
                    .style(style::search)
                    .size(13)
                    .padding(0)
                    .on_input(Msg::Search)
                    .on_submit_maybe(submit),
            ]
            .push((!self.query.is_empty()).then(|| {
                button(glyph("close", 14))
                    .padding(2)
                    .style(style::soft)
                    .on_press(Msg::ClearSearch)
            }))
            .spacing(7)
            .align_y(Center),
        )
        .padding([9, 10])
        .style(card)
        .into()
    }

    fn status<'a>(&'a self, fallback: &'a str) -> Element<'a, Msg> {
        match &self.feedback {
            Some(Err(e)) => text(tr(e)).size(12).color(style::ACCENT).into(),
            Some(Ok(msg)) => text(tr(msg)).size(12).font(BOLD).into(),
            None => text(fallback).size(12).style(secondary).into(),
        }
    }

    fn snippet_list(&self) -> Element<'_, Msg> {
        let query = self.query.trim().to_lowercase();
        let mut first = None;
        let mut count = 0;
        let mut list = column![].spacing(3);
        for (i, s) in self
            .library
            .rows
            .iter()
            .enumerate()
            .filter(|(_, s)| s.matches(&query))
        {
            first.get_or_insert(i);
            count += 1;
            list = list.push(
                row![
                    button(
                        column![
                            text(s.label()).size(13).font(BOLD),
                            text(preview(&s.body, 14)).size(12).style(secondary)
                        ]
                        .spacing(4)
                    )
                    .width(Fill)
                    .padding([9, 8])
                    .style(selectable(self.index == Some(i)))
                    .on_press(Msg::Select(Some(i))),
                    pill(tr("复制"), Msg::Copy(Some(i)))
                ]
                .align_y(Center)
                .spacing(2),
            );
        }
        if first.is_none() {
            let label = if self.library.rows.is_empty() {
                tr("在右侧添加第一条文本")
            } else {
                tr("没有匹配的文本")
            };
            list = list.push(
                container(text(label).size(12).style(secondary))
                    .center_x(Fill)
                    .padding(12),
            );
        }
        column![
            row![
                text(if query.is_empty() {
                    trf!("文本库  {}", count)
                } else {
                    trf!("文本库  {} / {}", count, self.library.rows.len())
                })
                .font(BOLD)
                .size(14),
                space().width(Fill),
                button(
                    row![glyph("add", 15), text(tr("新建")).size(13)]
                        .align_y(Center)
                        .spacing(4)
                )
                .padding([5, 8])
                .style(style::soft)
                .on_press(Msg::Select(None))
            ]
            .align_y(Center),
            self.search(tr("搜索标题或正文"), first.map(|i| Msg::Copy(Some(i)))),
            scroll::named(RESULTS, list),
        ]
        .spacing(9)
        .width(255)
        .into()
    }

    fn text_view(&self) -> Element<'_, Msg> {
        let controls: Element<Msg> = if self.deleting {
            row![
                text(tr("确定删除这条文本？")).size(13),
                space().width(Fill),
                pill(tr("取消"), Msg::CancelDelete),
                action(tr("确认删除"), Msg::ConfirmDelete)
            ]
            .spacing(5)
            .align_y(Center)
            .into()
        } else {
            row![
                text(if self.dirty {
                    tr("未保存")
                } else if self.index.is_some() {
                    tr("已保存")
                } else {
                    tr("新文本")
                })
                .style(secondary)
                .size(12),
                space().width(Fill)
            ]
            .push(self.dirty.then(|| pill(tr("取消编辑"), Msg::Revert)))
            .push((self.index.is_some() && !self.dirty).then(|| pill(tr("删除"), Msg::AskDelete)))
            .push(self.index.map(|_| pill(tr("另存副本"), Msg::SaveCopy)))
            .push(
                button(text(tr("复制正文")).size(13))
                    .padding([6, 10])
                    .style(style::soft)
                    .on_press_maybe((!self.body.is_empty()).then_some(Msg::Copy(None))),
            )
            .push(
                button(text(tr("保存")).size(13))
                    .padding([7, 14])
                    .style(style::primary)
                    .on_press_maybe(self.dirty.then_some(Msg::Save)),
            )
            .spacing(5)
            .align_y(Center)
            .into()
        };
        let editor = container(
            column![
                text_input(tr("标题（可选）"), &self.title)
                    .id(TITLE)
                    .font(BOLD)
                    .size(17)
                    .padding([4, 0])
                    .style(style::search)
                    .on_input(Msg::Title)
                    .on_submit(Msg::FocusBody),
                line(),
                text_editor(&self.body)
                    .id(BODY)
                    .height(Fill)
                    .padding(0)
                    .size(15)
                    .placeholder(tr("输入常用回复、模板或多行文本…"))
                    .line_height(text::LineHeight::Relative(1.55))
                    .wrapping(text::Wrapping::WordOrGlyph)
                    .key_binding(shortcut)
                    .on_action(Msg::Body)
                    .style(|theme, _| {
                        let colors = style::palette(theme);
                        text_editor::Style {
                            background: Color::TRANSPARENT.into(),
                            border: Default::default(),
                            placeholder: colors.muted,
                            value: colors.fg,
                            selection: Color {
                                a: 0.24,
                                ..style::ACCENT
                            },
                        }
                    }),
                line(),
                controls
            ]
            .spacing(11),
        )
        .padding(16)
        .width(Fill)
        .height(Fill)
        .style(card);
        column![
            row![self.snippet_list(), editor].spacing(13).height(Fill),
            self.status(if cfg!(target_os = "macos") {
                tr("搜索后回车复制首项  ·  正文中按 ⌘ S 保存  ·  本机明文存储，请勿存放密码")
            } else {
                tr("搜索后回车复制首项  ·  正文中按 Ctrl + S 保存  ·  本机明文存储，请勿存放密码")
            })
        ]
        .spacing(10)
        .height(Fill)
        .into()
    }

    fn emoji_view(&self) -> Element<'_, Msg> {
        let matches = find_symbols(self.group, &self.query);
        let mut tabs = row![].spacing(4).align_y(Center);
        for (index, name) in std::iter::once(tr("全部"))
            .chain(GROUPS.iter().map(|g| tr(g.0)))
            .enumerate()
        {
            tabs = tabs.push(
                button(text(name).size(13))
                    .padding([6, 10])
                    .style(selectable(self.group == index))
                    .on_press(Msg::Group(index)),
            );
        }
        let mut grid = column![].spacing(4);
        if matches.is_empty() {
            grid = grid.push(
                container(
                    text(if self.group == 0 {
                        tr("未找到表情，试试“开心”或“点赞”")
                    } else {
                        tr("当前分类没有匹配的表情，试试切换到「全部」")
                    })
                    .size(14)
                    .style(secondary),
                )
                .center_x(Fill)
                .padding(30),
            );
        }
        // 较长的译名允许折行，短名称仍保持原来的紧凑网格。
        let tile_height = if matches.iter().any(|(_, name)| name.chars().count() > 8) {
            76
        } else {
            60
        };
        for chunk in matches.chunks(10) {
            let mut tiles = row![].spacing(4);
            for &(symbol, name) in chunk {
                tiles = tiles.push(
                    button(
                        container(
                            column![
                                text(symbol).font(emoji_font()).size(25),
                                text(name)
                                    .size(11)
                                    .wrapping(text::Wrapping::WordOrGlyph)
                                    .style(secondary)
                            ]
                            .spacing(2)
                            .align_x(Center),
                        )
                        .center_x(Fill),
                    )
                    .width(67)
                    .height(tile_height)
                    .padding([4, 2])
                    .style(selectable(self.copied == Some(symbol)))
                    .on_press(Msg::Symbol(symbol, name)),
                );
            }
            grid = grid.push(tiles);
        }
        let first = matches
            .first()
            .map(|&(symbol, name)| Msg::Symbol(symbol, name));
        column![
            self.search(tr("搜索表情、名称或分类"), first),
            tabs,
            scroll::named(RESULTS, grid),
            line(),
            row![
                self.status(tr("点击复制表情  ·  回车复制第一项")),
                space().width(Fill),
                text(trf!("{} 个表情", matches.len()))
                    .size(12)
                    .style(secondary)
            ]
            .align_y(Center),
        ]
        .spacing(10)
        .height(Fill)
        .into()
    }
}
