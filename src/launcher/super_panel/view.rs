//! 鼠标旁的选区菜单。保留选择摘要和常用入口，只展示能处理当前内容的操作。
mod content;

use super::{
    Event, Item, Language, Launcher, MAX_TOOLS, Msg, Panel, ResultView, Section, Task,
    menu::Choice, tool_item,
};
use crate::{
    launcher::views::shorten,
    style::{self, BOLD, glyph, line, scroll, secondary},
};
use iced::{
    Center, Element, Fill, Theme,
    widget::{
        Column, Space, button, column, container, mouse_area, operation, pick_list, row,
        scrollable::AbsoluteOffset, text, text_editor,
    },
};
use rtools_desktop::{PANEL_HEADER_HEIGHT as HEADER, PanelDirection};
use rtools_i18n::trf;

const PREVIEW: u32 = 58;
const INSET: u32 = 8;
const RESULT: u32 = 99;
const ACTION: u32 = 35;
const STRIP: u32 = 72;
const NOTICE: u32 = 39;
const MENU: &str = "super-panel-actions";
const VISIBLE_ROWS: usize = 8;

// 译文、服务名与目标语言选择框并排显示，较长的语言名需为操作按钮留出空间。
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
        let actions = actions.min(VISIBLE_ROWS) as u32;
        let result = match s.result_view {
            ResultView::Summary => HEADER,
            ResultView::Expanded => RESULT,
            ResultView::Inline => u32::from(s.secondary_text().is_some() || s.translating) * RESULT,
        };
        let notice = u32::from(s.notice.is_some());
        // 预览、菜单和页脚之间留白与窗口外边线一起计入。
        HEADER + PREVIEW + INSET + 14 + actions * ACTION + result + notice * NOTICE
    }

    pub(super) fn scroll_to_action(&self, count: usize) -> Task<Msg> {
        let Some(row) = self.session.highlighted.filter(|_| count > VISIBLE_ROWS) else {
            return Task::none();
        };
        let top = row
            .saturating_sub(VISIBLE_ROWS / 2)
            .min(count - VISIBLE_ROWS);
        operation::scroll_to(
            MENU,
            AbsoluteOffset {
                x: 0.,
                y: (top as u32 * ACTION) as f32,
            },
        )
    }
}

impl Launcher {
    pub(in crate::launcher) fn panel_size(&self) -> (u32, u32) {
        let config = &self.state.settings.super_panel;
        let strips =
            u32::from(!config.tools.is_empty()) + u32::from(self.panel_pins().next().is_some());
        let actions = self.panel_choices().len();
        let send_text = !self.panel_text_plugins(&self.panel.input()).is_empty();
        (
            if wide_panel() { 494 } else { 394 },
            self.panel.body_height(actions) + strips * STRIP + u32::from(send_text) * ACTION,
        )
    }

    pub(in crate::launcher) fn panel_view(&self) -> Column<'_, Msg> {
        let s = &self.panel.session;
        let input = s.input.text();
        let header = self.panel_header(&input);
        let mut body = column![self.selection_preview(&input)];
        if s.result_view == ResultView::Inline && (s.secondary_text().is_some() || s.translating) {
            body = body.push(self.panel_result(&input));
        }
        if let Some(note) = &s.notice {
            body = body.push(
                container(text(shorten(note, 84)).size(12).style(secondary))
                    .padding([3, 15])
                    .height(NOTICE)
                    .center_y(NOTICE)
                    .clip(true),
            );
        }
        let mut menu = Column::new().width(Fill);
        let mut language_picker = true;
        let choices = self.panel_choices();
        let overflow = choices.len() > VISIBLE_ROWS;
        for (i, choice) in choices.into_iter().enumerate() {
            let picker =
                language_picker && matches!(choice.event, Event::Translate | Event::QuickTranslate);
            language_picker &= !picker;
            menu = menu.push(self.panel_action_row(i, choice, picker));
        }
        let plugins = self.panel_text_plugins(&input);
        if !plugins.is_empty() {
            menu = menu.push(self.panel_plugins(&input, plugins));
        }
        let menu = if overflow {
            container(scroll::named(MENU, menu)).height(VISIBLE_ROWS as u32 * ACTION)
        } else {
            container(menu)
        };
        body = body.push(container(menu).padding([6, 8]).width(Fill));
        // 手动输入时让常用工具始终靠近指针。打字时保持编辑器在控件树中的位置。
        let tools_first =
            self.panel.direction == PanelDirection::Down && s.files.is_empty() && !s.preview;
        let body = body.padding(iced::Padding {
            top: INSET as f32,
            ..Default::default()
        });
        let shortcuts = self.panel_strips(tools_first);
        let content = if tools_first {
            column![shortcuts, body]
        } else {
            column![body, shortcuts]
        };
        // 自动翻译固定在面板底部。向上展开时，译文行也占用与标题栏等高的指针区域。
        if s.result_view != ResultView::Inline {
            let footer = match s.result_view {
                ResultView::Summary => self.translation_summary(),
                _ => self.panel_result(&input),
            };
            return column![header, scroll::list(content), footer];
        }
        // 标题栏不参与滚动，空间不足或译文展开后仍可拖动和关闭。
        match self.panel.direction {
            PanelDirection::Down => column![header, scroll::list(content)],
            PanelDirection::Up => column![scroll::list(content), header],
        }
    }

    fn panel_strips(&self, tools_first: bool) -> Column<'_, Msg> {
        let config = &self.state.settings.super_panel;
        let mut strips = Column::new().width(Fill);
        let mut pins = self.panel_pins().peekable();
        let pins = pins.peek().is_some().then(|| {
            self.panel_shortcuts(
                pins.map(|i| (self.library.saved_item(i), Msg::Launch(i.clone()))),
                tools_first,
            )
        });
        let tools = (!config.tools.is_empty()).then(|| {
            let tools = config
                .tools
                .iter()
                .filter_map(|id| rtools_builtin::get(id))
                .filter(|tool| tool.id != "super-panel")
                .take(MAX_TOOLS)
                .map(|t| (tool_item(t.id), Msg::Super(Event::Tool(t.id))));
            self.panel_shortcuts(tools, tools_first)
        });
        let rows = if tools_first {
            [tools, pins]
        } else {
            [pins, tools]
        };
        for strip in rows.into_iter().flatten() {
            strips = strips.push(strip);
        }
        strips
    }

    fn panel_header(&self, input: &str) -> Element<'_, Msg> {
        let s = &self.panel.session;
        let context = if !s.files.is_empty() {
            trf!("已选 {} 项", s.files.len())
        } else if s.preview {
            trf!("已选 {} 字", input.chars().count())
        } else {
            String::new()
        };
        let panel = tool_item("super-panel");
        let title = mouse_area(
            row![
                self.icon(&panel, 20),
                text(panel.name).size(14).font(BOLD),
                text(context).size(12).style(secondary),
                Space::new().width(Fill)
            ]
            .align_y(Center)
            .spacing(8),
        )
        .on_press(Msg::Drag);
        container(
            row![
                title,
                icon("settings", Msg::Section(Section::Super)),
                icon("close", Msg::Hide)
            ]
            .align_y(Center)
            .spacing(3),
        )
        .center_y(HEADER)
        .padding([0, 12])
        .width(Fill)
        .into()
    }

    fn panel_action_row(&self, index: usize, choice: Choice, picker: bool) -> Element<'_, Msg> {
        let s = &self.panel.session;
        let highlighted = s.highlighted == Some(index) && s.can_navigate();
        let translate = matches!(choice.event, Event::Translate | Event::QuickTranslate);
        let configured = matches!(choice.event, Event::Translate);
        let visual: Element<'_, Msg> = match &choice.event {
            Event::Tool(id) => self.icon(&tool_item(id), 21),
            Event::Plugin(item, _) => self.icon(item, 21),
            _ => glyph(choice.icon, 18).into(),
        };
        let mut label = row![
            container(visual).center_x(24),
            text(choice.label).size(14).width(Fill),
        ]
        .align_y(Center)
        .spacing(9);
        if !choice.hint.is_empty() {
            label = label.push(text(choice.hint).size(12).style(secondary));
        } else if configured {
            label = label.push(style::key(if cfg!(target_os = "macos") {
                "⌘ ↵"
            } else {
                "Ctrl ↵"
            }));
        } else if highlighted && !picker {
            label = label.push(style::key("Enter"));
        }
        let action = button(label)
            .padding([6, 9])
            .height(ACTION)
            .width(Fill)
            .style(style::selectable(highlighted))
            .on_press_maybe((!translate || !s.translating).then_some(Msg::Super(choice.event)));
        let mut row = row![action].width(Fill).align_y(Center).spacing(4);
        if picker {
            row = row.push(
                pick_list(Language::ALL, Some(s.language), |l| {
                    Msg::Super(Event::Language(l))
                })
                .text_size(12)
                .padding(5)
                .width(if wide_panel() { 154 } else { 104 })
                .style(super::settings::picker),
            );
        }
        row.into()
    }

    fn panel_shortcuts(
        &self,
        items: impl Iterator<Item = (Item, Msg)>,
        line_below: bool,
    ) -> Element<'_, Msg> {
        let mut strip = row![].spacing(3);
        let (width, units) = if wide_panel() { (92, 13) } else { (72, 10) };
        for (item, message) in items {
            let label = text(shorten(&item.name, units))
                .size(12)
                .align_x(Center)
                .width(Fill);
            let tile = column![self.icon(&item, 25), container(label).height(18).clip(true)]
                .spacing(5)
                .align_x(Center);
            strip = strip.push(
                button(tile)
                    .style(style::selectable(false))
                    .padding([6, 1])
                    .width(width)
                    .on_press(message),
            );
        }
        let strip = container(strip)
            .padding([5, 10])
            .width(Fill)
            .center_y(STRIP - 1);
        if line_below {
            column![strip, line()].into()
        } else {
            column![line(), strip].into()
        }
    }
}

fn editor_style(theme: &Theme, _: text_editor::Status) -> text_editor::Style {
    let p = style::palette(theme);
    text_editor::Style {
        background: p.field.into(),
        border: style::border(p.border, 8.),
        placeholder: p.muted,
        value: p.fg,
        selection: theme.extended_palette().primary.weak.color,
    }
}
