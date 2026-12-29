use super::{LIMITS, Msg, Panel, Runtime, back, short, utools};
use crate::{
    plugins::{FIELD, INPUT, Plugin},
    style::{self, BOLD, action, card, glyph, line, pill, scroll, secondary, selectable},
};
use iced::{
    Center, Element, Fill,
    widget::{button, column, container, image, row, space, text, text_editor, text_input},
};
use rtools_i18n::tr;

impl Panel {
    pub(super) fn runner_view<'a>(&'a self, plugin: &'a Plugin) -> Element<'a, Msg> {
        let (title, badge, placeholder) = if plugin.utools {
            (
                &plugin.item.name,
                "uTools · JS",
                tr("输入文本，或输入命令、空格和文本"),
            )
        } else {
            (
                &plugin.item.name,
                plugin.label(),
                tr("输入内容，按 Enter 运行"),
            )
        };
        let header = row![
            back(tr("我的插件")),
            text(short(title, 58)).style(secondary).size(12).width(Fill),
            style::key(badge)
        ]
        .spacing(10)
        .align_y(Center);
        if self.runner.grant.confirming {
            return column![header, self.confirm_access(plugin)]
                .spacing(14)
                .height(Fill)
                .into();
        }
        if !self.runner.busy
            && let Some((index, editor)) = &self.runner.editing
            && let Some(field) = self.runner.row(*index)
        {
            return column![
                header,
                line(),
                text(short(&field.title, 80)).size(14).font(BOLD),
                text_editor(editor)
                    .id(FIELD)
                    .size(14)
                    .height(Fill)
                    .padding(10)
                    .on_action(Msg::Edit),
                row![
                    text(tr("可输入多行文字，上限 32 KiB。应用后将重新运行插件。"))
                        .size(12)
                        .style(secondary)
                        .width(Fill),
                    pill(tr("取消"), Msg::CancelEdit),
                    action(tr("应用"), Msg::Run(Some(*index)))
                ]
                .align_y(Center)
                .spacing(8),
            ]
            .spacing(10)
            .height(Fill)
            .into();
        }
        let run = (!self.runner.busy).then_some(Msg::Run(None));
        let query = row![
            container(
                text_input(placeholder, &self.runner.input)
                    .id(INPUT)
                    .size(14)
                    .padding([8, 11])
                    .on_input(Msg::Input)
                    .on_submit_maybe(run.clone())
                    .style(style::search)
            )
            .width(Fill)
            .style(card),
            button(
                text(if self.runner.busy {
                    tr("处理中…")
                } else {
                    tr("运行")
                })
                .size(14)
            )
            .padding([9, 20])
            .style(style::primary)
            .on_press_maybe(run)
        ]
        .spacing(10)
        .align_y(Center);
        let hint = match plugin.runtime {
            Runtime::Js if plugin.extension.file_paths => {
                tr("确认后将发送原始文件路径。截图上限 8 MiB。")
            }
            Runtime::Js if plugin.extension.local_only() => {
                tr("每次运行前核对权限。选择文件与框选截图合计最多 8 MiB。")
            }
            Runtime::Js if plugin.utools => tr(utools::LIMITS),
            Runtime::Js => tr(LIMITS),
            Runtime::Wasm => tr(
                "WASM 纯文本模式   ·   输入上限 64 KiB，每次运行使用独立实例，插件无法访问系统资源。",
            ),
        };
        column![
            header,
            query,
            self.runner_output(plugin),
            line(),
            text(hint).size(12).style(secondary)
        ]
        .spacing(10)
        .height(Fill)
        .into()
    }

    fn runner_output<'a>(&'a self, plugin: &'a Plugin) -> Element<'a, Msg> {
        let mut output = column![].spacing(8).padding([0, 4]);
        if !self.runner.busy && plugin.extension.local_only() {
            output = output.push(self.access_controls(plugin));
        }
        if self.runner.busy {
            output = output.push(text(tr("正在处理，请稍候…")).size(13).style(secondary));
        } else if let Some(result) = &self.runner.result {
            let view = &result.view;
            if !view.title.is_empty() {
                output = output.push(text(&view.title).font(BOLD).size(15));
            }
            if !view.notice.is_empty() {
                output = output.push(text(&view.notice).size(13).style(secondary));
            }
            if !view.text.is_empty() && view.copy.as_ref() != Some(&view.text) {
                output = output.push(text(&view.text).size(14));
            }
            if let Some(handle) = &result.picture {
                let mut preview = column![
                    image(handle.clone())
                        .filter_method(image::FilterMethod::Nearest)
                        .width(192)
                        .height(192)
                ]
                .align_x(Center)
                .spacing(5);
                if view.image_copy_allowed {
                    preview = preview.push(pill(tr("复制图片"), Msg::CopyImage));
                }
                output = output.push(container(preview).center_x(Fill));
            }
            if let Some(value) = &view.copy {
                let preview = if value.is_empty() {
                    tr("（空文本）")
                } else {
                    value.as_str()
                };
                output = output.push(
                    container(
                        column![
                            row![
                                text(tr("输出内容")).size(12).style(secondary),
                                space::horizontal(),
                                pill(tr("复制结果"), Msg::Copy)
                            ]
                            .align_y(Center),
                            text(preview).size(14)
                        ]
                        .spacing(4),
                    )
                    .width(Fill)
                    .padding([8, 12])
                    .style(card),
                );
            }
            for (index, result) in view.rows.iter().enumerate() {
                let mut row_text = column![text(&result.title).size(14)].spacing(2).width(Fill);
                if !result.subtitle.is_empty() {
                    row_text = row_text.push(text(&result.subtitle).size(12).style(secondary));
                }
                if result.action.is_some() {
                    let (label, msg) = if result.editable {
                        (tr("编辑"), Msg::EditField(index))
                    } else {
                        ("", Msg::Run(Some(index)))
                    };
                    output = output.push(
                        button(
                            row![
                                row_text,
                                text(label).size(12).style(secondary),
                                glyph("next", 15)
                            ]
                            .spacing(5)
                            .align_y(Center),
                        )
                        .width(Fill)
                        .padding([7, 10])
                        .style(selectable(false))
                        .on_press(msg),
                    );
                } else {
                    output = output.push(container(row_text).padding([7, 10]));
                }
            }
            if view.title.is_empty()
                && view.text.is_empty()
                && view.copy.is_none()
                && result.picture.is_none()
                && view.rows.is_empty()
                && view.notice.is_empty()
            {
                output = output.push(
                    text(tr("运行完成，插件未返回内容。"))
                        .size(13)
                        .style(secondary),
                );
            }
        } else if plugin.utools {
            output = output.push(utools::instructions(plugin));
        } else {
            output = output.push(text(&plugin.description).size(14)).push(
                text(if plugin.extension.local_only() {
                    tr("点击运行后可核对本次权限，确认前不会执行插件。")
                } else {
                    tr("仅在你点击运行或按回车后，插件才会收到输入内容。")
                })
                .size(13)
                .style(secondary),
            );
        }
        scroll::list(output)
    }
}
