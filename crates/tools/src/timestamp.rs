use chrono::{
    DateTime, Datelike, Days, Local, Months, NaiveDate, NaiveDateTime, TimeDelta, TimeZone, Utc,
};
use chrono_tz::Tz;
use rtools_i18n::tr;

const DISPLAY: &str = "%Y-%m-%d %H:%M:%S%.3f %:z";
const WORLD: &[(&str, Tz)] = &[
    ("上海", chrono_tz::Asia::Shanghai),
    ("东京", chrono_tz::Asia::Tokyo),
    ("悉尼", chrono_tz::Australia::Sydney),
    ("迪拜", chrono_tz::Asia::Dubai),
    ("伦敦", chrono_tz::Europe::London),
    ("巴黎", chrono_tz::Europe::Paris),
    ("纽约", chrono_tz::America::New_York),
    ("洛杉矶", chrono_tz::America::Los_Angeles),
];

fn supported(year: i32) -> Result<(), String> {
    // Avoid overflow and dates unsupported by the OS local timezone provider.
    if (1602..=9998).contains(&year) {
        Ok(())
    } else {
        Err(tr("请输入 1602 至 9998 年之间的时间").into())
    }
}

fn parse_date(input: &str) -> Result<DateTime<Utc>, String> {
    if let Ok(date) =
        DateTime::parse_from_rfc3339(input).or_else(|_| DateTime::parse_from_str(input, DISPLAY))
    {
        return Ok(date.to_utc());
    }
    let text = input.replace('/', "-").replace('T', " ");
    let date = ["%Y-%m-%d %H:%M:%S%.f", "%Y-%m-%d %H:%M"]
        .iter()
        .find_map(|fmt| NaiveDateTime::parse_from_str(&text, fmt).ok())
        .or_else(|| {
            NaiveDate::parse_from_str(&text, "%Y-%m-%d")
                .ok()?
                .and_hms_opt(0, 0, 0)
        })
        .ok_or_else(|| tr("请输入日期时间，如 2026-12-28 12:00:00 或带时区的 ISO 8601 日期"))?;
    local_time(date)
}

fn local_time(date: NaiveDateTime) -> Result<DateTime<Utc>, String> {
    supported(date.year())?;
    Local
        .from_local_datetime(&date)
        .single()
        .map(|time| time.to_utc())
        .ok_or_else(|| tr("本地时间不存在或有歧义，请补充时区偏移量").into())
}

/// The launcher accepts calendar expressions such as 2024-01-31 + 1 month.
/// Never interpret an invalid YYYY-MM-DD date as a subtraction.
pub(crate) fn expression(text: &str) -> Option<Result<String, String>> {
    for name in ["now", "today", "今天", "现在"] {
        if let Some(rest) = text.strip_prefix(name)
            && rest.trim().starts_with(['+', '-'])
        {
            return Some(shift(Utc::now(), rest.trim(), false));
        }
    }
    let date = text.get(..10)?;
    if !date.bytes().enumerate().all(|(i, b)| {
        if i == 4 || i == 7 {
            b == b'-'
        } else {
            b.is_ascii_digit()
        }
    }) {
        return None;
    }
    let timed = text.get(10..11) == Some(" ") && text.get(13..14) == Some(":");
    let size = if timed { 16 } else { 10 };
    let base = text.get(..size)?;
    let rest = text[size..].trim();
    if !rest.is_empty() && !rest.starts_with(['+', '-']) {
        return None;
    }
    Some(parse_date(base).and_then(|dt| {
        if rest.is_empty() {
            // A plain date is most useful as a weekday lookup.
            let weekday = dt.with_timezone(&Local).weekday().num_days_from_monday();
            let names = [
                "星期一",
                "星期二",
                "星期三",
                "星期四",
                "星期五",
                "星期六",
                "星期日",
            ];
            Ok(format!("{base} {}", tr(names[weekday as usize])))
        } else {
            shift(dt, rest, timed)
        }
    }))
}

fn shift(dt: DateTime<Utc>, offset: &str, timed: bool) -> Result<String, String> {
    let overflow = tr("日期超出可表示范围");
    let backward = offset.starts_with('-');
    let rest = offset[1..].trim_start();
    let len = rest.bytes().take_while(u8::is_ascii_digit).count();
    let n = rest[..len]
        .parse::<u32>()
        .map_err(|_| tr("请输入非负整数作为日期偏移量"))?;
    let unit = rest[len..].trim();
    let amount = if backward {
        -i64::from(n)
    } else {
        i64::from(n)
    };
    // Count elapsed hours/minutes on the UTC timeline. Calendar units keep
    // local wall time across DST changes and clamp to the last day of a month.
    let duration = match unit {
        "minute" | "minutes" | "min" | "mins" | "分钟" | "分" => {
            Some(TimeDelta::try_minutes(amount))
        }
        "hour" | "hours" | "时" | "小时" => Some(TimeDelta::try_hours(amount)),
        _ => None,
    };
    let (result, show_time) = if let Some(delta) = duration {
        let shifted = dt
            .checked_add_signed(delta.ok_or(overflow)?)
            .ok_or(overflow)?;
        supported(shifted.year())?;
        (shifted.with_timezone(&Local).naive_local(), true)
    } else {
        let local = dt.with_timezone(&Local).naive_local();
        let shifted = match unit {
            "day" | "days" | "天" | "日" | "week" | "weeks" | "周" | "星期" => {
                let weeks = matches!(unit, "week" | "weeks" | "周" | "星期");
                let days = Days::new(u64::from(n) * if weeks { 7 } else { 1 });
                if backward {
                    local.checked_sub_days(days)
                } else {
                    local.checked_add_days(days)
                }
            }
            "month" | "months" | "月" | "个月" | "year" | "years" | "年" => {
                let years = matches!(unit, "year" | "years" | "年");
                let months =
                    Months::new(n.checked_mul(if years { 12 } else { 1 }).ok_or(overflow)?);
                if backward {
                    local.checked_sub_months(months)
                } else {
                    local.checked_add_months(months)
                }
            }
            _ => return Err(tr("请指定年、月、周、天、小时或分钟").into()),
        }
        .ok_or(overflow)?;
        // Reject non-existent local wall times around a DST transition.
        local_time(shifted)?;
        (shifted, timed)
    };
    Ok(result
        .format(if show_time {
            "%Y-%m-%d %H:%M"
        } else {
            "%Y-%m-%d"
        })
        .to_string())
}

fn parse(input: &str, mode: usize) -> Result<DateTime<Utc>, String> {
    if input.is_empty() || input.eq_ignore_ascii_case("now") || input == "现在" {
        return Ok(Utc::now());
    }
    if input.len() > 96 {
        return Err(tr("时间输入过长").into());
    }
    if mode == 3 || mode == 4 {
        return parse_date(input);
    }
    let Ok(n) = input.parse::<i64>() else {
        if mode == 1 || mode == 2 {
            return Err(tr("时间戳须为整数").into());
        }
        return parse_date(input);
    };
    if mode == 2 || (mode != 1 && n.unsigned_abs() >= 10_000_000_000) {
        DateTime::from_timestamp_millis(n)
    } else {
        DateTime::from_timestamp(n, 0)
    }
    .ok_or_else(|| tr("时间戳超出范围").into())
}

pub(crate) fn run(input: &str, target: &str, mode: usize) -> Result<String, String> {
    if matches!(mode, 0 | 5) {
        return timestamp_summary(input, target, mode == 5).map(|summary| summary.text);
    }
    let time = parse(input.trim(), mode)?;
    supported(time.year())?;
    match mode {
        1 | 2 => Ok(time.with_timezone(&Local).format(DISPLAY).to_string()),
        3 => Ok(time.timestamp().to_string()),
        4 => Ok(time.timestamp_millis().to_string()),
        _ => Err(tr("无效时间模式").into()),
    }
}

/// 整体文本与各项均来自同一时刻，复制单项时无须重新读时钟。
pub struct TimeSummary {
    pub text: String,
    pub fields: Vec<(String, String)>,
}

/// 按本地、UTC、可选目标时区及秒/毫秒或世界时钟生成结果。无效日期或时区返回错误。
pub fn timestamp_summary(input: &str, target: &str, world: bool) -> Result<TimeSummary, String> {
    let time = parse(input.trim(), 0)?;
    supported(time.year())?;
    let mut fields = vec![
        (
            "本地".to_owned(),
            time.with_timezone(&Local).format(DISPLAY).to_string(),
        ),
        ("UTC".to_owned(), time.format(DISPLAY).to_string()),
    ];
    if !target.trim().is_empty() {
        let zone = target
            .trim()
            .parse::<Tz>()
            .or_else(|_| {
                WORLD
                    .iter()
                    .find(|(city, _)| *city == target.trim())
                    .map(|(_, zone)| *zone)
                    .ok_or(())
            })
            .map_err(|_| tr("无效时区，请输入 Asia/Shanghai、Europe/London 等时区名"))?;
        fields.push((
            zone.to_string(),
            time.with_timezone(&zone).format(DISPLAY).to_string(),
        ));
    }
    if world {
        fields.extend(WORLD.iter().map(|(city, zone)| {
            (
                (*city).to_owned(),
                time.with_timezone(zone).format(DISPLAY).to_string(),
            )
        }));
    } else {
        fields.push(("秒".into(), time.timestamp().to_string()));
        fields.push(("毫秒".into(), time.timestamp_millis().to_string()));
    }
    let text = fields
        .iter()
        .map(|(name, value)| {
            let gap = match name.as_str() {
                "秒" => "      ",
                "UTC" => "   ",
                _ => "  ",
            };
            format!("{name}{gap}{value}")
        })
        .collect::<Vec<_>>()
        .join("\n");
    Ok(TimeSummary { text, fields })
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn calendar_arithmetic() {
        for (input, result) in [
            ("2024-01-31 + 1 month", "2024-02-29"),
            ("2024-02-29 - 1年", "2023-02-28"),
            ("2024-12-31 22:00 + 3 hours", "2025-01-01 01:00"),
            ("2025-01-01 - 1分钟", "2024-12-31 23:59"),
            ("2025-01-01 + 2周", "2025-01-15"),
            ("2026-12-28", "2026-12-28 星期一"),
        ] {
            assert_eq!(crate::calculate(input).as_deref(), Some(result), "{input}");
        }
        for input in [
            "2025-02-29",
            "2024-02-01 + 4294967295 years",
            "now + 99999999999 days",
            "today - 99999999 months",
        ] {
            assert_eq!(crate::calculate(input), None, "{input}");
        }
    }

    #[test]
    fn epoch_and_offsets() {
        assert_eq!(run("1970-01-01T08:00:00+08:00", "", 3).unwrap(), "0");
        assert_eq!(run("1969-12-31T23:59:59.999Z", "", 4).unwrap(), "-1");
        let local = run("1704067200123", "", 2).unwrap();
        assert_eq!(run(&local, "", 4).unwrap(), "1704067200123");
        assert_eq!(run("1970-01-01 08:00:00.000 +08:00", "", 3).unwrap(), "0");
        assert_eq!(
            run("1704067200", "", 1).unwrap(),
            run("1704067200000", "", 2).unwrap()
        );
        assert!(
            run("1704067200", "上海", 0)
                .unwrap()
                .contains("2024-01-01 08:00:00.000 +08:00")
        );
        assert!(
            run("2024-07-01T00:00:00Z", "", 5)
                .unwrap()
                .contains("纽约  2024-06-30 20:00:00.000 -04:00")
        );
        assert!(
            run("2024-01-01T00:00:00Z", "America/New_York", 0)
                .unwrap()
                .contains("2023-12-31 19:00:00.000 -05:00")
        );
    }

    #[test]
    fn invalid_dates_and_timestamps() {
        assert!(run("2024-02-29", "", 3).is_ok());
        for text in [
            "2026-02-29",
            "1538-01-01",
            "1000-01-01T00:00:00Z",
            "-9223372036854775808",
            "9223372036854775807",
        ] {
            assert!(run(text, "", 0).is_err(), "{text}");
        }
        assert!(run("0", "Not/TimeZone", 5).is_err());
    }
}
