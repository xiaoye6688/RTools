use super::{Event, Group, Msg, Panel, Place, Report, back, open_data};
use crate::style::{self, BOLD, action, glyph, line, pill, scroll, secondary};
use iced::widget::{Space, button, column, container, row, text};
use iced::{Center, Element, Fill, Right};
use rtools_i18n::tr;

fn size(bytes: u64) -> String {
    let mut value = bytes as f64;
    for unit in ["B", "KiB", "MiB", "GiB", "TiB"] {
        if value < 1024. || unit == "TiB" {
            return if unit == "B" {
                format!("{bytes} B")
            } else {
                format!("{value:.1} {unit}")
            };
        }
        value /= 1024.;
    }
    unreachable!()
}

impl Panel {
    pub(in crate::launcher) fn shortcut(&self) -> Element<'static, Msg> {
        let (icon, label, msg) = if self.visible {
            ("back", tr("返回设置"), back())
        } else {
            ("folder", tr("存储空间"), Msg::Storage(Event::Show))
        };
        button(
            row![glyph(icon, 16), text(label).size(14)]
                .spacing(8)
                .align_y(Center),
        )
        .padding([7, 10])
        .style(style::soft)
        .on_press(msg)
        .into()
    }

    pub(in crate::launcher) fn view(&self) -> Element<'_, Msg> {
        let mut summary = row![text(tr("数据目录")).size(15).font(BOLD)]
            .spacing(10)
            .align_y(Center);
        if let Some(report) = &self.report {
            summary = summary.push(
                text(size(report.total()))
                    .size(16)
                    .font(BOLD)
                    .style(style::accent),
            );
            if report.partial {
                summary = summary.push(text(tr("部分文件未计入")).size(12).style(secondary));
            }
        }
        summary = summary.push(Space::new().width(Fill));
        if self.scan.is_some() {
            summary = summary.push(text(tr("正在统计…")).size(13).style(secondary));
        } else {
            summary = summary.push(pill(tr("刷新"), Msg::Storage(Event::Refresh)));
        }
        let mut head = column![summary.push(action(tr("打开数据目录"), open_data()))].spacing(7);
        if let Some(report) = &self.report {
            head = head.push(
                text(report.root.to_string_lossy())
                    .size(13)
                    .style(secondary)
                    .wrapping(text::Wrapping::Glyph),
            );
        }
        let mut body = column![
            container(head)
                .padding([12, 16])
                .width(Fill)
                .style(style::card)
        ]
        .spacing(8);
        if let Some(report) = &self.report {
            let mut categories = column![];
            for group in Group::ALL {
                if group == Group::Other && !report.sizes.contains_key(&group) {
                    continue;
                }
                categories = categories.push(category(report, group)).push(line());
            }
            body = body.push(categories);
        }
        scroll::list(body.push(other_locations()).padding([0, 4]))
    }
}

fn category(report: &Report, group: Group) -> Element<'static, Msg> {
    let (label, icon) = match group {
        Group::Settings => (tr("配置与个人数据"), "settings"),
        Group::Plugins => (tr("插件文件"), "box"),
        Group::Wasm => (tr("WASM 目录"), "box"),
        Group::PluginData => (tr("插件数据"), "folder"),
        Group::Media => (tr("媒体工具"), "folder"),
        Group::Clipboard => (tr("剪贴板历史"), "copy"),
        Group::Cache => (tr("索引与缓存"), "file"),
        Group::Other => (tr("其他文件"), "folder"),
    };
    let detail = report.detail(group);
    let mut caption = column![text(label).size(14)].width(Fill).spacing(1);
    if !detail.is_empty() {
        caption = caption.push(text(detail).size(12).style(secondary));
    }
    let mut row = row![glyph(icon, 18), caption].align_y(Center).spacing(12);
    if let Some(bytes) = report.sizes.get(&group) {
        let action = if matches!(group, Group::Settings | Group::Cache) {
            tr("文件位置")
        } else {
            tr("打开目录")
        };
        row = row.push(text(size(*bytes)).size(13).align_x(Right)).push(
            container(pill(
                action,
                Msg::Storage(Event::Open(Place::Category(group))),
            ))
            .width(135)
            .align_x(Right),
        );
    } else {
        let status = if report.partial {
            "—"
        } else {
            tr("未创建")
        };
        row = row.push(text(status).size(13).style(secondary));
    }
    container(row).padding([5, 8]).width(Fill).into()
}

fn other_locations() -> Element<'static, Msg> {
    let mut links = row![].spacing(6).align_y(Center);
    for (label, place) in [
        (tr("程序目录"), Place::Program),
        (tr("系统下载目录"), Place::Downloads),
        ("FFmpeg", Place::Tool("ffmpeg")),
        ("yt-dlp", Place::Tool("yt-dlp")),
    ] {
        links = links.push(
            button(
                row![text(label).size(13), glyph("open", 13)]
                    .spacing(6)
                    .align_y(Center),
            )
            .style(style::soft)
            .padding([6, 8])
            .on_press(Msg::Storage(Event::Open(place))),
        );
    }
    column![
        text(tr("其他位置")).size(14).font(BOLD),
        links.wrap(),
        text(tr(
            "仅统计数据目录内的文件。点击工具名可定位当前使用的程序。"
        ))
        .size(12)
        .style(secondary),
        text(tr("清理前请退出 RTools，并备份重要数据。"))
            .size(12)
            .style(secondary),
    ]
    .spacing(5)
    .padding([4, 0])
    .into()
}
