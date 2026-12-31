//! 设置页的检查、提醒、下载进度和安装包操作。
use super::{hint, space};
use crate::launcher::updates::{Action, Event, Kind, Phase, Reminder, Trigger};
use crate::launcher::{Launcher, Msg};
use crate::style::{self, BOLD, action, pill, secondary};
use iced::widget::{column, container, progress_bar, row, text, toggler};
use iced::{Center, Element, Fill};
use rtools_i18n::tr;

impl Launcher {
    pub(super) fn app_update_row(&self) -> Element<'_, Msg> {
        let update = &self.updates;
        let settings = &self.state.settings;
        let now = crate::app_update::now();
        let release = update.details(settings, now);
        let mut title = format!("RTools  {}", env!("CARGO_PKG_VERSION"));
        if let Some(release) = release {
            title.push_str(&format!("  →  {}", release.version));
        }
        let status = self.update_status(now, release.is_some());
        let summary = column![text(title).size(15).font(BOLD), status]
            .spacing(4)
            .width(Fill);
        let mut header = row![summary].align_y(Center).spacing(4);
        if !update.checking() && !update.transfer.busy() {
            header = header.push(pill(
                tr("检查更新"),
                Msg::AppUpdate(Event::Check(Trigger::Manual)),
            ));
        }
        let notes = pill(tr("查看更新日志"), Msg::AppUpdate(Event::Notes));
        let mut block = column![container(header.push(notes)).center_y(50)];
        if !update.checking() && (release.is_some() || update.transfer.busy()) {
            block = block.push(self.update_controls(release));
        }
        let automatic = toggler(settings.check_app_updates)
            .on_toggle(|on| Msg::AppUpdate(Event::Toggle(on)))
            .size(20);
        block
            .push(
                container(
                    row![
                        text(tr("自动检查应用更新")).size(14),
                        hint(tr("每 12 小时检查一次，仅提示新版")),
                        space(),
                        automatic
                    ]
                    .align_y(Center)
                    .spacing(12),
                )
                .center_y(36),
            )
            .into()
    }

    fn update_status(&self, now: u64, has_release: bool) -> Element<'_, Msg> {
        let update = &self.updates;
        let settings = &self.state.settings;
        let phase = if has_release || update.transfer.busy() {
            &update.transfer.phase
        } else {
            &Phase::Idle
        };
        let error = !update.checking()
            && (matches!(phase, Phase::Failed(_) | Phase::Ready(_, Some(_)))
                || (matches!(phase, Phase::Idle) && update.check_error()));
        let status = match phase {
            _ if update.checking() => update.status(settings, now),
            Phase::Fetching { .. } => tr("正在下载到系统「下载」文件夹").into(),
            Phase::Opening => tr("正在重新校验文件…").into(),
            Phase::Failed(reason) | Phase::Ready(_, Some(reason)) => tr(reason).to_owned(),
            Phase::Ready(_, None) if update.transfer.kind() == Some(Kind::Portable) => {
                tr("便携 ZIP 已保存到「下载」并通过 SHA-256 校验").into()
            }
            Phase::Ready(_, None) if cfg!(windows) => {
                tr("安装包已校验，确认安装后将自动退出 RTools").into()
            }
            Phase::Ready(_, None) => {
                tr("已保存到「下载」并通过 SHA-256 校验，请退出 RTools 后安装").into()
            }
            Phase::Idle => update.status(settings, now),
        };
        text(status)
            .size(12)
            .style(move |theme: &iced::Theme| {
                if error {
                    text::Style {
                        color: Some(if theme.extended_palette().is_dark {
                            iced::color!(0xffb391)
                        } else {
                            iced::color!(0x9d3614)
                        }),
                    }
                } else {
                    secondary(theme)
                }
            })
            .into()
    }

    fn update_controls(&self, release: Option<&crate::app_update::Release>) -> Element<'_, Msg> {
        let installer = release.is_some_and(|r| r.download.is_some());
        let portable = release.is_some_and(|r| r.portable.is_some());
        let transfer = &self.updates.transfer;
        let send = |a| Msg::AppUpdate(Event::Transfer(a));
        let mut controls = row![].spacing(6).align_y(Center);
        if !transfer.busy() {
            controls = controls
                .push(pill(
                    tr("跳过此版本"),
                    Msg::AppUpdate(Event::Remind(Reminder::Skip)),
                ))
                .push(pill(
                    tr("稍后提醒（24 小时）"),
                    Msg::AppUpdate(Event::Remind(Reminder::Later)),
                ))
                .push(space());
        }
        match &transfer.phase {
            Phase::Idle | Phase::Failed(_) => {
                let retry = matches!(transfer.phase, Phase::Failed(_));
                if portable {
                    let label = if retry && transfer.kind() == Some(Kind::Portable) {
                        tr("重试便携 ZIP")
                    } else {
                        tr("下载便携 ZIP")
                    };
                    controls = controls.push(pill(label, send(Action::Start(Kind::Portable))));
                }
                if installer {
                    let label = if retry && transfer.kind() == Some(Kind::Installer) {
                        tr("重新下载")
                    } else {
                        tr("立即更新")
                    };
                    controls = controls.push(action(label, send(Action::Start(Kind::Installer))));
                }
            }
            Phase::Fetching {
                received, total, ..
            } => {
                let fraction = *received as f32 / *total as f32;
                let bar =
                    progress_bar(0.0..=1.0, fraction)
                        .girth(6)
                        .style(|theme| progress_bar::Style {
                            background: style::palette(theme).border.into(),
                            bar: theme.palette().primary.into(),
                            border: iced::Border::default().rounded(6.),
                        });
                let progress = format!(
                    "{:.0}%   {:.1} / {:.1} MB",
                    100. * fraction,
                    *received as f64 / 1e6,
                    *total as f64 / 1e6
                );
                let cancel = if transfer.cancelling() {
                    hint(tr("正在取消…"))
                } else {
                    pill(tr("取消下载"), send(Action::Cancel))
                };
                controls = controls
                    .spacing(16)
                    .push(bar)
                    .push(text(progress).size(13))
                    .push(cancel);
            }
            Phase::Ready(..) => {
                let label = if transfer.kind() == Some(Kind::Portable) {
                    if installer {
                        controls = controls
                            .push(pill(tr("下载安装包"), send(Action::Start(Kind::Installer))));
                    }
                    tr("打开 ZIP")
                } else {
                    if portable {
                        controls = controls.push(pill(
                            tr("下载便携 ZIP"),
                            send(Action::Start(Kind::Portable)),
                        ));
                    }
                    tr("打开安装包")
                };
                controls = controls
                    .push(pill(tr("显示文件"), send(Action::Reveal)))
                    .push(action(label, send(Action::Open)));
            }
            Phase::Opening => controls = controls.push(hint(tr("校验完成后将交给系统打开"))),
        }
        container(controls)
            .padding([8, 10])
            .width(Fill)
            .style(style::card)
            .into()
    }
}
