use super::{
    assets::Assets,
    page::{self, Page},
    storage::Storage,
    worker::Request,
};
use std::{cell::Cell, path::PathBuf};
use winit::{
    application::ApplicationHandler,
    dpi::LogicalSize,
    event::WindowEvent,
    event_loop::{ActiveEventLoop, EventLoop, EventLoopProxy},
    window::{Window, WindowId},
};
use wry::{NewWindowResponse, PermissionResponse, WebContext, WebView, WebViewBuilder};

#[cfg(windows)]
const UNAVAILABLE: &str = "无法打开网页插件，请确认已安装 Microsoft Edge WebView2 运行时";
#[cfg(target_os = "macos")]
const UNAVAILABLE: &str = "无法打开网页插件，请检查 macOS 系统 WebKit";

enum Action {
    Pin,
    Close,
}

struct Browser {
    // 保持销毁顺序，先释放浏览器，再释放其所属的窗口。
    _view: WebView,
    _window: Window,
}

#[derive(Clone)]
struct Channels {
    proxy: EventLoopProxy<Action>,
    storage: Option<Storage>,
}

struct App {
    pending: Option<Request>,
    channels: Channels,
    browser: Option<Browser>,
    result: Result<bool, String>,
}

pub(super) fn run(mut request: Request) -> Result<bool, String> {
    // 仅在独立工作进程的窗口生命周期外读写文件。
    let storage = Storage::open(&request.dir, &request.origins, &mut request.input)?;
    let events = EventLoop::<Action>::with_user_event()
        .build()
        .map_err(|_| "网页窗口初始化失败")?;
    let mut app = App {
        pending: Some(request),
        channels: Channels {
            proxy: events.create_proxy(),
            storage,
        },
        browser: None,
        result: Ok(false),
    };
    events.run_app(&mut app).map_err(|_| "网页窗口运行失败")?;
    let pin = app.result?;
    if let Some(storage) = app.channels.storage {
        storage.commit()?;
    }
    Ok(pin)
}

impl ApplicationHandler<Action> for App {
    fn resumed(&mut self, events: &ActiveEventLoop) {
        let Some(request) = self.pending.take() else {
            return;
        };
        match create(events, request, self.channels.clone()) {
            Ok(browser) => self.browser = Some(browser),
            Err(error) => {
                self.result = Err(error);
                events.exit();
            }
        }
    }

    fn user_event(&mut self, events: &ActiveEventLoop, event: Action) {
        match event {
            Action::Pin => self.result = Ok(true),
            Action::Close => events.exit(),
        }
    }

    fn window_event(&mut self, events: &ActiveEventLoop, _: WindowId, event: WindowEvent) {
        if matches!(event, WindowEvent::CloseRequested | WindowEvent::Destroyed) {
            events.exit();
        }
    }
}

fn create(
    events: &ActiveEventLoop,
    request: Request,
    channels: Channels,
) -> Result<Browser, String> {
    let assets = Assets::load(&request.dir, &request.entry)?;
    let page = Page::new(assets, &request.origins)?;
    let script = page::bootstrap(&request.input, &page.document())?;
    drop(request.input);
    let (width, height) = request.size;
    let window = events
        .create_window(
            Window::default_attributes()
                .with_visible(false)
                .with_title(format!("RTools · {}", request.title))
                .with_inner_size(LogicalSize::new(
                    width.clamp(320, 2560),
                    height.clamp(240, 1600),
                )),
        )
        .map_err(|_| "无法创建插件窗口")?;
    let view = build(&window, page, script, request.profile, channels)?;
    if !request.smoke {
        window.set_visible(true);
        window.focus_window();
    }
    Ok(Browser {
        _view: view,
        _window: window,
    })
}

fn build(
    window: &Window,
    page: Page,
    script: String,
    profile: PathBuf,
    channels: Channels,
) -> Result<WebView, String> {
    let mut context = WebContext::new(Some(profile));
    let target = page.document();
    let source = target.clone();
    let requested = Cell::new(false);
    let builder = WebViewBuilder::new_with_web_context(&mut context)
        .with_url(page.url())
        .with_custom_protocol(page::PROTOCOL.into(), move |_, req| page.serve(req))
        .with_navigation_handler(move |url| page::is_document(&url, &target))
        .with_new_window_req_handler(|_, _| NewWindowResponse::Deny)
        .with_download_started_handler(|_, _| false)
        .with_permission_handler(|_| PermissionResponse::Deny)
        .with_incognito(true)
        .with_general_autofill_enabled(false)
        .with_clipboard(false)
        .with_devtools(false)
        .with_initialization_script(script)
        .with_ipc_handler(move |message| {
            if !page::is_document(&message.uri().to_string(), &source) {
                return;
            }
            let action = match message.body().as_str() {
                "requestPin" if !requested.replace(true) => Action::Pin,
                "close" => Action::Close,
                body => {
                    if let Some(storage) = &channels.storage
                        && let Some(data) = body.strip_prefix("utools.storage:")
                    {
                        storage.receive(data);
                    }
                    return;
                }
            };
            let _ = channels.proxy.send_event(action);
        });
    #[cfg(windows)]
    let builder = {
        use wry::WebViewBuilderExtWindows;
        builder
            .with_https_scheme(true)
            .with_browser_accelerator_keys(false)
            .with_default_context_menus(false)
    };
    #[cfg(target_os = "macos")]
    let builder = {
        use wry::WebViewBuilderExtDarwin;
        builder.with_allow_link_preview(false)
    };
    builder.build(window).map_err(|_| UNAVAILABLE.to_owned())
}
