//! 只有用户打开存储页才遍历数据目录。只读元数据，不跟随目录链接。
use std::{
    collections::{BTreeMap, BTreeSet},
    fs, io,
    path::{Path, PathBuf},
    sync::atomic::{AtomicBool, Ordering},
};

#[derive(Clone, Copy, Debug, Eq, Ord, PartialEq, PartialOrd)]
pub(in crate::launcher) enum Group {
    Settings,
    Plugins,
    Wasm,
    PluginData,
    Media,
    Clipboard,
    Cache,
    Other,
}

impl Group {
    pub(super) const ALL: [Self; 8] = [
        Self::Settings,
        Self::Plugins,
        Self::Wasm,
        Self::PluginData,
        Self::Media,
        Self::Clipboard,
        Self::Cache,
        Self::Other,
    ];

    pub(super) fn folder(self) -> Option<&'static str> {
        Some(match self {
            Self::Plugins => "plugins",
            Self::Wasm => "wasm-plugins",
            Self::PluginData => "plugin-data",
            Self::Media => "media-tools",
            Self::Clipboard => "clipboard",
            _ => return None,
        })
    }

    pub(super) fn files(self) -> &'static [&'static str] {
        match self {
            Self::Settings => &[
                "state.json",
                "state.previous.json",
                "snippets.json",
                "calendar.json",
                "webdav-account.json",
                "webdav-previous.json",
            ],
            Self::Cache => &["files-v1.cache", "github-release.json"],
            _ => &[],
        }
    }

    fn classify(path: &Path, directory: bool, known_files: &mut BTreeSet<&'static str>) -> Self {
        let name = path
            .file_name()
            .and_then(|n| n.to_str())
            .unwrap_or_default();
        if directory {
            return Self::ALL
                .into_iter()
                .find(|g| g.folder() == Some(name))
                .unwrap_or(Self::Other);
        }
        // 只记录已知的顶层文件名，不保存用户文件清单或插件目录内容。
        for group in Self::ALL {
            if let Some(&file) = group.files().iter().find(|&&file| file == name) {
                known_files.insert(file);
                return group;
            }
        }
        Self::Other
    }
}

#[derive(Default)]
pub(in crate::launcher) struct Report {
    pub(super) root: PathBuf,
    pub(super) sizes: BTreeMap<Group, u64>,
    pub(super) known_files: BTreeSet<&'static str>,
    pub(super) partial: bool,
}

impl Report {
    pub(super) fn total(&self) -> u64 {
        self.sizes.values().copied().fold(0, u64::saturating_add)
    }

    pub(super) fn detail(&self, group: Group) -> String {
        if let Some(folder) = group.folder() {
            return folder.into();
        }
        group
            .files()
            .iter()
            .copied()
            .filter(|name| self.known_files.contains(name))
            .collect::<Vec<_>>()
            .join(" · ")
    }
}

pub(super) fn link(meta: &fs::Metadata) -> bool {
    #[cfg(windows)]
    {
        use std::os::windows::fs::MetadataExt;
        // FILE_ATTRIBUTE_REPARSE_POINT 也包括目录联接和云端占位文件。
        if meta.file_attributes() & 0x400 != 0 {
            return true;
        }
    }
    meta.is_symlink()
}

pub(super) fn scan(root: PathBuf, cancel: &AtomicBool) -> Result<Report, String> {
    let mut report = Report {
        root: root.clone(),
        ..Report::default()
    };
    match fs::symlink_metadata(&root) {
        Err(e) if e.kind() == io::ErrorKind::NotFound => return Ok(report),
        Ok(meta) if link(&meta) => {
            report.partial = true;
            return Ok(report);
        }
        Ok(meta) if meta.is_dir() => {}
        _ => return Err(rtools_i18n::tr("文件位置不可用").into()),
    }
    let mut scan = Scan {
        remaining: 100_000,
        cancel,
        report: &mut report,
    };
    scan.visit(&root, None, 0);
    Ok(report)
}

struct Scan<'a> {
    remaining: usize,
    cancel: &'a AtomicBool,
    report: &'a mut Report,
}

impl Scan<'_> {
    fn visit(&mut self, path: &Path, group: Option<Group>, depth: usize) {
        // 限制打开的目录句柄数及总工作量。只保留各类的小计。
        if depth > 32 {
            self.report.partial = true;
            return;
        }
        let Ok(entries) = fs::read_dir(path) else {
            self.report.partial = true;
            return;
        };
        for entry in entries {
            if self.remaining == 0 || self.cancel.load(Ordering::Relaxed) {
                self.report.partial = true;
                return;
            }
            self.remaining -= 1;
            let Ok((child, meta)) = entry.and_then(|e| Ok((e.path(), e.metadata()?))) else {
                self.report.partial = true;
                continue;
            };
            if link(&meta) || !(meta.is_dir() || meta.is_file()) {
                self.report.partial = true;
                continue;
            }
            let kind = group.unwrap_or_else(|| {
                Group::classify(&child, meta.is_dir(), &mut self.report.known_files)
            });
            let bytes = self.report.sizes.entry(kind).or_default();
            if meta.is_dir() {
                self.visit(&child, Some(kind), depth + 1);
            } else {
                *bytes = bytes.saturating_add(meta.len());
            }
        }
    }
}
