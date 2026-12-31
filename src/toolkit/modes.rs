//! 操作方向与底层工具模式的映射。切换方向不替换输入，只有使用结果时才回填。
use super::{INPUT_IDS, Msg, Panel, codec::Group};
use iced::{Task, widget::operation};

impl Panel {
    pub(super) fn change_mode(&mut self, mode: usize) -> Task<Msg> {
        if mode >= rtools_tools::modes(&self.id).len() {
            return Task::none();
        }
        let leaving_reader = self.reader.take().is_some();
        if self.mode == mode && !leaving_reader {
            return Task::none();
        }
        if self.id == "crypto-tool" && self.uuid_mode() != matches!(mode, 14 | 15) {
            // 编解码只显示一个输入框。另一个输入槽单独保管 UUID 数量或原文草稿。
            self.inputs[0].pending = None;
            self.inputs.swap(0, 1);
        }
        self.mode = mode;
        // 时区和背景色可以在不同视图间复用，密钥和密码不能跨模式保留。
        if !matches!(self.id.as_str(), "timestamp" | "color-picker") {
            self.extra.clear();
        }
        if self.id == "qr-code" {
            return self.qr_mode_changed();
        }
        self.compute(true)
    }

    pub(super) fn reverse_mode(&self) -> Option<usize> {
        match (self.id.as_str(), self.mode) {
            ("crypto-tool", _) => self.codec_reverse(),
            ("json-format", 0) => Some(1),
            ("json-format", 1) => Some(0),
            ("json-format", 3) => Some(4),
            ("json-format", 4) => Some(3),
            ("timestamp", 1 | 2) => Some(self.mode + 2),
            ("timestamp", 3 | 4) => Some(self.mode - 2),
            // 中文数字模式会根据输入自动选择转换方向，也能识别人民币大写。
            ("calculator", 2 | 3) => Some(3),
            _ => None,
        }
    }

    pub(super) fn reverse_label(&self) -> &'static str {
        match (self.id.as_str(), self.mode) {
            ("json-format", 0) => "压缩结果",
            ("json-format", 1) => "格式化结果",
            ("json-format", 3) => "反转义",
            ("json-format", 4) => "转义",
            ("calculator", 2) => "转回数字",
            _ => "反向转换",
        }
    }

    pub(super) fn reuse_label(&self) -> Option<&'static str> {
        match (self.id.as_str(), self.mode) {
            ("crypto-tool", _) if matches!(self.codec_group(), Group::Encode | Group::Decode) => {
                Some("用作输入")
            }
            ("json-format", 0 | 1 | 3..=5) | ("color-picker", 1..=5) => Some("用作输入"),
            ("calculator", 0 | 1) if self.output.text.parse::<f64>().is_ok_and(f64::is_finite) => {
                Some("继续计算")
            }
            _ => None,
        }
    }

    pub(super) fn clear_side(&mut self, index: usize) -> Task<Msg> {
        if self.id != "file-compare" || index >= self.inputs.len() {
            return Task::none();
        }
        self.inputs[index] = Default::default();
        self.next_drop = index;
        self.invalidate();
        Task::batch([operation::focus(INPUT_IDS[index]), self.compute(true)])
    }

    pub(super) fn swap_colors(&mut self) -> Task<Msg> {
        if self.id != "color-picker" || self.mode != 6 || self.output.swatch.is_none() {
            return Task::none();
        }
        let foreground = self.inputs[0].content.text();
        let background = if self.extra.trim().is_empty() {
            "#FFFFFF"
        } else {
            &self.extra
        };
        self.inputs[0].replace(background, None);
        self.extra = foreground;
        self.compute(true)
    }

    pub(super) fn can_swap(&self) -> bool {
        self.id == "file-compare"
            && self.inputs.iter().all(|field| field.pending.is_none())
            && self.inputs.iter().any(|field| !field.vacant())
    }
}
