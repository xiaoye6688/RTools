//! 运行前核对能力。文件关联和固定是入口偏好，均不替代本次批准。
use super::{Msg, Panel, Plugin, short};
use crate::{
    plugins::capabilities::{Access, Directory},
    style::{self, BOLD, card, line, pill, scroll, secondary},
};
use iced::{
    Center, Element, Fill,
    widget::{Column, button, column, container, row, space, text},
};
use rtools_i18n::{tr, trf};
use rtools_plugins::extension::Kind;

impl Panel {
    pub(super) fn access_controls<'a>(&'a self, plugin: &'a Plugin) -> Element<'a, Msg> {
        let profile = &plugin.extension;
        let grant = &self.runner.grant;
        let mut options = column![].spacing(8);
        let mut controls = row![].align_y(Center).spacing(8);
        if profile.files {
            controls = controls.push(pill(tr("选择文件"), Msg::Access(Access::Choose)));
            if !grant.files.is_empty() {
                controls = controls.push(pill(tr("清空文件"), Msg::Access(Access::Clear)));
            }
        }
        if profile.screenshot {
            let label = if grant.capture {
                tr("取消框选截图")
            } else {
                tr("附加框选截图")
            };
            controls = controls.push(pill(label, Msg::Access(Access::Capture)));
        }
        if !profile.file_types.is_empty() {
            let added = self.file_menu.contains(&plugin.item.target);
            controls = controls.push(space::horizontal()).push(pill(
                if added {
                    tr("移出超级面板")
                } else {
                    tr("加入超级面板")
                },
                Msg::Access(Access::ToggleMenu),
            ));
        }
        options = options.push(controls);
        if !grant.files.is_empty() {
            let name = grant.files[0]
                .file_name()
                .unwrap_or_default()
                .to_string_lossy();
            options = options.push(
                text(trf!(
                    "已选 {} 个文件 · {}",
                    grant.files.len(),
                    short(&name, 48)
                ))
                .size(13),
            );
        } else if !profile.file_types.is_empty() {
            options = options.push(
                text(trf!(
                    "关联类型  {}",
                    short(&profile.file_types.join(" · "), 60)
                ))
                .size(13),
            );
        }
        if grant.capture {
            options = options
                .push(text(tr("本次运行前会请你框选截图。取消框选将终止本次运行。")).size(13));
        }
        if profile.kind.program().is_some() {
            options = options.push(
                row![
                    pill(
                        tr("打开工具目录"),
                        Msg::Access(Access::Folder(Directory::Tools))
                    ),
                    pill(
                        tr("打开数据目录"),
                        Msg::Access(Access::Folder(Directory::Data))
                    ),
                    pill(
                        tr("打开缓存目录"),
                        Msg::Access(Access::Folder(Directory::Cache))
                    )
                ]
                .spacing(8),
            );
            options = options.push(
                text(tr("本机代码有权访问系统文件和网络。请先核对来源和代码。"))
                    .size(13)
                    .style(secondary),
            );
        }
        if !profile.origins.is_empty() {
            options = options.push(
                text(trf!(
                    "联网范围  {}",
                    short(&profile.origins.join(" · "), 60)
                ))
                .size(13),
            );
        }
        for (idx, tool) in profile.tools.iter().enumerate() {
            options = options.push(
                row![
                    text(short(&tool.name, 42)).size(13),
                    space::horizontal(),
                    pill(tr("下载安装"), Msg::Access(Access::Install(idx)))
                ]
                .align_y(Center),
            );
        }
        container(options)
            .padding(12)
            .width(Fill)
            .style(card)
            .into()
    }

    pub(super) fn confirm_access<'a>(&'a self, plugin: &'a Plugin) -> Element<'a, Msg> {
        let grant = &self.runner.grant;
        let ext = &plugin.extension;
        let mut details = column![
            text(short(&plugin.item.name, 55)).font(BOLD).size(20),
            text(format!("{}  ·  {}", plugin.label(), plugin.item.target))
                .size(13)
                .style(secondary),
            line(),
        ]
        .spacing(12);
        let native = ext.kind.program().is_some();
        let prompt = if let Some(dep) = grant.install.and_then(|i| ext.tools.get(i)) {
            details = details
                .push(text(trf!("下载到此插件的工具目录  ·  {}", dep.name)).size(16))
                .push(text(&dep.url).size(13))
                .push(text(format!("SHA-256  {}", dep.sha256)).size(13));
            if let Some(member) = &dep.member {
                details = details.push(text(trf!("仅提取  {}", member)).size(13));
            }
            details = details.push(
                text(tr(
                    "请独立核对来源与摘要。安装时不会运行程序或覆盖已有文件。",
                ))
                .size(14),
            );
            tr("确认下载")
        } else {
            details = self.permission_details(plugin, details);
            if native {
                tr("信任并运行一次")
            } else {
                tr("允许本次运行")
            }
        };
        let approve = button(text(prompt).size(14))
            .padding([8, 14])
            .style(if native {
                style::danger
            } else {
                style::primary
            })
            .on_press(Msg::Access(Access::Approve(self.runner.revision)));
        column![
            scroll::list(details.padding([6, 8])),
            line(),
            row![
                space::horizontal(),
                pill(tr("取消"), Msg::Access(Access::Cancel)),
                approve
            ]
            .spacing(10)
            .align_y(Center)
        ]
        .height(Fill)
        .spacing(12)
        .into()
    }

    fn permission_details<'a>(
        &'a self,
        plugin: &'a Plugin,
        mut details: Column<'a, Msg>,
    ) -> Column<'a, Msg> {
        let ext = &plugin.extension;
        let grant = &self.runner.grant;
        if ext.kind.program().is_some() {
            details = details
                .push(text(tr("此插件将以你的系统账户权限执行本机代码")).font(BOLD).size(16))
                .push(text(tr("可读写其他文件、访问网络和启动外部程序，权限不受以下选区限制。仅运行已核对的代码。")).size(14));
        } else if ext.kind == Kind::Webview {
            details = details.push(
                text(tr(
                    "打开独立网页窗口并加载插件的本地资源。只运行可信的网页插件。",
                ))
                .size(14),
            );
            if plugin.item.target.starts_with("plugin:utools-") && ext.origins.is_empty() {
                details = details.push(
                    text(tr(
                        "导入的网页可在关窗时保存最多 128 KiB 本地数据，强制退出会丢失本次修改。",
                    ))
                    .size(13)
                    .style(secondary),
                );
            }
        }
        details = details.push(text(trf!("入口文件  {}", ext.entry)).size(13));
        if !ext.origins.is_empty() {
            details = details
                .push(
                    text(tr(
                        "本次会话中可向下列地址发送数据，包括交给插件的输入和附件。",
                    ))
                    .size(14),
                )
                .push(text(ext.origins.join("\n")).size(14));
        }
        if grant.capture {
            details = details.push(text(tr("将交给插件你接下来框选的屏幕区域。")).size(14));
        }
        if !grant.files.is_empty() {
            if ext.file_paths {
                details = details.push(
                    text(tr("将直接传入原文件的完整路径。插件可修改原文件。"))
                        .font(BOLD)
                        .size(14),
                );
            }
            details = details.push(
                text(trf!("允许读取以下 {} 个文件", grant.files.len()))
                    .size(14)
                    .font(BOLD),
            );
            for file in &grant.files {
                details = details.push(text(file.to_string_lossy().into_owned()).size(13));
            }
        }
        details
    }
}
