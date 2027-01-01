mod grid;
mod results;
mod settings;
mod workspace;

use super::library::{Match, Shelf, tool_item};
use super::{Launcher, Msg, Page, SEARCH, context_menu, logo};
use crate::style::{self, BOLD, glyph, key, line, pill, secondary, soft};
use iced::widget::{Space, button, column, container, image, mouse_area, row, text, text_input};
use iced::{Center, Element, Fill, window};
use rtools_desktop as desktop;
use rtools_i18n::tr;

pub(super) fn shorten(s: &str, units: usize) -> String {
    let mut used = 0;
    let mut result = String::new();
    for c in s.chars() {
        let size = if c.is_ascii() { 1 } else { 2 };
        if used + size > units {
            result.push('…');
            break;
        }
        result.push(if c.is_control() { ' ' } else { c });
        used += size;
    }
    result
}

fn icon_button<'a>(name: &str, msg: Msg) -> Element<'a, Msg> {
    button(glyph(name, 17))
        .style(soft)
        .padding(7)
        .on_press(msg)
        .into()
}

fn space<'a>() -> Element<'a, Msg> {
    Space::new().width(Fill).into()
}

fn hint<'a>(label: &'a str) -> Element<'a, Msg> {
    text(label).size(12).style(secondary).into()
}

impl Launcher {
    pub fn view(&self, id: window::Id) -> Element<'_, Msg> {
        // 隐藏窗口仍会参与每轮布局，却不一定绘制和清理渲染缓存。
        // 只跳过快捷窗，工作台和截图编辑器有各自的窗口生命周期。
        if id == self.window && !self.visible {
            return Space::new().into();
        }
        // 同一个组件树保留输入焦点、选区和滚动位置，弹层也继承配色。
        iced::widget::themer(Some(self.content_theme()), self.window_content(id))
            .text_color(|theme| theme.palette().text)
            .into()
    }

    fn window_content(&self, id: window::Id) -> Element<'_, Msg> {
        if let Some(editor) = &self.shot.editor
            && editor.id == id
        {
            return editor.view();
        }
        if id != self.window {
            return context_menu::Menu::layer(self.menu_for(id), self.main_view());
        }
        let body = match self.page {
            Page::Super => self.panel_view(),
            Page::Home | Page::Shelf(Shelf::Pinned) if self.pin_editor.is_some() => {
                self.pin_editor_view()
            }
            Page::Home | Page::Shelf(_) => column![
                self.search_bar(),
                line(),
                container(if self.searching() {
                    self.result_grid()
                } else if let Page::Shelf(section) = self.page {
                    self.grid(section)
                } else {
                    self.home()
                })
                .padding([3, 12])
                .height(Fill)
                .width(Fill),
                line(),
                self.footer()
            ],
            Page::Tool(id) => {
                let body = match id {
                    "ocr" | "image" => self.pictures.view().map(Msg::Pictures),
                    "calendar" | "focus" => self.productivity.view().map(Msg::Productivity),
                    "archive" => self.archives.view().map(Msg::Archives),
                    "snippets" | "emoji" => self.snippets.view().map(Msg::Snippets),
                    "monitor" => self.monitor.view().map(Msg::Monitor),
                    "memo" | "todo" => self.notes.view(&self.state).map(Msg::Organizer),
                    "clipboard" => self.clips.view(self.history.as_ref()).map(Msg::History),
                    // 系统授权期间窗口可能失焦，等用户返回后再展示含密码的二维码。
                    "qr-code"
                        if !self.focused && self.smoke.is_none() && self.tools.private_qr() =>
                    {
                        container(hint(tr("返回此窗口查看 Wi-Fi 二维码")))
                            .center(Fill)
                            .into()
                    }
                    _ => self.tools.view().map(Msg::Toolkit),
                };
                let mut page = column![self.header(id), line()];
                if self.notice.is_some() {
                    page = page.push(self.notice_bar())
                }
                page.push(
                    container(Self::tool_content(body))
                        .width(Fill)
                        .height(Fill)
                        .padding([12, 15]),
                )
            }
        };
        let launcher = mouse_area(
            container(self.with_background(self.popup_surface(), body.width(Fill).height(Fill)))
                .padding(1)
                .style(style::surface)
                .width(Fill)
                .height(Fill)
                .clip(true),
        )
        .on_release(Msg::DropPin(None));
        if self.page == Page::Tool("monitor") {
            return self.monitor.layer(launcher.into(), Msg::Monitor);
        }
        context_menu::Menu::layer(self.menu_for(id), launcher.into())
    }

    pub(super) fn notice_bar(&self) -> Element<'_, Msg> {
        container(
            row![
                text(shorten(self.notice.as_deref().unwrap_or_default(), 97))
                    .size(12)
                    .style(style::accent),
                space(),
                icon_button("close", Msg::Dismiss)
            ]
            .align_y(Center),
        )
        .padding([0, 12])
        .width(Fill)
        .into()
    }

    fn search_bar(&self) -> Element<'_, Msg> {
        let lead: Element<Msg> = if matches!(self.page, Page::Shelf(_)) {
            icon_button("back", Msg::Back)
        } else {
            mouse_area(
                container(image(logo()).width(28).height(28))
                    .center_x(34)
                    .center_y(38),
            )
            .on_press(Msg::Drag)
            .into()
        };
        let mut bar = row![
            lead,
            text_input(tr("搜索应用、文件或工具，输入算式直接计算"), &self.query)
                .id(SEARCH)
                .on_input(Msg::Query)
                .on_submit_maybe(self.menu.is_none().then_some(Msg::Submit))
                .padding([6, 3])
                .size(20)
                .width(Fill)
                .style(style::search)
        ]
        .align_y(Center)
        .spacing(5);
        if self.searching() {
            bar = bar.push(icon_button("close", Msg::Query(String::new())))
        }
        bar = bar.push(
            button(
                row![style::accent_icon("grid", 16), text(tr("主窗口")).size(13)]
                    .spacing(6)
                    .align_y(Center),
            )
            .on_press(Msg::Native(desktop::Event::Main))
            .padding([7, 8])
            .style(|theme, status| {
                let p = style::palette(theme);
                let mut base = style::selectable(false)(theme, status);
                base.text_color = p.active_text;
                base.border = style::border(p.border, 8.);
                if status == button::Status::Active {
                    base.background = Some(p.field.into());
                }
                base
            }),
        );
        bar = bar.push(icon_button(
            "settings",
            Msg::Section(super::Section::Settings),
        ));
        container(bar)
            .center_y(57)
            .padding([0, 13])
            .width(Fill)
            .into()
    }

    fn header(&self, id: &'static str) -> Element<'_, Msg> {
        let item = tool_item(id);
        let pinned = self.state.is_pinned(&item.target);
        let keys = if cfg!(target_os = "macos") {
            "⌘ ⇧ C"
        } else {
            "Ctrl Shift C"
        };
        let shortcut = self.result_copy(id).map(|action| {
            button(
                row![glyph("copy", 14), key(keys)]
                    .align_y(Center)
                    .spacing(6),
            )
            .style(soft)
            .padding([5, 7])
            .on_press(action)
        });
        let title = mouse_area(
            container(
                row![
                    self.icon(&item, 24),
                    text(shorten(&item.name, 46)).font(BOLD).size(16)
                ]
                .spacing(10)
                .align_y(Center),
            )
            .width(Fill)
            .center_y(48),
        )
        .on_press(Msg::Drag);
        container(
            row![
                icon_button("back", Msg::Back),
                title,
                shortcut,
                pill(
                    if pinned {
                        tr("取消固定")
                    } else {
                        tr("固定到首页")
                    },
                    Msg::Pin(item)
                ),
                icon_button("close", Msg::Hide)
            ]
            .spacing(8)
            .align_y(Center),
        )
        .center_y(54)
        .width(Fill)
        .padding([0, 12])
        .into()
    }

    fn footer(&self) -> Element<'_, Msg> {
        if self.pin_drag.is_some() {
            return container(hint(tr("拖到另一项上松开即可排序，移出固定区可取消")))
                .center_y(37)
                .padding([0, 15])
                .into();
        }
        if self.notice.is_some() {
            return self.notice_bar();
        }
        let mut bar = row![].align_y(Center).spacing(6);
        let pages = self.pages();
        if pages.total > 1 {
            bar = bar
                .push(icon_button("back", Msg::Turn(-1)))
                .push(
                    text(format!("{} / {}", pages.current + 1, pages.total))
                        .size(12)
                        .style(secondary),
                )
                .push(icon_button("next", Msg::Turn(1)))
        }
        if let Some(item) = self.items.get(self.selected) {
            bar = bar
                .push(text(shorten(&item.name, 27)).size(12).style(secondary))
                .push(space());
            if self.page == Page::Shelf(Shelf::Recent) && !self.searching() {
                bar = bar.push(pill(tr("移除记录"), Msg::Forget(item.clone())));
            }
            if self.searching() && std::path::Path::new(&item.target).is_absolute() {
                bar = bar.push(icon_button("folder", Msg::Reveal(item.clone())));
            }
            if !item.target.starts_with("copy:") && Match::parse(&item.target).is_none() {
                let label = if self.state.is_pinned(&item.target) {
                    tr("取消固定")
                } else {
                    tr("固定")
                };
                bar = bar.push(pill(label, Msg::Pin(item.clone()))).push(key(
                    if cfg!(target_os = "macos") {
                        "⌘ P"
                    } else {
                        "Ctrl P"
                    },
                ));
            }
            bar = bar
                .push(hint(if item.target.starts_with("copy:") {
                    tr("复制")
                } else {
                    tr("打开")
                }))
                .push(key("Enter"));
        } else {
            bar = bar
                .push(hint(tr("右键查看操作  ·  拖入文件添加")))
                .push(space());
        }
        bar = bar
            .push(hint(if self.page == Page::Home {
                tr("隐藏")
            } else {
                tr("返回")
            }))
            .push(key("Esc"));
        container(bar)
            .padding([0, 15])
            .center_y(37)
            .width(Fill)
            .style(|theme| {
                container::Style::default()
                    .background(style::palette(theme).field)
                    .border(
                        iced::Border::default()
                            .rounded(iced::border::bottom(desktop::LAUNCHER_RADIUS - 1.)),
                    )
            })
            .into()
    }
}
