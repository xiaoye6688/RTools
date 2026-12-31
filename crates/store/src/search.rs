//! 搜索范围仅保存在本机，不进入 WebDAV 或可移植设置文件。
use serde::{Deserialize, Serialize};
use std::path::PathBuf;

#[derive(Clone, Debug, Default, PartialEq, Eq, Serialize, Deserialize)]
#[serde(default)]
pub struct SearchSources {
    pub system: bool,
    pub everything: bool,
    pub cache: bool,
    pub folders: Vec<PathBuf>,
    pub excluded: Vec<PathBuf>,
}

impl super::Settings {
    /// 本地文件索引与外部索引可以单独启用。
    pub fn searches_files(&self) -> bool {
        self.file_search
            || (cfg!(windows) && self.search_sources.everything)
            || (cfg!(any(windows, target_os = "macos")) && self.search_sources.system)
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    #[test]
    fn old_config_does_not_enable_new_providers_or_disk_cache() {
        let mut s: super::super::Settings =
            serde_json::from_str(r#"{"file_search":false}"#).unwrap();
        assert_eq!(s.search_sources, SearchSources::default());
        assert!(!s.searches_files());
        s.search_sources.everything = true;
        assert_eq!(s.searches_files(), cfg!(windows));
        s.search_sources.system = true;
        assert_eq!(s.searches_files(), cfg!(any(windows, target_os = "macos")));
    }
}
