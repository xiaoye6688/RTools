use super::{Msg, Panel, SOURCE};
use crate::style::{self, BOLD, action, card, glyph, pill, secondary, selectable};
use iced::widget::{button, column, container, row, scrollable, space, text, text_input};
use iced::{Center, Element, Fill};

impl Panel {
    fn confirmation(&self, verb: &'static str) -> Element<'_, Msg> {
        let title = if self.running.is_some() {
            format!("正在{verb}，请勿退出程序…")
        } else {
            format!("确认{verb}所选的 {} 项？", self.sources.len())
        };
        let mut details = column![
            text(title).size(19).font(BOLD),
            text(if self.unpack {
                "将创建新目录"
            } else {
                "将创建新压缩包"
            })
            .size(13)
            .style(secondary),
            scrollable(text(&self.output).size(14)).height(80),
            text("原文件保持不变。如果目标已经存在，操作会停止。")
                .size(13)
                .style(secondary)
        ]
        .spacing(12)
        .max_width(510);
        if let Some(job) = &self.running {
            if job.cancelled() {
                details = details.push(
                    text("正在停止任务并清理未完成的输出…")
                        .size(13)
                        .style(secondary),
                );
            } else {
                details = details.push(pill("取消任务", Msg::Cancel));
            }
        } else {
            details = details.push(
                row![
                    pill("返回修改", Msg::Cancel),
                    action(
                        if self.unpack {
                            "确认解压"
                        } else {
                            "确认压缩"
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
        if self.sources.is_empty() {
            container(
                column![
                    glyph("folder", 30),
                    text(if self.unpack {
                        "支持未加密的标准 ZIP，解压到新目录"
                    } else {
                        "可以同时选择多项，保留文件夹层级"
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
            for (i, path) in self.sources.iter().enumerate() {
                entries = entries.push(
                    row![
                        glyph("file", 16),
                        text(path.to_string_lossy().into_owned())
                            .size(13)
                            .width(Fill),
                        pill("移除", Msg::Remove(i))
                    ]
                    .align_y(Center)
                    .spacing(8),
                );
            }
            scrollable(entries).height(Fill).into()
        }
    }

    pub fn view(&self) -> Element<'_, Msg> {
        let verb = if self.unpack { "解压" } else { "压缩" };
        if self.running.is_some() || self.confirming {
            return self.confirmation(verb);
        }
        let tabs = row![
            button(text("压缩为 ZIP").size(14))
                .padding([6, 14])
                .style(selectable(!self.unpack))
                .on_press(Msg::Mode(false)),
            button(text("解压 ZIP").size(14))
                .padding([6, 14])
                .style(selectable(self.unpack))
                .on_press(Msg::Mode(true)),
            space::horizontal(),
            text("最多 4096 项  ·  总大小 256 MiB")
                .size(12)
                .style(secondary)
        ]
        .spacing(5)
        .align_y(Center);
        let placeholder = if self.unpack {
            "拖入一个 ZIP 文件，或粘贴完整路径"
        } else {
            "拖入文件和文件夹，或粘贴路径后按 Enter 添加"
        };
        let source = row![
            container(
                text_input(placeholder, &self.source)
                    .size(14)
                    .padding(8)
                    .style(style::search)
                    .id(SOURCE)
                    .on_input(Msg::Source)
                    .on_submit(Msg::Add)
            )
            .width(Fill)
            .style(card),
            pill("添加", Msg::Add)
        ]
        .align_y(Center)
        .spacing(6);
        let output = container(
            text_input(
                if self.unpack {
                    "新目录的完整路径"
                } else {
                    "新 ZIP 文件的完整路径"
                },
                &self.output,
            )
            .on_input(Msg::Output)
            .size(14)
            .padding(8)
            .style(style::search),
        )
        .width(Fill)
        .style(card);
        let note: Element<Msg> = match &self.result {
            Some(Ok(s)) => row![text(s).size(13).font(BOLD), pill("显示结果", Msg::Reveal)]
                .spacing(4)
                .align_y(Center)
                .into(),
            Some(Err(s)) => text(s).size(13).color(style::ACCENT).into(),
            None => text("不会覆盖同名目标，也不会处理符号链接。")
                .size(12)
                .style(secondary)
                .into(),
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
                    "解压到新目录"
                } else {
                    "保存到"
                })
                .font(BOLD)
                .size(13),
                space::horizontal(),
                text(format!("已选 {} 项", self.sources.len()))
                    .size(12)
                    .style(secondary),
                pill("清空", Msg::Clear)
            ]
            .spacing(6)
            .align_y(Center),
            output,
            row![
                container(note).width(Fill),
                action("检查并继续", Msg::Review)
            ]
            .align_y(Center)
            .spacing(8)
        ]
        .spacing(10)
        .height(Fill)
        .width(Fill)
        .into()
    }
}
