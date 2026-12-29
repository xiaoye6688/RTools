//! Exact decimal conversion for the calculator's Chinese-number modes.
//! Keep fractional digits as text, including significant zeros and the fen place.

use rtools_i18n::tr;

const LOWER: [char; 10] = ['零', '一', '二', '三', '四', '五', '六', '七', '八', '九'];
const UPPER: [char; 10] = ['零', '壹', '贰', '叁', '肆', '伍', '陆', '柒', '捌', '玖'];
const GROUPS: [&str; 4] = ["", "万", "亿", "兆"];
const FORMAT: &str = "请输入有效数字，如 12345.67、三百零五或壹元零伍分";
const LIMIT: &str = "整数和小数部分各自最多支持 16 位";

fn normalize(c: char) -> char {
    if let Some(n) = LOWER
        .iter()
        .position(|&d| d == c)
        .or_else(|| UPPER.iter().position(|&d| d == c))
    {
        return char::from(b'0' + n as u8);
    }
    match c {
        '０'..='９' | '＋' | '－' | '．' | '，' => {
            char::from_u32(c as u32 - 0xfee0).unwrap_or(c)
        }
        '〇' => '0',
        '两' | '兩' | '貳' => '2',
        '參' => '3',
        '陸' => '6',
        '拾' => '十',
        '佰' => '百',
        '仟' => '千',
        '萬' => '万',
        '億' => '亿',
        '點' | '点' => '.',
        '负' | '負' => '-',
        '正' => '整',
        '圆' | '圓' => '元',
        _ => c,
    }
}

// Parse one group up to 9999. A bridging zero distinguishes 三百零五 from 三百五.
fn group(text: &str) -> Result<u64, &'static str> {
    let mut sum = 0;
    let mut place = 10_000;
    let mut digit = None;
    let mut zero = false;
    for c in text.chars() {
        if digit.is_none() && c == '0' {
            zero = true;
            continue;
        }
        if let Some(n) = c.to_digit(10) {
            if digit.is_some() {
                return Err(FORMAT);
            }
            digit = Some(u64::from(n));
            continue;
        }
        let next = match c {
            '十' => 10,
            '百' => 100,
            '千' => 1000,
            _ => return Err(FORMAT),
        };
        if next >= place || (digit.is_none() && (zero || sum > 0)) {
            return Err(FORMAT);
        }
        place = next;
        sum += digit.take().unwrap_or(1) * place;
        zero = false;
    }
    if zero && digit.is_none() {
        return Err(FORMAT);
    }
    let weight = if place == 10_000 || zero {
        1
    } else {
        place / 10
    };
    Ok(sum + digit.unwrap_or(0) * weight)
}

fn integer(text: &str) -> Result<u64, &'static str> {
    let value = if text.bytes().all(|c| c.is_ascii_digit() || c == b',') {
        if text.contains(',') {
            let mut chunks = text.split(',');
            if !(1..=3).contains(&chunks.next().unwrap_or("").len())
                || !chunks.all(|s| s.len() == 3)
            {
                return Err("千位分隔符位置有误");
            }
        }
        text.replace(',', "").parse::<u64>().map_err(|_| LIMIT)?
    } else {
        let mut rest = text;
        let mut sum = 0;
        let mut previous = 1;
        for (name, place) in [
            ('兆', 1_000_000_000_000),
            ('亿', 100_000_000),
            ('万', 10_000),
        ] {
            if let Some((part, tail)) = rest.split_once(name) {
                let n = group(part)?;
                if n == 0 {
                    return Err(FORMAT);
                }
                sum += n * place;
                previous = place;
                rest = tail;
            }
        }
        // A lone final digit after a large unit is colloquial (一万五 = 15000).
        let trailing = if previous > 1 && rest.len() == 1 {
            previous / 10
        } else {
            1
        };
        sum + group(rest)? * trailing
    };
    if value >= 10_000_000_000_000_000 {
        return Err(LIMIT);
    }
    Ok(value)
}

fn chinese_integer(value: u64, upper: bool) -> String {
    if value == 0 {
        return "零".into();
    }
    let digits = if upper { UPPER } else { LOWER };
    let places = if upper {
        ["", "拾", "佰", "仟"]
    } else {
        ["", "十", "百", "千"]
    };
    let mut out = String::new();
    let mut skipped = false;
    for (i, suffix) in GROUPS.iter().enumerate().rev() {
        let group = value / 10_000u64.pow(i as u32) % 10_000;
        if group == 0 {
            skipped = true;
            continue;
        }
        if !out.is_empty() && (skipped || group < 1000) {
            out.push('零');
        }
        skipped = false;
        let mut started = false;
        let mut gap = false;
        for (j, place) in places.iter().enumerate().rev() {
            let n = (group / 10u64.pow(j as u32) % 10) as usize;
            if n == 0 {
                gap = started;
                continue;
            }
            if gap {
                out.push('零');
            }
            if upper || !out.is_empty() || n != 1 || j != 1 {
                out.push(digits[n]);
            }
            out.push_str(place);
            started = true;
            gap = false;
        }
        out.push_str(suffix);
    }
    out
}

fn split_amount(value: &str) -> Result<(u64, String), &'static str> {
    if value.contains(['元', '角', '分', '整']) {
        let (whole, rest) = if let Some((yuan, fraction)) = value.split_once('元') {
            if yuan.is_empty() {
                return Err(FORMAT);
            }
            let whole = integer(yuan)?;
            if matches!(fraction, "" | "整") {
                return Ok((whole, String::new()));
            }
            (whole, fraction)
        } else {
            (0, value)
        };
        let (jiao, tail) = rest.split_once('角').unwrap_or(("0", rest));
        let fen = match tail {
            "" => "0",
            text => {
                let raw = text.strip_suffix('分').ok_or(FORMAT)?;
                if raw.len() == 2 {
                    raw.strip_prefix('0').ok_or(FORMAT)?
                } else {
                    raw
                }
            }
        };
        if ![jiao, fen]
            .iter()
            .all(|s| s.len() == 1 && s.as_bytes()[0].is_ascii_digit())
        {
            return Err(FORMAT);
        }
        return Ok((whole, format!("{jiao}{fen}")));
    }
    let (whole, fraction) = value.split_once('.').unwrap_or((value, ""));
    if (whole.is_empty() && fraction.is_empty()) || !fraction.bytes().all(|b| b.is_ascii_digit()) {
        return Err(FORMAT);
    }
    if fraction.len() > 16 {
        return Err(LIMIT);
    }
    Ok((
        integer(if whole.is_empty() { "0" } else { whole })?,
        fraction.into(),
    ))
}

pub(crate) fn run(input: &str, money: bool) -> Result<String, String> {
    if input.len() > 768 {
        return Err(tr(LIMIT).into());
    }
    let value: String = input.trim().chars().map(normalize).collect();
    let negative = value.starts_with('-');
    let rest = value.strip_prefix(['+', '-']).unwrap_or(&value);
    let rest = rest.strip_prefix("人民币").unwrap_or(rest);
    let (whole, fraction) = split_amount(rest).map_err(tr)?;
    let fraction = fraction.trim_end_matches('0');
    let signed = negative && (whole != 0 || !fraction.is_empty());
    if !money && input.contains(|c: char| ('一'..='龥').contains(&c) || c == '〇') {
        let sign = if signed { "-" } else { "" };
        let dot = if fraction.is_empty() { "" } else { "." };
        return Ok(format!("{sign}{whole}{dot}{fraction}"));
    }
    let mut out = if signed {
        String::from("负")
    } else {
        String::new()
    };
    out.push_str(&chinese_integer(whole, money));
    if money {
        if fraction.len() > 2 {
            return Err(tr("金额精确到分，请先处理分以下的小数").into());
        }
        out.push('元');
        if fraction.is_empty() {
            out.push('整');
        }
        for (i, b) in fraction.bytes().enumerate() {
            if b != b'0' {
                out.push(UPPER[(b - b'0') as usize]);
                out.push(if i == 0 { '角' } else { '分' });
            } else if whole > 0 {
                out.push('零');
            }
        }
    } else if !fraction.is_empty() {
        out.push('点');
        out.extend(fraction.bytes().map(|b| LOWER[(b - b'0') as usize]));
    }
    Ok(out)
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn exact_amounts_in_both_directions() {
        for (arabic, ticket) in [
            ("12345.67", "壹万贰仟叁佰肆拾伍元陆角柒分"),
            ("0.05", "零元伍分"),
            ("10.01", "壹拾元零壹分"),
            ("-100200300.5", "负壹亿零贰拾万零叁佰元伍角"),
            ("0", "零元整"),
            (
                "9999999999999999.99",
                "玖仟玖佰玖拾玖兆玖仟玖佰玖拾玖亿玖仟玖佰玖拾玖万玖仟玖佰玖拾玖元玖角玖分",
            ),
        ] {
            assert_eq!(run(arabic, true).unwrap(), ticket);
            assert_eq!(run(ticket, false).unwrap(), arabic);
        }
        assert_eq!(run("１２，３４５．６７", true), run("12345.67", true));
        assert_eq!(run("负零点零五", true).unwrap(), "负零元伍分");
        assert_eq!(run("－０．００", true).unwrap(), "零元整");
    }

    #[test]
    fn words_and_abbreviations() {
        assert_eq!(run("12.03", false).unwrap(), "十二点零三");
        assert_eq!(run("三百五", false).unwrap(), "350");
        assert_eq!(run("三百零五", false).unwrap(), "305");
        assert_eq!(run("一万五", false).unwrap(), "15000");
        assert_eq!(run("一万零五", false).unwrap(), "10005");
        assert_eq!(run("两千零一", false).unwrap(), "2001");
        for bad in [
            "",
            ".",
            "3,00",
            "Ⅲ",
            "十百",
            "一元整五分",
            "三分五",
            "元整",
            "1.001",
            "10000000000000000",
        ] {
            assert!(run(bad, true).is_err(), "{bad}");
        }
    }
}
