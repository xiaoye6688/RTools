//! 图标右键菜单。仅记录点中的项目，选择操作后再分发给原有的启动、固定和整理逻辑。

use super::library::{Match, Shelf, tool_item};
use super::{Launcher, Msg, Page, Section, links};
use crate::style::{self, glyph, line, pointer::axis, secondary};
use iced::keyboard::{Key, key::Named};
use iced::{
    Center, Fill, Point,
    widget::{
        Space, button, column, container, mouse_area, opaque, pin, responsive, row, stack, text,
    },
};
use iced::{Element, Size, Task, keyboard, window};
use rtools_i18n::tr;
use rtools_store::Item;
use std::path::Path;

const MENU_WIDTH: f32 = 208.;
const ITEM_HEIGHT: u32 = 32;
const PADDING: u16 = 5;
const SEPARATOR: u32 = 9;

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Target {
    Entry(usize),
    Workspace(&'static str),
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Action {
    Open,
    CopyResult,
    Pin,
    Unpin,
    First,
    Earlier,
    Later,
    Organize,
    Reveal,
    CopyPath,
    CopyUrl,
    Forget,
}

use Action::*;

impl Action {
    fn label(self) -> (&'static str, &'static str, &'static str) {
        let mac = cfg!(target_os = "macos");
        let toggle = if mac { "⌘ P" } else { "Ctrl P" };
        match self {
            Open => ("open", "打开", "Enter"),
            CopyResult => ("copy", "复制结果", "Enter"),
            Pin => ("pin", "固定到首页", toggle),
            Unpin => ("unpin", "取消固定", toggle),
            First => ("first", "移到首位", ""),
            Earlier => ("back", "前移", "Shift ←"),
            Later => ("forward", "后移", "Shift →"),
            Organize => ("sort", "整理固定项", ""),
            Reveal if mac => ("folder", "在访达中显示", "⌘ O"),
            Reveal => ("folder", "打开文件位置", "Ctrl O"),
            CopyPath => ("copy", "复制路径", ""),
            CopyUrl => ("copy", "复制链接", ""),
            Forget => ("forget", "从最近使用中移除", ""),
        }
    }

    fn divider(self) -> bool {
        matches!(self, Pin | Unpin | Reveal | CopyUrl | Forget)
    }
}

pub struct Menu {
    pub target: Target,
    item: Item,
    position: Point,
    pub actions: Vec<Action>,
    pub highlight: Option<Action>,
}

impl Menu {
    fn step(&mut self, down: bool) {
        let n = self.actions.len();
        let current = self.actions.iter().position(|a| Some(*a) == self.highlight);
        let next = if down {
            current.map_or(0, |i| (i + 1) % n)
        } else {
            current.unwrap_or(0).checked_sub(1).unwrap_or(n - 1)
        };
        self.highlight = Some(self.actions[next]);
    }

    pub(super) fn layer<'a>(menu: Option<&'a Menu>, base: Element<'a, Msg>) -> Element<'a, Msg> {
        // 底层组件始终在同一位置，保留搜索框的焦点和光标。右键可以切换到另一项。
        let mut layers = stack![mouse_area(base).on_right_press(Msg::CloseMenu)];
        if let Some(menu) = menu {
            let outside = mouse_area(Space::new().width(Fill).height(Fill))
                .on_press(Msg::CloseMenu)
                .on_middle_press(Msg::CloseMenu)
                .on_scroll(|_| Msg::CloseMenu);
            layers = layers
                .push(outside)
                .push(responsive(move |size| menu.view(size)));
        }
        layers.into()
    }

    fn view(&self, size: Size) -> Element<'static, Msg> {
        let mut rows = column![];
        let mut height = u32::from(PADDING) * 2;
        for (i, &action) in self.actions.iter().enumerate() {
            if i > 0 && action.divider() {
                rows = rows.push(container(line()).center_y(SEPARATOR).padding([0, 5]));
                height += SEPARATOR;
            }
            let (icon, title, shortcut) = action.label();
            let selected = self.highlight == Some(action);
            let content = row![
                if selected {
                    style::accent_icon(icon, 16)
                } else {
                    glyph(icon, 16)
                },
                text(tr(title)).size(13),
                Space::new().width(Fill),
                text(shortcut).style(secondary).size(12)
            ]
            .align_y(Center)
            .spacing(10);
            let control = button(container(content).center_y(Fill))
                .style(move |theme, _| style::selectable(selected)(theme, button::Status::Active))
                .width(Fill)
                .height(ITEM_HEIGHT)
                .padding([0, 10])
                .on_press(Msg::MenuPick(action));
            rows = rows.push(mouse_area(control).on_enter(Msg::MenuHover(action)));
            height += ITEM_HEIGHT;
        }
        let menu = container(rows)
            .width(MENU_WIDTH)
            .padding(PADDING)
            .style(style::popup);
        let x = axis(self.position.x, MENU_WIDTH, size.width);
        let y = axis(self.position.y, height as f32, size.height);
        let at = Point::new(x, y);
        menu_layers(at, height as f32, opaque(menu))
    }
}

// 普通背景会遵循每一帧的裁剪范围。投影不参与命中测试，只有菜单本身阻止点击穿透。
fn menu_layers(at: Point, height: f32, menu: Element<'static, Msg>) -> Element<'static, Msg> {
    let mut layers = stack![Space::new().width(Fill).height(Fill)];
    for (spread, alpha) in [
        (8., 0.008),
        (6., 0.015),
        (4., 0.024),
        (2., 0.035),
        (1., 0.045),
    ] {
        let shade = container(Space::new())
            .width(MENU_WIDTH + spread * 2.)
            .height(height + spread * 2.)
            .style(move |theme: &iced::Theme| {
                let alpha = if theme.extended_palette().is_dark {
                    alpha * 2.
                } else {
                    alpha
                };
                container::Style::default()
                    .background(iced::Color::BLACK.scale_alpha(alpha))
                    .border(iced::Border::default().rounded(10. + spread))
            });
        let corner = Point::new(at.x - spread, at.y + 3. - spread);
        layers = layers.push(pin(shade).position(corner));
    }
    layers.push(pin(menu).position(at)).into()
}

impl Launcher {
    pub(super) fn menu_for(&self, id: window::Id) -> Option<&Menu> {
        self.menu.as_ref().filter(|menu| match menu.target {
            Target::Entry(_) => id == self.window,
            Target::Workspace(_) => Some(id) == self.main_window,
        })
    }

    pub(super) fn show_menu(&mut self, target: Target, position: Point) -> Task<Msg> {
        let mut editing = false;
        let mut pinned_tile = None;
        let mut recent = false;
        let item = match target {
            Target::Workspace(id)
                if self.section == Section::Home && self.main_window.is_some() =>
            {
                tool_item(id)
            }
            Target::Entry(index) if self.visible && self.is_launcher() => {
                let Some(item) = self.items.get(index).cloned() else {
                    return Task::none();
                };
                self.pin_drag = None;
                self.pin_hover = None;
                self.selected = index;
                editing = self.pin_editor.is_some();
                if !self.searching() {
                    match self.page {
                        Page::Home if !editing => {
                            let [first, pins, _] = self.library.home(&self.state);
                            recent = first.shelf == Shelf::Recent && first.range.contains(&index);
                            if pins.range.contains(&index) {
                                pinned_tile = Some(index - pins.range.start);
                            }
                        }
                        Page::Shelf(Shelf::Pinned) => pinned_tile = Some(index),
                        Page::Shelf(Shelf::Recent) => recent = true,
                        _ => {}
                    }
                }
                item
            }
            _ => return Task::none(),
        };
        let mut actions = Vec::new();
        if editing {
            if self.selected > 0 {
                actions.extend([First, Earlier]);
            }
            if self.selected + 1 < self.items.len() {
                actions.push(Later);
            }
            actions.push(Unpin);
        } else if item.target.starts_with("copy:") {
            actions.push(CopyResult);
        } else if Match::parse(&item.target).is_some() {
            actions.push(Open);
        } else {
            actions.push(Open);
            actions.push(if self.state.is_pinned(&item.target) {
                Unpin
            } else {
                Pin
            });
            if let Some(i) = pinned_tile {
                if i > 0 {
                    actions.push(First);
                }
                actions.push(Organize);
            }
            if Path::new(&item.target).is_absolute() {
                actions.extend([Reveal, CopyPath]);
            } else if item.target.starts_with(links::PREFIX) {
                actions.push(CopyUrl);
            }
            if recent {
                actions.push(Forget);
            }
        }
        self.menu = Some(Menu {
            target,
            item,
            position,
            actions,
            highlight: None,
        });
        Task::none()
    }

    pub(super) fn menu_key(&mut self, key: &Key, mods: keyboard::Modifiers) -> Task<Msg> {
        let Some(menu) = &mut self.menu else {
            return Task::none();
        };
        let action = match key.as_ref() {
            Key::Named(Named::Escape) => return self.handle(Msg::CloseMenu),
            Key::Named(Named::ArrowUp | Named::ArrowDown) => {
                menu.step(*key == Key::Named(Named::ArrowDown));
                return Task::none();
            }
            Key::Named(Named::Enter) => menu.highlight.or_else(|| {
                menu.actions
                    .first()
                    .copied()
                    .filter(|a| matches!(a, Open | CopyResult))
            }),
            Key::Character("p" | "P") if mods.command() => menu
                .actions
                .iter()
                .copied()
                .find(|a| matches!(a, Pin | Unpin)),
            Key::Character("o" | "O") if mods.command() => Some(Reveal),
            Key::Named(Named::ArrowLeft) if mods.shift() => Some(Earlier),
            Key::Named(Named::ArrowRight) if mods.shift() => Some(Later),
            _ => None,
        };
        action.map_or_else(Task::none, |a| self.pick_menu(a))
    }

    pub(super) fn pick_menu(&mut self, action: Action) -> Task<Msg> {
        let Some(menu) = self.menu.take() else {
            return Task::none();
        };
        if !menu.actions.contains(&action) {
            return self.focus();
        }
        let item = menu.item;
        // 异步扫描可能替换当前行。只允许原目标执行菜单命令。
        if let Target::Entry(i) = menu.target
            && (self.selected != i || self.items.get(i) != Some(&item))
        {
            return self.focus();
        }
        let message = match action {
            Open | CopyResult => match menu.target {
                Target::Workspace(id) => Msg::QuickTool(id),
                _ => Msg::Launch(item),
            },
            Pin | Unpin => Msg::Pin(item),
            First => {
                let state = self
                    .pin_editor
                    .as_ref()
                    .map_or(&self.state, |edit| &edit.draft);
                if let Some(i) = state.pins.iter().position(|p| p.target == item.target) {
                    return self.reorder_pin(i, 0);
                }
                return Task::none();
            }
            Earlier => Msg::Shift(self.selected, -1),
            Later => Msg::Shift(self.selected, 1),
            Organize => Msg::EditPins,
            Reveal => Msg::Reveal(item),
            CopyPath | CopyUrl => {
                let value = item
                    .target
                    .strip_prefix(links::PREFIX)
                    .unwrap_or(&item.target);
                match rtools_clipboard::copy_text(value) {
                    Ok(()) => self.hide(),
                    Err(e) => self.notice = Some(e),
                }
                return Task::none();
            }
            Forget => Msg::Forget(item),
        };
        self.handle(message)
    }
}

#[cfg(test)]
mod tests;
