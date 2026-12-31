//! 设置底部与侧栏版本信息共用同一窗口，不切换页面，也不在打开时联网。
use super::{LOGO, Msg, links};
use crate::{
    style::{self, BOLD, glyph, secondary},
    task::blocking,
};
use iced::{
    Center, Color, Element, Fill, Task,
    widget::{
        Space, button, column, container, image, mouse_area, opaque, row, stack, text, tooltip,
    },
};
use rtools_i18n::tr;

/// 关于页只对用户主动点击的固定项目地址打开浏览器。
#[derive(Clone, Copy)]
pub(super) enum ProjectLink {
    Repository,
    Issues,
    License,
}

impl ProjectLink {
    pub(super) fn url(self) -> &'static str {
        match self {
            Self::Repository => env!("CARGO_PKG_REPOSITORY"),
            Self::Issues => concat!(env!("CARGO_PKG_REPOSITORY"), "/issues"),
            Self::License => concat!(env!("CARGO_PKG_REPOSITORY"), "/blob/main/LICENSE"),
        }
    }
}

#[derive(Clone)]
pub(super) enum Event {
    Show,
    Dismiss,
    Visit(ProjectLink),
    Copy,
    Finished(u64, Result<bool, String>),
}

#[derive(Default)]
pub(super) struct Dialog {
    open: bool,
    request: u64,
    status: Option<Result<bool, String>>,
}

pub(super) fn open() -> Msg {
    Msg::About(Event::Show)
}
pub(super) fn close() -> Msg {
    Msg::About(Event::Dismiss)
}

pub(super) fn info_button() -> Element<'static, Msg> {
    tooltip(
        button(glyph("info", 17))
            .on_press(open())
            .style(style::soft)
            .padding(5),
        container(text(tr("关于 RTools")).size(12))
            .style(style::card)
            .padding(6),
        tooltip::Position::Top,
    )
    .into()
}

fn details() -> String {
    let edition = if cfg!(feature = "legacy-js") {
        tr("标准版")
    } else {
        tr("精简版")
    };
    let os = if cfg!(target_os = "macos") {
        "macOS"
    } else {
        "Windows"
    };
    let arch = match std::env::consts::ARCH {
        "x86_64" => "x64",
        "aarch64" => "ARM64",
        value => value,
    };
    format!(
        "{}  ·  {edition}  ·  {os} {arch}",
        env!("CARGO_PKG_VERSION")
    )
}

fn link(title: &'static str, detail: &'static str, project: ProjectLink) -> Element<'static, Msg> {
    button(
        row![
            text(tr(title)).font(BOLD).size(14),
            Space::new().width(Fill),
            text(detail).size(13).style(secondary),
            glyph("open", 15)
        ]
        .spacing(10)
        .align_y(Center),
    )
    .on_press(Msg::About(Event::Visit(project)))
    .style(style::soft)
    .padding([10, 12])
    .width(Fill)
    .into()
}

impl Dialog {
    pub(super) fn visible(&self) -> bool {
        self.open
    }

    pub(super) fn dismiss(&mut self) {
        self.open = false;
        self.status = None;
        self.request = self.request.wrapping_add(1);
    }

    pub(super) fn handle(&mut self, event: Event, smoke: bool) -> Task<Msg> {
        match event {
            Event::Show => self.open = true,
            Event::Dismiss => self.dismiss(),
            _ if !self.open || smoke => {}
            Event::Finished(id, result) if id == self.request => self.status = Some(result),
            Event::Finished(..) => {}
            Event::Visit(_) | Event::Copy => {
                self.request = self.request.wrapping_add(1);
                self.status = None;
                let id = self.request;
                return blocking(
                    move || match event {
                        Event::Visit(project) => links::open(project.url())
                            .map(|_| false)
                            .map_err(|_| tr("无法打开浏览器，请检查默认浏览器设置").to_owned()),
                        Event::Copy => {
                            rtools_clipboard::copy_text(&format!("RTools {}", details()))
                                .map(|_| true)
                        }
                        _ => unreachable!("仅复制和打开链接需要后台任务"),
                    },
                    move |result| Msg::About(Event::Finished(id, result)),
                );
            }
        }
        Task::none()
    }

    pub(super) fn overlay<'a>(&self, body: Element<'a, Msg>) -> Element<'a, Msg> {
        if !self.open {
            return body;
        }
        let mask = container(opaque(self.card())).center(Fill).style(|_| {
            container::Style::default().background(Color::from_rgba(0.04, 0.045, 0.10, 0.32))
        });
        // 保留底层页面滚动位置。弹窗打开时，底层表单不能响应按键或指针消息。
        stack![
            body.map(|_| open()),
            opaque(mouse_area(mask).on_press(close()))
        ]
        .into()
    }

    fn card(&self) -> Element<'static, Msg> {
        let repository = ProjectLink::Repository.url();
        let identity = row![
            image(image::Handle::from_bytes(LOGO)).width(50).height(50),
            column![
                text(tr("关于 RTools")).size(21).font(BOLD),
                text(details()).size(13).style(secondary),
            ]
            .spacing(5)
            .width(Fill),
            button(glyph("close", 18))
                .style(style::soft)
                .padding(7)
                .on_press(close())
        ]
        .spacing(13)
        .align_y(Center);
        let intro = text(tr("一款开源桌面启动器，帮助你快速查找应用、文件和工具。")).size(14);
        let links = column![
            link(
                "项目主页",
                repository.strip_prefix("https://").unwrap_or(repository),
                ProjectLink::Repository
            ),
            link("报告问题", "GitHub Issues", ProjectLink::Issues),
            link("开源许可证", "GNU GPL v3.0", ProjectLink::License)
        ]
        .spacing(2);
        let copied = matches!(self.status, Some(Ok(true)));
        let copy = button(
            row![
                glyph(if copied { "check" } else { "copy" }, 15),
                text(tr(if copied {
                    "已复制"
                } else {
                    "复制版本信息"
                }))
                .size(13)
            ]
            .spacing(8)
            .align_y(Center),
        )
        .style(style::soft)
        .padding([7, 10])
        .on_press(Msg::About(Event::Copy));
        let footer = row![copy, Space::new().width(Fill), style::key("Esc")]
            .spacing(8)
            .align_y(Center);
        let mut content =
            column![identity, intro, style::line(), links, style::line(), footer].spacing(12);
        if let Some(Err(error)) = &self.status {
            content = content.push(text(error.clone()).size(12).style(text::danger));
        }
        container(content)
            .padding(22)
            .width(458)
            .style(|theme| container::Style {
                background: Some(style::palette(theme).bg.into()),
                shadow: iced::Shadow {
                    color: Color::from_rgba(0., 0., 0., 0.14),
                    offset: iced::Vector::new(0., 6.),
                    blur_radius: 24.,
                },
                ..style::card(theme)
            })
            .into()
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn closing_the_dialog_discards_old_results_and_never_copies_in_smoke() {
        let mut state = Dialog::default();
        let _ = state.handle(Event::Show, true);
        let _ = state.handle(Event::Copy, true);
        assert!(state.visible() && state.request == 0);
        state.dismiss();
        let _ = state.handle(Event::Show, false);
        let _ = state.handle(Event::Finished(0, Ok(true)), false);
        assert!(state.status.is_none());
        let home = env!("CARGO_PKG_REPOSITORY");
        assert_eq!(ProjectLink::Repository.url(), home);
        assert_eq!(ProjectLink::Issues.url(), format!("{home}/issues"));
        assert_eq!(
            ProjectLink::License.url(),
            format!("{home}/blob/main/LICENSE")
        );
        assert!(details().contains(env!("CARGO_PKG_VERSION")));
    }
}
