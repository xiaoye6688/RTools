//! Keep network credentials scoped to the open QR form. Only an explicit user
//! action can request permission or read the password for the connected network.
use super::{Msg, Panel};
use crate::task::blocking;
use iced::Task;

#[derive(Clone, Copy, PartialEq, Eq)]
pub(super) enum Read {
    Automatic,
    Network,
    Password,
}

#[derive(Default)]
pub(super) struct State {
    pub(super) pending: Option<Read>,
    pub(super) system_password: bool,
    system_name: bool,
}

impl Panel {
    pub(super) fn wifi_mode(&self) -> bool {
        self.id == "qr-code" && matches!(self.mode, 1 | 2)
    }

    /// The OS may temporarily take focus while authorizing a network lookup.
    pub(crate) fn wifi_pending(&self) -> bool {
        self.wifi.pending.is_some()
    }

    pub(crate) fn has_wifi_password(&self) -> bool {
        self.wifi_mode() && self.mode == 1 && !self.extra.is_empty()
    }

    pub(super) fn qr_mode_changed(&mut self) -> Task<Msg> {
        self.inputs[0].pending = None;
        self.wifi.pending = None;
        self.wifi.system_password = false;
        if !self.wifi_mode() && self.wifi.system_name {
            self.inputs[0] = Default::default();
            self.wifi.system_name = false;
        }
        if self.wifi_mode() && self.inputs[0].vacant() {
            self.invalidate();
            return self.start_wifi_read(Read::Automatic);
        }
        self.compute(true)
    }

    pub(super) fn network_changed(&mut self) {
        if self.wifi.system_password {
            self.extra.clear();
        }
        self.wifi = State::default();
    }

    pub(super) fn can_read_wifi(&self, request: Read) -> bool {
        if !self.wifi_mode()
            || self.wifi_pending()
            || self.saving
            || self.save_path.is_some()
            || self.inputs[0].pending.is_some()
        {
            return false;
        }
        match request {
            Read::Automatic => self.inputs[0].vacant() && self.extra.is_empty(),
            Read::Network => self.extra.is_empty() || self.wifi.system_password,
            Read::Password => self.mode == 1 && !self.inputs[0].vacant() && self.extra.is_empty(),
        }
    }

    pub(super) fn read_wifi(&mut self, request: Read) -> Task<Msg> {
        if !self.can_read_wifi(request) {
            return Task::none();
        }
        // 即使重新读取网络失败，也不能继续用上一次的系统密码生成二维码。
        if request == Read::Network && self.wifi.system_password {
            self.extra.clear();
            self.wifi.system_password = false;
        }
        self.invalidate();
        self.start_wifi_read(request)
    }

    fn start_wifi_read(&mut self, request: Read) -> Task<Msg> {
        self.wifi.pending = Some(request);
        let ticket = self.revision;
        let ssid = self.inputs[0].content.text();
        blocking(
            move || match request {
                Read::Automatic => rtools_desktop::current_ssid(),
                Read::Network => rtools_desktop::request_ssid(),
                Read::Password => rtools_desktop::current_password(&ssid),
            },
            move |result| Msg::WifiReady(ticket, result),
        )
    }

    pub(super) fn wifi_ready(&mut self, ticket: u64, result: Result<String, String>) -> Task<Msg> {
        if ticket != self.revision || !self.wifi_mode() {
            return Task::none();
        }
        let Some(request) = self.wifi.pending.take() else {
            return Task::none();
        };
        match result {
            Ok(value) if request == Read::Password => {
                self.extra = value;
                self.wifi.system_password = true;
            }
            Ok(name) => {
                if self.inputs[0].content.text() != name {
                    self.network_changed();
                    self.inputs[0].replace(&name, None);
                }
                self.wifi.system_name = true;
            }
            Err(error) => {
                self.feedback = Some(Err(error));
                return Task::none();
            }
        }
        self.compute(true)
    }

    /// Use only synthetic data in the isolated window check, without OS lookups.
    pub(crate) fn smoke_wifi(&mut self) -> Task<Msg> {
        self.close();
        self.id = "qr-code".into();
        self.mode = 1;
        self.inputs[0].replace("RTools Guest", None);
        self.wifi.system_name = true;
        self.wifi.pending = Some(Read::Password);
        self.wifi_ready(self.revision, Ok("demo-only-1234".into()))
    }
}

#[cfg(test)]
mod tests;
