//! 存储入口只定位文件或打开目录，不执行选中的工具，也不写入最近使用。
#[cfg(test)]
mod tests;
mod usage;
mod view;

use super::{Launcher, Msg, Section, super_panel};
use crate::task::blocking;
use iced::Task;
use rtools_i18n::tr;
use std::{
    fs,
    path::{Path, PathBuf},
    sync::{
        Arc,
        atomic::{AtomicBool, Ordering},
    },
};
use usage::{Group, Report};

#[derive(Clone, Copy)]
pub(super) enum Place {
    Data,
    Category(Group),
    Program,
    Downloads,
    Tool(&'static str),
}

#[derive(Clone)]
pub(super) enum Event {
    Show,
    Back,
    Refresh,
    Scanned(u64, Result<Arc<Report>, String>),
    Open(Place),
    Opened(u64, Result<(), String>),
}

pub(super) fn open_data() -> Msg {
    Msg::Storage(Event::Open(Place::Data))
}

pub(super) fn back() -> Msg {
    Msg::Storage(Event::Back)
}

#[derive(Default)]
pub(super) struct Panel {
    pub(super) visible: bool,
    revision: u64,
    scan: Option<Arc<AtomicBool>>,
    report: Option<Arc<Report>>,
    opening: bool,
}

impl Panel {
    pub(super) fn close(&mut self) {
        if let Some(cancel) = self.scan.take() {
            cancel.store(true, Ordering::Relaxed);
        }
        self.visible = false;
        self.revision = self.revision.wrapping_add(1);
        self.report = None;
        self.opening = false;
    }

    fn refresh(&mut self, sample: bool) -> Task<Msg> {
        if self.scan.is_some() || !self.visible {
            return Task::none();
        }
        let cancel = Arc::new(AtomicBool::new(false));
        self.scan = Some(cancel.clone());
        let revision = self.revision;
        blocking(
            move || {
                if sample {
                    return Ok(Arc::new(sample_report()));
                }
                let root =
                    std::path::absolute(rtools_store::data_dir()).map_err(|_| unavailable())?;
                usage::scan(root, &cancel).map(Arc::new)
            },
            move |result| Msg::Storage(Event::Scanned(revision, result)),
        )
    }
}

impl Launcher {
    pub(super) fn storage_action(&mut self, event: Event) -> Task<Msg> {
        let panel = &mut self.storage;
        if self.section != Section::Settings || self.main_window.is_none() {
            return Task::none();
        }
        match event {
            Event::Show | Event::Refresh => {
                if matches!(event, Event::Show) {
                    self.webdav.leave_settings();
                    panel.visible = true;
                }
                self.notice = None;
                return panel.refresh(self.smoke.is_some());
            }
            Event::Back => panel.close(),
            Event::Scanned(revision, result) if revision == panel.revision => {
                panel.scan = None;
                match result {
                    Ok(report) => panel.report = Some(report),
                    Err(reason) => {
                        panel.report = None;
                        self.notice = Some(reason);
                    }
                }
            }
            Event::Open(place) if !panel.opening && self.smoke.is_none() => {
                self.notice = None;
                let revision = panel.revision;
                panel.opening = true;
                return blocking(
                    move || open(place),
                    move |result| Msg::Storage(Event::Opened(revision, result)),
                );
            }
            Event::Opened(revision, result) if revision == panel.revision => {
                panel.opening = false;
                self.notice = result.err();
            }
            _ => {}
        }
        Task::none()
    }
}

enum Target {
    Folder(PathBuf),
    File(PathBuf),
}

fn unavailable() -> String {
    tr("文件位置不可用").into()
}

fn data_target(dir: &Path, group: Option<Group>) -> Result<Target, String> {
    if let Some(folder) = group.and_then(Group::folder) {
        let child = dir.join(folder);
        let meta = child.symlink_metadata().map_err(|_| unavailable())?;
        if !meta.is_dir() || usage::link(&meta) {
            return Err(unavailable());
        }
        return Ok(Target::Folder(child));
    }
    for name in group.map_or(&[][..], Group::files) {
        let file = dir.join(name);
        if file
            .symlink_metadata()
            .is_ok_and(|m| m.is_file() && !usage::link(&m))
        {
            return Ok(Target::File(file));
        }
    }
    if group.is_none() {
        fs::create_dir_all(dir).map_err(|_| tr("无法创建数据目录").to_owned())?;
    }
    Ok(Target::Folder(dir.to_owned()))
}

fn open(place: Place) -> Result<(), String> {
    let target = match place {
        Place::Data => data_target(&rtools_store::data_dir(), None)?,
        Place::Category(group) => data_target(&rtools_store::data_dir(), Some(group))?,
        Place::Program => {
            let exe = std::env::current_exe().map_err(|_| unavailable())?;
            Target::Folder(exe.parent().ok_or_else(unavailable)?.to_owned())
        }
        Place::Downloads => Target::Folder(dirs::download_dir().ok_or_else(unavailable)?),
        Place::Tool(name) => Target::File(
            super_panel::find_tool(name)
                .ok_or_else(|| tr("未找到工具，请下载或重新检测").to_owned())?,
        ),
    };
    match target {
        Target::Folder(path) if path.is_dir() => {
            let path = std::path::absolute(path).map_err(|_| unavailable())?;
            rtools_catalog::open(path.to_str().ok_or_else(unavailable)?)
        }
        Target::File(path) if path.is_file() => {
            let path = std::path::absolute(path).map_err(|_| unavailable())?;
            rtools_catalog::reveal(path.to_str().ok_or_else(unavailable)?)
        }
        _ => Err(unavailable()),
    }
}

// 离屏截图仅显示模拟路径和用量，不读取、展示或打开用户目录。
fn sample_report() -> Report {
    Report {
        root: if cfg!(windows) {
            r"C:\Users\Example\AppData\Roaming\RTools"
        } else {
            "/Users/Example/Library/Application Support/RTools"
        }
        .into(),
        sizes: [
            (Group::Settings, 12348),
            (Group::Plugins, 2_440_638),
            (Group::PluginData, 102400),
            (Group::Media, 31_457_280),
            (Group::Clipboard, 4_734_976),
            (Group::Cache, 760_240),
        ]
        .into(),
        known_files: [
            "state.json",
            "state.previous.json",
            "files-v1.cache",
            "github-release.json",
        ]
        .into(),
        partial: false,
    }
}
