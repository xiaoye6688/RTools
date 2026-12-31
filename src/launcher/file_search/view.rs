use super::{Event, Kind, Launcher, Msg, emit};
use crate::style::{self, pill, secondary};
use iced::{
    Center, Element, Fill,
    widget::{Space, column, container, row, text, toggler},
};
use rtools_i18n::tr;

fn toggle(on: bool, event: Event) -> Element<'static, Msg> {
    toggler(on)
        .on_toggle(move |_| emit(event.clone()))
        .size(20)
        .into()
}

fn label(name: &'static str, desc: &'static str) -> Element<'static, Msg> {
    column![
        text(tr(name)).size(14),
        text(tr(desc)).size(12).style(secondary)
    ]
    .spacing(3)
    .width(Fill)
    .into()
}

impl Launcher {
    pub(in crate::launcher) fn file_settings(&self) -> Element<'_, Msg> {
        let ui = &self.file_ui;
        let s = &self.state.settings;
        let sources = &s.search_sources;
        let local = row![
            label("本地文件索引", "桌面、文档、下载与自选目录，支持拼音"),
            pill(
                tr(if ui.expanded {
                    "收起"
                } else {
                    "搜索范围"
                }),
                emit(Event::Expand)
            ),
            toggle(s.file_search, Event::Local)
        ]
        .spacing(10)
        .align_y(Center);
        let mut form = column![container(local).center_y(44)];
        #[cfg(windows)]
        {
            let status = if !sources.everything && !ui.expanded {
                "使用独立安装的 Everything，可关闭本地索引"
            } else if ui.online {
                "已检测到 Everything"
            } else {
                "请先启动 Everything，查询时自动连接"
            };
            let mut external = row![label("Everything", status)]
                .spacing(10)
                .align_y(Center);
            if ui.expanded || sources.everything {
                external = external.push(pill(tr("检测"), emit(Event::Check)));
                if !ui.online {
                    external = external.push(pill(tr("官网下载"), emit(Event::Download)));
                }
            }
            form = form.push(
                container(external.push(toggle(sources.everything, Event::Everything)))
                    .center_y(44),
            );
        }
        if cfg!(any(windows, target_os = "macos")) {
            let system = row![
                label(
                    if cfg!(windows) {
                        "Windows Search"
                    } else {
                        "Spotlight"
                    },
                    if cfg!(windows) && sources.everything {
                        "Everything 不可用时查询系统索引"
                    } else {
                        "按文件名查询系统索引，无需额外建库"
                    }
                ),
                toggle(sources.system, Event::System)
            ]
            .spacing(8)
            .align_y(Center);
            form = form.push(container(system).center_y(44));
        }
        if ui.expanded {
            form = form.push(self.scope_view());
        }
        if let Some(err) = &ui.error {
            form = form.push(text(err.as_str()).size(12).style(text::danger));
        }
        form.into()
    }

    fn scope_view(&self) -> Element<'_, Msg> {
        let s = &self.state.settings;
        let sources = &s.search_sources;
        let mut body = column![
            text(tr("自选目录用于本地索引，排除目录对所有文件搜索源生效。"))
                .size(12)
                .style(secondary)
        ]
        .spacing(8);
        for (kind, paths, title) in [
            (Kind::Include, &sources.folders, "添加文件夹"),
            (Kind::Exclude, &sources.excluded, "排除文件夹"),
        ] {
            body = body.push(
                row![
                    pill(tr(title), emit(Event::Choose(kind))),
                    Space::new().width(Fill),
                    text(format!("{} / {}", paths.len(), super::MAX_FOLDERS))
                        .size(12)
                        .style(secondary)
                ]
                .align_y(Center),
            );
            for (i, path) in paths.iter().enumerate() {
                body = body.push(
                    row![
                        text(path.to_string_lossy().into_owned())
                            .size(13)
                            .width(Fill),
                        pill(tr("移除"), emit(Event::Remove(kind, i)))
                    ]
                    .spacing(8)
                    .align_y(Center),
                );
            }
        }
        if s.file_search {
            body = body.push(style::line()).push(
                row![
                    label(
                        "缓存本地索引",
                        "在本机明文保存文件名、路径和属性，关闭即清除"
                    ),
                    toggle(sources.cache, Event::Cache)
                ]
                .align_y(Center)
                .spacing(8),
            );
        }
        container(body)
            .style(style::card)
            .padding(12)
            .width(Fill)
            .into()
    }
}
