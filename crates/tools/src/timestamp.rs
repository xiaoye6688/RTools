use chrono::{DateTime, Datelike, Local, NaiveDate, NaiveDateTime, TimeZone, Utc};
use chrono_tz::Tz;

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
        Err("请输入 1602 至 9998 年之间的时间".into())
    }
}

fn parse_date(input: &str) -> Result<DateTime<Utc>, String> {
    if let Ok(date) = DateTime::parse_from_rfc3339(input) {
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
        .ok_or("请输入日期时间，如 2026-12-28 12:00:00 或带时区的 ISO 8601 日期")?;
    supported(date.year())?;
    Local
        .from_local_datetime(&date)
        .single()
        .map(|time| time.to_utc())
        .ok_or_else(|| "本地时间不存在或有歧义，请补充时区偏移量".into())
}

fn parse(input: &str, mode: usize) -> Result<DateTime<Utc>, String> {
    if input.is_empty() || input.eq_ignore_ascii_case("now") || input == "现在" {
        return Ok(Utc::now());
    }
    if input.len() > 96 {
        return Err("时间输入过长".into());
    }
    if mode == 3 || mode == 4 {
        return parse_date(input);
    }
    let Ok(n) = input.parse::<i64>() else {
        if mode == 1 || mode == 2 {
            return Err("时间戳须为整数".into());
        }
        return parse_date(input);
    };
    if mode == 2 || (mode != 1 && n.unsigned_abs() >= 10_000_000_000) {
        DateTime::from_timestamp_millis(n)
    } else {
        DateTime::from_timestamp(n, 0)
    }
    .ok_or_else(|| "时间戳超出范围".into())
}

pub(crate) fn run(input: &str, target: &str, mode: usize) -> Result<String, String> {
    let time = parse(input.trim(), mode)?;
    supported(time.year())?;
    let local = time.with_timezone(&Local).format(DISPLAY).to_string();
    match mode {
        1 | 2 => Ok(local),
        3 => Ok(time.timestamp().to_string()),
        4 => Ok(time.timestamp_millis().to_string()),
        0 | 5 => {
            let mut lines = vec![
                format!("本地  {local}"),
                format!("UTC   {}", time.format(DISPLAY)),
            ];
            if !target.trim().is_empty() {
                let zone = target
                    .trim()
                    .parse::<Tz>()
                    .or_else(|_| {
                        WORLD
                            .iter()
                            .find(|(city, _)| *city == target.trim())
                            .map(|(_, tz)| *tz)
                            .ok_or(())
                    })
                    .map_err(|_| "无效时区，请输入 Asia/Shanghai、Europe/London 等时区名")?;
                lines.push(format!(
                    "{zone}  {}",
                    time.with_timezone(&zone).format(DISPLAY)
                ));
            }
            if mode == 5 {
                lines.extend(WORLD.iter().map(|(city, tz)| {
                    format!("{city}  {}", time.with_timezone(tz).format(DISPLAY))
                }));
            } else {
                lines.push(format!("秒      {}", time.timestamp()));
                lines.push(format!("毫秒  {}", time.timestamp_millis()));
            }
            Ok(lines.join("\n"))
        }
        _ => Err("无效时间模式".into()),
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn epoch_and_offsets() {
        assert_eq!(run("1970-01-01T08:00:00+08:00", "", 3).unwrap(), "0");
        assert_eq!(run("1969-12-31T23:59:59.999Z", "", 4).unwrap(), "-1");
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
