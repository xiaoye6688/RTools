use super::{INPUT_IDS, MAX_INPUT, Msg, Output, PREVIEW_LIMIT, Panel, files::save_png, wifi::Read};
use crate::task::blocking;
use iced::{
    Task,
    widget::{
        operation,
        text_editor::{Action, Content, Edit},
    },
};
use rtools_i18n::{tr, trf};
use std::{
    path::PathBuf,
    sync::Arc,
    time::{SystemTime, UNIX_EPOCH},
};

impl Panel {
    pub fn update(&mut self, msg: Msg) -> Task<Msg> {
        match msg {
            Msg::Mode(mode) => return self.change_mode(mode),
            Msg::ClearSide(index) => return self.clear_side(index),
            Msg::SwapColors => return self.swap_colors(),
            Msg::ReadQr
            | Msg::QrPath(_)
            | Msg::LoadQr
            | Msg::QrRead(..)
            | Msg::RevealQr
            | Msg::GenerateQr => return self.update_reader(msg),
            Msg::CopyPart(index) => return self.copy_part(index),
            Msg::NetworkName(name) if self.wifi_mode() => {
                self.network_changed();
                self.inputs[0].replace(&name, None);
                return self.schedule();
            }
            Msg::ReadNetwork => return self.read_wifi(Read::Network),
            Msg::ReadPassword => return self.read_wifi(Read::Password),
            Msg::WifiReady(ticket, result) => return self.wifi_ready(ticket, result),
            Msg::Edit(index, action) => return self.edit_input(index, action),
            Msg::Select(action) if !action.is_edit() => self.preview.perform(action),
            Msg::Extra(value) => {
                self.wifi.system_password = false;
                self.extra = value;
                return self.schedule();
            }
            Msg::Paste(index) => {
                let ticket = self.reserve(index);
                return blocking(rtools_clipboard::read_text, move |r| {
                    Msg::Loaded(index, ticket, None, r)
                });
            }
            Msg::Loaded(index, ticket, name, result)
                if self.inputs[index].pending == Some(ticket) =>
            {
                return self.input_loaded(index, name, result);
            }
            Msg::Swap if self.inputs.iter().all(|field| field.pending.is_none()) => {
                self.inputs.swap(0, 1);
                self.next_drop = 1 - self.next_drop;
                return self.compute(true);
            }
            Msg::Clear if self.reader.is_some() => return self.update_reader(msg),
            Msg::Clear => {
                self.wifi = Default::default();
                self.inputs = Default::default();
                self.next_drop = 0;
                self.extra.clear();
                return Task::batch([operation::focus(INPUT_IDS[0]), self.compute(true)]);
            }
            Msg::Keypad(key) => {
                let edit = match key {
                    "退格" => Edit::Backspace,
                    _ => Edit::Paste(Arc::new(key.to_owned())),
                };
                let update = self.edit_input(0, Action::Edit(edit));
                return Task::batch([operation::focus(INPUT_IDS[0]), update]);
            }
            Msg::Example(value) => {
                self.inputs[0].replace(value, None);
                return Task::batch([operation::focus(INPUT_IDS[0]), self.compute(true)]);
            }
            Msg::Reuse if self.reuse_label().is_some() => return self.reuse_output(None),
            Msg::Reverse => {
                if let Some(mode) = self.reverse_mode() {
                    return self.reuse_output(Some(mode));
                }
            }
            Msg::Tab(true) => return operation::focus_previous(),
            Msg::Tab(false) => return operation::focus_next(),
            Msg::Run if !self.busy && !self.wifi_pending() => return self.compute(false),
            Msg::Timer(ticket) if ticket == self.revision => return self.compute(true),
            Msg::Ready(ticket, result) if ticket == self.revision => self.apply_output(result),
            Msg::Copy if self.copy_ready() => {
                let ticket = self.revision;
                let value = self.output.clone();
                return blocking(
                    move || match value.image {
                        Some((_, bytes)) => rtools_clipboard::copy_png(&bytes),
                        None => rtools_clipboard::copy_text(&value.text),
                    },
                    move |r| Msg::Copied(ticket, r),
                );
            }
            Msg::Copied(ticket, result) if ticket == self.revision => {
                self.feedback = Some(result.map(|_| tr("已复制到剪贴板").into()));
            }
            Msg::SaveAs if self.output.image.is_some() && !self.saving => {
                return self.prompt_save();
            }
            Msg::Path(value) if self.save_path.is_some() => self.save_path = Some(value),
            Msg::CancelSave => {
                self.save_path = None;
                self.feedback = None;
            }
            Msg::Save if !self.saving => return self.save_image(),
            Msg::Saved(ticket, result) if ticket == self.revision => {
                self.saving = false;
                if result.is_ok() {
                    self.save_path = None;
                }
                self.feedback = Some(result);
            }
            _ => {}
        }
        Task::none()
    }

    fn reuse_output(&mut self, reverse_mode: Option<usize>) -> Task<Msg> {
        if self.output.text.is_empty() || self.busy {
            return Task::none();
        }
        if self.output.text.len() > MAX_INPUT {
            self.feedback = Some(Err(tr("结果超过 1 MiB，请直接复制").into()));
            return Task::none();
        }
        if let Some(mode) = reverse_mode {
            self.mode = mode;
        }
        // 反向转换使用完整结果，即使编辑器仅展示了前 64 KiB。
        self.inputs[0].replace(&self.output.text, None);
        Task::batch([
            operation::focus(INPUT_IDS[0]),
            self.compute(reverse_mode.is_none()),
        ])
    }

    fn edit_input(&mut self, index: usize, action: Action) -> Task<Msg> {
        if matches!(&action, Action::Edit(Edit::Paste(value)) if !self.inputs[index].can_paste(value))
        {
            self.feedback = Some(Err(tr("粘贴内容不能超过 1 MiB").into()));
            return Task::none();
        }
        let edited = action.is_edit();
        let field = &mut self.inputs[index];
        field.content.perform(action);
        if edited {
            field.pending = None;
            field.name = None;
            if self.wifi_mode() {
                self.network_changed();
            }
            return self.schedule();
        }
        Task::none()
    }

    fn input_loaded(
        &mut self,
        index: usize,
        name: Option<String>,
        result: Result<String, String>,
    ) -> Task<Msg> {
        let field = &mut self.inputs[index];
        field.pending = None;
        match result {
            Ok(value) if name.is_some() || field.can_paste(&value) => {
                if name.is_some() {
                    field.replace(&value, name);
                } else {
                    field
                        .content
                        .perform(Action::Edit(Edit::Paste(Arc::new(value))));
                    field.name = None;
                }
                if self.wifi_mode() {
                    self.network_changed();
                }
                // Preserve a failed companion import instead of comparing against stale text.
                if self.feedback.as_ref().is_some_and(Result::is_err) {
                    return operation::focus(INPUT_IDS[index]);
                }
                return Task::batch([operation::focus(INPUT_IDS[index]), self.compute(true)]);
            }
            Ok(_) => self.feedback = Some(Err(tr("输入不能超过 1 MiB").into())),
            Err(error) => {
                let label = if self.id == "file-compare" {
                    ["原始文本", "修改后"][index]
                } else {
                    "输入"
                };
                self.feedback = Some(Err(trf!("{}读取失败，{}", tr(label), error)));
            }
        }
        Task::none()
    }

    fn apply_output(&mut self, result: Result<Output, String>) {
        self.busy = false;
        match result {
            Ok(output) => {
                if output.image.is_none() {
                    let n = output
                        .text
                        .floor_char_boundary(PREVIEW_LIMIT.min(output.text.len()));
                    // 只翻译已知的状态文案，不让与译文键同名的解码结果发生变化。
                    let preview = &output.text[..n];
                    let preview = match (self.id.as_str(), self.mode, preview) {
                        ("json-format", 2, "JSON 格式正确")
                        | ("file-compare", _, "两段文本一致") => tr(preview),
                        _ => preview,
                    };
                    self.preview = Content::with_text(preview);
                    if n < output.text.len() {
                        self.feedback = Some(Ok(tr("仅显示前 64 KiB，复制时包含完整结果").into()));
                    }
                }
                self.output = output;
            }
            Err(error) => self.feedback = Some(Err(error)),
        }
    }

    fn prompt_save(&mut self) -> Task<Msg> {
        let home = if cfg!(windows) { "USERPROFILE" } else { "HOME" };
        let now = SystemTime::now()
            .duration_since(UNIX_EPOCH)
            .unwrap_or_default();
        let name = format!("RTools-{}-{}.png", self.id, now.as_millis());
        self.save_path = Some(
            std::env::var_os(home)
                .map(|dir| PathBuf::from(dir).join("Pictures").join(name))
                .map(|path| path.to_string_lossy().into_owned())
                .unwrap_or_default(),
        );
        self.feedback = None;
        Task::batch([
            operation::focus("tool-save"),
            operation::select_all("tool-save"),
        ])
    }

    fn save_image(&mut self) -> Task<Msg> {
        if let (Some(path), Some((_, png))) = (&self.save_path, &self.output.image) {
            let (path, bytes, ticket) = (path.clone(), Arc::clone(png), self.revision);
            self.saving = true;
            self.feedback = None;
            return blocking(
                move || save_png(&path, &bytes),
                move |r| Msg::Saved(ticket, r),
            );
        }
        Task::none()
    }
}
