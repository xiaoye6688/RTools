//! 无窗口自检。只驱动应用自己的 Task 和组件树，不创建 winit 事件循环、托盘或系统窗口。
use super::{Launcher, Msg, Run, State, desktop};
use crate::style;
use iced::{
    Color, Renderer, Size, Task, Theme,
    advanced::{
        clipboard,
        graphics::Viewport,
        renderer,
        widget::{Operation, operation::Outcome},
    },
    futures::{StreamExt, stream::SelectAll},
    mouse::Cursor,
    window::{self, Id},
};
use iced_runtime::{Action, UserInterface, task, user_interface::Cache, window::Action as Window};
use std::{collections::HashMap, sync::mpsc, time::Duration};

// 使用与 Windows 默认验收画面相同的 125% 缩放，结果不依赖当前显示器和光标。
const SCALE: f32 = 1.25;

pub(in crate::launcher) fn render(state: State, run: Run) {
    let runtime = tokio::runtime::Builder::new_current_thread()
        .enable_time()
        .max_blocking_threads(4)
        .build()
        .expect("初始化后台自检");
    runtime.block_on(async {
        let (app, initial) = Launcher::new(
            state,
            Ok(mpsc::channel().1),
            Some(run),
            desktop::LaunchMode::Interactive,
        );
        assert!(app.offscreen);
        tokio::time::timeout(Duration::from_secs(240), drive(app, initial))
            .await
            .expect("后台自检超时，请查看最后一张截图");
    });
}

pub(in crate::launcher) fn load_icon(target: String) -> Task<Msg> {
    let path = target.clone();
    crate::task::blocking(
        move || {
            Ok(rtools_catalog::with_icon_session(|| {
                rtools_catalog::icon_png(&path, 48)
            }))
        },
        move |result| {
            Msg::Icon(
                target,
                result
                    .ok()
                    .flatten()
                    .map(iced::widget::image::Handle::from_bytes),
            )
        },
    )
}

async fn drive(mut app: Launcher, initial: Task<Msg>) {
    let mut surfaces = HashMap::new();
    let mut tasks = SelectAll::new();
    tasks.extend(task::into_stream(initial));
    // 仅缓存自检的下一步。先处理当前页的全部任务及其连锁消息，包括异步
    // 计算、窗口创建和滚动回调。不能用固定睡眠猜测一帧何时准备好。
    let mut next = None;
    loop {
        let Some(action) = tasks.next().await else {
            let step = next.take().expect("后台自检在完成前退出");
            tasks.extend(task::into_stream(app.update(Msg::Smoke(step))));
            continue;
        };
        match action {
            Action::Output(Msg::Smoke(step)) => {
                assert!(next.replace(step).is_none(), "同一帧请求了多次自检");
            }
            Action::Output(msg) => tasks.extend(task::into_stream(app.update(msg))),
            Action::Window(action) => process_window(&app, &mut surfaces, action),
            Action::Widget(op) => {
                for message in operate(&app, &mut surfaces, op) {
                    tasks.extend(task::into_stream(app.update(message)));
                }
            }
            Action::Exit => return,
            // 出现未支持的动作应明确失败，尤其不能转发到操作系统的真实剪贴板。
            _ => panic!("后台自检遇到未支持的系统操作"),
        }
    }
}

fn process_window(app: &Launcher, surfaces: &mut HashMap<Id, Surface>, action: Window) {
    match action {
        Window::Open(id, settings, reply) => {
            surfaces.insert(id, Surface::new(settings.size));
            let _ = reply.send(id);
        }
        Window::Close(id) => {
            surfaces.remove(&id);
        }
        Window::GetSize(id, reply) => {
            let _ = reply.send(surfaces[&id].size(app, id));
        }
        Window::Screenshot(id, reply) => {
            let surface = surfaces.get_mut(&id).expect("要保存的界面已关闭");
            let _ = reply.send(surface.snapshot(app, id));
        }
        Window::Minimize(..) | Window::GainFocus(_) => {}
        _ => panic!("后台自检遇到未支持的窗口操作"),
    }
}

fn operate(
    app: &Launcher,
    surfaces: &mut HashMap<Id, Surface>,
    mut op: Box<dyn Operation>,
) -> Vec<Msg> {
    loop {
        for (&id, surface) in surfaces.iter_mut() {
            let mut ui = surface.layout(app, id);
            ui.operate(&surface.renderer, op.as_mut());
            surface.cache = ui.into_cache();
        }
        match op.finish() {
            Outcome::Chain(next) => op = next,
            Outcome::None | Outcome::Some(()) => break,
        }
    }
    // 滚动、聚焦等操作在下一次 RedrawRequested 回传结果。等待这些消息的步骤
    // 尚未请求截图，必须先驱动一次组件更新，不能仅在保存图片时刷新。
    let mut messages = Vec::new();
    for (&id, surface) in surfaces.iter_mut() {
        let mut ui = surface.layout(app, id);
        redraw(&mut ui, &mut surface.renderer, &mut messages);
        surface.cache = ui.into_cache();
    }
    messages
}

fn redraw(
    ui: &mut UserInterface<'_, Msg, Theme, Renderer>,
    renderer: &mut Renderer,
    messages: &mut Vec<Msg>,
) {
    let redraw = iced::Event::Window(window::Event::RedrawRequested(iced::time::Instant::now()));
    let _ = ui.update(
        &[redraw],
        Cursor::Unavailable,
        renderer,
        &mut clipboard::Null,
        messages,
    );
}

struct Surface {
    initial_size: Size,
    cache: Cache,
    renderer: Renderer,
}

impl Surface {
    fn new(initial_size: Size) -> Self {
        Self {
            initial_size,
            cache: Cache::new(),
            renderer: Renderer::new(style::FONT, 16.into()),
        }
    }

    fn size(&self, app: &Launcher, id: Id) -> Size {
        if id == app.window {
            let (w, h) = app.window_size();
            Size::new(w as f32, h as f32)
        } else if app
            .shot
            .editor
            .as_ref()
            .is_some_and(|editor| editor.id == id)
        {
            Size::new(1280., 800.)
        } else {
            self.initial_size
        }
    }

    fn layout<'a>(&mut self, app: &'a Launcher, id: Id) -> UserInterface<'a, Msg, Theme, Renderer> {
        let size = self.size(app, id);
        let cache = std::mem::replace(&mut self.cache, Cache::new());
        UserInterface::build(app.view(id), size, cache, &mut self.renderer)
    }

    fn snapshot(&mut self, app: &Launcher, id: Id) -> window::Screenshot {
        let theme = app.content_theme();
        let palette = style::palette(&theme);
        let size = self.size(app, id);
        let mut ui = self.layout(app, id);
        // 使响应式布局、文本编辑器和滚动容器有机会更新内部状态。
        redraw(&mut ui, &mut self.renderer, &mut Vec::new());
        ui.draw(
            &mut self.renderer,
            &theme,
            &renderer::Style {
                text_color: palette.fg,
            },
            Cursor::Unavailable,
        );
        self.cache = ui.into_cache();
        let width = (size.width * SCALE).round() as u32;
        let height = (size.height * SCALE).round() as u32;
        let physical = Size::new(width, height);
        let bg = if cfg!(target_os = "macos") {
            palette.bg
        } else {
            Color::TRANSPARENT
        };
        // 复用 Iced 系统窗口的截图通道，包含从软件帧缓冲区到 RGBA 的红蓝通道转换。
        let rgba = iced_tiny_skia::window::compositor::screenshot(
            &mut self.renderer,
            &Viewport::with_physical_size(physical, SCALE),
            bg,
        );
        window::Screenshot::new(rgba, physical, SCALE)
    }
}
