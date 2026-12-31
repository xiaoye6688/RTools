//! 结果复制和 PNG 保存。界面与快捷键共用相同的状态检查。
use super::{Msg, Panel, files::save_png};
use crate::task::blocking;
use iced::{Task, widget::operation};
use rtools_i18n::tr;
use std::{
    path::PathBuf,
    sync::Arc,
    time::{SystemTime, UNIX_EPOCH},
};

impl Panel {
    /// 快捷键和界面按钮共用当前结果的可复制状态，避免误复制隐藏内容或重复写入。
    pub(crate) fn copy_action(&self) -> Option<Msg> {
        (self.copy_ready() && self.copying.is_none() && self.save_path.is_none() && !self.saving)
            .then_some(Msg::Copy)
    }

    /// 仅关闭正在编辑的保存路径，后台已经开始的写入不能通过 Esc 取消。
    pub(crate) fn cancel_save_action(&self) -> Option<Msg> {
        (self.save_path.is_some() && !self.saving).then_some(Msg::CancelSave)
    }

    pub(super) fn update_export(&mut self, msg: Msg) -> Task<Msg> {
        match msg {
            Msg::CopyPart(index) => return self.copy_result(Some(index)),
            Msg::Copy => return self.copy_result(None),
            Msg::Copied(ticket, result) if self.copying == Some(ticket) => {
                self.copying = None;
                if ticket == self.revision {
                    self.feedback = Some(result.map(|_| tr("已复制到剪贴板").into()));
                }
            }
            Msg::SaveAs if self.output.image.is_some() && self.copy_action().is_some() => {
                return self.prompt_save();
            }
            Msg::Path(value) if self.cancel_save_action().is_some() => {
                self.save_path = Some(value);
                self.feedback = None;
            }
            Msg::CancelSave if self.cancel_save_action().is_some() => {
                self.save_path = None;
                self.feedback = None;
            }
            Msg::Save if !self.saving => return self.save_image(),
            Msg::Saved(ticket, result) if self.saving && ticket == self.revision => {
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

    fn copy_result(&mut self, part: Option<usize>) -> Task<Msg> {
        if self.copy_action().is_none() {
            return Task::none();
        }
        let text = match part {
            Some(index) => {
                let Some((_, value)) = self.output.parts.get(index) else {
                    return Task::none();
                };
                value.clone()
            }
            None => self.output.text.clone(),
        };
        let image = self
            .output
            .image
            .as_ref()
            .map(|(_, bytes)| Arc::clone(bytes));
        let ticket = self.revision;
        self.copying = Some(ticket);
        blocking(
            move || match image {
                Some(bytes) => rtools_clipboard::copy_png(&bytes),
                None => rtools_clipboard::copy_text(&text),
            },
            move |result| Msg::Copied(ticket, result),
        )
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
