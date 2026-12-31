//! 手动 WebDAV 设置同步。先预览差异，仅在确认后写入。离开设置即清空会话口令。
mod local;
mod snapshot;
#[cfg(test)]
mod tests;
mod transport;
mod view;

use super::{Launcher, Msg, OptionKey};
use crate::task::blocking;
use chrono::Local;
use iced::Task;
use local::PendingFile;
use rtools_i18n::tr;
use snapshot::{Preferences, Snapshot};
use transport::{Account, Client, Remote};

const STALE: &str = "本机设置已变化，请重新预览";

#[derive(Clone)]
pub(super) enum Event {
    Expand(bool),
    PreviewSample,
    Address(String),
    User(String),
    Password(String),
    Test,
    Forget,
    Upload,
    Download,
    Restore,
    Confirm,
    Cancel,
    Done(u64, Box<Reply>),
}

#[derive(Clone)]
pub(super) struct Reply(Result<Outcome, String>);

#[derive(Clone)]
enum Outcome {
    Loaded(Option<Account>),
    Verified(PendingFile),
    Forgotten,
    Preview(Box<Preview>),
    Uploaded,
    Ready(Box<Preview>, PendingFile),
    Identical,
}

#[derive(Clone, Copy, PartialEq, Eq)]
enum Direction {
    Upload,
    Download,
    Restore,
}

#[derive(Clone)]
struct Preview {
    direction: Direction,
    before: Preferences,
    other: Option<Snapshot>,
    tag: Option<String>,
}

impl Preview {
    fn prepare(
        direction: Direction,
        before: Preferences,
        remote: Option<Remote>,
    ) -> Result<Outcome, String> {
        let (other, tag) = match remote {
            Some(remote) => (Some(remote.snapshot), remote.etag),
            None if direction == Direction::Upload => (None, None),
            None if direction == Direction::Restore => return Err(tr("暂无本机备份").into()),
            None => return Err(tr(transport::MISSING).into()),
        };
        before.language_code()?;
        if let Some(file) = &other {
            if file.prefs == before {
                return Ok(Outcome::Identical);
            }
            if direction == Direction::Upload {
                if tag.is_none() {
                    return Err(tr(transport::NO_ETAG).into());
                }
            } else {
                file.prefs.language_code()?;
            }
        }
        Ok(Outcome::Preview(Box::new(Self {
            direction,
            before,
            other,
            tag,
        })))
    }
}

#[derive(Default)]
pub(super) struct Sync {
    expanded: bool,
    saved: bool,
    account: Account,
    password: String,
    seq: u64,
    busy: bool,
    preview: Option<Box<Preview>>,
    report: Option<Result<String, String>>,
}

impl Sync {
    pub(super) fn leave_settings(&mut self) {
        *self = Self {
            seq: self.seq.wrapping_add(1),
            ..Self::default()
        };
    }

    fn run(
        &mut self,
        work: impl FnOnce() -> Result<Outcome, String> + Send + 'static,
    ) -> Task<Msg> {
        self.busy = true;
        self.report = None;
        self.seq = self.seq.wrapping_add(1);
        let seq = self.seq;
        blocking(work, move |result| {
            Msg::WebDav(Event::Done(seq, Box::new(Reply(result))))
        })
    }

    fn status(&mut self, key: &'static str) {
        self.report = Some(Ok(format!(
            "{} · {}",
            tr(key),
            Local::now().format("%H:%M:%S")
        )));
    }

    fn request(&mut self, event: Event, prefs: Preferences) -> Task<Msg> {
        self.preview = None;
        let account = self.account.clone();
        let password = self.password.clone();
        self.run(move || {
            let root = rtools_store::data_dir();
            match event {
                Event::Forget => {
                    local::forget(&root)?;
                    Ok(Outcome::Forgotten)
                }
                Event::Restore => {
                    let file = local::previous(&root)?.map(|snapshot| Remote {
                        snapshot,
                        etag: None,
                    });
                    Preview::prepare(Direction::Restore, prefs, file)
                }
                Event::Test => {
                    Client::new(&account, &password)?.verify()?;
                    local::remember(&root, &account).map(Outcome::Verified)
                }
                Event::Upload | Event::Download => {
                    let direction = if matches!(event, Event::Upload) {
                        Direction::Upload
                    } else {
                        Direction::Download
                    };
                    let remote = Client::new(&account, &password)?.read()?;
                    Preview::prepare(direction, prefs, remote)
                }
                _ => Err(tr(STALE).into()),
            }
        })
    }

    fn confirm(&mut self, current: Preferences) -> Task<Msg> {
        let Some(preview) = self.preview.take() else {
            return Task::none();
        };
        if current != preview.before {
            self.report = Some(Err(tr(STALE).into()));
            return Task::none();
        }
        let account = self.account.clone();
        let password = self.password.clone();
        self.run(move || {
            let data = Snapshot::encode(current)?;
            if preview.direction == Direction::Upload {
                Client::new(&account, &password)?.upload(&data, preview.tag.as_deref())?;
                Ok(Outcome::Uploaded)
            } else {
                let file = PendingFile::backup(&rtools_store::data_dir(), &data)?;
                Ok(Outcome::Ready(preview, file))
            }
        })
    }

    fn sample(&mut self) {
        let settings = rtools_store::Settings::default();
        let before = Preferences::capture(&settings);
        let mut sample = settings;
        sample.theme = "dark".into();
        sample.super_panel.tools.reverse();
        let file = Snapshot::encode(Preferences::capture(&sample))
            .and_then(|data| Snapshot::decode(&data));
        if let Ok(other) = file {
            self.expanded = true;
            self.account.address = "https://dav.example.org/RTools/".into();
            self.account.user = "demo".into();
            self.preview = Some(Box::new(Preview {
                direction: Direction::Download,
                before,
                other: Some(other),
                tag: None,
            }));
        }
    }
}

impl Launcher {
    pub(super) fn webdav_action(&mut self, event: Event) -> Task<Msg> {
        let sync = &mut self.webdav;
        match event {
            Event::Expand(false) => sync.leave_settings(),
            Event::Expand(true) if !sync.expanded => {
                sync.expanded = true;
                if self.smoke.is_none() {
                    return sync
                        .run(|| local::profile(&rtools_store::data_dir()).map(Outcome::Loaded));
                }
            }
            Event::PreviewSample if self.smoke.is_some() => sync.sample(),
            Event::Done(seq, result) if sync.seq == seq && sync.busy => {
                sync.busy = false;
                match result.0 {
                    Ok(Outcome::Loaded(Some(account))) => {
                        sync.saved = true;
                        sync.account = account;
                    }
                    Ok(Outcome::Loaded(None)) => {}
                    Ok(Outcome::Verified(profile)) => match profile.publish() {
                        Ok(()) => {
                            sync.saved = true;
                            sync.status("连接成功，已保存地址和账号");
                        }
                        Err(error) => sync.report = Some(Err(error)),
                    },
                    Ok(Outcome::Forgotten) => {
                        sync.leave_settings();
                        sync.expanded = true;
                        sync.status("已忘记连接");
                    }
                    Ok(Outcome::Preview(preview)) => sync.preview = Some(preview),
                    Ok(Outcome::Uploaded) => sync.status("已上传本机设置"),
                    Ok(Outcome::Identical) => sync.status("设置相同，无需同步"),
                    Ok(Outcome::Ready(preview, backup)) => {
                        match self.apply_snapshot(*preview, backup) {
                            Ok(task) => return task,
                            Err(error) => self.webdav.report = Some(Err(error)),
                        }
                    }
                    Err(error) => sync.report = Some(Err(error)),
                }
            }
            _ if !sync.expanded || sync.busy || self.smoke.is_some() => {}
            Event::Address(_) | Event::User(_) | Event::Password(_) => {
                sync.preview = None;
                sync.report = None;
                match event {
                    Event::Password(password) => sync.password = password,
                    Event::User(user) => {
                        sync.account.user = user;
                        sync.password.clear();
                    }
                    Event::Address(address) => {
                        sync.account.address = address;
                        sync.password.clear();
                    }
                    _ => {}
                }
            }
            Event::Cancel => sync.preview = None,
            Event::Confirm => return sync.confirm(Preferences::capture(&self.state.settings)),
            Event::Test | Event::Upload | Event::Download | Event::Restore | Event::Forget => {
                return sync.request(event, Preferences::capture(&self.state.settings));
            }
            _ => {}
        }
        Task::none()
    }

    fn apply_snapshot(
        &mut self,
        preview: Preview,
        backup: PendingFile,
    ) -> Result<Task<Msg>, String> {
        if Preferences::capture(&self.state.settings) != preview.before {
            return Err(tr(STALE).into());
        }
        let prefs = preview.other.ok_or_else(|| tr(STALE))?.prefs;
        let language = prefs.language_code()?;
        backup.commit(|| {
            prefs.apply(&mut self.state.settings);
            self.persist();
            if self.dirty {
                preview.before.apply(&mut self.state.settings);
                return Err(tr("保存失败，已保留本机设置").into());
            }
            Ok(())
        })?;
        let mut task = self.restore_backgrounds();
        if preview.before.language != language {
            task = Task::batch([
                task,
                self.handle(Msg::Change(OptionKey::Language(language))),
            ]);
        }
        self.webdav
            .status(if preview.direction == Direction::Restore {
                "已恢复备份，原设置可再次恢复"
            } else {
                "已应用云端设置，原设置已备份"
            });
        Ok(task)
    }
}
