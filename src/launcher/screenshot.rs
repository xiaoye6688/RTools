//! 单次截图会话。冻结原图和交互窗口一起释放，传给其他工具的只有用户确认的选区。
mod export;
mod input;
mod selection;
#[cfg(test)]
mod tests;
mod view;

use super::{Launcher, Msg, Page, library::tool_item, search_title};
use crate::{task::blocking, toolkit};
use iced::{
    Point, Rectangle, Size, Task,
    keyboard::{Key, key::Named},
    widget::image::Handle,
    window,
};
use rtools_desktop as desktop;
use selection::Selection;

pub(super) const TITLE: &str = "RTools · Capture";

#[derive(Clone, Copy, Debug, Eq, PartialEq)]
pub(super) enum Command {
    Copy,
    Save,
    Qr,
    Ocr,
    Convert,
}

#[derive(Clone)]
pub(super) enum ResultAction {
    Dismiss,
    Cancel,
    Retry,
    Reader(toolkit::Output),
    Picture(&'static str, Vec<u8>),
    Error(String),
}

#[derive(Clone)]
pub(super) enum Event {
    Hidden(window::Id, window::Mode),
    Frozen(usize, Result<Handle, String>),
    Press(Point, Size),
    Drag(Point),
    Release(Point),
    Full(Size),
    Cancel,
    Run(Command),
    Exported(window::Id, Result<ResultAction, String>),
    Resume(ResultAction),
}

#[derive(Default)]
pub(super) struct Session {
    pub editor: Option<Editor>,
    main: Option<(window::Id, window::Mode)>,
}

pub(super) struct Editor {
    pub id: window::Id,
    display: usize,
    frame: Handle,
    selection: Selection,
    monitor: Rectangle,
    error: Option<String>,
    busy: bool,
    focused: bool,
}

impl Editor {
    fn new(id: window::Id, display: usize, frame: Handle, offscreen: bool) -> Self {
        Self {
            id,
            display,
            frame,
            selection: Selection::default(),
            monitor: if offscreen {
                Rectangle::with_size(Size::new(1., 1.))
            } else {
                Self::monitor_at(None)
            },
            error: None,
            busy: false,
            focused: false,
        }
    }

    fn pixels(&self) -> Option<Rectangle<u32>> {
        let Handle::Rgba { width, height, .. } = &self.frame else {
            return None;
        };
        self.selection.pixels(*width, *height)
    }

    fn monitor_at(_position: Option<(f32, f32)>) -> Rectangle {
        #[cfg(windows)]
        let (x, y, width, height) = desktop::capture_monitor(_position);
        #[cfg(not(windows))]
        let (x, y, width, height) = (0., 0., 1., 1.);
        Rectangle {
            x,
            y,
            width,
            height,
        }
    }

    fn monitor_bounds(&self, size: Size) -> Rectangle {
        Rectangle {
            x: self.monitor.x * size.width,
            y: self.monitor.y * size.height,
            width: self.monitor.width * size.width,
            height: self.monitor.height * size.height,
        }
    }

    fn window_event(&mut self, event: iced::Event) -> Option<Event> {
        match event {
            iced::Event::Window(window::Event::CloseRequested) => Some(Event::Cancel),
            iced::Event::Window(window::Event::Focused) => {
                self.focused = true;
                None
            }
            iced::Event::Window(window::Event::Unfocused) if self.focused && !self.busy => {
                Some(Event::Cancel)
            }
            iced::Event::Keyboard(iced::keyboard::Event::KeyPressed {
                key,
                modifiers,
                repeat: false,
                ..
            }) => match key.as_ref() {
                Key::Named(Named::Escape) => Some(Event::Cancel),
                Key::Named(Named::Enter) => Some(Event::Run(Command::Copy)),
                Key::Character("c" | "C") if modifiers.command() => Some(Event::Run(Command::Copy)),
                Key::Character("s" | "S") if modifiers.command() => Some(Event::Run(Command::Save)),
                _ => None,
            },
            _ => None,
        }
    }
}

impl Launcher {
    pub(super) fn screen_window_event(&mut self, event: iced::Event) -> Task<Msg> {
        self.shot
            .editor
            .as_mut()
            .and_then(|editor| editor.window_event(event))
            .map_or_else(Task::none, |event| self.screen_event(event))
    }

    pub(super) fn start_screenshot(&mut self) -> Task<Msg> {
        let display = desktop::capture_display();
        self.capture_after_hide(
            move || {
                let frame = rtools_utilities::capture_frame(display)?;
                Ok(Handle::from_rgba(frame.width, frame.height, frame.rgba))
            },
            move |r| Msg::Screen(Event::Frozen(display, r)),
        )
    }

    pub(super) fn capture_after_hide<T: Send + 'static>(
        &mut self,
        capture: impl FnOnce() -> Result<T, String> + Send + 'static,
        done: impl FnOnce(Result<T, String>) -> Msg + Send + 'static,
    ) -> Task<Msg> {
        if self.capturing || self.smoke.is_some() {
            return Task::none();
        }
        self.capturing = true;
        self.visible = false;
        self.focused = false;
        desktop::hide(search_title());
        let work = blocking(capture, done);
        let Some(id) = self.main_window else {
            return work;
        };
        // 不唤起原本已最小化的主窗口。隐藏指令先提交，平台截屏还有桌面合成等待。
        window::is_minimized(id)
            .then(move |minimized| {
                if minimized == Some(true) {
                    return Task::none();
                }
                window::mode(id).then(move |mode| {
                    if mode == window::Mode::Hidden {
                        return Task::none();
                    }
                    window::set_mode(id, window::Mode::Hidden)
                        .chain(Task::done(Msg::Screen(Event::Hidden(id, mode))))
                })
            })
            .chain(work)
    }

    pub(super) fn restore_main(&mut self, next: Msg) -> Task<Msg> {
        let done = Task::done(next);
        if let Some((id, mode)) = self.shot.main.take()
            && self.main_window == Some(id)
        {
            return window::set_mode(id, mode).chain(done);
        }
        done
    }

    pub(super) fn main_was_hidden(&self) -> bool {
        self.shot.main.is_some()
    }

    pub(super) fn screen_ready(&mut self, id: window::Id) -> Task<Msg> {
        if self.offscreen {
            return Task::none();
        }
        let Some(editor) = self.shot.editor.as_ref().filter(|e| e.id == id) else {
            return Task::none();
        };
        match desktop::show_capture(TITLE, editor.display) {
            Ok(()) => window::gain_focus(id),
            Err(reason) => self.end_screen(ResultAction::Error(reason)),
        }
    }

    pub(super) fn screen_event(&mut self, event: Event) -> Task<Msg> {
        match event {
            Event::Hidden(id, mode) => self.shot.main = Some((id, mode)),
            Event::Frozen(display, result) if self.capturing => {
                let frame = match result {
                    Ok(frame) => frame,
                    Err(e) => return self.end_screen(ResultAction::Error(e)),
                };
                let (id, open) = window::open(window::Settings {
                    visible: false,
                    decorations: false,
                    resizable: false,
                    level: window::Level::AlwaysOnTop,
                    exit_on_close_request: false,
                    #[cfg(windows)]
                    platform_specific: window::settings::PlatformSpecific {
                        skip_taskbar: true,
                        ..Default::default()
                    },
                    ..Default::default()
                });
                self.shot.editor = Some(Editor::new(id, display, frame, self.offscreen));
                return open.map(Msg::Ready);
            }
            Event::Exported(id, result) => return self.exported(id, result),
            Event::Resume(result) => return self.resume_screen(result),
            other => {
                let Some(editor) = self.shot.editor.as_mut().filter(|e| !e.busy) else {
                    return Task::none();
                };
                match other {
                    Event::Press(p, size) => {
                        editor.error = None;
                        editor.selection.press(p, size);
                    }
                    Event::Drag(p) => editor.selection.update(p, false),
                    Event::Release(p) => {
                        editor.selection.update(p, true);
                        let size = editor.selection.size;
                        if !self.offscreen {
                            editor.monitor =
                                Editor::monitor_at(Some((p.x / size.width, p.y / size.height)));
                        }
                    }
                    Event::Full(size) => {
                        editor.selection.full(size);
                        if !self.offscreen {
                            editor.monitor = Editor::monitor_at(None);
                        }
                    }
                    Event::Run(cmd) if self.smoke.is_none() || cmd == Command::Qr => {
                        return editor.export(cmd);
                    }
                    Event::Cancel => return self.end_screen(ResultAction::Cancel),
                    _ => {}
                }
            }
        }
        Task::none()
    }

    fn end_screen(&mut self, result: ResultAction) -> Task<Msg> {
        let close = self
            .shot
            .editor
            .take()
            .map_or_else(Task::none, |e| window::close(e.id));
        close.chain(self.restore_main(Msg::Screen(Event::Resume(result))))
    }

    fn resume_screen(&mut self, result: ResultAction) -> Task<Msg> {
        self.capturing = false;
        let next = match result {
            ResultAction::Cancel if self.tools.screenshot_bytes().is_some() => Task::none(),
            ResultAction::Dismiss | ResultAction::Cancel | ResultAction::Retry => {
                self.hide();
                return Task::none();
            }
            ResultAction::Reader(original) => {
                let Some(scan) = self.tools.read_captured_qr(original) else {
                    return Task::none();
                };
                self.page = Page::Tool("qr-code");
                self.state.record(tool_item("qr-code"));
                self.persist();
                scan.map(Msg::Toolkit)
            }
            ResultAction::Picture(target, png) => {
                let open = self.launch(tool_item(target));
                Task::batch([open, self.pictures.open_screenshot(png).map(Msg::Pictures)])
            }
            ResultAction::Error(e) => self.tools.captured(Err(e)).map(Msg::Toolkit),
        };
        Task::batch([self.show(), next])
    }
}
