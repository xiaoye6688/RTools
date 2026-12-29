use rtools_i18n::{tr, trf};
use serde_json::Value;
mod model;

const MAX_FORMATTED: usize = 2 * 1024 * 1024;

fn error(err: serde_json::Error) -> String {
    trf!(
        "JSON 格式错误，第 {} 行，第 {} 列\n{}",
        err.line(),
        err.column(),
        err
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
    if mode >= 7 && source.len() > 128 * 1024 {
        return Err(tr("生成数据模型的 JSON 样本请控制在 128 KiB 以内").into());
    }
    // These operations need only the JSON grammar. IgnoredAny skips allocating an
    // object model, including serde_json's special treatment of private number keys.
    // Keep original number spellings, duplicate keys, escapes and field order.
    if mode <= 2 {
        serde_json::from_str::<serde::de::IgnoredAny>(source).map_err(error)?;
        return if mode == 2 {
            Ok("JSON 格式正确".into())
        } else {
            format_validated(source, mode == 0)
        };
    }
    // Structural tools need a bounded tree; do not silently collapse repeated keys.
    let mut root = serde_json::from_str::<Value>(source).map_err(error)?;
    if key_count(source) != object_members(&root) {
        return Err(tr("对象含有重复键，请先消除重复后再执行此操作").into());
    }
    match mode {
        5 => {
            root.sort_all_objects();
            format_validated(&serde_json::to_string(&root).map_err(error)?, true)
        }
        6 => list_paths(&root),
        7 => model::generate(&root, model::Language::TypeScript),
        8 => model::generate(&root, model::Language::Rust),
        9 => model::generate(&root, model::Language::Go),
        _ => Err(tr("不支持的 JSON 模式").into()),
    }
}

// Value collapses duplicate keys (including escaped equivalents). A colon outside
// a string always introduces one member, since the entire input is already valid.
fn key_count(source: &str) -> usize {
    let mut count = 0;
    let mut string = false;
    let mut bytes = source.bytes();
    while let Some(byte) = bytes.next() {
        match byte {
            b'\\' => {
                bytes.next();
            }
            b'"' => string = !string,
            b':' if !string => count += 1,
            _ => {}
        }
    }
    count
}

fn object_members(value: &Value) -> usize {
    match value {
        Value::Object(obj) => obj.len() + obj.values().map(object_members).sum::<usize>(),
        Value::Array(array) => array.iter().map(object_members).sum(),
        _ => 0,
    }
}

fn list_paths(root: &Value) -> Result<String, String> {
    const LIMIT: usize = 150;
    let mut paths = Vec::new();
    fn walk(value: &Value, path: String, paths: &mut Vec<String>) -> Result<(), String> {
        if path.len() > 4096 {
            return Err(tr("JSON 路径超过 4096 字节").into());
        }
        paths.push(path.clone());
        match value {
            Value::Object(object) => {
                for (key, child) in object {
                    if paths.len() > LIMIT {
                        break;
                    }
                    let simple = !key.is_empty()
                        && key.bytes().enumerate().all(|(i, b)| {
                            b.is_ascii_alphabetic()
                                || b == b'_'
                                || b == b'$'
                                || (i > 0 && b.is_ascii_digit())
                        });
                    let next = if simple {
                        format!("{path}.{key}")
                    } else {
                        format!("{path}[{}]", serde_json::to_string(key).map_err(error)?)
                    };
                    walk(child, next, paths)?;
                }
            }
            Value::Array(array) => {
                for (i, child) in array.iter().enumerate() {
                    if paths.len() > LIMIT {
                        break;
                    }
                    walk(child, format!("{path}[{i}]"), paths)?;
                }
            }
            _ => {}
        }
        Ok(())
    }
    walk(root, "$".into(), &mut paths)?;
    if paths.len() > LIMIT {
        paths[LIMIT] = trf!("… 仅显示前 {} 条路径", LIMIT);
    }
    Ok(paths.join("\n"))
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
            return Err(tr("格式化结果超过 2 MiB，请缩小输入范围").into());
        }
    }
    Ok(out)
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn preserves_lexemes() {
        let key = r#"{"$serde_json::private::Number":"hello"}"#;
        assert_eq!(run(&run(key, 0).unwrap(), 1).unwrap(), key);
        assert!(run(key, 2).is_ok());
        let compact =
            r#"{"z":[],"a":[true,{"x":"a\" , b:\\"}],"z":123456789012345678901234,"n":1e-10}"#;
        let pretty = run(compact, 0).unwrap();
        assert!(pretty.starts_with("{\n  \"z\": [],\n  \"a\": [\n    true,\n    {\n"));
        assert_eq!(run(&pretty, 1).unwrap(), compact);
        assert_eq!(run(&run(&pretty, 3).unwrap(), 4).unwrap(), pretty);
        assert!(run(&pretty, 2).is_ok());
    }

    #[test]
    fn paths_and_sorting() {
        let input = r#"{"z.x":"foo:\"","a":[{"b":1,"a":2}]}"#;
        assert_eq!(
            run(&run(input, 5).unwrap(), 1).unwrap(),
            r#"{"a":[{"a":2,"b":1}],"z.x":"foo:\""}"#
        );
        let paths = run(input, 6).unwrap();
        assert!(paths.contains(r#"$["z.x"]"#) && paths.contains("$.a[0].b"));
        assert!(
            run(r#"{"a":0,"\u0061":5}"#, 5)
                .unwrap_err()
                .contains("重复键")
        );
        let huge = format!("[{}null]", "0,".repeat(300));
        assert_eq!(run(&huge, 6).unwrap().lines().count(), 151);
    }

    #[test]
    fn bounded_and_validated() {
        for malformed in [
            r#"[1,]"#,
            r#"{"a":01}"#,
            r#"{true:1}"#,
            r#""\x00""#,
            r#"[1e,0]"#,
            "1 2",
        ] {
            assert!(run(malformed, 2).is_err(), "{malformed}");
        }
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
