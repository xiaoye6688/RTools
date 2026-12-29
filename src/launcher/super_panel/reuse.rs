//! 复用译文只调整当前面板的本地状态，不发起翻译，也不写入偏好。
use super::{Language, MAX_TEXT, Panel, Selection, Session};
use rtools_i18n::tr;

pub(super) struct Original {
    text: String,
    language: Language,
    preview: bool,
}

impl Session {
    /// 下方卡片与复制操作必须始终指向同一段文字。
    pub(super) fn secondary_text(&self) -> Option<&str> {
        self.previous
            .as_ref()
            .map(|previous| previous.text.as_str())
            .or(self.output.as_deref())
    }
}

impl Panel {
    pub(super) fn use_translation(&mut self) {
        let s = &mut self.session;
        let Some(translation) = s.output.take() else {
            return;
        };
        if translation.len() > MAX_TEXT {
            s.output = Some(translation);
            s.notice = Some(tr("译文超过 64 KiB，请复制后分段处理").into());
            return;
        }
        let original = Original {
            text: s.input.text(),
            language: s.language,
            preview: s.preview,
        };
        // 拉丁字母不足以区分英、法、德、西等语言，不据此覆盖已指定的目标。
        let target = match rtools_translate::source_hint(&original.text) {
            Some("en") | None => original.language,
            Some(code) => Language::from_code(code),
        };
        self.replace(Ok(Selection::Text(translation)), target);
        self.session.previous = Some(original);
    }

    pub(super) fn restore_original(&mut self) -> bool {
        let Some(previous) = self.session.previous.take() else {
            return false;
        };
        let translated = self.input();
        self.replace(Ok(Selection::Text(previous.text)), previous.language);
        self.session.preview = previous.preview;
        self.session.output = Some(translated);
        true
    }

    pub(super) fn change_language(&mut self, language: Language) {
        if self.session.language != language {
            // 切换目标只让旧译文失效，仍允许用户在提交前恢复原文。
            let previous = self.session.previous.take();
            self.invalidate();
            self.session.previous = previous;
            self.session.language = language;
        }
    }

    pub(super) fn paste(&mut self, result: Result<String, String>) -> bool {
        let value = match result {
            Ok(value) if value.len() > MAX_TEXT => Err(tr("面板最多输入 64 KiB").to_owned()),
            Ok(value) if value.trim().is_empty() => Err(tr("剪贴板中没有可用的文本").to_owned()),
            other => other,
        };
        match value {
            Ok(text) => {
                self.replace(Ok(Selection::Text(text)), self.session.language);
                self.session.preview = false;
                true
            }
            Err(err) => {
                self.session.notice = Some(err);
                false
            }
        }
    }
}
