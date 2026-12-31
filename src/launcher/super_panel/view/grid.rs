//! 选区操作、常用工具与固定项共用一套三列网格和键盘索引。
use super::{
    COLUMNS, Choice, Event, Launcher, Msg, Panel, Task, glyph, scroll, secondary, shorten, style,
    tool_item, wide_panel,
};
use iced::{
    Center, Element, Fill, Theme,
    widget::{
        Space, button, column, container, operation, row, scrollable::AbsoluteOffset, svg, text,
        tooltip,
    },
};
use rtools_i18n::tr;

const MENU: &str = "super-panel-actions";
const ROW: u32 = 74;
const ICON: u32 = 28;
const VISIBLE_ROWS: usize = 4;

pub(super) fn height(count: usize) -> u32 {
    count.div_ceil(COLUMNS).min(VISIBLE_ROWS) as u32 * ROW
}

impl Panel {
    pub(in crate::launcher::super_panel) fn scroll_to_action(&self, count: usize) -> Task<Msg> {
        let rows = count.div_ceil(COLUMNS);
        let Some(index) = self.session.highlighted.filter(|_| rows > VISIBLE_ROWS) else {
            return Task::none();
        };
        let top = (index / COLUMNS)
            .saturating_sub(VISIBLE_ROWS / 2)
            .min(rows - VISIBLE_ROWS);
        operation::scroll_to(
            MENU,
            AbsoluteOffset {
                x: 0.,
                y: (top as u32 * ROW) as f32,
            },
        )
    }
}

impl Launcher {
    pub(super) fn panel_grid(&self, actions: Vec<Choice>) -> Element<'_, Msg> {
        let count = actions.len();
        let mut actions = actions.into_iter().enumerate();
        let mut rows = Vec::new();
        for _ in 0..count.div_ceil(COLUMNS) {
            let mut tiles = row![].width(Fill).height(ROW);
            for column in 0..COLUMNS {
                if count == 1 && column == 0 {
                    tiles = tiles.push(Space::new().width(Fill));
                    continue;
                }
                tiles = match actions.next() {
                    Some((index, choice)) => tiles.push(self.panel_tile(index, choice)),
                    None => tiles.push(Space::new().width(Fill)),
                };
            }
            rows.push(tiles.into());
        }
        // 向上展开时仍把用户的第一排常用工具放在靠近指针的一侧。
        if self.panel.reverse_rows() {
            rows.reverse();
        }
        let grid = iced::widget::Column::with_children(rows).width(Fill);
        if count > COLUMNS * VISIBLE_ROWS {
            container(scroll::named(MENU, grid))
                .height(height(count))
                .into()
        } else {
            grid.into()
        }
    }

    fn panel_tile(&self, index: usize, choice: Choice) -> Element<'static, Msg> {
        let selected = self.panel.session.highlighted == Some(index);
        let translation = matches!(
            choice.event,
            Event::Translate | Event::QuickTranslate | Event::GoogleWeb
        );
        let translating = self.panel.session.translating && translation;
        let visual = match &choice.event {
            Event::Tool(id) => self.icon(&tool_item(id), ICON),
            Event::Plugin(item, _) | Event::Pin(item) => self.icon(item, ICON),
            Event::Customize => glyph("add", 24).into(),
            _ => action_icon(choice.icon),
        };
        let (label, hint) = match choice.event {
            Event::Translate | Event::GoogleWeb if choice.hint.is_empty() => {
                (tr("网页翻译"), "Google")
            }
            Event::Reveal if self.panel.session.files.len() == 1 => (tr("文件位置"), ""),
            Event::Translate | Event::QuickTranslate => (tr("翻译"), choice.hint.as_str()),
            _ => (choice.label.as_str(), ""),
        };
        let detail =
            label != choice.label || matches!(choice.event, Event::Pin(_) | Event::Plugin(..));
        let label = text(shorten(label, if wide_panel() { 30 } else { 22 }))
            .size(12)
            .align_x(Center)
            .width(Fill);
        let caption: Element<'_, Msg> = if hint.is_empty() {
            label.wrapping(text::Wrapping::WordOrGlyph).into()
        } else {
            column![
                label.wrapping(text::Wrapping::None),
                text(hint.to_owned())
                    .size(11)
                    .style(secondary)
                    .wrapping(text::Wrapping::None)
            ]
            .align_x(Center)
            .into()
        };
        let tile = column![
            container(visual).center_x(ICON).center_y(ICON),
            container(caption).width(Fill).height(32).clip(true),
        ]
        .spacing(5)
        .align_x(Center);
        let button = button(tile)
            .width(Fill)
            .height(ROW)
            .padding(iced::Padding {
                top: 8.,
                bottom: 1.,
                left: 4.,
                right: 4.,
            })
            .style(style::selectable(selected))
            .on_press_maybe((!translating).then_some(Msg::Super(choice.event)));
        if detail {
            let label = if choice.hint.is_empty() {
                choice.label
            } else {
                format!("{} · {}", choice.label, choice.hint)
            };
            tooltip(
                button,
                container(text(label).size(12).wrapping(text::Wrapping::WordOrGlyph))
                    .max_width(215),
                tooltip::Position::Bottom,
            )
            .style(style::popup)
            .into()
        } else {
            button.into()
        }
    }
}

fn action_icon(name: &str) -> Element<'static, Msg> {
    let symbol = glyph(name, 19).style(|theme: &Theme, _| svg::Style {
        color: Some(style::palette(theme).accent),
    });
    container(symbol)
        .center_x(ICON)
        .center_y(ICON)
        .style(|theme| {
            container::Style::default()
                .background(style::palette(theme).selected)
                .border(iced::Border::default().rounded(7.))
        })
        .into()
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn height_includes_partial_rows_without_extra_empty_space() {
        for (count, rows) in [
            (0, 0),
            (1, 1),
            (3, 1),
            (4, 2),
            (6, 2),
            (10, 4),
            (12, 4),
            (60, 4),
        ] {
            assert_eq!(height(count), ROW * rows);
        }
    }
}
