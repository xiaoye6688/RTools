//! 用隔离配置验证固定项修改和取消操作。

use crate::launcher::library::{Shelf, tool_item};
use crate::launcher::{Launcher, Msg, Page, WIDTH, context_menu, home_height};
use iced::keyboard::{Key, key::Named};
use iced::{Task, keyboard};

impl Launcher {
    // 使用测试配置验证右键只选中，只有确认菜单命令后才能改动固定项。
    pub(super) fn check_context_menu(&mut self) {
        use context_menu::{Action::*, Target::Entry};
        let old = self.state.pins.clone();
        let index = self.library.home(&self.state)[2].range.end - 1;
        let open = Msg::MenuAt(Entry(index), iced::Point::new(705., 329.));
        let _ = self.handle(open.clone());
        assert_eq!(self.state.pins, old);
        let _ = self.menu_key(&Key::Named(Named::Escape), keyboard::Modifiers::empty());
        assert!(self.visible && self.menu.is_none());
        let _ = self.handle(open);
        for key in [Named::ArrowDown, Named::ArrowDown, Named::Enter] {
            let _ = self.menu_key(&Key::Named(key), keyboard::Modifiers::empty());
        }
        assert_eq!(self.state.pins.len(), old.len() + 1);
        assert_eq!(self.items[self.selected], *self.state.pins.last().unwrap());
        let _ = self.handle(Msg::MenuAt(Entry(self.selected), iced::Point::ORIGIN));
        let _ = self.handle(Msg::MenuPick(Unpin));
        assert_eq!(rtools_store::load().pins, old);
    }

    pub(super) fn check_home_pins(&mut self) {
        let original = self.state.pins.clone();
        let first = self.library.home(&self.state)[1].range.start;
        let _ = self.select(first + 8);
        let _ = self.handle(Msg::Key(
            Key::Named(Named::ArrowDown),
            keyboard::Modifiers::empty(),
        ));
        assert_eq!(self.items[self.selected], original[9]);
        for (from, to) in [(9, 0), (0, 9)] {
            let _ = self.handle(Msg::GrabPin(from));
            let _ = self.handle(Msg::HoverPin(to, true));
            let _ = self.handle(Msg::DropPin(Some(to)));
            assert_eq!(self.selected, first + to);
            assert_eq!(self.items[self.selected], original[9]);
        }
        let _ = self.handle(Msg::Pin(original[9].clone()));
        assert_eq!(self.window_size(), (WIDTH, home_height(9)));
        let _ = self.handle(Msg::Pin(original[9].clone()));
        assert_eq!(self.state.pins, original);
        for id in [
            "focus",
            "ocr",
            "image",
            "clipboard",
            "archive",
            "snippets",
            "emoji",
            "monitor",
        ] {
            let _ = self.handle(Msg::Pin(tool_item(id)));
        }
        let _ = self.handle(Msg::Pin(tool_item("system-info")));
        assert_eq!(self.state.pins.len(), 18);
        assert_eq!(rtools_store::load().pins, self.state.pins);
        assert!(self.notice.is_some());
        let _ = self.handle(Msg::Dismiss);
        let _ = self.select(self.items.len() - 1);
        assert_eq!(self.offset, 0);
        assert_eq!(self.visible_items(), self.items);
    }

    pub(super) fn check_pin_editor(&mut self) {
        use keyboard::Modifiers;
        let original = self.state.pins.clone();
        let send = |app: &mut Self, msg| {
            let _ = app.update(msg);
        };
        // 单击选择不会启动工具。调整顺序、取消固定都要等到完成后才写盘。
        send(self, Msg::GrabPin(2));
        send(self, Msg::DropPin(Some(2)));
        assert_eq!(self.page, Page::Shelf(Shelf::Pinned));
        assert_eq!(self.selected, 2);
        send(self, Msg::GrabPin(2));
        send(self, Msg::HoverPin(4, true));
        send(self, Msg::DropPin(Some(4)));
        assert_eq!(self.items[4], original[2]);
        send(
            self,
            Msg::Key(Key::Named(Named::Delete), Modifiers::empty()),
        );
        assert!(!self.items.contains(&original[2]));
        assert_eq!(rtools_store::load().pins, original);
        send(
            self,
            Msg::Key(Key::Named(Named::Escape), Modifiers::empty()),
        );
        assert_eq!(self.items, original);

        send(self, Msg::EditPins);
        send(self, Msg::Pin(tool_item("calendar")));
        send(self, Msg::GrabPin(8));
        send(self, Msg::DropPin(Some(8)));
        send(
            self,
            Msg::Key(Key::Named(Named::ArrowRight), Modifiers::SHIFT),
        );
        assert_eq!(self.offset, 0);
        assert_eq!(self.selected, 9);
        assert_eq!(self.visible_items()[9], original[8]);
        send(self, Msg::Key(Key::Named(Named::Enter), Modifiers::empty()));
        assert!(self.pin_editor.is_none());
        assert_eq!(rtools_store::load().pins[9], original[8]);
        send(self, Msg::Pin(tool_item("calendar")));
        assert_eq!(rtools_store::load().pins, original);
    }

    pub(super) fn exercise_pin_drag(&mut self) -> Task<Msg> {
        let _ = self.handle(Msg::CloseMenu);
        let original = self.state.pins.clone();
        let _ = self.update(Msg::GrabPin(0));
        let _ = self.update(Msg::HoverPin(1, true));
        let _ = self.update(Msg::DropPin(Some(1)));
        assert_eq!(self.state.pins[1], original[0]);
        assert_eq!(self.page, Page::Shelf(Shelf::Pinned));
        let _ = self.update(Msg::Shift(1, -1));
        assert_eq!(self.state.pins, original);
        assert_eq!(rtools_store::load().pins, original);
        let _ = self.update(Msg::GrabPin(0));
        let _ = self.update(Msg::HoverPin(0, false));
        let _ = self.update(Msg::DropPin(Some(0)));
        assert_eq!(self.page, Page::Shelf(Shelf::Pinned));
        self.update(Msg::EditPins)
    }

    pub(super) fn show_home_with_pins(&mut self, keep: usize) -> Task<Msg> {
        if self.menu.is_some() {
            let original = self.state.pins.clone();
            let _ = self.handle(Msg::MenuPick(context_menu::Action::Unpin));
            assert_eq!(self.items.len(), original.len() - 1);
            assert_eq!(rtools_store::load().pins, original);
        }
        if self.pin_editor.is_none() {
            let _ = self.start_pins();
        }
        for index in (keep..self.items.len()).rev() {
            let _ = self.handle(Msg::Pin(self.items[index].clone()));
        }
        let action = self.finish_pins(true);
        assert_eq!(self.page, Page::Home);
        assert_eq!(self.state.pins.len(), keep);
        assert_eq!(self.window_size(), (WIDTH, home_height(keep)));
        action
    }
}
