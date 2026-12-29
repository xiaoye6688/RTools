//! 编解码界面按操作分组，保留工具库已有的模式编号。
use super::Panel;

pub(super) const BASE64_ENCODE: usize = 4;

#[derive(Clone, Copy, PartialEq, Eq)]
pub(super) enum Group {
    Encode,
    Decode,
    Digest,
    Uuid,
}

impl Group {
    pub(super) const ALL: [Self; 4] = [Self::Encode, Self::Decode, Self::Digest, Self::Uuid];

    pub(super) fn modes(self) -> &'static [usize] {
        match self {
            Self::Encode => &[BASE64_ENCODE, 6, 8, 10],
            Self::Decode => &[5, 7, 9, 11],
            Self::Digest => &[0, 1, 2, 3, 12, 13],
            Self::Uuid => &[14, 15],
        }
    }

    pub(super) fn label(self) -> &'static str {
        match self {
            Self::Encode => "编码",
            Self::Decode => "解码",
            Self::Digest => "摘要",
            Self::Uuid => "UUID",
        }
    }

    pub(super) fn command(self) -> &'static str {
        match self {
            Self::Digest => "计算摘要",
            Self::Uuid => "生成",
            _ => self.label(),
        }
    }

    fn opposite(self) -> Option<Self> {
        match self {
            Self::Encode => Some(Self::Decode),
            Self::Decode => Some(Self::Encode),
            _ => None,
        }
    }

    // 编码与解码使用相同的格式顺序，切换方向保留当前格式。
    pub(super) fn select(self, mode: usize) -> usize {
        if self.modes().contains(&mode) {
            return mode;
        }
        let index = self
            .opposite()
            .and_then(|other| other.modes().iter().position(|&m| m == mode))
            .unwrap_or(0);
        self.modes()[index]
    }
}

impl Panel {
    pub(super) fn codec_group(&self) -> Group {
        Group::ALL
            .into_iter()
            .find(|group| group.modes().contains(&self.mode))
            .unwrap_or(Group::Encode)
    }

    pub(super) fn codec_reverse(&self) -> Option<usize> {
        if self.id != "crypto-tool" {
            return None;
        }
        self.codec_group()
            .opposite()
            .map(|group| group.select(self.mode))
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::toolkit::{MAX_INPUT, Msg, Output, PREVIEW_LIMIT};

    #[test]
    fn all_algorithms_are_reachable_without_changing_their_ids() {
        let mut indices = Group::ALL
            .into_iter()
            .flat_map(Group::modes)
            .copied()
            .collect::<Vec<_>>();
        indices.sort_unstable();
        let count = rtools_tools::modes("crypto-tool").len();
        assert_eq!(indices, (0..count).collect::<Vec<_>>());
    }

    #[test]
    fn switching_direction_preserves_the_edited_input_and_discards_stale_output() {
        let mut panel = Panel::default();
        let _ = panel.open("crypto-tool", "Hello");
        assert_eq!(panel.mode, BASE64_ENCODE);
        let _ = panel.update(Msg::Example("48 69"));
        let _ = panel.update(Msg::Mode(8));
        let stale = panel.revision;
        let _ = panel.update(Msg::Mode(Group::Decode.select(panel.mode)));
        let _ = panel.update(Msg::Ready(
            stale,
            Output::generate("crypto-tool", "48 69", "", 8),
        ));
        assert_eq!(panel.mode, 9);
        assert_eq!(panel.inputs[0].content.text(), "48 69");
        assert!(panel.output.text.is_empty());
        assert!(panel.busy);
    }

    #[test]
    fn reverse_action_round_trips_every_text_format() {
        let original = "RTools · 你好！🌍\r\n+% /\n";
        for &mode in Group::Encode.modes() {
            let mut panel = Panel::default();
            let _ = panel.open("crypto-tool", original);
            let _ = panel.update(Msg::Mode(mode));
            let input = panel.inputs[0].content.text();
            assert_eq!(input, original);
            let encoded = Output::generate("crypto-tool", &input, "", mode).unwrap();
            let _ = panel.update(Msg::Ready(panel.revision, Ok(encoded.clone())));
            let _ = panel.update(Msg::Reverse);
            assert_eq!(panel.mode, mode + 1);
            assert_eq!(panel.inputs[0].content.text(), encoded.text);
            let decoded = Output::generate("crypto-tool", &encoded.text, "", panel.mode).unwrap();
            let _ = panel.update(Msg::Ready(panel.revision, Ok(decoded)));
            let _ = panel.update(Msg::Reverse);
            assert_eq!(panel.mode, mode);
            assert_eq!(panel.inputs[0].content.text(), original);
        }
    }

    #[test]
    fn only_reversible_formats_support_reversing_a_result() {
        let mut panel = Panel::default();
        let _ = panel.open("crypto-tool", "abc");
        for &mode in Group::Digest.modes().iter().chain(Group::Uuid.modes()) {
            let _ = panel.update(Msg::Mode(mode));
            assert!(panel.reverse_mode().is_none());
        }
        let _ = panel.open("json-format", "{}");
        let _ = panel.update(Msg::Mode(2));
        assert!(panel.reverse_mode().is_none());
    }

    #[test]
    fn reverse_uses_the_full_output_or_keeps_the_original_when_over_limit() {
        let mut panel = Panel::default();
        let _ = panel.open("crypto-tool", "original");
        let mut output = Output {
            text: "a".repeat(MAX_INPUT + 1),
            ..Output::default()
        };
        let _ = panel.update(Msg::Ready(panel.revision, Ok(output.clone())));
        let _ = panel.update(Msg::Reverse);
        assert_eq!(panel.mode, BASE64_ENCODE);
        assert_eq!(panel.inputs[0].content.text(), "original");
        assert!(matches!(panel.feedback, Some(Err(_))));
        output.text.truncate(PREVIEW_LIMIT + 4);
        let _ = panel.update(Msg::Ready(panel.revision, Ok(output.clone())));
        let _ = panel.update(Msg::Reverse);
        assert_eq!(panel.mode, 5);
        assert_eq!(panel.inputs[0].content.text(), output.text);
    }
}
