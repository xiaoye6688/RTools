//! 剪贴板列表卡片。只绘制短文本和后台生成的缩略图。
use super::{Filter, Msg, Panel, Selection};
use crate::style::{self, BOLD, glyph, palette, pill, secondary};
use chrono::{DateTime, Datelike, Local};
use iced::{
    Center, Element, Fill, Theme, color,
    widget::{button, column, container, image, row, svg, text, tooltip},
};
use rtools_clipboard::{Entry, History, Kind};
use rtools_i18n::tr;
use std::collections::HashMap;

impl Panel {
    /// 仅面板打开时保留当前记录的缩略图。历史库已生成小尺寸 RGBA，无需再解码原图。
    pub(crate) fn sync_thumbnails(&mut self, history: &History) {
        let Some(cache) = &mut self.thumbnails else {
            return;
        };
        let mut current = HashMap::with_capacity(cache.len());
        for entry in history.entries() {
            if let Some((w, h, rgba)) = entry.thumbnail() {
                let handle = cache
                    .remove(&entry.id)
                    .unwrap_or_else(|| image::Handle::from_rgba(w, h, rgba.to_vec()));
                current.insert(entry.id, handle);
            }
        }
        *cache = current;
        if let Selection::Preview(id) = self.selection
            && !history.entries().iter().any(|entry| entry.id == id)
        {
            self.preview = None;
        }
    }
}

pub(super) fn item(
    entry: &Entry,
    selection: Selection,
    now: DateTime<Local>,
    thumbnail: Option<image::Handle>,
) -> Element<'_, Msg> {
    let content = button(caption(entry, thumbnail))
        .style(style::selectable(false))
        .padding([5, 7])
        .width(Fill)
        .on_press(Msg::Preview(entry.id));
    let mut line = row![content].spacing(6).align_y(Center);
    if selection == Selection::Remove(entry.id) {
        let remove = button(text(tr("确认移除")).size(13))
            .style(style::danger)
            .padding([6, 10])
            .on_press(Msg::ConfirmRemove(entry.id));
        line = line.push(pill(tr("取消"), Msg::Cancel)).push(remove);
    } else {
        let mark = if entry.pinned {
            tr("取消收藏")
        } else {
            tr("加入收藏")
        };
        let time = time_label(entry.copied_at, now)
            .map(|value| container(text(value).size(11).style(secondary)).padding([0, 4]));
        line = line
            .push(time)
            .push(control(star(entry.pinned), mark, Msg::Pin(entry.id)))
            .push(control(glyph("copy", 16), tr("复制"), Msg::Copy(entry.id)))
            .push(control(trash(), tr("删除"), Msg::AskRemove(entry.id)));
    }
    container(line)
        .padding(iced::Padding {
            right: 11.,
            ..iced::Padding::new(7.)
        })
        .width(Fill)
        .style(surface)
        .into()
}

pub(super) fn surface(theme: &Theme) -> container::Style {
    let p = palette(theme);
    container::Style::default()
        .background(p.bg)
        .color(p.fg)
        .border(style::border(p.border, 10.))
}

fn time_label(seconds: Option<u64>, now: DateTime<Local>) -> Option<String> {
    let local = DateTime::from_timestamp(i64::try_from(seconds?).ok()?, 0)?.with_timezone(&Local);
    let format = if local.date_naive() == now.date_naive() {
        "%H:%M"
    } else if local.year() == now.year() {
        "%m-%d %H:%M"
    } else {
        "%Y-%m-%d"
    };
    Some(local.format(format).to_string())
}

fn caption(entry: &Entry, thumbnail: Option<image::Handle>) -> Element<'_, Msg> {
    if let Some(handle) = thumbnail {
        return row![
            image(handle).width(64).height(38).border_radius(4),
            text(entry.preview()).size(13).style(secondary),
        ]
        .spacing(10)
        .align_y(Center)
        .into();
    }
    if let Some(files) = entry.files()
        && let Some(first) = files.first()
    {
        let name = if files.len() == 1 {
            first
                .file_name()
                .map(|x| x.to_string_lossy())
                .unwrap_or_else(|| entry.preview())
        } else {
            entry.preview()
        };
        let file = container(
            text(name)
                .size(14)
                .font(BOLD)
                .wrapping(text::Wrapping::None),
        )
        .max_height(18)
        .clip(true);
        let path = container(
            text(first.to_string_lossy())
                .size(12)
                .style(secondary)
                .wrapping(text::Wrapping::None),
        )
        .max_height(16)
        .clip(true);
        return row![
            style::accent_icon("file", 26),
            column![file, path].spacing(2).width(Fill)
        ]
        .align_y(Center)
        .spacing(9)
        .into();
    }
    let value = summary(entry.full_text().unwrap_or_default());
    let label = text(value)
        .size(14)
        .line_height(iced::Pixels(19.))
        .wrapping(text::Wrapping::WordOrGlyph)
        .width(Fill);
    container(label)
        .max_height(57)
        .clip(true)
        .width(Fill)
        .into()
}

// 不把整篇剪贴板文本交给排版器，保留可见的段落与换行。
fn summary(value: &str) -> String {
    let mut chars = value.trim().chars().filter(|ch| *ch != '\r');
    let mut body = String::new();
    let mut lines = 1;
    for ch in chars.by_ref().take(180) {
        if ch == '\n' {
            lines += 1;
            if lines > 3 {
                body.push('…');
                return body;
            }
        }
        body.push(ch);
    }
    if chars.next().is_some() {
        body.push('…');
    }
    body
}

pub(super) fn control(
    icon: svg::Svg<'static>,
    label: &'static str,
    message: Msg,
) -> Element<'static, Msg> {
    let button = button(container(icon).center(16))
        .on_press(message)
        .padding(7)
        .style(|theme, status| {
            let mut result = style::soft(theme, status);
            let p = palette(theme);
            result.background = Some(
                match status {
                    button::Status::Hovered | button::Status::Pressed => p.selected,
                    _ => p.field,
                }
                .into(),
            );
            result
        });
    tooltip(button, text(label).size(12), tooltip::Position::Top)
        .style(style::popup)
        .gap(4)
        .into()
}

pub(super) fn tab_icon(filter: Filter) -> svg::Svg<'static> {
    let (name, tone) = match filter {
        Filter::All => return style::accent_icon("grid", 16),
        Filter::Pinned => return star(true),
        Filter::Type(Kind::Text) => ("file", color!(0x5289cd)),
        Filter::Type(Kind::Image) => ("picture", color!(0x239882)),
        Filter::Type(Kind::Files) => ("folder", color!(0xd78d36)),
    };
    glyph(name, 16).style(move |_, _| svg::Style { color: Some(tone) })
}

fn star(filled: bool) -> svg::Svg<'static> {
    outlined(
        "M12 2.5 15 9l7 .9-5.1 4.9 1.2 7-6.1-3.4-6.1 3.4 1.2-7L2 9.9 9 9Z",
        filled,
    )
}

fn trash() -> svg::Svg<'static> {
    outlined("M3 6h18M9 6V3h6v3M5 6l1 15h12l1-15M10 10v7M14 10v7", false)
}

fn outlined(path: &str, filled: bool) -> svg::Svg<'static> {
    let fill = if filled { "white" } else { "none" };
    let xml = format!(
        r#"<svg xmlns="http://www.w3.org/2000/svg" viewBox="0 0 24 24"><path d="{path}" fill="{fill}" stroke="white" stroke-width="1.8" stroke-linecap="round" stroke-linejoin="round"/></svg>"#
    );
    svg(svg::Handle::from_memory(xml.into_bytes()))
        .width(16)
        .height(16)
        .style(move |theme: &Theme, _| svg::Style {
            color: Some(if filled {
                color!(0xefa926)
            } else {
                palette(theme).subtle
            }),
        })
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn summaries_preserve_three_lines_and_bound_long_unicode() {
        assert_eq!(summary("一\r\n二\n三\n四"), "一\n二\n三…");
        assert_eq!(summary(&"🍊".repeat(181)), format!("{}…", "🍊".repeat(180)));
    }

    #[test]
    fn missing_timestamps_do_not_look_like_recent_copies() {
        let now = Local::now();
        assert!(time_label(None, now).is_none());
        assert!(time_label(Some(u64::MAX), now).is_none());
        assert_eq!(
            time_label(Some(now.timestamp() as u64), now),
            Some(now.format("%H:%M").to_string())
        );
    }
}
