//! 设置卡片只显示内存状态。方向、覆盖范围与确认按钮同时出现。
use super::{Direction, Event, Launcher, Msg, Preview, Sync};
use crate::style::{self, BOLD, action, card, pill, secondary};
use iced::{
    Center, Element, Fill,
    widget::{Space, button, column, container, row, text, text_input},
};
use rtools_i18n::{tr, trf};

fn emit(event: Event) -> Msg {
    Msg::WebDav(event)
}

impl Launcher {
    pub(in crate::launcher) fn webdav_settings(&self) -> Element<'_, Msg> {
        let sync = &self.webdav;
        let title = row![
            text(tr("设置同步")).size(14),
            text(tr("本地文件 · WebDAV")).size(12).style(secondary),
            Space::new().width(Fill),
            pill(
                tr(if sync.expanded {
                    "收起"
                } else {
                    "配置同步"
                }),
                emit(Event::Expand(!sync.expanded))
            )
        ]
        .spacing(10)
        .align_y(Center);
        let mut form = column![container(title).center_y(38)];
        if sync.expanded {
            form = form.push(sync.form());
        }
        form.into()
    }
}

impl Sync {
    fn form(&self) -> Element<'_, Msg> {
        let mut body = column![
            text(tr(
                "同步语言、外观、背景效果、常用工具和媒体开关，不含文件、密钥或历史记录。"
            ))
            .size(12)
            .style(secondary)
        ]
        .spacing(8);
        if self.busy {
            body = body.push(text(tr("正在处理，请稍候…")).size(13).style(secondary));
        } else if let Some(preview) = &self.preview {
            body = body.push(preview.view());
        } else {
            let local = row![
                text(tr("本地文件")).font(BOLD).size(13),
                pill(tr("导出本地设置"), emit(Event::Export)),
                pill(tr("导入配置文件"), emit(Event::Import)),
                pill(tr("恢复备份"), emit(Event::Restore)),
            ]
            .align_y(Center)
            .spacing(6)
            .wrap();
            body = body.push(local).push(style::line()).push(self.remote());
        }
        if let Some(report) = &self.report {
            body = body.push(match report {
                Ok(status) => text(status.as_str()).size(12).style(style::accent),
                Err(error) => text(error.as_str()).size(12).style(text::danger),
            });
        }
        container(body)
            .width(Fill)
            .padding([12, 14])
            .style(card)
            .into()
    }

    fn remote(&self) -> Element<'_, Msg> {
        let field = |label, value, message: fn(String) -> Event| {
            text_input(label, value)
                .on_input(move |v| emit(message(v)))
                .size(13)
                .style(style::field)
                .padding([7, 10])
        };
        let address = field(
            "https://dav.example.org/RTools/",
            &self.account.address,
            Event::Address,
        );
        let inputs = row![
            field(tr("账号"), &self.account.user, Event::User),
            field(tr("密码或应用密码"), &self.password, Event::Password).secure(true)
        ]
        .spacing(8);
        let ready = !self.account.address.trim().is_empty()
            && !self.account.user.trim().is_empty()
            && !self.password.is_empty();
        let remote = |label, event| {
            button(text(tr(label)).size(13))
                .padding([6, 10])
                .on_press_maybe(ready.then_some(emit(event)))
        };
        let controls = row![
            remote("验证并保存连接", Event::Test).style(style::primary),
            remote("下载云端设置", Event::Download).style(style::soft),
            remote("上传本机设置", Event::Upload).style(style::soft),
        ]
        .push(
            self.saved
                .then(|| pill(tr("忘记连接"), emit(Event::Forget))),
        )
        .align_y(Center)
        .spacing(4)
        .wrap();
        column![
            text(tr(
                "填写已有的 WebDAV 专用目录。仅保存地址和账号，离开设置即清除密码。"
            ))
            .size(12)
            .style(secondary),
            address,
            inputs,
            controls
        ]
        .spacing(8)
        .into()
    }
}

impl Preview {
    fn view(&self) -> Element<'_, Msg> {
        let (label, confirm) = match self.direction {
            Direction::Upload if self.other.is_none() => {
                ("将在云端创建 rtools-settings.json", "确认上传")
            }
            Direction::Upload => ("本机 → 云端，替换云端设置", "确认上传"),
            Direction::Download => ("云端 → 本机，先备份再替换", "应用到本机"),
            Direction::Import => ("配置文件 → 本机，先备份再替换", "确认导入"),
            Direction::Restore => ("备份 → 本机，先备份再替换", "应用到本机"),
        };
        let header = row![text(tr(label)).font(BOLD).size(13)]
            .push(
                self.other
                    .as_ref()
                    .map(|file| text(file.date()).size(12).style(secondary)),
            )
            .spacing(8)
            .align_y(Center)
            .wrap();
        let diff = self.other.as_ref().map(|file| {
            text(trf!("变化项：{}", self.before.differences(&file.prefs)))
                .size(12)
                .style(secondary)
        });
        let controls = row![
            Space::new().width(Fill),
            pill(tr("取消"), emit(Event::Cancel)),
            action(tr(confirm), emit(Event::Confirm))
        ]
        .spacing(4)
        .align_y(Center);
        column![style::line(), header]
            .push(
                self.file_name
                    .as_ref()
                    .map(|name| text(name.as_str()).size(12).style(secondary)),
            )
            .push(diff)
            .push(controls)
            .spacing(5)
            .into()
    }
}
