//! 目录与搜索源仅在当前设备生效。外部源按需查询，不启动或托管服务。
mod view;
use super::{Launcher, Msg, library};
use crate::task::blocking;
use iced::Task;
use rtools_i18n::tr;
use rtools_search::{External, FileIndex};
use rtools_store::Settings;
use std::path::PathBuf;

const MAX_FOLDERS: usize = 16;

#[derive(Default)]
pub(super) struct Panel {
    expanded: bool,
    choosing: bool,
    #[cfg(windows)]
    online: bool,
    error: Option<String>,
    running: bool,
    pending: Option<u64>,
}

#[derive(Clone, Copy, PartialEq)]
pub(super) enum Kind {
    Include,
    Exclude,
}

#[derive(Clone)]
pub(super) enum Event {
    Expand,
    Local,
    Cache,
    System,
    #[cfg(windows)]
    Everything,
    #[cfg(windows)]
    Check,
    #[cfg(windows)]
    Download,
    Choose(Kind),
    Add(Kind, Result<Option<PathBuf>, String>),
    Remove(Kind, usize),
    Done(Result<(), String>),
    External(u64, Vec<PathBuf>),
}

fn emit(e: Event) -> Msg {
    Msg::FileSearch(e)
}

fn cache_path() -> PathBuf {
    rtools_store::data_dir().join("files-v1.cache")
}

pub(super) fn new_index(settings: &Settings) -> FileIndex {
    let mut roots = rtools_search::default_roots();
    let sources = &settings.search_sources;
    roots.extend(sources.folders.iter().take(MAX_FOLDERS).cloned());
    FileIndex::configured(
        roots,
        sources.excluded.clone(),
        sources.cache.then(cache_path),
    )
}

impl Launcher {
    pub(super) fn refresh_settings_status(&mut self) -> Task<Msg> {
        #[cfg(windows)]
        {
            self.file_ui.online = self.smoke.is_none() && rtools_search::everything_running();
        }
        self.refresh_auto_start()
    }

    pub(super) fn external_search(&self) -> External {
        if self.smoke.is_some() {
            return External::default();
        }
        let sources = &self.state.settings.search_sources;
        External {
            system: sources.system,
            everything: sources.everything,
        }
    }

    /// The latest waiting query replaces all intermediate keystrokes.
    pub(super) fn queue_external(&mut self, rev: u64) -> Task<Msg> {
        if self.file_ui.running {
            self.file_ui.pending = Some(rev);
            return Task::none();
        }
        self.file_ui.running = true;
        let provider = self.external_search();
        let query = self.query.clone();
        let omitted = self.state.settings.search_sources.excluded.clone();
        blocking(
            move || Ok(provider.search(&query, &omitted, 60)),
            move |result| emit(Event::External(rev, result.unwrap_or_default())),
        )
    }

    fn external_ready(&mut self, rev: u64, files: Vec<PathBuf>) -> Task<Msg> {
        self.file_ui.running = false;
        if let Some(pending) = self.file_ui.pending.take()
            && self.revision == pending
            && self.external_search().enabled()
        {
            return self.queue_external(pending);
        }
        if self.revision != rev {
            return Task::none();
        }
        self.loading_files = false;
        let selected = self.result_selection_target();
        library::add_files(&mut self.items, files);
        self.restore_selection(selected);
        self.load_icons()
    }

    fn choose_folder(&mut self, kind: Kind) -> Task<Msg> {
        if self.file_ui.choosing || self.smoke.is_some() {
            return Task::none();
        }
        self.file_ui.choosing = true;
        blocking(
            || {
                let path = rtools_utilities::choose_search_folder()?;
                if let Some(p) = &path
                    && !rtools_search::allowed_folder(p)
                {
                    return Err(tr("请选择本机文件夹，不支持整盘或链接").into());
                }
                Ok(path)
            },
            move |result| emit(Event::Add(kind, result)),
        )
    }

    pub(super) fn file_event(&mut self, event: Event) -> Task<Msg> {
        if let Event::External(rev, files) = event {
            return self.external_ready(rev, files);
        }
        let ui = &mut self.file_ui;
        ui.error = None;
        let s = &mut self.state.settings;
        let sources = &mut s.search_sources;
        let mut rebuild = true;
        match event {
            Event::Expand => {
                ui.expanded = !ui.expanded;
                #[cfg(windows)]
                {
                    ui.online = self.smoke.is_none() && rtools_search::everything_running();
                }
                if ui.expanded {
                    return iced::widget::operation::scroll_to(
                        "main-settings",
                        iced::widget::scrollable::AbsoluteOffset { x: 0., y: 360. },
                    );
                }
                return Task::none();
            }
            Event::Local => {
                s.file_search = !s.file_search;
                if !s.file_search {
                    sources.cache = false;
                }
            }
            Event::Cache => sources.cache = !sources.cache,
            Event::System => {
                sources.system = !sources.system;
                rebuild = false;
            }
            #[cfg(windows)]
            Event::Everything => {
                sources.everything = !sources.everything;
                ui.online = self.smoke.is_none() && rtools_search::everything_running();
                rebuild = false;
            }
            #[cfg(windows)]
            Event::Check => {
                ui.online = self.smoke.is_none() && rtools_search::everything_running();
                return Task::none();
            }
            #[cfg(windows)]
            Event::Download if self.smoke.is_none() => {
                return blocking(
                    || {
                        super::links::open("https://www.voidtools.com/downloads/")
                            .map_err(|_| tr("无法打开浏览器，请检查默认浏览器设置").to_owned())
                    },
                    |r| emit(Event::Done(r)),
                );
            }
            Event::Choose(kind) => return self.choose_folder(kind),
            Event::Remove(kind, i) => {
                let list = folders(sources, kind);
                if i >= list.len() {
                    return Task::none();
                }
                list.remove(i);
            }
            Event::Add(kind, result) => {
                ui.choosing = false;
                let path = match result {
                    Ok(Some(path)) => path,
                    other => {
                        ui.error = other.err();
                        return Task::none();
                    }
                };
                if let Err(err) = add(sources, kind, path) {
                    ui.error = Some(tr(err).into());
                    return Task::none();
                }
            }
            Event::Done(r) => {
                ui.error = r.err();
                return Task::none();
            }
            _ => return Task::none(),
        }
        let mut work = Task::none();
        if rebuild && self.smoke.is_none() {
            if let Some(old) = self.index.take() {
                old.stop();
            }
            self.index = s.file_search.then(|| new_index(s));
            if !s.file_search || !s.search_sources.cache {
                work = blocking(
                    || {
                        FileIndex::clear_cache(&cache_path())
                            .map_err(|_| tr("无法清除索引缓存").into())
                    },
                    |r| emit(Event::Done(r)),
                );
            }
        }
        self.persist();
        Task::batch([work, self.refresh()])
    }
}

fn folders(s: &mut rtools_store::SearchSources, kind: Kind) -> &mut Vec<PathBuf> {
    match kind {
        Kind::Include => &mut s.folders,
        Kind::Exclude => &mut s.excluded,
    }
}

fn add(s: &mut rtools_store::SearchSources, kind: Kind, path: PathBuf) -> Result<(), &'static str> {
    if s.folders.iter().chain(&s.excluded).any(|p| {
        p == &path
            || cfg!(windows)
                && p.to_string_lossy().to_lowercase() == path.to_string_lossy().to_lowercase()
    }) {
        return Err("此目录已添加或排除");
    }
    let list = folders(s, kind);
    if list.len() >= MAX_FOLDERS {
        return Err("每组最多添加 16 个目录");
    }
    list.push(path);
    Ok(())
}

#[cfg(test)]
mod tests {
    use super::*;
    #[test]
    fn directories_are_bounded_and_cannot_be_in_both_lists() {
        let mut sources = rtools_store::SearchSources::default();
        for n in 0..MAX_FOLDERS {
            add(&mut sources, Kind::Include, format!("folder{n}").into()).unwrap();
        }
        assert!(add(&mut sources, Kind::Include, "overflow".into()).is_err());
        assert!(add(&mut sources, Kind::Exclude, "folder0".into()).is_err());
        assert!(add(&mut sources, Kind::Exclude, "unused".into()).is_ok());
    }
}
