mod icons;

use super::{hint, shorten, space};
use crate::launcher::library::{COLUMNS, MAX_PINS, Shelf, is_plugin, tool_item};
use crate::launcher::{Launcher, Msg, ROW_GAP, Section, TILE_HEIGHT, context_menu, links, pointer};
use crate::style::{self, BOLD, glyph, pill, secondary, selectable, soft};
use iced::widget::{Space, button, column, container, image, mouse_area, row, text};
use iced::{Center, Element, Fill, Length, Theme};
use rtools_i18n::{tr, trf};
use rtools_store::Item;

impl Launcher {
    pub(in crate::launcher) fn icon(&self, item: &Item, size: u32) -> Element<'static, Msg> {
        self.tile_icon(item, size, false)
    }

    pub(super) fn tile_icon(
        &self,
        item: &Item,
        size: u32,
        selected: bool,
    ) -> Element<'static, Msg> {
        let length = Length::Fixed(size as f32);
        if let Some(id) = item.target.strip_prefix("tool:")
            && let Some(tool) = rtools_builtin::get(id)
        {
            icons::tool(tool, size, self.state.settings.color_scheme, selected)
        } else if let Some(handle) = self.icons.get(&item.target) {
            image(handle.clone()).width(length).height(length).into()
        } else if item.target.starts_with(links::PREFIX) {
            glyph("search", size).into()
        } else if item.target.starts_with("copy:") {
            self.tile_icon(&tool_item("calculator"), size, selected)
        } else {
            glyph(
                if is_plugin(&item.target) {
                    "grid"
                } else {
                    "file"
                },
                size,
            )
            .into()
        }
    }

    fn tile(&self, index: usize, item: &Item, pin: Option<usize>) -> Element<'static, Msg> {
        let selected = self.selected == index;
        let name = text(shorten(&item.name, 19))
            .wrapping(text::Wrapping::WordOrGlyph)
            .size(12)
            .align_x(Center)
            .width(Fill);
        let content = column![
            self.tile_icon(item, 32, selected),
            container(name).max_height(33).width(Fill).clip(true)
        ]
        .spacing(5)
        .align_x(Center);
        let tile = container(content).width(Fill).center_y(71).clip(true);
        if let Some(pin) = pin {
            let hover = self.pin_hover == Some(pin);
            let moving = self.pin_drag.is_some();
            let source = self.pin_drag.is_some_and(|(start, _)| start == pin);
            let content = container(tile)
                .width(75)
                .height(TILE_HEIGHT)
                .padding([4, 1])
                .style(move |theme: &Theme| {
                    let palette = style::palette(theme);
                    let bg = if source || selected {
                        palette.selected
                    } else if hover {
                        palette.hover
                    } else {
                        iced::Color::TRANSPARENT
                    };
                    let border = if moving && hover {
                        style::border(palette.accent, 9.)
                    } else if selected {
                        style::border(palette.halo, 9.)
                    } else {
                        iced::Border::default().rounded(9.)
                    };
                    container::Style {
                        background: Some(bg.into()),
                        text_color: selected.then_some(palette.active_text),
                        border,
                        ..Default::default()
                    }
                });
            return mouse_area(content)
                .on_press(Msg::GrabPin(pin))
                .on_enter(Msg::HoverPin(pin, true))
                .on_exit(Msg::HoverPin(pin, false))
                .on_release(Msg::DropPin(Some(pin)))
                .interaction(if moving {
                    iced::mouse::Interaction::Grabbing
                } else {
                    iced::mouse::Interaction::Grab
                })
                .into();
        }
        button(tile)
            .width(75)
            .height(TILE_HEIGHT)
            .padding([4, 1])
            .style(selectable(selected))
            .on_press(Msg::Launch(item.clone()))
            .into()
    }

    fn tiles(
        &self,
        start: usize,
        items: &[Item],
        pin_start: Option<usize>,
    ) -> Element<'static, Msg> {
        let mut rows = column![].spacing(ROW_GAP);
        for (row_index, chunk) in items.chunks(COLUMNS).enumerate() {
            let mut tiles = row![].spacing(7);
            for (col, item) in chunk.iter().enumerate() {
                let i = row_index * COLUMNS + col;
                tiles = tiles.push(pointer::target(
                    context_menu::Target::Entry(start + i),
                    self.tile(start + i, item, pin_start.map(|base| base + i)),
                ));
            }
            rows = rows.push(tiles.height(TILE_HEIGHT));
        }
        rows.into()
    }

    pub(super) fn home(&self) -> Element<'_, Msg> {
        let mut rows = column![].spacing(3);
        for group in self.library.home(&self.state) {
            let section = group.shelf;
            let count = group.total;
            let pinned = section == Shelf::Pinned;
            let symbol = if pinned {
                "pin"
            } else if section == Shelf::Recent {
                "recent"
            } else {
                "grid"
            };
            let mut header = row![
                style::accent_icon(symbol, 15),
                text(section.title()).font(BOLD).size(13)
            ]
            .spacing(9)
            .align_y(Center);
            if pinned {
                if count == 0 {
                    header = header.push(hint(tr("右键选择「固定到首页」，或拖入文件和文件夹")));
                } else if count > MAX_PINS {
                    header = header.push(
                        text(trf!("共 {} 项，显示前 {} 项", count, MAX_PINS))
                            .size(12)
                            .style(secondary),
                    );
                } else {
                    header = header.push(
                        text(format!("{count} / {MAX_PINS}"))
                            .size(12)
                            .style(secondary),
                    );
                }
            }
            header = header.push(space());
            if pinned && count > 0 {
                header = header.push(self.edit_pins_button());
            } else {
                let more = match section {
                    Shelf::Pinned => tr("选择应用").to_owned(),
                    Shelf::Tools => trf!("全部 {}", count),
                    _ => trf!("展开 {}", count),
                };
                header = header.push(
                    button(
                        row![text(more).size(12), glyph("next", 13)]
                            .spacing(3)
                            .align_y(Center),
                    )
                    .on_press(Msg::Browse(if count == 0 { Shelf::Apps } else { section }))
                    .padding([3, 6])
                    .style(soft),
                );
            }
            let mut block = column![container(header).width(Fill).height(27).padding([0, 6])];
            if !group.range.is_empty()
                && let Some(items) = self.items.get(group.range.clone())
            {
                block = block.push(self.tiles(group.range.start, items, pinned.then_some(0)));
            } else if pinned {
                block = block.push(Space::new().height(TILE_HEIGHT));
            }
            rows = rows.push(block);
        }
        container(rows).width(Fill).center_y(Fill).into()
    }

    fn edit_pins_button(&self) -> Element<'static, Msg> {
        button(
            row![glyph("sort", 15), text(tr("整理")).size(13)]
                .spacing(6)
                .align_y(Center),
        )
        .padding([4, 7])
        .style(soft)
        .on_press(Msg::EditPins)
        .into()
    }

    pub(super) fn grid(&self, section: Shelf) -> Element<'_, Msg> {
        let mut tabs = row![].spacing(5).align_y(Center);
        for s in Shelf::ALL {
            tabs = tabs.push(
                button(text(s.title()).size(13))
                    .on_press(Msg::Browse(s))
                    .padding([6, 9])
                    .style(selectable(s == section)),
            )
        }
        tabs = tabs.push(space());
        if section == Shelf::Pinned && !self.items.is_empty() {
            tabs = tabs.push(self.edit_pins_button());
        }
        if section == Shelf::Plugins {
            tabs = tabs.push(pill(tr("插件中心"), Msg::Section(Section::Plugins)))
        }
        let mut grid = column![container(tabs).center_y(42).width(Fill)].spacing(9);
        if self.items.is_empty() {
            let info = match section {
                Shelf::Pinned => tr("右键点击应用或工具，选择「固定到首页」"),
                Shelf::Recent => tr("打开应用或工具后，最近记录会显示在这里"),
                Shelf::Plugins => tr("前往插件中心管理插件"),
                _ if self.apps_loading => tr("正在查找本地应用…"),
                _ => tr("没有可显示的项目"),
            };
            grid = grid.push(container(hint(info)).center(Fill))
        } else {
            grid = grid.push(self.tiles(
                self.offset,
                self.visible_items(),
                (section == Shelf::Pinned).then_some(self.offset),
            ));
        }
        grid.into()
    }
}
