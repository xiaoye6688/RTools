//! 工具内优先处理当前层，再把导航交回启动器。复制只使用面板允许的结果。
use crate::launcher::{Launcher, Msg, Page};
use crate::{history, monitor, organizer, snippets, toolkit};
use iced::{
    Element, Event, Length, Rectangle, Renderer, Size, Task, Theme,
    advanced::{Clipboard, Layout, Shell, Widget, layout, renderer, widget::Tree},
    keyboard::{self, Key, Modifiers, key::Named},
    mouse,
    widget::{operation, stack},
};

fn copies_result(key: &Key, mods: Modifiers) -> bool {
    matches!(key.as_ref(), Key::Character("c" | "C"))
        && mods == (Modifiers::COMMAND | Modifiers::SHIFT)
}

// 多行和单行编辑器都会把带 Shift 的复制键当成普通复制。
// Stack 从顶层分发事件。这里只阻止原文写入，窗口订阅仍统一执行一次结果复制。
struct ReserveCopy;

impl Widget<Msg, Theme, Renderer> for ReserveCopy {
    fn size(&self) -> Size<Length> {
        Size::new(Length::Shrink, Length::Shrink)
    }

    fn layout(&mut self, _: &mut Tree, _: &Renderer, _: &layout::Limits) -> layout::Node {
        layout::Node::new(Size::ZERO)
    }

    fn update(
        &mut self,
        _: &mut Tree,
        event: &Event,
        _: Layout<'_>,
        _: mouse::Cursor,
        _: &Renderer,
        _: &mut dyn Clipboard,
        shell: &mut Shell<'_, Msg>,
        _: &Rectangle,
    ) {
        if let Event::Keyboard(keyboard::Event::KeyPressed { key, modifiers, .. }) = event
            && copies_result(key, *modifiers)
        {
            shell.capture_event();
        }
    }

    fn draw(
        &self,
        _: &Tree,
        _: &mut Renderer,
        _: &Theme,
        _: &renderer::Style,
        _: Layout<'_>,
        _: mouse::Cursor,
        _: &Rectangle,
    ) {
    }
}

impl Launcher {
    pub(in crate::launcher) fn tool_content(body: Element<'_, Msg>) -> Element<'_, Msg> {
        stack![body, Element::new(ReserveCopy)].into()
    }

    pub(super) fn tool_back_action(&self) -> Option<Msg> {
        let Page::Tool(id) = self.page else {
            return None;
        };
        match id {
            "memo" | "todo" => self.notes.back_action().map(Msg::Organizer),
            "clipboard" if self.history.is_some() => self.clips.back_action().map(Msg::History),
            "snippets" | "emoji" => self.snippets.back_action().map(Msg::Snippets),
            "calendar" => self.productivity.calendar_back().map(Msg::Productivity),
            "archive" => self.archives.back_action().map(Msg::Archives),
            "monitor" => self.monitor.back_action().map(Msg::Monitor),
            "screenshot" | "qr-code" => self.tools.cancel_save_action().map(Msg::Toolkit),
            _ => None,
        }
    }

    fn tool_search(&self, id: &str) -> Option<Task<Msg>> {
        let field = match id {
            "memo" | "todo" => organizer::SEARCH,
            "clipboard" if self.history.is_some() => history::SEARCH,
            "snippets" | "emoji" => snippets::QUERY,
            "monitor" => monitor::SEARCH,
            _ => return None,
        };
        Some(operation::focus(field).chain(operation::select_all(field)))
    }

    // Ctrl/Cmd+C 保留给编辑器里的选区。加 Shift 时才复制整个结果。
    pub(in crate::launcher) fn result_copy(&self, id: &str) -> Option<Msg> {
        match id {
            "ocr" => self.pictures.copy_action().map(Msg::Pictures),
            "snippets" => self.snippets.copy_action().map(Msg::Snippets),
            "clipboard" => self
                .clips
                .preview_copy(self.history.as_ref()?)
                .map(Msg::History),
            _ => self.tools.copy_action().map(Msg::Toolkit),
        }
    }

    pub(super) fn tool_key(&mut self, id: &str, key: &Key, mods: Modifiers) -> Option<Task<Msg>> {
        let event = match key.as_ref() {
            Key::Character("f" | "F") if mods == Modifiers::COMMAND => return self.tool_search(id),
            _ if copies_result(key, mods) => self.result_copy(id)?,
            Key::Named(Named::F5) if mods.is_empty() => match id {
                "monitor" => Msg::Monitor(monitor::Msg::Refresh),
                "system-info" => Msg::Toolkit(toolkit::Msg::Run),
                _ => return None,
            },
            _ => return None,
        };
        Some(self.handle(event))
    }
}

#[cfg(test)]
mod tests;
