//! 选区命令只在点击或回车后生效。与选择绑定的哈希任务和后台转码分开管理。
use super::{Event, Launcher, Msg, Panel, Task, blocking, media, online};
mod choices;
use crate::launcher::library::{MAX_PINS, file_item};
use rtools_i18n::{tr, trf};
use rtools_store::State;
use rtools_tools::FileHashes;
use std::{
    path::PathBuf,
    sync::{
        Arc,
        atomic::{AtomicBool, Ordering},
    },
};

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub(in crate::launcher) enum Action {
    Add,
    Names,
    Hash,
    Digest(usize),
    Video,
    Audio,
    Convert(usize),
    Inspect,
    Download(usize),
    Back,
}

#[derive(Default)]
pub(super) enum Page {
    #[default]
    List,
    Hashing,
    Hashes(Vec<FileHashes>),
    Formats(Action),
    Inspecting,
    Online(online::Info),
}

impl Page {
    pub(super) fn is_detail(&self) -> bool {
        !matches!(self, Self::List)
    }
}

pub(super) struct Transfer {
    pub(super) ticket: u64,
    pub(super) result: Option<String>,
    pub(super) progress: &'static str,
    pub(super) cancel: Arc<AtomicBool>,
}

impl Drop for Transfer {
    fn drop(&mut self) {
        self.cancel.store(true, Ordering::Release);
    }
}

pub(super) const ALGORITHMS: [&str; 3] = ["SHA-256", "SHA-1", "MD5"];

fn digest(h: &FileHashes, index: usize) -> &str {
    match index {
        0 => &h.sha256,
        1 => &h.sha1,
        _ => &h.md5,
    }
}

fn names(files: &[PathBuf]) -> String {
    files
        .iter()
        .map(|p| p.file_name().unwrap_or(p.as_os_str()).to_string_lossy())
        .collect::<Vec<_>>()
        .join("\n")
}

// 一次确认对应一次完整的固定操作。不反向取消既有固定项，也不截断多选。
fn add_files(state: &mut State, files: &[PathBuf]) -> Result<usize, String> {
    let mut plan = State {
        pins: state.pins.clone(),
        ..Default::default()
    };
    for path in files {
        let item = file_item(path.clone()).ok_or_else(|| tr("无法添加此文件到本地启动"))?;
        if !plan.is_pinned(&item.target) {
            plan.toggle_pin(item);
        }
    }
    let count = plan.pins.len() - state.pins.len();
    if count > MAX_PINS.saturating_sub(state.pins.len()) {
        return Err(trf!("最多固定 {} 项，请先取消一个固定项", MAX_PINS));
    }
    state.pins = plan.pins;
    Ok(count)
}

impl Panel {
    pub(super) fn file_page(&mut self, page: Page) {
        self.invalidate();
        self.session.cancelled = Arc::default();
        self.session.file_page = page;
    }

    pub(super) fn finish_hash(&mut self, rev: u64, result: Result<Vec<FileHashes>, String>) {
        if self.revision != rev || !matches!(self.session.file_page, Page::Hashing) {
            return;
        }
        match result {
            Ok(hashes) if hashes.len() == self.session.files.len() => {
                self.file_page(Page::Hashes(hashes))
            }
            other => {
                self.file_page(Page::List);
                self.session.notice =
                    Some(other.err().unwrap_or_else(|| tr("文件读取失败").into()));
            }
        }
    }

    pub(super) fn finish_inspection(&mut self, rev: u64, result: Result<online::Info, String>) {
        if self.revision != rev || !matches!(self.session.file_page, Page::Inspecting) {
            return;
        }
        match result {
            Ok(info) => self.file_page(Page::Online(info)),
            Err(error) => {
                self.file_page(Page::List);
                self.session.notice = Some(error);
            }
        }
    }

    pub(super) fn digest_text(&self, index: usize) -> Option<String> {
        let Page::Hashes(values) = &self.session.file_page else {
            return None;
        };
        ALGORITHMS.get(index)?;
        if let [single] = values.as_slice() {
            return Some(digest(single, index).into());
        }
        let rows = values.iter().zip(&self.session.files).map(|(h, p)| {
            format!(
                "{}  {}",
                digest(h, index),
                p.file_name().unwrap_or(p.as_os_str()).to_string_lossy()
            )
        });
        Some(rows.collect::<Vec<_>>().join("\n"))
    }

    pub(super) fn finish_conversion(&mut self, ticket: u64, result: Result<String, String>) {
        if let Some(job) = &mut self.transfer
            && job.ticket == ticket
            && job.result.is_none()
        {
            job.result = Some(result.unwrap_or_else(|error| error));
        }
    }

    pub(super) fn dismiss_transfer(&mut self, ticket: u64) {
        if let Some(job) = &self.transfer
            && job.ticket == ticket
        {
            if job.result.is_some() {
                self.transfer = None;
            } else {
                job.cancel.store(true, Ordering::Release);
            }
        }
    }

    pub(super) fn formats(&self, action: Action) -> Vec<media::Format> {
        if self.session.with_folder || !matches!(action, Action::Audio | Action::Video) {
            return vec![];
        }
        media::formats(&self.session.files)
            .into_iter()
            .filter(|fmt| fmt.is_video() == (action == Action::Video))
            .collect()
    }
}

impl Launcher {
    pub(super) fn file_action(&mut self, action: Action) -> Task<Msg> {
        match action {
            Action::Back => self.panel.file_page(Page::List),
            Action::Inspect => return self.inspect_video(),
            Action::Download(index) => return self.download_video(index),
            _ if self.panel.session.files.is_empty() => (),
            Action::Digest(index) => {
                if let Some(text) = self.panel.digest_text(index) {
                    self.copy_file_text(text);
                }
            }
            Action::Convert(index) => return self.convert_media(index),
            _ if self.panel.session.file_page.is_detail() => (),
            Action::Names => self.copy_file_text(names(&self.panel.session.files)),
            Action::Add => return self.add_local_files(),
            Action::Hash if !self.panel.session.with_folder => {
                self.panel.file_page(Page::Hashing);
                let files = self.panel.session.files.clone();
                let cancel = self.panel.session.cancelled.clone();
                let ticket = self.panel.revision;
                return blocking(
                    move || {
                        files
                            .iter()
                            .map(|path| {
                                if cancel.load(Ordering::Acquire) {
                                    return Err(tr("已取消").into());
                                }
                                let file = rtools_utilities::open_selected_file(path)?;
                                rtools_tools::file_hashes(file, &cancel)
                                    .map_err(|_| tr("文件读取失败").to_owned())
                            })
                            .collect()
                    },
                    move |result| Msg::Super(Event::Hashed(ticket, result)),
                );
            }
            Action::Hash => (),
            Action::Video | Action::Audio => {
                if self.state.settings.super_panel.ffmpeg && !self.panel.formats(action).is_empty()
                {
                    self.panel.file_page(Page::Formats(action));
                }
            }
        }
        Task::none()
    }

    fn copy_file_text(&mut self, value: String) {
        if !value.is_empty() {
            self.panel.session.notice = Some(
                rtools_clipboard::copy_text(&value)
                    .map(|()| tr("已复制到剪贴板").to_owned())
                    .unwrap_or_else(|e| e),
            );
        }
    }

    fn add_local_files(&mut self) -> Task<Msg> {
        match add_files(&mut self.state, &self.panel.session.files) {
            Ok(0) => self.panel.session.notice = Some(tr("已在本地启动中").into()),
            Ok(_) => {
                self.persist();
                self.panel.session.notice = if self.dirty {
                    self.notice.take()
                } else {
                    Some(tr("已加入本地启动，可在首页「已固定」中打开").into())
                };
                return self.refresh();
            }
            Err(err) => self.panel.session.notice = Some(err),
        }
        Task::none()
    }

    fn inspect_video(&mut self) -> Task<Msg> {
        let url = self.panel.input().trim().to_owned();
        if !self.state.settings.super_panel.yt_dlp
            || !online::accepts(&url)
            || self.panel.session.file_page.is_detail()
            || !self.panel.session.files.is_empty()
        {
            return Task::none();
        }
        self.panel.file_page(Page::Inspecting);
        let cancel = self.panel.session.cancelled.clone();
        let ticket = self.panel.revision;
        blocking(
            move || online::inspect(&url, &cancel),
            move |r| Msg::Super(Event::Inspected(ticket, r)),
        )
    }

    fn download_video(&mut self, index: usize) -> Task<Msg> {
        let Page::Online(info) = &self.panel.session.file_page else {
            return Task::none();
        };
        let Some(format) = info.formats.get(index).cloned() else {
            return Task::none();
        };
        let url = self.panel.input().trim().to_owned();
        if !self.state.settings.super_panel.yt_dlp || !online::accepts(&url) {
            return Task::none();
        }
        self.run_transfer(tr("正在下载视频…"), move |cancel| {
            online::download(&url, &format, cancel)
        })
    }

    fn convert_media(&mut self, index: usize) -> Task<Msg> {
        if !self.state.settings.super_panel.ffmpeg {
            return Task::none();
        }
        let Page::Formats(action) = self.panel.session.file_page else {
            return Task::none();
        };
        let Some(format) = self.panel.formats(action).get(index).copied() else {
            return Task::none();
        };
        let files = self.panel.session.files.clone();
        self.run_transfer(tr("正在转换音视频…"), move |cancel| {
            media::convert(&files, format, cancel)
        })
    }

    fn run_transfer(
        &mut self,
        progress: &'static str,
        job: impl FnOnce(&AtomicBool) -> Result<String, String> + Send + 'static,
    ) -> Task<Msg> {
        if self
            .panel
            .transfer
            .as_ref()
            .is_some_and(|t| t.result.is_none())
        {
            self.panel.session.notice = Some(tr("请先等待当前任务结束或取消").into());
            return Task::none();
        }
        self.panel.file_page(Page::List);
        let cancel = Arc::<AtomicBool>::default();
        let ticket = self.panel.revision;
        self.panel.transfer = Some(Transfer {
            ticket,
            cancel: cancel.clone(),
            result: None,
            progress,
        });
        blocking(
            move || job(&cancel),
            move |result| Msg::Super(Event::Converted(ticket, result)),
        )
    }
}

#[cfg(test)]
mod tests;
