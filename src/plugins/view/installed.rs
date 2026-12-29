//! 已安装列表。仅 RTools 市场收据允许更新和卸载，手动添加的插件继续由用户自行管理。

use super::{Msg, Panel, Plugin, Runtime, State, entry, fact, mark, short};
use crate::style::{self, BOLD, card, glyph, line, pill, secondary};
use iced::{
    Center, Element, Fill,
    widget::{button, column, container, row, space, text, toggler},
};
use rtools_i18n::{tr, trf};

impl Panel {
    pub(super) fn update_settings(&self) -> Element<'_, Msg> {
        let enabled = !self.busy();
        let controls = row![
            toggler(self.auto_update)
                .label(tr("自动更新"))
                .size(18)
                .text_size(13)
                .on_toggle_maybe(enabled.then_some(Msg::AutoUpdate)),
            text(tr("仅更新已启用的 RTools 市场插件，新增权限需确认。"))
                .size(12)
                .style(secondary)
                .width(Fill),
            button(
                text(if !self.updating.is_empty() {
                    tr("正在更新…")
                } else if self.checking {
                    tr("更新检查中…")
                } else {
                    tr("检查全部更新")
                })
                .size(13)
            )
            .style(style::soft)
            .padding([5, 8])
            .on_press_maybe(enabled.then_some(Msg::CheckUpdates))
        ]
        .align_y(Center)
        .spacing(12);
        let mut content = column![controls].spacing(6);
        if let Some(report) = &self.report {
            content = content.push(text(short(report, 180)).size(12).width(Fill));
        }
        container(content)
            .width(Fill)
            .padding([7, 12])
            .style(card)
            .into()
    }

    pub(super) fn local_entry<'a>(&'a self, plugin: &'a Plugin) -> Element<'a, Msg> {
        let enabled = !self.busy();
        let status = match plugin.state {
            State::Disabled => tr("已停用"),
            State::Invalid => tr("状态异常"),
            _ => tr("打开"),
        };
        let by = if let Some(receipt) = &plugin.receipt {
            format!("RTools · {} · v{}", plugin.runtime.label(), receipt.version)
        } else if plugin.utools {
            tr("uTools · 本地 JS").into()
        } else {
            trf!("本地 · {}", plugin.label())
        };
        let mut item = row![entry(
            &plugin.item.name,
            &plugin.description,
            &by,
            status,
            (plugin.state.available() && self.can_open(plugin))
                .then(|| Msg::Open(plugin.item.target.clone())),
        )]
        .align_y(Center)
        .spacing(3);
        let cmd = |label: &'static str, msg| {
            button(text(label).size(13))
                .padding([7, 8])
                .style(style::soft)
                .on_press_maybe(enabled.then_some(msg))
        };
        if plugin.state.manageable() {
            let label = if plugin.state == State::Disabled {
                tr("启用")
            } else {
                tr("停用")
            };
            item = item.push(cmd(label, Msg::Toggle(plugin.dir.clone())));
        }
        if let Some(receipt) = &plugin.receipt {
            let label = if self.pending_details.as_ref() == Some(&plugin.dir) {
                tr("查询中…")
            } else if self
                .market
                .iter()
                .flatten()
                .any(|item| item.updates(receipt))
            {
                tr("查看更新")
            } else {
                tr("检查更新")
            };
            item = item
                .push(cmd(label, Msg::ShowUpdate(plugin.dir.clone())))
                .push(cmd(tr("卸载"), Msg::Remove(plugin.dir.clone())));
        }
        item.into()
    }

    pub(super) fn confirm_remove(&self) -> Element<'_, Msg> {
        let selected = self
            .local
            .iter()
            .find(|p| self.removing.as_ref() == Some(&p.dir));
        let Some((p, receipt)) = selected.and_then(|p| Some((p, p.receipt.as_ref()?))) else {
            return container(pill(tr("返回我的插件"), Msg::CancelRemove))
                .center(Fill)
                .into();
        };
        let title = row![
            mark(&p.item.name),
            column![
                text(tr("确认卸载插件？")).font(BOLD).size(17),
                text(tr("卸载后将无法从启动器打开此插件。"))
                    .size(13)
                    .style(secondary)
            ]
            .spacing(4)
        ]
        .spacing(12)
        .align_y(Center);
        let buttons = row![
            space::horizontal(),
            pill(tr("取消"), Msg::CancelRemove),
            button(text(tr("确认卸载")).size(13))
                .style(style::primary)
                .padding([7, 14])
                .on_press_maybe((!self.busy()).then_some(Msg::ConfirmRemove)),
        ]
        .align_y(Center)
        .spacing(8);
        let content = column![
            title,
            line(),
            fact(tr("插件名称"), &p.item.name),
            fact(tr("插件 ID"), &receipt.id),
            fact(
                tr("安装版本"),
                format!("{} · v{}", p.runtime.label(), receipt.version)
            ),
            text(tr("将删除插件文件，保留已保存的插件数据。")).size(13),
            buttons,
        ]
        .spacing(11);
        container(container(content).max_width(460).style(card).padding(20))
            .center(Fill)
            .into()
    }

    pub(super) fn local_footer(&self) -> Element<'_, Msg> {
        let folder = |runtime: Runtime| {
            button(
                row![
                    glyph("folder", 15),
                    text(match runtime {
                        Runtime::Js => tr("插件目录"),
                        Runtime::Wasm => tr("WASM 目录"),
                    })
                    .size(12)
                ]
                .spacing(5)
                .align_y(Center),
            )
            .padding([6, 10])
            .style(style::soft)
            .on_press(Msg::Folder(runtime))
        };
        row![
            text(tr("每个插件使用独立文件夹，放入插件目录后点击刷新。"))
                .size(12)
                .style(secondary)
                .width(Fill),
            folder(Runtime::Js),
            folder(Runtime::Wasm),
        ]
        .align_y(Center)
        .spacing(6)
        .into()
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::plugins::{Page, catalog::discover_in};

    #[test]
    fn installed_entry_and_confirmation_keep_ownership_separate() {
        // 使用真实的随附插件生成收据。渲染管理和确认界面不触发安装、删除或执行。
        let scratch = tempfile::tempdir().unwrap();
        let scripts = scratch.path().join("plugins");
        let wasm = scratch.path().join("wasm-plugins");
        let item = rtools_market::bundled()
            .unwrap()
            .into_iter()
            .find(|i| i.runtime == Runtime::Js)
            .unwrap();
        let dir = rtools_market::install(&item, &scripts).unwrap();
        let mut panel = Panel::with_plugins(discover_in(&scripts, &wasm));
        assert_eq!(panel.local.len(), 1);
        assert!(panel.local[0].receipt.is_some());
        let _ = panel.view();
        panel.removing = Some(dir.clone());
        let _ = panel.view();
        assert!(dir.join("plugin.json").exists());
        // 无市场收据的同名本地插件，既不能被覆盖，也不能通过市场卸载。
        let _ = panel.update(Msg::CancelRemove);
        panel.local[0].receipt = None;
        panel.local[0].state = State::Manual;
        let _ = panel.update(Msg::Remove(dir));
        assert!(panel.removing.is_none());
        assert!(!panel.can_install(&item));
        panel.market = Some(vec![item]);
        panel.page = Page::Details(0);
        let _ = panel.view();
    }
}
