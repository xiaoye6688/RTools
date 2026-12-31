//! Opt-in candidate sources. No disk crawler, bundled daemon or PATH lookup.
#[cfg(any(target_os = "macos", test))]
mod macos;
#[cfg(windows)]
mod windows;

use crate::files::{Entry, Folder, ranked, scope, seconds};
use crate::filter::Filter;
use std::{path::PathBuf, time::SystemTime};

/// Query the local Everything IPC endpoint without starting or installing it.
pub fn everything_running() -> bool {
    #[cfg(windows)]
    return windows::everything_running();
    #[cfg(not(windows))]
    false
}

/// Independent providers. If both are on, Windows Search backs up unavailable Everything.
#[derive(Debug, Clone, Copy, Default)]
pub struct External {
    pub everything: bool,
    pub system: bool,
}

impl External {
    pub fn enabled(self) -> bool {
        (cfg!(windows) && self.everything)
            || (cfg!(any(windows, target_os = "macos")) && self.system)
    }

    /// Query a local provider on a worker thread. Timeouts, unsupported expressions
    /// and unavailable services return no candidates. Never forward pasted documents.
    pub fn search(self, query: &str, omitted: &[PathBuf], limit: usize) -> Vec<PathBuf> {
        if limit == 0 || !self.enabled() {
            return vec![];
        }
        let Some((filter, term)) = request(query) else {
            return vec![];
        };
        let cap = limit.saturating_mul(3).min(180);
        let candidates = self.lookup(&term, cap).unwrap_or_default();
        results(candidates, &filter, omitted, limit, &[])
    }

    #[cfg(windows)]
    fn lookup(self, term: &str, cap: usize) -> Option<Vec<PathBuf>> {
        if self.everything
            && let Some(paths) = windows::everything(term, cap)
        {
            return Some(paths);
        }
        if self.system {
            windows::system(term, cap)
        } else {
            None
        }
    }

    #[cfg(target_os = "macos")]
    fn lookup(self, term: &str, cap: usize) -> Option<Vec<PathBuf>> {
        macos::system(term, cap)
    }

    #[cfg(not(any(windows, target_os = "macos")))]
    fn lookup(self, _: &str, _: usize) -> Option<Vec<PathBuf>> {
        None
    }
}

fn request(query: &str) -> Option<(Filter, String)> {
    if query.len() > 192
        || query.chars().any(char::is_control)
        || query.contains(['@', '/', '\\', '=', '?'])
        || query.split_whitespace().count() > 5
    {
        return None;
    }
    let filter = Filter::parse(query, seconds(SystemTime::now()))?;
    let term = filter.candidate()?.to_owned();
    Some((filter, term))
}

fn results(
    mut paths: Vec<PathBuf>,
    filter: &Filter,
    omitted: &[PathBuf],
    limit: usize,
    roots: &[PathBuf],
) -> Vec<PathBuf> {
    let mut drives = scope::Drives::default();
    paths.sort_unstable();
    paths.dedup();
    let ignored = scope::Exclusions::new(omitted);
    let entries = paths
        .into_iter()
        .filter(|p| !ignored.contains(p))
        .filter_map(|path| {
            let meta = scope::current_item(&path, roots, &mut drives)?;
            Some(Entry::new(
                &Folder::new(path.parent()?),
                path.file_name()?,
                meta.is_dir(),
                meta.len(),
                meta.modified().map(seconds).unwrap_or_default(),
            ))
        })
        .collect::<Vec<_>>();
    ranked(entries.iter(), filter, limit)
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn passes_one_literal_not_a_search_expression() {
        for bad in [
            "!private",
            "ext:pdf | ext:jpg",
            "a",
            "https://example.org",
            "file: path:secret",
            "text\ntext",
            "name@example.org",
            "a b c d e f",
        ] {
            assert!(request(bad).is_none(), "{bad}");
        }
        for (q, word) in [
            ("file: 年度报告 -草稿 ext:pdf", "年度报告"),
            ("ext:pdf", "pdf"),
            ("dir: 项目", "项目"),
            ("^plan.txt$", "plan.txt"),
        ] {
            assert_eq!(request(q).unwrap().1, word);
        }
    }

    #[test]
    fn candidates_are_filtered_ranked_and_deduplicated() {
        let dir = tempfile::tempdir_in(std::env::temp_dir().canonicalize().unwrap()).unwrap();
        #[cfg(windows)]
        let root = PathBuf::from(dir.path().to_str().unwrap().trim_start_matches(r"\\?\"));
        #[cfg(not(windows))]
        let root = dir.path().to_owned();
        let p = root.join("report.pdf");
        let draft = root.join("report draft.pdf");
        let sub = root.join("sub");
        std::fs::create_dir(&sub).unwrap();
        let other = sub.join("report-copy.pdf");
        for item in [&p, &draft, &other] {
            std::fs::write(item, []).unwrap();
        }
        let paths = vec![
            draft,
            p.clone(),
            p.clone(),
            other,
            root.join("report missing.pdf"),
        ];
        let (filter, _) = request("report -draft ext:pdf").unwrap();
        assert_eq!(results(paths, &filter, &[sub], 4, &[root]), vec![p]);
    }
}
