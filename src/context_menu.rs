//! 图标右键菜单。仅记录点中的项目，选择操作后再分发给原有的启动、固定和整理逻辑。
use super::*;
use iced::{
    Center, Fill, Point, Shadow, Vector,
    widget::{
        Space, button, column, container, mouse_area, opaque, pin, responsive, row, stack, text,
    },
};
use style::{glyph, line, palette, secondary};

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
                glyph(icon, 16),
                text(title).size(13),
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
            .style(|theme: &Theme| {
                let p = palette(theme);
                container::Style {
                    background: Some(p.bg.into()),
                    text_color: Some(p.fg),
                    border: style::border(p.border, 10.),
                    shadow: Shadow {
                        color: iced::Color::BLACK.scale_alpha(
                            if theme.extended_palette().is_dark {
                                0.44
                            } else {
                                0.16
                            },
                        ),
                        offset: Vector::new(0., 3.),
                        blur_radius: 14.,
                    },
                    ..Default::default()
                }
            });
        let x = axis(self.position.x, MENU_WIDTH, size.width);
        let y = axis(self.position.y, height as f32, size.height);
        pin(opaque(menu)).position(Point::new(x, y)).into()
    }
}

// 优先向右下展开，靠边时翻转，短窗口则将整个菜单限制在可见区域。
fn axis(cursor: f32, span: f32, available: f32) -> f32 {
    let end = (available - span - 8.).max(8.);
    let start = if cursor + 3. <= end {
        cursor + 3.
    } else {
        cursor - span - 3.
    };
    start.round().clamp(8., end)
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

#[test]
fn flips_near_edges_and_stays_inside_compact_windows() {
    assert_eq!(axis(30., MENU_WIDTH, 760.), 33.);
    assert_eq!(axis(730., MENU_WIDTH, 760.), 519.);
    for h in [202., 250., 426., 514.] {
        for y in [0., 12., 124., h - 1.] {
            let top = axis(y, 180., h);
            assert!(top >= 8. && top + 180. <= h - 8.);
        }
    }
}

#[test]
fn context_clicks_cannot_trigger_the_underlying_button() {
    use iced::{
        Event, Rectangle, Renderer,
        advanced::{Layout, Shell, clipboard, layout, widget::Tree},
        mouse::{Button, Cursor, Event as Mouse},
    };
    // 将原生同类事件直接送入实际组件树，不操作系统鼠标和用户的应用。
    let position = Point::new(40., 40.);
    let target = Target::Entry(2);
    let menu = Menu {
        position,
        target,
        item: tool_item("calendar"),
        actions: vec![Open, Pin],
        highlight: None,
    };
    let renderer = Renderer::new(style::FONT, 14.into());
    let click = |popup, point, which| {
        let base = pointer::target(
            target,
            button("日历")
                .width(Fill)
                .height(Fill)
                .on_press(Msg::Submit),
        );
        let mut view = Menu::layer(popup, base);
        let mut tree = Tree::new(&view);
        let size = Size::new(480., 280.);
        let layout = view.as_widget_mut().layout(
            &mut tree,
            &renderer,
            &layout::Limits::new(Size::ZERO, size),
        );
        let mut messages = Vec::new();
        for event in [
            Mouse::CursorMoved { position: point },
            Mouse::ButtonPressed(which),
            Mouse::ButtonReleased(which),
        ] {
            view.as_widget_mut().update(
                &mut tree,
                &Event::Mouse(event),
                Layout::new(&layout),
                Cursor::Available(point),
                &renderer,
                &mut clipboard::Null,
                &mut Shell::new(&mut messages),
                &Rectangle::with_size(size),
            );
        }
        messages
    };
    assert!(matches!(
        click(None, position, Button::Left).as_slice(),
        [Msg::Submit]
    ));
    assert!(
        matches!(click(None, position, Button::Right).as_slice(), [Msg::MenuAt(t, p)] if *t == target && *p == position)
    );
    let outside = Point::new(310., 110.);
    assert!(matches!(
        click(Some(&menu), outside, Button::Left).as_slice(),
        [Msg::CloseMenu]
    ));
    assert!(
        matches!(click(Some(&menu), outside, Button::Right).as_slice(), [Msg::MenuAt(_, p)] if *p == outside)
    );
    let commands = click(Some(&menu), Point::new(90., 104.), Button::Left);
    assert!(
        matches!(
            commands.as_slice(),
            [Msg::MenuHover(Pin), Msg::MenuPick(Pin)]
        ),
        "{commands:?}"
    );
}
