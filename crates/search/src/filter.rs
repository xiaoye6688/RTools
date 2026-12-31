use crate::files::Entry;
use crate::matcher::{Word, normalise};

/// Space-separated clauses are ANDed. An unquoted pipe starts a new OR branch.
pub(super) struct Filter(Vec<Vec<Clause>>);

struct Clause {
    negative: bool,
    test: Test,
}

enum Test {
    Directory(bool),
    Extensions(Vec<String>),
    Path(String),
    Size(u64, u64),
    ModifiedSince(u64),
    Exact(String),
    Prefix(String),
    Suffix(String),
    Literal(String),
    Pattern(String),
    Smart(Word),
}

impl Filter {
    pub fn parse(raw: &str, now: u64) -> Option<Self> {
        // Do not treat pasted documents as expensive file-system queries.
        if raw.trim().is_empty() || raw.len() > 1024 {
            return None;
        }
        let mut quoted = false;
        let mut token = String::new();
        let mut branch = Vec::new();
        let mut branches = Vec::new();
        for ch in normalise(raw).chars().chain(['|']) {
            if ch == '"' {
                quoted = !quoted;
            } else if !quoted && (ch == '|' || ch.is_whitespace()) {
                if !token.is_empty() {
                    let negative = token.len() > 1 && token.starts_with(['-', '!']);
                    let term = if negative { &token[1..] } else { &token };
                    let test = Test::parse(term, now)?;
                    branch.push(Clause { negative, test });
                    token.clear();
                }
                if ch == '|' && !branch.is_empty() {
                    branches.push(std::mem::take(&mut branch));
                }
            } else {
                token.push(ch);
            }
        }
        if quoted || branches.is_empty() {
            return None;
        }
        Some(Self(branches))
    }

    // Build one literal candidate lookup; evaluate the complete expression locally.
    pub fn candidate(&self) -> Option<&str> {
        let [branch] = self.0.as_slice() else {
            return None;
        };
        branch
            .iter()
            .filter(|c| !c.negative)
            .filter_map(|c| match &c.test {
                Test::Smart(word) => Some(word.text.as_str()),
                Test::Exact(s) | Test::Literal(s) | Test::Prefix(s) | Test::Suffix(s) => {
                    Some(s.as_str())
                }
                Test::Extensions(exts) if exts.len() == 1 => Some(exts[0].as_str()),
                _ => None,
            })
            .filter(|s| {
                s.len() >= 2
                    && s.len() <= 96
                    && s.chars()
                        .all(|c| c.is_alphanumeric() || " -_().".contains(c))
                    && s.chars().any(char::is_alphanumeric)
            })
            .max_by_key(|s| s.len())
    }

    pub fn score(&self, entry: &Entry) -> Option<i64> {
        self.0
            .iter()
            .filter_map(|branch| {
                let mut total = 0;
                for clause in branch {
                    let hit = clause.test.score(entry);
                    if hit.is_some() == clause.negative {
                        return None;
                    }
                    total += hit.unwrap_or(0);
                }
                Some(total)
            })
            .max()
    }
}

impl Test {
    fn parse(term: &str, now: u64) -> Option<Self> {
        let filter = match term {
            "file:" | "type:file" => Self::Directory(false),
            "dir:" | "folder:" | "type:folder" | "type:dir" => Self::Directory(true),
            _ if term.starts_with("ext:") => {
                let list: Vec<_> = term[4..]
                    .split([',', ';'])
                    .map(|part| part.trim().trim_start_matches('.'))
                    .filter(|part| !part.is_empty())
                    .map(str::to_string)
                    .collect();
                if list.is_empty() {
                    return None;
                }
                Self::Extensions(list)
            }
            _ if term.starts_with("path:") || term.starts_with("in:") => {
                let (_, value) = term.split_once(':')?;
                if value.is_empty() {
                    return None;
                }
                Self::Path(value.to_string())
            }
            _ if term.starts_with("size:") => {
                let (min, max) = size_bounds(&term[5..])?;
                Self::Size(min, max)
            }
            _ if term.starts_with("dm:") || term.starts_with("modified:") => {
                let (_, age) = term.split_once(':')?;
                let unit = match age.chars().last()? {
                    'h' => 3600,
                    'd' => 86400,
                    'w' => 604800,
                    _ => return None,
                };
                let amount = age[..age.len() - 1].parse::<u64>().ok()?;
                Self::ModifiedSince(now.saturating_sub(amount.checked_mul(unit)?))
            }
            _ if term.starts_with('^') && term.ends_with('$') && term.len() > 2 => {
                Self::Exact(term[1..term.len() - 1].to_owned())
            }
            _ if term.starts_with('^') && term.len() > 1 => Self::Prefix(term[1..].to_owned()),
            _ if term.starts_with('\'') && term.len() > 1 => Self::Literal(term[1..].to_owned()),
            _ if term.ends_with('$') && term.len() > 1 => {
                Self::Suffix(term[..term.len() - 1].to_owned())
            }
            _ if term.contains(['*', '?']) => Self::Pattern(term.to_owned()),
            _ if term.contains('/') => Self::Path(term.to_owned()),
            _ if term.contains(' ') => Self::Literal(term.to_owned()),
            _ => Self::Smart(Word::new(term)),
        };
        Some(filter)
    }

    fn score(&self, entry: &Entry) -> Option<i64> {
        let name = entry.name.lower();
        let extension = || name.rsplit_once('.').map(|(_, ext)| ext);
        match self {
            Self::Directory(dir) => (*dir == entry.directory).then_some(0),
            Self::Extensions(exts) => {
                if entry.directory {
                    return None;
                }
                let ext = extension()?;
                exts.iter().any(|v| v == ext).then_some(0)
            }
            Self::Path(fragment) => {
                if entry.folder.lower.contains(fragment) || name.contains(fragment) {
                    return Some(40);
                }
                let (dir, file) = fragment.rsplit_once('/')?;
                (entry.folder.lower.ends_with(dir) && name.starts_with(file)).then_some(70)
            }
            Self::Size(min, max) => {
                (!entry.directory && (*min..=*max).contains(&entry.size)).then_some(0)
            }
            Self::ModifiedSince(time) => (entry.modified >= *time).then_some(0),
            Self::Exact(text) => (name == text).then_some(1600),
            Self::Prefix(text) => name.starts_with(text).then_some(1250),
            Self::Suffix(text) => name.ends_with(text).then_some(1000),
            Self::Literal(text) => name.contains(text).then_some(1000),
            Self::Pattern(glob) => {
                if glob.contains('/') {
                    wildcard(glob, &format!("{}/{name}", entry.folder.lower)).then_some(600)
                } else {
                    wildcard(glob, name).then_some(800)
                }
            }
            Self::Smart(word) => {
                if !entry.directory && extension() == Some(word.text.as_str()) {
                    return Some(980);
                }
                entry.name.matches(word).or_else(|| {
                    (word.text.len() >= 3 && entry.folder.lower.contains(&word.text)).then_some(60)
                })
            }
        }
    }
}

// Iterative glob matcher. '?' consumes one Unicode scalar, not one UTF-8 byte.
fn wildcard(mut pattern: &str, mut text: &str) -> bool {
    let mut last_star = None;
    while let Some(ch) = text.chars().next() {
        match pattern.chars().next() {
            Some('*') => {
                pattern = &pattern[1..];
                last_star = Some((pattern, text));
            }
            Some(p) if p == '?' || p == ch => {
                pattern = &pattern[p.len_utf8()..];
                text = &text[ch.len_utf8()..];
            }
            _ => {
                let Some((tail, remaining)) = last_star else {
                    return false;
                };
                let Some(skip) = remaining.chars().next() else {
                    return false;
                };
                pattern = tail;
                text = &remaining[skip.len_utf8()..];
                last_star = Some((tail, text));
            }
        }
    }
    pattern.trim_matches('*').is_empty()
}

fn bytes(s: &str) -> Option<u64> {
    let digits = s
        .find(|ch: char| !ch.is_ascii_digit() && ch != '.')
        .unwrap_or(s.len());
    let (number, suffix) = s.split_at(digits);
    let multiplier = match suffix {
        "b" | "" => 1u64,
        "k" | "kb" | "kib" => 1 << 10,
        "m" | "mb" | "mib" => 1 << 20,
        "g" | "gb" | "gib" => 1 << 30,
        "t" | "tb" | "tib" => 1 << 40,
        _ => return None,
    };
    let result = number.parse::<f64>().ok()? * multiplier as f64;
    (result.is_finite() && result < u64::MAX as f64).then_some(result as u64)
}

fn size_bounds(s: &str) -> Option<(u64, u64)> {
    let range = if let Some((a, b)) = s.split_once("..") {
        (bytes(a)?, bytes(b)?)
    } else if let Some(value) = s.strip_prefix(">=") {
        (bytes(value)?, u64::MAX)
    } else if let Some(value) = s.strip_prefix("<=") {
        (0, bytes(value)?)
    } else if let Some(value) = s.strip_prefix('>') {
        (bytes(value)?.checked_add(1)?, u64::MAX)
    } else if let Some(value) = s.strip_prefix('<') {
        (0, bytes(value)?.checked_sub(1)?)
    } else {
        let value = bytes(s.strip_prefix('=').unwrap_or(s))?;
        (value, value)
    };
    (range.0 <= range.1).then_some(range)
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn patterns_keep_utf8_boundaries() {
        assert!(wildcard("*.?xt", "文档.txt"));
        assert!(wildcard("??.txt", "文档.txt"));
        assert!(!wildcard("?.txt", "文档.txt"));
        assert!(wildcard("a*ab*bc", "aaaabcbbc"));
        assert!(!wildcard("a*b", "aaaaaca"));
        assert!(wildcard("***", ""));
    }

    #[test]
    fn ranges_reject_invalid_or_ambiguous_inputs() {
        assert_eq!(size_bounds(">2k"), Some((2049, u64::MAX)));
        assert_eq!(size_bounds("0.5mb..1mb"), Some((524_288, 1_048_576)));
        assert_eq!(size_bounds("<0"), None);
        assert_eq!(size_bounds("3g..1g"), None);
        assert_eq!(size_bounds("1🚫"), None);
        for input in [
            "",
            "  ",
            "\"unfinished",
            "ext:",
            "size:..",
            "dm:月",
            "path:",
        ] {
            assert!(Filter::parse(input, 0).is_none());
        }
    }
}
