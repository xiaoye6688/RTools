//! 固定项整理只修改草稿，避免拖动、取消或窗口失焦时写入半成品。

use super::library::{COLUMNS, MAX_PINS, Shelf};
use super::views::shorten;
use super::{Launcher, Msg, Page, context_menu, pointer};
use crate::style::{self, BOLD, action, glyph, line, palette, pill, secondary, soft};
use iced::keyboard::{Key, key::Named};
use iced::{
    Center, Color, Fill,
    widget::{Column, button, column, container, mouse_area, row, text},
};
use iced::{Element, Task, Theme, keyboard};
use rtools_i18n::{tr, trf};
use rtools_store::{Item, State};

const COLS: usize = 3;
const CARD_WIDTH: u32 = 162;
const CARD_HEIGHT: u32 = 54;
const GAP: u32 = 10;
const SIDE: u16 = 16;
const INSET: u16 = 14;
const HEADER: u32 = 66;
const FOOTER: u32 = 50;

pub(super) fn size(count: usize) -> (u32, u32) {
    // 外边框和两条分隔线各占 1 点，空列表仍保留一行供撤销提示使用。
    let cols = COLS as u32;
    let rows = count.div_ceil(COLS).max(1) as u32;
    let width = 2 + u32::from(SIDE) * 2 + cols * CARD_WIDTH + (cols - 1) * GAP;
    let height = 4 + HEADER + FOOTER + u32::from(INSET) * 2 + rows * CARD_HEIGHT + (rows - 1) * GAP;
    (width, height)
}

#[test]
fn pin_windows_only_grow_at_row_boundaries() {
    use super::{ROW_GAP, TILE_HEIGHT, WIDTH, home_height};

    assert_eq!(home_height(0), home_height(1));
    assert_eq!(home_height(1), home_height(9));
    assert_eq!(home_height(10) - home_height(9), TILE_HEIGHT + ROW_GAP);
    assert_eq!(home_height(10), home_height(18));
    assert_eq!(home_height(18), home_height(19));
    assert!(size(1).0 < WIDTH);
    assert_eq!(size(1), size(3));
    assert!(size(4).1 > size(3).1);
    assert!(size(9).1 < size(18).1);
}

pub struct Editor {
    // 仅复制原始固定项，沿用 State 的路径去重和排序规则，显示名由应用索引提供。
    pub draft: State,
    original_selection: usize,
}

impl Launcher {
    pub(super) fn reorder_pin(&mut self, from: usize, to: usize) -> Task<Msg> {
        self.pin_drag = None;
        self.pin_hover = None;
        if let Some(editor) = &mut self.pin_editor {
            if editor.draft.move_pin(from, to) {
                self.selected = to;
                return self.refresh();
            }
        } else if self.state.move_pin(from, to) {
            let offset = if self.page == Page::Home {
                self.library.home(&self.state)[1].range.start
            } else {
                0
            };
            self.selected = offset + to;
            self.persist();
            return Task::batch([self.refresh(), self.focus()]);
        }
        Task::none()
    }

    pub(super) fn pin_key(&mut self, key: Key, mods: keyboard::Modifiers) -> Task<Msg> {
        let remove = matches!(key, Key::Named(Named::Delete | Named::Backspace))
            || (mods.command() && matches!(key.as_ref(), Key::Character("p" | "P")));
        if remove && let Some(item) = self.items.get(self.selected) {
            return self.handle(Msg::Pin(item.clone()));
        }
        let step = match key {
            Key::Named(Named::Escape) => return self.finish_pins(false),
            Key::Named(Named::Enter) => return self.finish_pins(true),
            Key::Named(Named::PageDown) => return self.handle(Msg::Turn(1)),
            Key::Named(Named::PageUp) => return self.handle(Msg::Turn(-1)),
            Key::Named(Named::ArrowLeft) => -1,
            Key::Named(Named::ArrowRight) => 1,
            Key::Named(Named::ArrowUp) => -(COLS as i32),
            Key::Named(Named::ArrowDown) => COLS as i32,
            _ => return Task::none(),
        };
        if mods.shift() {
            self.handle(Msg::Shift(self.selected, step))
        } else {
            self.select(self.selected.saturating_add_signed(step as isize))
        }
    }

    pub(super) fn start_pins(&mut self) -> Task<Msg> {
        if !matches!(self.page, Page::Home | Page::Shelf(Shelf::Pinned))
            || self.searching()
            || self.pin_editor.is_some()
        {
            return Task::none();
        }
        self.pin_editor = Some(Editor {
            draft: State {
                pins: self.state.pins.clone(),
                ..State::default()
            },
            original_selection: self.selected,
        });
        if self.page == Page::Home {
            let pins = &self.library.home(&self.state)[1].range;
            self.selected = if pins.contains(&self.selected) {
                self.selected - pins.start
            } else {
                0
            };
        }
        self.pin_drag = None;
        self.pin_hover = None;
        self.notice = None;
        self.refresh()
    }

    pub(super) fn finish_pins(&mut self, save: bool) -> Task<Msg> {
        let Some(editor) = self.pin_editor.take() else {
            return Task::none();
        };
        self.notice = None;
        if !save {
            self.selected = editor.original_selection;
        } else {
            if self.state.pins != editor.draft.pins {
                self.state.pins = editor.draft.pins;
                self.persist();
            }
            if self.page == Page::Home {
                let pins = &self.library.home(&self.state)[1].range;
                self.selected = if self.selected < pins.len() {
                    pins.start + self.selected
                } else {
                    0
                };
            }
        }
        self.pin_drag = None;
        self.pin_hover = None;
        Task::batch([self.refresh(), self.focus()])
    }

    pub(super) fn pin_editor_view(&self) -> Column<'_, Msg> {
        let count = self.items.len();
        let counter = if count > MAX_PINS {
            trf!("共 {} 项", count)
        } else {
            format!("{count} / {MAX_PINS}")
        };
        let tip = if let Some(notice) = &self.notice {
            text(shorten(notice, 48)).style(style::accent)
        } else if count > MAX_PINS {
            text(trf!("首页只显示前 {} 项，原有固定项已保留", MAX_PINS)).style(secondary)
        } else {
            text(tr("拖动排序，或按 Shift + 方向键移动")).style(secondary)
        };
        let title = column![
            row![
                text(tr("整理固定项")).font(BOLD).size(17),
                text(counter).size(12).style(secondary)
            ]
            .align_y(Center)
            .spacing(10),
            tip.size(12)
        ]
        .spacing(4);
        let header = row![
            mouse_area(container(title).width(Fill)).on_press(Msg::Drag),
            pill(tr("取消"), Msg::FinishPins(false)),
            action(tr("完成"), Msg::FinishPins(true))
        ]
        .align_y(Center)
        .spacing(10);
        let mut grid = column![].spacing(GAP);
        for (row_index, group) in self.visible_items().chunks(COLS).enumerate() {
            let mut cards = row![].spacing(GAP);
            for (col, item) in group.iter().enumerate() {
                let index = self.offset + row_index * COLS + col;
                cards = cards.push(pointer::target(
                    context_menu::Target::Entry(index),
                    self.pin_card(index, item),
                ));
            }
            grid = grid.push(cards);
        }
        let body: Element<Msg> = if self.items.is_empty() {
            container(
                text(tr("暂无固定项，点击取消可恢复原来的列表"))
                    .style(secondary)
                    .size(14),
            )
            .center(Fill)
            .into()
        } else {
            grid.width(Fill).into()
        };
        column![
            container(header)
                .center_y(HEADER)
                .width(Fill)
                .padding([0, SIDE]),
            line(),
            container(body)
                .width(Fill)
                .height(Fill)
                .padding([INSET, SIDE]),
            line(),
            container(self.pin_controls())
                .center_y(FOOTER)
                .width(Fill)
                .padding([0, SIDE])
        ]
    }

    fn pin_card(&self, index: usize, item: &Item) -> Element<'static, Msg> {
        let selected = self.selected == index;
        let hover = self.pin_hover == Some(index);
        let dragging = self.pin_drag.is_some();
        let destination = dragging && hover;
        let shortcut = if index < COLUMNS {
            let modifier = if cfg!(target_os = "macos") {
                "⌘"
            } else {
                "Ctrl"
            };
            format!("{modifier}  {}", index + 1)
        } else {
            trf!("第 {} 项", index + 1)
        };
        let label = column![
            text(shorten(&item.name, 11))
                .size(13)
                .font(BOLD)
                .wrapping(text::Wrapping::None),
            text(shortcut).size(11).style(secondary),
        ]
        .spacing(2);
        let mut content = row![self.icon(item, 28), container(label).width(Fill).clip(true)]
            .spacing(8)
            .align_y(Center);
        if selected || hover {
            content = content.push(glyph("grip", 14).style(|theme: &Theme, _| {
                iced::widget::svg::Style {
                    color: Some(palette(theme).muted),
                }
            }));
        }
        let card = container(content)
            .padding([0, 10])
            .center_y(CARD_HEIGHT)
            .width(CARD_WIDTH)
            .style(move |theme: &Theme| {
                let p = palette(theme);
                let highlight = destination || (selected && !dragging);
                let background = if highlight {
                    Color {
                        a: if destination { 0.16 } else { 0.08 },
                        ..p.accent
                    }
                } else if hover || selected {
                    p.hover
                } else {
                    p.field
                };
                container::Style {
                    background: Some(background.into()),
                    border: style::border(if highlight { p.accent } else { p.border }, 9.),
                    ..Default::default()
                }
            });
        mouse_area(card)
            .on_press(Msg::GrabPin(index))
            .on_enter(Msg::HoverPin(index, true))
            .on_exit(Msg::HoverPin(index, false))
            .on_release(Msg::DropPin(Some(index)))
            .interaction(if dragging {
                iced::mouse::Interaction::Grabbing
            } else {
                iced::mouse::Interaction::Grab
            })
            .into()
    }

    fn pin_controls(&self) -> Element<'_, Msg> {
        let mut bar = row![].align_y(Center).spacing(8);
        let count = self.items.len();
        if count > MAX_PINS {
            let page = self.offset / MAX_PINS + 1;
            let pages = count.div_ceil(MAX_PINS);
            bar = bar
                .push(
                    button(glyph("back", 15))
                        .style(soft)
                        .on_press_maybe((page > 1).then_some(Msg::Turn(-1))),
                )
                .push(text(format!("{page} / {pages}")).size(12).style(secondary))
                .push(
                    button(glyph("next", 15))
                        .style(soft)
                        .on_press_maybe((page < pages).then_some(Msg::Turn(1))),
                );
        }
        if self.pin_drag.is_some() {
            let tip = match self.pin_hover {
                Some(to) if to != self.selected => trf!("松开移到第 {} 位", to + 1),
                _ => tr("拖到目标位置松开，移出卡片可取消").into(),
            };
            return bar.push(text(tip).size(13).style(secondary)).into();
        }
        if let Some(item) = self.items.get(self.selected) {
            let move_button = |icon: &str, label: &'static str, dir: i32, enabled: bool| {
                button(
                    row![glyph(icon, 15), text(label).size(13)]
                        .spacing(5)
                        .align_y(Center),
                )
                .padding([7, 10])
                .style(|theme: &Theme, status| {
                    let mut style = soft(theme, status);
                    if status == button::Status::Disabled {
                        style.text_color = palette(theme).muted;
                    }
                    style
                })
                .on_press_maybe(enabled.then_some(Msg::Shift(self.selected, dir)))
            };
            if count <= MAX_PINS {
                bar = bar.push(
                    text(trf!("第 {} 项", self.selected + 1))
                        .size(12)
                        .style(secondary),
                );
            }
            bar = bar
                .push(
                    container(
                        text(shorten(&item.name, 44))
                            .size(13)
                            .wrapping(text::Wrapping::None),
                    )
                    .width(Fill)
                    .height(19)
                    .clip(true),
                )
                .push(move_button("back", tr("前移"), -1, self.selected > 0))
                .push(move_button(
                    "forward",
                    tr("后移"),
                    1,
                    self.selected + 1 < count,
                ))
                .push(
                    button(
                        row![glyph("unpin", 16), text(tr("取消固定")).size(13)]
                            .spacing(6)
                            .align_y(Center),
                    )
                    .padding([7, 10])
                    .style(soft)
                    .on_press(Msg::Pin(item.clone())),
                );
        }
        bar.into()
    }
}
