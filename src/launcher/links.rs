//! User-directed web and local-path actions. Generating results is always offline.
use rtools_i18n::{tr, trf};
use rtools_store::Item;
use std::path::PathBuf;
use url::Url;

pub const PREFIX: &str = "link:";

fn parse(value: &str) -> Option<Url> {
    if value.len() > 4096 || value.contains(['\\', '\0']) || value.chars().any(char::is_whitespace)
    {
        return None;
    }
    let url = Url::parse(value).ok()?;
    (matches!(url.scheme(), "https" | "http")
        && url.has_host()
        && url.username().is_empty()
        && url.password().is_none())
    .then_some(url)
}
pub fn link(input: &str) -> Option<Item> {
    if input.len() > 2048 {
        return None;
    }
    for (prefix, engine, base, query) in [
        ("?", tr("必应"), "https://www.bing.com/search", "q"),
        ("？", tr("必应"), "https://www.bing.com/search", "q"),
        ("bd ", tr("百度"), "https://www.baidu.com/s", "wd"),
        ("g ", "Google", "https://www.google.com/search", "q"),
        ("gh ", "GitHub", "https://github.com/search", "q"),
    ] {
        if let Some(text) = input
            .strip_prefix(prefix)
            .map(str::trim)
            .filter(|s| !s.is_empty())
        {
            let mut url = Url::parse(base).ok()?;
            url.query_pairs_mut().append_pair(query, text);
            if url.as_str().len() > 4096 {
                return None;
            }
            return Some(Item {
                name: trf!("用{}搜索「{}」", engine, text),
                target: format!("{PREFIX}{url}"),
            });
        }
    }
    let url = if input.starts_with("www.") {
        parse(&format!("https://{input}"))?
    } else if input.to_ascii_lowercase().starts_with("http://")
        || input.to_ascii_lowercase().starts_with("https://")
    {
        parse(input)?
    } else {
        return None;
    };
    Some(Item {
        name: url.as_str().into(),
        target: format!("{PREFIX}{url}"),
    })
}

pub fn open(link: &str) -> Result<(), String> {
    let url = parse(link).ok_or(tr("不支持该网址"))?;
    webbrowser::open(url.as_str()).map_err(|err| err.to_string())
}

// Do not probe the filesystem synchronously in response to every keystroke.
pub fn local(input: &str) -> Option<Item> {
    if input.len() > 4096 || input.contains(['\0', '\n', '\r']) {
        return None;
    }
    let path = PathBuf::from(input.trim_matches('"'));
    if !path.is_absolute() {
        return None;
    }
    #[cfg(windows)]
    if !matches!(path.components().next(),Some(std::path::Component::Prefix(p)) if matches!(p.kind(),std::path::Prefix::Disk(_)))
    {
        return None;
    }
    super::library::file_item(path)
}

#[cfg(test)]
mod tests {
    use super::*;
    #[test]
    fn only_unambiguous_web_links() {
        for input in [
            "file:///tmp/program",
            "javascript:open()",
            "data:,abc",
            "shell:startup",
            "https://test:secret@example.org",
            "http://test.org\nfoo",
            "http:\\bad",
        ] {
            assert!(link(input).is_none(), "{input}");
        }
        assert_eq!(
            link("www.example.org").unwrap().target,
            "link:https://www.example.org/"
        );
    }
    #[test]
    fn search_is_explicit_and_encoded() {
        assert!(link("Rust & iced").is_none());
        assert_eq!(
            link("gh Rust & iced").unwrap().target,
            "link:https://github.com/search?q=Rust+%26+iced"
        );
    }
}
