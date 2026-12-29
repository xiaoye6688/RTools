//! 在确认操作前展示目录来源、版本变动以及实际申请的权限。

use super::{
    LIMITS, Listing, Msg, Panel, Plugin, Runtime, Source, State, accent, back, fact, mark,
    same_source,
};
use crate::style::{self, BOLD, action, card, line, pill, secondary};
use iced::{
    Center, Element, Fill, Theme,
    widget::{button, column, container, row, scrollable, space, text},
};

impl Panel {
    pub(super) fn details<'a>(&'a self, item: &'a Listing) -> Element<'a, Msg> {
        let header = row![
            back("插件市场"),
            space::horizontal(),
            text(self.source_name()).style(secondary).size(12)
        ]
        .align_y(Center);
        let mut body = column![identity(item), self.metadata(item)]
            .spacing(13)
            .padding([0, 12]);
        if !item.description.is_empty() {
            body = body.push(
                text(&item.description)
                    .size(14)
                    .wrapping(text::Wrapping::WordOrGlyph),
            );
        }
        if !item.changelog.is_empty() {
            body = body.push(
                column![
                    text("更新日志").size(14).font(BOLD),
                    text(&item.changelog)
                        .size(13)
                        .wrapping(text::Wrapping::WordOrGlyph)
                ]
                .spacing(6),
            );
        }
        let limits = match item.runtime {
            Runtime::Wasm => "仅处理输入的文本。每次运行使用独立实例，插件无法访问系统资源。",
            Runtime::Js => LIMITS,
        };
        body = body.push(text(limits).size(12).style(secondary));
        if let Err(reason) = item.compatibility() {
            body = body.push(text(format!("不兼容 · {reason}")).size(13).font(BOLD));
        }
        let local = self.local_plugin(item);
        let conflict = local.is_some_and(|p| !same_source(p, item));
        let update = !conflict && self.update_available(item);
        let needs_permission = update && self.permission_change(item);
        let (hint, control) = if conflict {
            (
                "已存在其他来源的同 ID 插件，无法覆盖。",
                pill("查看我的插件", Msg::Installed),
            )
        } else if needs_permission {
            (
                "新版申请了额外权限，请核对后确认。",
                self.install_button(item, "同意并更新"),
            )
        } else if update {
            (
                "升级时保留本地插件数据。",
                self.install_button(item, "确认更新"),
            )
        } else if let Some(plugin) = local {
            ("已安装此插件。", self.local_control(plugin))
        } else if item.compatibility().is_err() {
            ("该插件未通过兼容性预检。", pill("返回市场", Msg::Back))
        } else {
            (
                "请先核对插件来源和声明权限。",
                self.install_button(item, "确认安装"),
            )
        };
        let footer = row![
            text(hint).size(13).width(Fill).style(move |theme: &Theme| {
                text::Style {
                    color: Some(if needs_permission {
                        accent(theme)
                    } else {
                        style::palette(theme).subtle
                    }),
                }
            }),
            control
        ]
        .spacing(8)
        .align_y(Center);
        column![
            header,
            line(),
            scrollable(body).height(Fill).width(Fill),
            line(),
            footer
        ]
        .height(Fill)
        .spacing(10)
        .into()
    }

    fn local_control(&self, plugin: &Plugin) -> Element<'static, Msg> {
        if self.busy() {
            return button(text("处理中…").size(13))
                .style(style::primary)
                .padding([7, 14])
                .into();
        }
        match plugin.state {
            State::Disabled => action("启用插件", Msg::Toggle(plugin.dir.clone())),
            State::Invalid => action("检查已安装插件", Msg::Installed),
            _ => action("打开插件", Msg::Open(plugin.item.target.clone())),
        }
    }

    fn install_button(&self, item: &Listing, label: &'static str) -> Element<'static, Msg> {
        let label = if self.installing.as_ref() == Some(&item.id) {
            "处理中…"
        } else {
            label
        };
        button(text(label).size(13))
            .padding([7, 14])
            .style(style::primary)
            .on_press_maybe(self.can_install(item).then_some(Msg::Install))
            .into()
    }

    fn metadata<'a>(&'a self, item: &'a Listing) -> Element<'a, Msg> {
        let source = if item.source == Source::RTools && self.offline {
            "RTools 随附安装包"
        } else {
            item.download_url().unwrap_or("无兼容安装包")
        };
        let local = self
            .local_plugin(item)
            .filter(|p| same_source(p, item))
            .and_then(|p| p.receipt.as_ref());
        let mut fields = column![fact("插件 ID", &item.id), fact("安装来源", source)].spacing(9);
        if let Some(receipt) = local {
            fields = fields.push(fact("已装版本", format!("v{}", receipt.version)));
        }
        if let Some(size) = item.download_size() {
            fields = fields.push(fact(
                "安装包",
                format!("{} KB    ·    安装前校验 SHA-256", size.div_ceil(1024)),
            ));
        }
        let rights = if item.permissions.is_empty() && item.compatibility().is_err() {
            "未列出".to_owned()
        } else {
            permissions(&item.permissions)
        };
        fields = fields.push(fact("声明权限", rights));
        if self.update_available(item)
            && self.permission_change(item)
            && let Some(receipt) = local
        {
            fields = fields.push(fact("现有权限", permissions(&receipt.permissions)));
        }
        container(fields).style(card).width(Fill).padding(13).into()
    }
}

fn identity(item: &Listing) -> Element<'_, Msg> {
    let mut tags = vec![
        format!("v{}", item.version),
        item.runtime.label().to_owned(),
    ];
    if !item.category.is_empty() {
        tags.push(item.category.clone());
    }
    if !item.author.is_empty() {
        tags.push(item.author.clone());
    }
    row![
        mark(&item.name),
        column![
            text(&item.name)
                .font(BOLD)
                .size(18)
                .wrapping(text::Wrapping::WordOrGlyph),
            text(tags.join("    ·    "))
                .style(secondary)
                .size(13)
                .wrapping(text::Wrapping::WordOrGlyph)
        ]
        .spacing(4)
        .width(Fill)
    ]
    .align_y(Center)
    .spacing(12)
    .into()
}

fn permissions(names: &[String]) -> String {
    if names.is_empty() {
        return "无".to_owned();
    }
    names
        .iter()
        .map(|name| {
            if name == "clipboard" {
                "剪贴板（仅可请求用户复制）"
            } else {
                name.as_str()
            }
        })
        .collect::<Vec<_>>()
        .join("、")
}
