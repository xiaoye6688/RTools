use super::{Msg, Panel, SOURCE};
use crate::style::{self, BOLD, action, card, glyph, pill, scroll, secondary, selectable};
use iced::widget::{button, column, container, row, space, text, text_input};
use iced::{Center, Element, Fill};
use rtools_i18n::{tr, trf};

impl Panel {
    fn confirmation(&self) -> Element<'_, Msg> {
        let title = match (self.running.is_some(), self.unpack) {
            (true, true) => tr("正在解压，请勿退出程序…").to_owned(),
            (true, false) => tr("正在压缩，请勿退出程序…").to_owned(),
            (false, true) => trf!("确认解压所选的 {} 项？", self.form.sources.len()),
            (false, false) => trf!("确认压缩所选的 {} 项？", self.form.sources.len()),
        };
        let mut details = column![
            text(title).size(19).font(BOLD),
            text(if self.unpack {
                tr("将创建新目录")
            } else {
                tr("将创建新压缩包")
            })
            .size(13)
            .style(secondary),
            container(scroll::list(
                text(&self.form.output)
                    .size(14)
                    .width(Fill)
                    .wrapping(text::Wrapping::WordOrGlyph)
            ))
            .height(80),
            text(tr("原文件保持不变。如果目标已经存在，操作会停止。"))
                .size(13)
                .style(secondary)
        ]
        .spacing(12)
        .max_width(510);
        if let Some(job) = &self.running {
            if job.cancelled() {
                details = details.push(
                    text(tr("正在停止任务并清理未完成的输出…"))
                        .size(13)
                        .style(secondary),
                );
            } else {
                details = details.push(pill(tr("取消任务"), Msg::Cancel));
            }
        } else {
            details = details.push(
                row![
                    pill(tr("返回修改"), Msg::Cancel),
                    action(
                        if self.unpack {
                            tr("确认解压")
                        } else {
                            tr("确认压缩")
                        },
                        Msg::Confirm
                    )
                ]
                .spacing(8)
                .align_y(Center),
            );
        }
        container(details).center(Fill).into()
    }

    fn source_list(&self) -> Element<'_, Msg> {
        if self.form.sources.is_empty() {
            container(
                column![
                    glyph("folder", 30),
                    text(if self.unpack {
                        tr("支持未加密的标准 ZIP，解压到新目录")
                    } else {
                        tr("可以同时选择多项，保留文件夹层级")
                    })
                    .size(13)
                    .style(secondary)
                ]
                .align_x(Center)
                .spacing(8),
            )
            .center(Fill)
            .into()
        } else {
            let mut entries = column![].spacing(5);
            for (i, path) in self.form.sources.iter().enumerate() {
                entries = entries.push(
                    row![
                        glyph("file", 16),
                        text(path.to_string_lossy().into_owned())
                            .wrapping(text::Wrapping::WordOrGlyph)
                            .size(13)
                            .width(Fill),
                        pill(tr("移除"), Msg::Remove(i))
                    ]
                    .align_y(Center)
                    .spacing(8),
                );
            }
            scroll::list(entries)
        }
    }

    fn footer(&self) -> Element<'_, Msg> {
        if let Some(selected) = &self.replacement {
            let warning = if selected.unpack {
                tr("解压页已有草稿。要用选中的 ZIP 文件替换它吗？")
            } else {
                tr("压缩页已有草稿。要用解压后的目录替换它吗？")
            };
            return row![
                text(warning).size(13).width(Fill),
                pill(tr("取消"), Msg::Cancel),
                action(tr("替换草稿"), Msg::ReplaceDraft),
            ]
            .spacing(8)
            .align_y(Center)
            .into();
        }
        if let Some(Ok(result)) = &self.form.result {
            return row![
                text(result).size(13).font(BOLD),
                pill(tr("显示结果"), Msg::Reveal),
                space::horizontal(),
                action(
                    if self.unpack {
                        tr("压缩此目录")
                    } else {
                        tr("解压此 ZIP")
                    },
                    Msg::Transfer
                ),
            ]
            .spacing(8)
            .align_y(Center)
            .into();
        }
        let note: Element<Msg> = match &self.form.result {
            Some(Err(s)) => text(s).size(13).color(style::ACCENT).into(),
            _ if !self.unpack && self.form.single_zip().is_some() => row![
                text(tr("已选择一个 ZIP 文件")).size(13).style(secondary),
                pill(tr("解压此 ZIP"), Msg::Transfer),
            ]
            .align_y(Center)
            .spacing(6)
            .into(),
            _ => text(tr("不会覆盖同名目标，也不会处理符号链接。"))
                .size(12)
                .style(secondary)
                .into(),
        };
        let ready = !self.form.sources.is_empty() || !self.form.source.trim().is_empty();
        row![
            container(note).width(Fill),
            button(
                text(if self.unpack {
                    tr("准备解压")
                } else {
                    tr("准备压缩")
                })
                .size(13)
            )
            .style(style::primary)
            .padding([7, 14])
            .on_press_maybe(ready.then_some(Msg::Review))
        ]
        .align_y(Center)
        .spacing(8)
        .into()
    }

    pub fn view(&self) -> Element<'_, Msg> {
        if self.running.is_some() || self.confirming {
            return self.confirmation();
        }
        let directions = row![
            button(text(tr("压缩为 ZIP")).size(14))
                .padding([6, 14])
                .style(selectable(!self.unpack))
                .on_press(Msg::Mode(false)),
            button(text(tr("解压 ZIP")).size(14))
                .padding([6, 14])
                .style(selectable(self.unpack))
                .on_press(Msg::Mode(true))
        ]
        .spacing(3);
        let tabs = row![
            container(directions).padding(3).style(card),
            space::horizontal(),
            text(tr("最多 4096 项  ·  总大小 256 MiB"))
                .size(12)
                .style(secondary)
        ]
        .align_y(Center);
        let placeholder = if self.unpack {
            tr("拖入一个 ZIP 文件，或粘贴完整路径")
        } else {
            tr("拖入文件和文件夹，或粘贴路径后按 Enter 添加")
        };
        let add = (!self.form.source.trim().is_empty()).then_some(Msg::Add);
        let source = row![
            container(
                text_input(placeholder, &self.form.source)
                    .size(14)
                    .padding(8)
                    .style(style::search)
                    .id(SOURCE)
                    .on_input(Msg::Source)
                    .on_submit_maybe(add.clone())
            )
            .width(Fill)
            .style(card),
            button(text(tr("添加")).size(13))
                .style(button::subtle)
                .padding([7, 12])
                .on_press_maybe(add)
        ]
        .align_y(Center)
        .spacing(6);
        let output = container(
            text_input(
                if self.unpack {
                    tr("新目录的完整路径")
                } else {
                    tr("新 ZIP 文件的完整路径")
                },
                &self.form.output,
            )
            .on_input(Msg::Output)
            .size(14)
            .padding(8)
            .style(style::search),
        )
        .width(Fill)
        .style(card);
        let reset: Element<Msg> = if self.form.manual_output {
            pill(tr("恢复默认路径"), Msg::ResetOutput)
        } else {
            space::horizontal().width(0).into()
        };
        column![
            tabs,
            source,
            container(self.source_list())
                .width(Fill)
                .height(Fill)
                .padding(9)
                .style(card),
            row![
                text(if self.unpack {
                    tr("解压到新目录")
                } else {
                    tr("保存到")
                })
                .font(BOLD)
                .size(13),
                reset,
                space::horizontal(),
                text(trf!("已选 {} 项", self.form.sources.len()))
                    .size(12)
                    .style(secondary),
                pill(tr("清空"), Msg::Clear)
            ]
            .spacing(6)
            .align_y(Center),
            output,
            self.footer(),
        ]
        .spacing(10)
        .height(Fill)
        .width(Fill)
        .into()
    }
}
