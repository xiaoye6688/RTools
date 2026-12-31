//! 主窗口与快捷搜索共享数据，各自处理焦点、导航和关闭事件。

use super::library::tool_item;
use super::{LOGO, Launcher, Msg, background, context_menu, pointer, startup};
#[cfg(feature = "legacy-js")]
use crate::plugins;
use crate::style;
use crate::style::{BOLD, glyph, key, line, palette, pill, scroll, secondary};
use iced::keyboard::Key;
use iced::widget::image::Handle;
use iced::{
    Center, Fill,
    widget::{Space, button, column, container, image, row, text},
};
use iced::{Element, Size, Task, window};
use rtools_i18n::{tr, trf};

#[derive(Clone, Copy, Debug, Eq, PartialEq)]
pub enum Section {
    Home,
    #[cfg(feature = "legacy-js")]
    Market,
    Plugins,
    Super,
    Settings,
}

impl Section {
    fn label(self) -> &'static str {
        match self {
            Self::Home => tr("工作台"),
            #[cfg(feature = "legacy-js")]
            Self::Market => tr("插件市场"),
            Self::Plugins => tr("我的插件"),
            Self::Super => tr("超级面板"),
            Self::Settings => tr("设置"),
        }
    }
}

impl Launcher {
    pub(super) fn window_event(&mut self, id: window::Id, event: iced::Event) -> Task<Msg> {
        use iced::{Event, keyboard::Event::KeyPressed, window::Event as Window};
        if self
            .shot
            .editor
            .as_ref()
            .is_some_and(|editor| editor.id == id)
        {
            return self.screen_window_event(event);
        }
        if self.capturing {
            return Task::none();
        }
        if self.menu_for(id).is_some() {
            match &event {
                Event::Keyboard(KeyPressed { key, modifiers, .. }) => {
                    return self.menu_key(key, *modifiers);
                }
                Event::Mouse(iced::mouse::Event::WheelScrolled { .. }) => {
                    return self.handle(Msg::CloseMenu);
                }
                Event::Window(
                    Window::Unfocused | Window::CloseRequested | Window::FileDropped(_),
                ) => self.menu = None,
                _ => {}
            }
        }
        if Some(id) == self.main_window {
            if self.about.visible() {
                return match event {
                    Event::Window(Window::CloseRequested) => self.close_main(),
                    Event::Keyboard(KeyPressed {
                        key: Key::Named(iced::keyboard::key::Named::Escape),
                        ..
                    }) => self.handle(super::about::close()),
                    Event::Keyboard(KeyPressed {
                        key: Key::Character(c),
                        modifiers,
                        ..
                    }) if modifiers.command() && c == "w" => self.close_main(),
                    _ => Task::none(),
                };
            }
            return match event {
                Event::Keyboard(pressed @ KeyPressed { .. }) if self.editing_key.is_some() => {
                    self.record_hotkey(pressed)
                }
                Event::Window(Window::Unfocused) => {
                    self.editing_key = None;
                    Task::none()
                }
                Event::Window(Window::CloseRequested) => self.close_main(),
                Event::Window(Window::FileDropped(path))
                    if let Some(target) = self.background_ui.editing =>
                {
                    self.background_event(background::Event::Import(target, path))
                }
                Event::Keyboard(KeyPressed {
                    key: Key::Named(iced::keyboard::key::Named::Escape),
                    ..
                }) if self.background_ui.editing.is_some() => {
                    self.background_event(background::Event::Done)
                }
                Event::Window(Window::Focused) if self.section == Section::Settings => {
                    self.refresh_settings_status()
                }
                Event::Keyboard(KeyPressed {
                    key: iced::keyboard::Key::Named(iced::keyboard::key::Named::Escape),
                    ..
                }) if self.section == Section::Super => {
                    self.panel.dismiss_models();
                    Task::none()
                }
                #[cfg(feature = "legacy-js")]
                Event::Window(Window::FileDropped(path))
                    if matches!(self.section, Section::Market | Section::Plugins) =>
                {
                    self.update(Msg::Plugins(plugins::Msg::PreviewImport(path)))
                }
                Event::Keyboard(KeyPressed { key, modifiers, .. }) if modifiers.command() => {
                    match key.as_ref() {
                        Key::Character(",") => self.open_section(Section::Settings, None),
                        Key::Character("w") => self.close_main(),
                        _ => Task::none(),
                    }
                }
                _ => Task::none(),
            };
        }
        if id != self.window {
            return Task::none();
        }
        let msg = match event {
            Event::Window(Window::Focused) => Msg::Focus(true),
            Event::Window(Window::Unfocused) => Msg::Focus(false),
            Event::Window(Window::CloseRequested) => Msg::Hide,
            Event::Window(Window::FileDropped(path)) => Msg::Drop(path),
            Event::Keyboard(KeyPressed { key, modifiers, .. }) => Msg::Key(key, modifiers),
            Event::Mouse(iced::mouse::Event::WheelScrolled { delta }) => {
                let y = match delta {
                    iced::mouse::ScrollDelta::Lines { y, .. } => y,
                    iced::mouse::ScrollDelta::Pixels { y, .. } => y / 12.,
                };
                if y.abs() < 0.5 {
                    return Task::none();
                }
                Msg::Turn(if y < 0. { 1 } else { -1 })
            }
            _ => return Task::none(),
        };
        self.handle(msg)
    }

    pub(super) fn present_main(&mut self) -> Task<Msg> {
        self.panel.clear();
        self.menu = None;
        #[cfg(target_os = "macos")]
        if !self.offscreen {
            rtools_desktop::set_main_open(true);
        }
        if self.visible {
            self.hide();
        }
        if let Some(id) = self.main_window {
            return Task::batch([window::minimize(id, false), window::gain_focus(id)]);
        }
        let (id, open) = window::open(window::Settings {
            size: Size::new(1020., 680.),
            min_size: Some(Size::new(900., 540.)),
            position: window::Position::Centered,
            exit_on_close_request: false,
            icon: startup::app_icon(),
            ..Default::default()
        });
        self.main_window = Some(id);
        open.map(Msg::Ready)
    }

    pub(super) fn close_main(&mut self) -> Task<Msg> {
        self.background_ui.editing = None;
        self.editing_key = None;
        self.about.dismiss();
        self.webdav.leave_settings();
        self.updates.leave_settings();
        self.panel
            .reset_draft(&self.state.settings.super_panel.translator);
        self.flush();
        let Some(id) = self.main_window.take() else {
            return Task::none();
        };
        #[cfg(target_os = "macos")]
        if !self.offscreen {
            rtools_desktop::set_main_open(false);
        }
        window::close(id)
    }

    pub(super) fn open_section(&mut self, section: Section, target: Option<&str>) -> Task<Msg> {
        self.background_ui.editing = None;
        self.editing_key = None;
        self.about.dismiss();
        if self.section != section {
            self.webdav.leave_settings();
            self.updates.leave_settings();
            self.panel
                .reset_draft(&self.state.settings.super_panel.translator);
        }
        self.section = section;
        let show = self.present_main();
        let content = match section {
            Section::Settings => self.refresh_settings_status(),
            Section::Super => self.scan_dependencies(),
            Section::Plugins => self.plugin.open(target).map(Msg::Plugins),
            #[cfg(feature = "legacy-js")]
            Section::Market => self.plugin.update(plugins::Msg::Market).map(Msg::Plugins),
            _ => Task::none(),
        };
        Task::batch([show, content])
    }

    fn sidebar(&self) -> Element<'_, Msg> {
        let nav = |section: Section, icon: &str| {
            let active = self.section == section;
            button(
                row![
                    if active {
                        style::accent_icon(icon, 18)
                    } else {
                        glyph(icon, 18)
                    },
                    text(section.label())
                        .size(15)
                        .font(if active { BOLD } else { style::FONT })
                ]
                .spacing(12)
                .align_y(Center),
            )
            .width(Fill)
            .padding([11, 14])
            .style(move |theme, status| {
                let mut base = style::selectable(active)(theme, status);
                base.border.width = 0.;
                base
            })
            .on_press(Msg::Section(section))
        };
        let logo = image(Handle::from_bytes(LOGO)).width(38).height(38);
        let version: Element<'_, Msg> = if let Some(release) = self
            .updates
            .badge(&self.state.settings, crate::app_update::now())
        {
            button(
                row![
                    text(trf!("新版 {}", release.version)).size(13).font(BOLD),
                    glyph("forward", 14)
                ]
                .align_y(Center)
                .spacing(8),
            )
            .style(style::primary)
            .padding([7, 14])
            .on_press(Msg::Section(Section::Settings))
            .into()
        } else {
            container(
                text(trf!("版本  {}", env!("CARGO_PKG_VERSION")))
                    .size(13)
                    .style(secondary),
            )
            .padding([0, 14])
            .into()
        };
        let mut links = column![nav(Section::Home, "grid")].spacing(6);
        #[cfg(feature = "legacy-js")]
        {
            links = links.push(nav(Section::Market, "market"));
        }
        links = links
            .push(nav(Section::Plugins, "box"))
            .push(nav(Section::Super, "panel"))
            .push(nav(Section::Settings, "settings"));
        container(
            column![
                container(
                    row![logo, text("RTools").font(BOLD).size(18)]
                        .spacing(10)
                        .align_y(Center)
                )
                .padding([8, 10]),
                links,
                Space::new().height(Fill),
                line(),
                row![version, super::about::info_button()].align_y(Center),
            ]
            .spacing(18),
        )
        .width(204)
        .height(Fill)
        .padding([22, 14])
        .style(|theme| container::Style::default().background(palette(theme).field))
        .into()
    }

    pub(super) fn main_view(&self) -> Element<'_, Msg> {
        let shortcut = super::hotkeys::search_label(&self.state.settings);
        let search = button(
            row![
                glyph("search", 16),
                text(tr("快捷搜索")).size(14),
                key(shortcut)
            ]
            .spacing(9)
            .align_y(Center),
        )
        .style(style::soft)
        .padding([6, 10])
        .on_press(Msg::QuickSearch);
        let mut heading = row![
            text(self.section.label()).size(25).font(BOLD),
            Space::new().width(Fill)
        ]
        .align_y(Center)
        .spacing(12);
        if self.section == Section::Plugins && self.plugin.active_item().is_none() {
            heading = heading.push(pill(tr("可选媒体插件"), Msg::Section(Section::Super)));
        }
        if self.section == Section::Plugins
            && let Some(item) = self.plugin.active_item()
        {
            let pinned = self.state.is_pinned(&item.target);
            #[cfg(feature = "legacy-js")]
            if !pinned && self.plugin.pin_requested() {
                heading = heading
                    .push(text(tr("插件请求固定到首页")).size(13))
                    .push(pill(
                        tr("暂不"),
                        Msg::Plugins(crate::plugins::Panel::dismiss_pin()),
                    ));
            }
            let label = if pinned {
                tr("取消固定")
            } else {
                tr("固定到搜索首页")
            };
            heading = heading.push(pill(label, Msg::Pin(item.clone())));
        }
        let mut content = column![heading.push(search)].spacing(18);
        if self.notice.is_some() && !self.visible {
            content = content.push(self.notice_bar());
        }
        let body = match self.section {
            Section::Settings | Section::Super if self.editing_key.is_some() => {
                self.hotkey_editor()
            }
            Section::Home => self.workspace(),
            Section::Settings => match self.background_ui.editing {
                Some(target) => self.background_settings(target),
                None => self.settings(),
            },
            Section::Super => self.panel_settings(),
            _ => self.plugin.view().map(Msg::Plugins),
        };
        let divider = container(Space::new())
            .width(1)
            .height(Fill)
            .style(|theme| container::Style::default().background(palette(theme).border));
        let main = row![
            self.sidebar(),
            divider,
            container(content.push(body).height(Fill))
                .width(Fill)
                .height(Fill)
                .padding([24, 28])
        ]
        .width(Fill)
        .height(Fill);
        let body = container(self.with_background(rtools_store::Surface::Main, main))
            .width(Fill)
            .height(Fill)
            .style(|theme| container::Style::default().background(palette(theme).bg));
        self.about.overlay(body.into())
    }

    fn workspace(&self) -> Element<'_, Msg> {
        let mut groups = column![].spacing(18);
        for (title, tools) in [
            (
                tr("日常效率"),
                ["memo", "todo", "calendar", "focus", "calculator"],
            ),
            (
                tr("文本与剪贴板"),
                ["clipboard", "snippets", "emoji", "file-compare", "qr-code"],
            ),
            (
                tr("图像与文件"),
                ["screenshot", "ocr", "image", "color-picker", "archive"],
            ),
            (
                tr("开发与系统"),
                [
                    "json-format",
                    "timestamp",
                    "crypto-tool",
                    "system-info",
                    "monitor",
                ],
            ),
        ] {
            let mut tiles = row![].spacing(10);
            for id in tools {
                let item = tool_item(id);
                let active = self
                    .menu
                    .as_ref()
                    .is_some_and(|m| m.target == context_menu::Target::Workspace(id));
                let tile = column![
                    self.icon(&item, 36),
                    text(item.name).size(14).align_x(Center)
                ]
                .spacing(9)
                .align_x(Center);
                tiles = tiles.push(pointer::target(
                    context_menu::Target::Workspace(id),
                    button(container(tile).center_x(Fill).center_y(88))
                        .style(move |theme, status| {
                            let mut base = style::selectable(active)(theme, status);
                            let p = palette(theme);
                            base.border = style::border(
                                if active || matches!(status, button::Status::Hovered) {
                                    p.accent
                                } else {
                                    p.border
                                },
                                12.,
                            );
                            base
                        })
                        .padding(0)
                        .width(Fill)
                        .on_press(Msg::QuickTool(id)),
                ));
            }
            groups = groups.push(column![text(title).size(15).font(BOLD), tiles].spacing(10));
        }
        scroll::list(groups.padding([2, 4]))
    }
}
