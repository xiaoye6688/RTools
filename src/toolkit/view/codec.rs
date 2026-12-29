use super::{Msg, Panel, action, mode_picker};
use crate::{style, toolkit::codec::Group};
use iced::widget::{Row, container, row};
use std::fmt;

#[derive(Clone, Copy, PartialEq, Eq)]
struct Format(usize);

impl fmt::Display for Format {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        // 方向已在分段按钮上显示，格式选择器只需要显示格式名称。
        let label = rtools_tools::modes("crypto-tool")[self.0];
        f.write_str(label.trim_end_matches(" 编码").trim_end_matches(" 解码"))
    }
}

impl Panel {
    pub(super) fn codec_controls(&self) -> Row<'static, Msg> {
        let active = self.codec_group();
        let mut tabs = row![].spacing(3);
        for group in Group::ALL {
            tabs = tabs.push(
                action(group.label(), Msg::Mode(group.select(self.mode)))
                    .padding([5, 11])
                    .style(style::selectable(group == active)),
            );
        }
        let formats = active
            .modes()
            .iter()
            .copied()
            .map(Format)
            .collect::<Vec<_>>();
        row![
            container(tabs).padding(3).style(style::card),
            mode_picker(
                formats,
                Some(Format(self.mode)),
                |format| Msg::Mode(format.0),
                "选择格式"
            ),
        ]
    }

    pub(super) fn codec_input(&self) -> (&'static str, &'static str) {
        match self.codec_group() {
            Group::Encode => ("原文", "输入要编码的文本"),
            Group::Decode => (
                "编码文本",
                match self.mode {
                    5 => "粘贴 Base64 文本，如 SGVsbG8=",
                    7 => "输入 URL 转义文本，如 Hello%20World",
                    9 => "输入十六进制文本，如 48 65 6c 6c 6f",
                    _ => r"输入 Unicode 转义文本，如 \u4f60\u597d",
                },
            ),
            Group::Digest => ("原文", "输入要计算摘要的文本"),
            Group::Uuid => ("生成数量", "输入 1 到 1000，默认为 1"),
        }
    }

    pub(super) fn codec_output(&self) -> &'static str {
        match self.codec_group() {
            Group::Encode => "编码结果",
            Group::Decode => "解码结果",
            Group::Digest => "摘要",
            Group::Uuid => "生成结果",
        }
    }

    pub(super) fn codec_hint(&self) -> &'static str {
        match self.codec_group() {
            Group::Encode | Group::Decode => {
                "支持拖入 UTF-8 文本文件，最大 1 MiB。切换编码或解码时保留输入"
            }
            Group::Digest => "摘要是单向计算，无法解码还原原文",
            Group::Uuid => "每次点击生成都会得到一组新的 UUID",
        }
    }
}
