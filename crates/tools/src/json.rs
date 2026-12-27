use serde_json::Value;

const MAX_FORMATTED: usize = 2 * 1024 * 1024;

fn error(err: serde_json::Error) -> String {
    format!(
        "JSON 格式错误，第 {} 行，第 {} 列\n{err}",
        err.line(),
        err.column()
    )
}

pub(crate) fn run(input: &str, mode: usize) -> Result<String, String> {
    match mode {
        3 => return serde_json::to_string(input).map_err(error),
        4 => {
            let value = input.trim();
            return if value.starts_with('"') {
                serde_json::from_str(value).map_err(error)
            } else {
                serde_json::from_str(&format!("\"{input}\"")).map_err(error)
            };
        }
        _ => {}
    }
    let source = input.trim_start_matches('\u{feff}');
    // Validate with the normal recursion bound. Never emit a reserialized object map,
    // which may discard duplicate keys, change key order or round large numbers.
    serde_json::from_str::<Value>(source).map_err(error)?;
    match mode {
        0 | 1 => format_validated(source, mode == 0),
        2 => Ok("JSON 格式正确".into()),
        _ => Err("不支持的 JSON 模式".into()),
    }
}

fn format_validated(source: &str, pretty: bool) -> Result<String, String> {
    let mut out = String::with_capacity(source.len());
    let mut depth = 0;
    let mut quoted = false;
    let mut escape = false;
    let mut previous = None;
    for ch in source.chars() {
        if quoted {
            if escape {
                escape = false;
            } else if ch == '\\' {
                escape = true;
            } else if ch == '"' {
                quoted = false;
            }
        } else {
            if ch.is_ascii_whitespace() {
                continue;
            }
            if pretty {
                let closes = matches!(ch, ']' | '}');
                let after_open = matches!(previous, Some('[' | '{'));
                if closes {
                    depth -= 1;
                }
                if previous == Some(',') || closes != after_open {
                    out.push('\n');
                    out.extend(std::iter::repeat_n(' ', depth * 2));
                } else if previous == Some(':') {
                    out.push(' ');
                }
                if matches!(ch, '[' | '{') {
                    depth += 1;
                }
            }
            quoted = ch == '"';
        }
        out.push(ch);
        previous = Some(ch);
        if out.len() > MAX_FORMATTED {
            return Err("格式化结果超过 2 MiB，请缩小输入范围".into());
        }
    }
    Ok(out)
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn preserves_lexemes() {
        let compact =
            r#"{"z":[],"a":[true,{"x":"a\" , b:\\"}],"z":123456789012345678901234,"n":1e-10}"#;
        let pretty = run(compact, 0).unwrap();
        assert!(pretty.starts_with("{\n  \"z\": [],\n  \"a\": [\n    true,\n    {\n"));
        assert_eq!(run(&pretty, 1).unwrap(), compact);
        assert_eq!(run(&run(&pretty, 3).unwrap(), 4).unwrap(), pretty);
        assert!(run(&pretty, 2).is_ok());
    }

    #[test]
    fn bounded_and_validated() {
        assert!(run("{\n  \"x\":,}", 0).unwrap_err().contains("第 2 行"));
        assert!(run(&"[".repeat(2000), 1).is_err());
        let huge = format!(
            "{}{}null{}",
            "[".repeat(100),
            "1,".repeat(15000),
            "]".repeat(100)
        );
        assert!(run(&huge, 0).unwrap_err().contains("2 MiB"));
    }
}
