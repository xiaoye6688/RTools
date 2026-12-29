//! 只识别 {} 和 {数字}。URL 模板和 JSON 示例里的其余花括号保留为字面量。
use std::fmt::{Display, Write};

fn slots(text: &str) -> impl Iterator<Item = (usize, usize, usize)> + '_ {
    let mut next = 0;
    text.match_indices('{').filter_map(move |(start, _)| {
        let tail = &text[start + 1..];
        let digits = tail.bytes().take_while(u8::is_ascii_digit).count();
        if tail.as_bytes().get(digits) != Some(&b'}') {
            return None;
        }
        let index = if digits == 0 {
            let index = next;
            next += 1;
            index
        } else {
            tail[..digits].parse().ok()?
        };
        Some((start, start + digits + 2, index))
    })
}

pub(super) fn compatible(source: &str, translated: &str) -> bool {
    let indices = |s: &str| {
        let mut list: Vec<_> = slots(s).map(|(_, _, i)| i).collect();
        list.sort_unstable();
        list
    };
    indices(source) == indices(translated)
}

pub(super) fn render(template: &str, args: &[&dyn Display]) -> String {
    let mut result = String::with_capacity(template.len());
    let mut offset = 0;
    for (start, end, index) in slots(template) {
        if let Some(value) = args.get(index) {
            result.push_str(&template[offset..start]);
            write!(&mut result, "{value}").expect("format into a String");
            offset = end;
        }
    }
    result.push_str(&template[offset..]);
    result
}
