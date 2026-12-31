//! 鼠标旁的快捷菜单。选区摘要与底部翻译都不占用工具网格的行。
mod content;
mod files;
mod grid;

use super::{
    COLUMNS, Event, Language, Launcher, Msg, Panel, ResultView, Task, menu::Choice, tool_item,
};
use crate::{
    launcher::views::shorten,
    style::{self, BOLD, glyph, line, scroll, secondary},
};
use iced::{
    Center, Element, Fill,
    widget::{Column, button, column, container, mouse_area, pick_list, row, text},
};
use rtools_desktop::{PANEL_HEADER_HEIGHT as HEADER, PanelDirection};
use rtools_i18n::trf;

const PREVIEW: u32 = 51;
const CONSENT: u32 = 78;
const RESULT: u32 = 99;
const ACTION: u32 = 35;
const NOTICE: u32 = 39;
const GRID_INSET: u32 = 6;

// 为较长的本地化名称和目标语言留出空间。
fn wide_panel() -> bool {
    !matches!(rtools_i18n::language(), "zh-CN" | "zh-TW" | "ko")
}

fn icon(name: &str, msg: Msg) -> Element<'static, Msg> {
    button(glyph(name, 16))
        .on_press(msg)
        .padding(6)
        .style(style::soft)
        .into()
}
fn option(name: &'static str, symbol: &str, event: Event) -> Element<'static, Msg> {
    button(
        row![glyph(symbol, 14), text(name).size(12)]
            .spacing(5)
            .align_y(Center),
    )
    .padding([6, 5])
    .on_press(Msg::Super(event))
    .style(style::soft)
    .into()
}

impl Panel {
    pub(super) fn body_height(&self, actions: usize) -> u32 {
        let s = &self.session;
        let transfer = u32::from(self.transfer.is_some()) * NOTICE;
        if self.uses_list() {
            return self.file_height(actions) + transfer;
        }
        let result = match s.result_view {
            ResultView::Consent => CONSENT,
            ResultView::Summary => HEADER,
            ResultView::Expanded => RESULT,
            ResultView::Inline => u32::from(s.secondary_text().is_some() || s.translating) * RESULT,
        };
        // 边框上下各一像素，标题下方一条分隔线。空选区完全省去预览。
        HEADER
            + transfer
            + 3
            + u32::from(!s.is_empty()) * PREVIEW
            + 2 * GRID_INSET
            + grid::height(actions)
            + result
            + u32::from(s.notice.is_some()) * NOTICE
    }

    pub(super) fn reverse_rows(&self) -> bool {
        self.direction == PanelDirection::Up && self.session.is_empty()
    }
}

impl Launcher {
    pub(in crate::launcher) fn panel_size(&self) -> (u32, u32) {
        let actions = self.panel_choices().len();
        let send_text =
            !self.panel.uses_list() && !self.panel_text_plugins(self.panel.input()).is_empty();
        (
            if wide_panel() {
                342
            } else if self.panel.uses_list() {
                292
            } else {
                276
            },
            self.panel.body_height(actions) + u32::from(send_text) * ACTION,
        )
    }

    pub(in crate::launcher) fn panel_view(&self) -> Column<'_, Msg> {
        let s = &self.panel.session;
        let input = self.panel.input();
        let header = self.panel_header();
        let mut body = Column::new().width(Fill);
        if let Some(job) = &self.panel.transfer {
            body = body.push(files::transfer(job));
        }
        if self.panel.uses_list() {
            return self.file_view(body, header);
        }
        if !s.is_empty() {
            body = body.push(self.selection_preview(input)).push(line());
        }
        if s.result_view == ResultView::Inline && (s.secondary_text().is_some() || s.translating) {
            body = body.push(self.panel_result(input));
        }
        if let Some(note) = &s.notice {
            body = body.push(
                container(scroll::list(
                    text(note).size(12).style(secondary).width(Fill),
                ))
                .padding([3, 12])
                .height(NOTICE),
            );
        }
        body = body.push(
            container(self.panel_grid(self.panel_choices()))
                .padding([GRID_INSET as u16, 6])
                .width(Fill),
        );
        let plugins = self.panel_text_plugins(input);
        if !plugins.is_empty() {
            body = body.push(self.panel_plugins(input, plugins));
        }
        // 自动翻译始终固定在底边；其余场景下让指针落在可拖动的标题栏上。
        match s.result_view {
            ResultView::Consent => {
                column![
                    header,
                    line(),
                    scroll::list(body),
                    self.translation_consent()
                ]
            }
            ResultView::Summary => column![
                header,
                line(),
                scroll::list(body),
                self.translation_summary()
            ],
            ResultView::Expanded => {
                column![header, line(), scroll::list(body), self.panel_result(input)]
            }
            ResultView::Inline if self.panel.direction == PanelDirection::Up => {
                column![scroll::list(body), line(), header]
            }
            ResultView::Inline => column![header, line(), scroll::list(body)],
        }
    }

    fn panel_header(&self) -> Element<'_, Msg> {
        let s = &self.panel.session;
        let panel = tool_item("super-panel");
        let label = if self.panel.uses_list() {
            self.panel.file_title()
        } else if !s.input.is_empty() {
            trf!("已选 {} 字", s.input.chars().count())
        } else {
            panel.name.clone()
        };
        let title = text(label)
            .size(if !s.files.is_empty() {
                13
            } else if s.is_empty() || self.panel.uses_list() {
                14
            } else {
                12
            })
            .font(BOLD)
            .wrapping(text::Wrapping::None);
        let title = mouse_area(container(title).width(Fill).center_y(HEADER).clip(true))
            .on_press(Msg::Drag);
        let leading = if s.file_page.is_detail() {
            icon(
                "back",
                Msg::Super(Event::File(self.panel.revision, super::files::Action::Back)),
            )
        } else if s.is_empty() {
            container(self.icon(&panel, 21)).center_x(28).into()
        } else {
            icon("back", Msg::Super(Event::Clear))
        };
        let mut header = row![leading, title].align_y(Center).spacing(4);
        if !s.input.is_empty() && !self.panel.uses_list() {
            header = header.push(
                pick_list(Language::ALL, Some(s.language), |l| {
                    Msg::Super(Event::Language(l))
                })
                .text_size(12)
                .padding(5)
                .width(if wide_panel() { 138 } else { 92 })
                .style(super::settings::picker),
            );
        } else {
            header = header.push(icon("search", Msg::QuickSearch));
        }
        container(header.push(icon("close", Msg::Hide)))
            .center_y(HEADER)
            .padding([0, 8])
            .width(Fill)
            .into()
    }
}
