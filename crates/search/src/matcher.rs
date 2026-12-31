use pinyin::ToPinyin;

/// A display name and optional translated names or aliases, normalised once at discovery time.
#[derive(Clone, Debug)]
pub struct SearchKey {
    name: TextKey,
    keywords: Option<TextKey>,
    alternate_name: bool,
}

impl SearchKey {
    pub fn new(name: &str, keywords: &str) -> Self {
        Self {
            name: TextKey::new(name.trim()),
            keywords: (!keywords.trim().is_empty()).then(|| TextKey::new(keywords.trim())),
            alternate_name: false,
        }
    }

    /// 应用的本地化标题和原文件名都是名称。普通工具关键词仍然降低权重。
    pub fn with_alternate_name(name: &str, alternate: &str) -> Self {
        Self {
            alternate_name: true,
            ..Self::new(name, alternate)
        }
    }
}

/// All words must match. They may appear in different fields and in any order.
#[derive(Clone, Debug)]
pub struct SearchQuery {
    words: Vec<Word>,
}

impl SearchQuery {
    pub fn new(query: &str) -> Self {
        Self {
            words: query.split_whitespace().map(Word::new).collect(),
        }
    }

    pub fn score(&self, key: &SearchKey) -> Option<i64> {
        if self.words.is_empty() {
            return Some(0);
        }
        let mut total = 0;
        for word in &self.words {
            let direct = key.name.matches(word);
            let alias = key.keywords.as_ref().and_then(|k| k.matches(word));
            let weighted = alias.map(|n| if key.alternate_name { n } else { n * 3 / 4 });
            total += direct.max(weighted)?;
        }
        Some(total / self.words.len() as i64)
    }
}

/// Convenience API for one-off lookups. Larger lists should reuse [SearchKey].
pub fn score(query: &str, name: &str, keywords: &str) -> Option<i64> {
    SearchQuery::new(query).score(&SearchKey::new(name, keywords))
}

/// Bounded tie-breaker for non-empty application queries. The latest use halves its
/// bonus after four hours; accumulated uses decay with a thirty-day half-life.
/// Keep empty-query recents and manually reordered pins in their own display order.
pub fn usage_bonus(count: u64, elapsed_secs: u64, pinned: bool) -> i64 {
    let pin = if pinned { 72 } else { 0 };
    if count == 0 {
        return pin;
    }
    let hours = elapsed_secs as f64 / 3600.0;
    let recency = 120.0 / (1.0 + hours / 4.0);
    let hits = count as f64 * 0.5f64.powf(hours / 720.0);
    let frequency = (25.0 * hits.ln_1p()).min(100.0);
    pin + (recency + frequency).round().min(180.0) as i64
}

/// Windows paths and pasted full-width characters should match keyboard input.
pub(super) fn normalise(s: &str) -> String {
    if s.is_ascii() && !s.contains('\\') {
        return s.to_ascii_lowercase();
    }
    s.chars()
        .map(|ch| match ch {
            '\u{ff01}'..='\u{ff5e}' => char::from((ch as u32 - 0xfee0) as u8),
            '\u{3000}' => ' ',
            other => other,
        })
        .map(|ch| if ch == '\\' { '/' } else { ch })
        .flat_map(char::to_lowercase)
        .collect()
}

#[derive(Clone, Debug)]
pub(super) struct Word {
    pub text: String,
    mask: u64,
}

impl Word {
    pub fn new(s: &str) -> Self {
        let text = normalise(s);
        let mask = letter_mask(&text);
        Self { text, mask }
    }
}

// Cheap necessary condition for a match. Collisions only trigger a normal comparison.
fn letter_mask(s: &str) -> u64 {
    s.bytes().fold(0, |bits, b| bits | 1u64 << (b % 64))
}

#[derive(Clone, Debug)]
pub(super) struct TextKey {
    // All three strings share one allocation. Offsets are UTF-8 boundaries.
    data: Box<str>,
    joined_at: usize,
    initials_at: usize,
    mask: u64,
}

impl TextKey {
    pub fn new(name: &str) -> Self {
        let lower = normalise(name);
        let mut joined = String::with_capacity(lower.len());
        let mut initial = String::new();
        let mut previous = None::<char>;
        let mut chars = name.chars().peekable();
        while let Some(ch) = chars.next() {
            if !ch.is_ascii()
                && let Some(syllable) = ch.to_pinyin()
            {
                let sound =
                    contextual_reading(previous, ch, chars.peek().copied(), syllable.plain());
                joined.push_str(sound);
                if let Some(first) = sound.chars().next() {
                    initial.push(first);
                }
            } else if ch.is_alphanumeric() {
                let word_start = previous.is_none_or(|p| {
                    !p.is_ascii_alphanumeric()
                        || (p.is_ascii_lowercase() && ch.is_ascii_uppercase())
                        || (p.is_ascii_uppercase() && ch.is_ascii_uppercase())
                        || p.is_ascii_digit() != ch.is_ascii_digit()
                });
                if word_start {
                    initial.extend(ch.to_lowercase());
                }
                joined.extend(ch.to_lowercase());
            }
            previous = Some(ch);
        }
        if joined == lower {
            joined.clear();
        }
        if initial.len() < 2 || initial == lower || initial == joined {
            initial.clear();
        }
        let mask = letter_mask(&lower) | letter_mask(&joined) | letter_mask(&initial);
        let joined_at = lower.len();
        let initials_at = joined_at + joined.len();
        let mut data = lower;
        data.push_str(&joined);
        data.push_str(&initial);
        Self {
            data: data.into_boxed_str(),
            joined_at,
            initials_at,
            mask,
        }
    }

    pub fn lower(&self) -> &str {
        &self.data[..self.joined_at]
    }

    pub fn bytes(&self) -> usize {
        self.data.len()
    }

    pub fn matches(&self, word: &Word) -> Option<i64> {
        if self.mask & word.mask != word.mask {
            return None;
        }
        let q = word.text.as_str();
        let s = self.lower();
        if q == s {
            return Some(1600);
        }
        if let Some(rest) = s.strip_prefix(q) {
            return Some(if rest.starts_with('.') { 1440 } else { 1240 } - length_penalty(rest));
        }
        let mut best = s.find(q).map(|at| {
            let boundary = s[..at]
                .chars()
                .next_back()
                .is_some_and(|ch| !ch.is_alphanumeric());
            (if boundary { 1050 } else { 890 }) - length_penalty(s)
        });
        if q.is_ascii() {
            let joined = &self.data[self.joined_at..self.initials_at];
            let initial = &self.data[self.initials_at..];
            if joined == q {
                return Some(1330);
            }
            if initial == q {
                return Some(1160);
            }
            if joined.starts_with(q) || initial.starts_with(q) {
                best = best.max(Some(1020 - length_penalty(s)));
            } else if q.len() > 1 && (initial.contains(q) || joined.contains(q)) {
                best = best.max(Some(775 - length_penalty(s)));
            }
        }
        best.or_else(|| subsequence(q, s))
    }
}

fn length_penalty(s: &str) -> i64 {
    s.len().min(120) as i64
}

// A few common launcher terms where character-by-character pinyin is ambiguous.
fn contextual_reading(
    prev: Option<char>,
    ch: char,
    next: Option<char>,
    plain: &'static str,
) -> &'static str {
    match (prev, ch, next) {
        (_, '重', Some('启' | '庆' | '置' | '复' | '新' | '命' | '装' | '试')) => "chong",
        (Some('音' | '声'), '乐', _) => "yue",
        (Some('银'), '行', _) => "hang",
        (Some('运' | '执' | '令'), '行', _) => "xing",
        (_, '长', Some('度' | '沙' | '城' | '按' | '期')) => "chang",
        (_, '调', Some('整' | '色' | '节' | '试')) => "tiao",
        (_, '调', Some('用' | '度')) => "diao",
        _ => plain,
    }
}

/// An ordered subsequence with a distance penalty. Reject long, accidental matches
/// instead of producing noise for short application names.
fn subsequence(needle: &str, haystack: &str) -> Option<i64> {
    if needle.len() < 2 || haystack.len() < needle.len() {
        return None;
    }
    let mut rest = haystack;
    let mut gaps = 0;
    let mut count = 0;
    for c in needle.chars() {
        let at = rest.find(c)?;
        if count > 0 {
            gaps += rest[..at].chars().count();
        }
        rest = &rest[at + c.len_utf8()..];
        count += 1;
    }
    if count < 2 || gaps > count * 4 {
        return None;
    }
    Some(550 - (gaps * 12).min(220) as i64 - length_penalty(haystack))
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn direct_alias_full_pinyin_and_initials() {
        for (q, name) in [
            ("微信", "微信"),
            ("wx", "微信"),
            ("weixin", "微信"),
            ("wx", "企业微信"),
            ("chongqi", "重启"),
            ("音乐", "网易云音乐"),
            ("wyyy", "网易云音乐"),
            ("qqyy", "QQ音乐"),
            ("yinhang", "银行"),
            ("jsq", "计算器"),
            ("vsc", "Visual Studio Code"),
            ("vscode", "Visual Studio Code"),
            ("c++", "C++"),
            ("ＪＳＯＮ", "JSON 格式化"),
            ("fc", "FileCompare"),
        ] {
            assert!(score(q, name, "").is_some(), "{q} -> {name}");
        }
        assert!(score("code 编辑", "Visual Studio Code", "代码编辑器").is_some());
        assert!(score("code pdf", "Visual Studio Code", "代码编辑器").is_none());
        assert!(score("c#", "C++", "").is_none());
        assert_eq!(score("", "", ""), Some(0));
    }

    #[test]
    fn localized_app_preserves_original_name_priority() {
        let app = SearchKey::with_alternate_name("微信", "WeChat");
        for word in ["we", "wechat"] {
            let query = SearchQuery::new(word);
            assert_eq!(query.score(&app), score(word, "WeChat", ""));
            assert!(query.score(&app) > score(word, "工具", "WeChat"));
        }
        assert!(SearchQuery::new("微信 chat").score(&app).is_some());
    }

    #[test]
    fn exact_beats_usage_and_fuzzy_does_not_overmatch() {
        let direct = score("wechat", "WeChat", "").unwrap();
        let prefix = score("wechat", "WeChat Desktop", "").unwrap();
        let fuzzy = score("wcat", "WeChat", "").unwrap();
        assert!(direct > prefix + usage_bonus(5_000, 0, true));
        assert!(prefix > fuzzy);
        assert_eq!(
            score("abcd", "a very long paragraph beginning with c and d", ""),
            None
        );
        assert!(usage_bonus(1, 0, false) > usage_bonus(1, 4 * 3600, false));
        assert!(usage_bonus(1, 0, true) > usage_bonus(1, 0, false));
    }
}
