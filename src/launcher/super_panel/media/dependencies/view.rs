//! 每个工具拥有单独的来源、版本和下载状态。设置页绘制不联网，也不执行程序。
use super::{Catalog, Command, Entry, Job, Manager, Source, Tool, message};
use crate::{
    launcher::{
        Launcher, Msg,
        super_panel::{Event, preferences::Change},
    },
    style::{self, BOLD, action, card, pill, secondary},
};
use iced::{
    Center, Element, Fill,
    widget::{Space, column, container, row, text, toggler, tooltip},
};
use rtools_i18n::{tr, trf};
use std::sync::atomic::Ordering;

impl Source {
    fn label(self) -> &'static str {
        match self {
            Self::System => tr("系统安装"),
            Self::Bundled => tr("应用随附"),
            Self::Managed => tr("独立下载"),
        }
    }
}

fn size(bytes: u64) -> String {
    format!("{:.1} MB", bytes as f64 / 1_000_000.)
}

impl Entry {
    fn status(&self) -> String {
        match self.job {
            Some(Job::Check) => tr("正在检查更新…").into(),
            Some(Job::Install) => {
                if self.progress.cancelled() {
                    return tr("正在取消…").into();
                }
                let now = self.progress.received.load(Ordering::Relaxed);
                let total = self.progress.total.load(Ordering::Relaxed);
                if total == 0 {
                    return trf!("正在下载 · {}", size(now));
                }
                if now >= total {
                    return tr("正在验证工具…").into();
                }
                format!("{} / {} · {}%", size(now), size(total), now * 100 / total)
            }
            Some(_) => tr("正在检测…").into(),
            None => {
                if let Some(release) = &self.release {
                    let current = self.info.as_ref().and_then(|v| v.tag.as_deref());
                    if current == Some(release.version.as_str()) {
                        return tr("独立副本已是最新").into();
                    }
                    let mut next = trf!("可下载版本 {}", release.version);
                    if release.size > 0 {
                        next.push_str(&format!(" · {}", size(release.size)));
                    }
                    return next;
                }
                String::new()
            }
        }
    }

    fn controls(&self, tool: Tool) -> Element<'static, Msg> {
        let info = self.info.as_ref();
        let active = info.and_then(|i| i.active);
        let mut buttons = row![].align_y(Center).spacing(4);
        if self.job.is_some() {
            if self.job == Some(Job::Install) && !self.progress.cancelled() {
                buttons = buttons.push(pill(tr("取消"), message(tool, Command::Cancel)));
            }
            return buttons.into();
        }
        let start = |job| message(tool, Command::Start(job));
        if let Some(info) = info {
            for (source, _) in &info.available {
                if Some(*source) != active {
                    buttons = buttons.push(
                        iced::widget::button(text(trf!("使用{}", source.label())).size(13))
                            .on_press(start(Job::Select(*source)))
                            .padding([6, 10])
                            .style(style::soft),
                    );
                }
            }
        }
        let tag = info.and_then(|info| info.tag.as_deref());
        let offer = match (tag, self.release.as_ref()) {
            _ if self.error.as_deref() == Some(tr(super::catalog::DAMAGED)) => Some(tr("重新下载")),
            (None, _) => Some(tr("下载独立版")),
            (Some(current), Some(next)) if current != next.version => Some(tr("更新独立版")),
            _ => None,
        };
        buttons = buttons
            .push(pill(tr("检测版本"), start(Job::Detect)))
            .push(pill(tr("检查更新"), start(Job::Check)));
        buttons
            .push(offer.map(|title| action(title, start(Job::Install))))
            .wrap()
            .into()
    }

    fn row(&self, tool: Tool, enabled: bool) -> Element<'static, Msg> {
        let (title, change): (_, fn(bool) -> Change) = match tool {
            Tool::Ffmpeg => (tr("音视频转换 · FFmpeg"), Change::Ffmpeg),
            Tool::YtDlp => (tr("视频解析 · yt-dlp"), Change::YtDlp),
        };
        let toggle = toggler(enabled)
            .on_toggle(move |v| Msg::Super(Event::Configure(change(v))))
            .size(18);
        let info = self.info.as_ref();
        let path = info.and_then(|i| i.path(i.active));
        let origin = if let (Some(source), Some(path)) = (info.and_then(|i| i.active), path) {
            let version = info
                .and_then(|i| i.version.as_deref())
                .unwrap_or(tr("版本待检测"));
            let label = format!(
                "{} · {}",
                source.label(),
                crate::launcher::views::shorten(version, 28)
            );
            tooltip(
                text(label).size(12).style(secondary),
                container(text(path.display().to_string()).size(12))
                    .padding(8)
                    .max_width(510)
                    .style(card),
                tooltip::Position::Top,
            )
            .into()
        } else {
            Element::from(
                text(if self.job == Some(Job::Scan) {
                    ""
                } else {
                    tr("未安装")
                })
                .size(12)
                .style(secondary),
            )
        };
        let header = row![
            text(title).font(BOLD).size(14),
            origin,
            Space::new().width(Fill),
            toggle
        ]
        .spacing(12)
        .align_y(Center);
        let status = self.status();
        let controls = column![]
            .push((!status.is_empty()).then(|| text(status).size(12).style(style::accent)))
            .push(container(self.controls(tool)).align_right(Fill))
            .spacing(4);
        let error = self
            .error
            .as_ref()
            .map(|e| text(e.clone()).size(12).style(text::danger));
        container(column![header, controls].push(error).spacing(5))
            .width(Fill)
            .padding([11, 14])
            .style(card)
            .into()
    }
}

impl Launcher {
    pub(in crate::launcher::super_panel) fn media_plugins(&self) -> Element<'_, Msg> {
        let s = &self.state.settings.super_panel;
        let [ffmpeg, yt] = &self.panel.dependencies.entries;
        column![
            text(tr("可选媒体插件")).font(BOLD).size(15),
            text(tr(
                "可直接使用系统工具。独立下载后自动切换，不会覆盖系统安装。悬停版本可查看路径。"
            ))
            .size(12)
            .style(secondary),
            ffmpeg.row(Tool::Ffmpeg, s.ffmpeg),
            yt.row(Tool::YtDlp, s.yt_dlp),
        ]
        .spacing(7)
        .into()
    }
}

impl Manager {
    pub(super) fn samples(&mut self) {
        self.entries[0].info = Some(Catalog {
            active: Some(Source::System),
            available: vec![(Source::System, "Tools/ffmpeg".into())],
            version: Some("7.1.1".into()),
            tag: None,
        });
        self.entries[1].info = Some(Catalog::default());
    }
}
