//! Infer data models from all array elements, including missing and nullable fields.
//! This module only emits text. No user-provided code is executed.

use rtools_i18n::tr;
use serde_json::Value;
use std::collections::{BTreeMap, HashSet};

#[derive(Clone, Copy, PartialEq)]
pub(super) enum Language {
    TypeScript,
    Rust,
    Go,
}
use Language::*;

pub(super) fn generate(root: &Value, language: Language) -> Result<String, String> {
    let mut generator = Generator {
        language,
        names: HashSet::new(),
        definitions: Vec::new(),
        fields_left: 2048,
    };
    let ty = generator.infer(&[root], "RootObject", 0)?;
    if ty != "RootObject" {
        generator.definitions.push(match language {
            TypeScript => format!("export type RootObject = {ty};"),
            Rust => format!("pub type RootObject = {ty};"),
            Go => format!("type RootObject = {ty}"),
        });
    }
    generator.definitions.reverse();
    Ok(generator.definitions.join("\n\n"))
}

struct Generator {
    language: Language,
    names: HashSet<String>,
    definitions: Vec<String>,
    fields_left: usize,
}

fn fresh(used: &mut HashSet<String>, base: String) -> String {
    let mut name = base.clone();
    let mut n = 1;
    while !used.insert(name.clone()) {
        n += 1;
        name = format!("{base}{n}");
    }
    name
}

// Never interpolate untrusted names into code as-is. Preserve them separately as
// escaped JSON properties, serde rename attributes, or validated Go field tags.
fn identifier(key: &str, pascal: bool) -> String {
    let mut out = String::new();
    let mut start = true;
    for c in key.chars().take(64) {
        if !c.is_ascii_alphanumeric() {
            start = true;
            continue;
        }
        if pascal {
            out.push(if start { c.to_ascii_uppercase() } else { c });
        } else {
            if !out.is_empty() && (start || c.is_ascii_uppercase()) {
                out.push('_');
            }
            out.push(c.to_ascii_lowercase());
        }
        start = false;
    }
    if out.is_empty() || out.starts_with(|c: char| c.is_ascii_digit()) {
        out.insert_str(0, if pascal { "Field" } else { "field" });
    }
    // Includes reserved/future Rust keywords, plus historic ones.
    const KEYWORDS: &str = "as async await break const continue crate dyn else enum extern false fn for if impl in let loop match mod move mut pub ref return self static struct super trait true type unsafe use where while abstract become box do final gen macro override priv try typeof unsized virtual yield";
    if !pascal && KEYWORDS.split_whitespace().any(|w| w == out) {
        out.push('_');
    }
    out
}

impl Language {
    fn unknown(self) -> &'static str {
        match self {
            TypeScript => "unknown",
            Rust => "serde_json::Value",
            Go => "any",
        }
    }

    fn optional(self, ty: String) -> String {
        match self {
            TypeScript => format!("{ty} | null"),
            Rust if !ty.starts_with("Option<") => format!("Option<{ty}>"),
            Go if ty != "any" && !ty.starts_with(['*', '[']) => format!("*{ty}"),
            _ => ty,
        }
    }

    fn number(self, values: &[&Value]) -> &'static str {
        let signed = values.iter().all(|n| n.is_i64());
        let unsigned = values.iter().all(|n| n.is_u64());
        match self {
            TypeScript => "number",
            Rust if signed => "i64",
            Rust if unsigned => "u64",
            Go if signed => "int64",
            Go if unsigned => "uint64",
            _ if values.iter().any(|n| {
                !n.is_f64() && !n.is_i64() && !n.is_u64()
                    || n.as_u64().is_some_and(|v| v > (1 << 53))
                    || n.as_i64().is_some_and(|v| v < -(1 << 53))
            }) =>
            {
                self.unknown()
            }
            Rust => "f64",
            Go => "float64",
        }
    }
}

impl Generator {
    fn infer(&mut self, samples: &[&Value], name: &str, depth: usize) -> Result<String, String> {
        if depth > 24 {
            return Err(tr("结构嵌套超过 24 层，请缩小样本").into());
        }
        let lang = self.language;
        let values: Vec<_> = samples.iter().copied().filter(|v| !v.is_null()).collect();
        let Some(first) = values.first() else {
            return Ok(if lang == TypeScript && !samples.is_empty() {
                "null"
            } else {
                lang.unknown()
            }
            .into());
        };
        if !values
            .iter()
            .all(|v| std::mem::discriminant(*v) == std::mem::discriminant(*first))
        {
            return Ok(lang.unknown().into());
        }
        let ty = match first {
            Value::Object(_) => self.object(&values, name, depth)?,
            Value::Array(_) => {
                let items: Vec<_> = values
                    .iter()
                    .filter_map(|v| v.as_array())
                    .flatten()
                    .collect();
                let inner = self.infer(&items, &format!("{name}Item"), depth + 1)?;
                match lang {
                    TypeScript => format!("Array<{inner}>"),
                    Rust => format!("Vec<{inner}>"),
                    Go => format!("[]{inner}"),
                }
            }
            Value::Number(_) => lang.number(&values).into(),
            Value::String(_) if lang == Rust => "String".into(),
            Value::String(_) => "string".into(),
            Value::Bool(_) if lang == TypeScript => "boolean".into(),
            Value::Bool(_) => "bool".into(),
            Value::Null => lang.unknown().into(),
        };
        Ok(if values.len() < samples.len() {
            lang.optional(ty)
        } else {
            ty
        })
    }

    fn object(&mut self, values: &[&Value], name: &str, depth: usize) -> Result<String, String> {
        let lang = self.language;
        let mut fields = BTreeMap::<&str, Vec<&Value>>::new();
        for object in values.iter().filter_map(|v| v.as_object()) {
            for (key, value) in object {
                if key.len() > 256 {
                    return Err(tr("字段名超过 256 字节，请缩小样本").into());
                }
                if lang == Go
                    && (key.is_empty()
                        || !key.chars().all(|c| {
                            c.is_alphanumeric() || "!#$%&()*+-./:;<=>?@[]^_{|}~ ".contains(c)
                        }))
                {
                    // A struct tag cannot faithfully encode this key.
                    return Ok("map[string]any".into());
                }
                fields.entry(key).or_default().push(value);
            }
        }
        self.fields_left = self
            .fields_left
            .checked_sub(fields.len())
            .ok_or_else(|| tr("生成模型最多支持 2048 个字段"))?;
        let name = fresh(&mut self.names, name.to_string());
        let mut body = match lang {
            TypeScript => format!("export interface {name} {{\n"),
            Rust => format!(
                "#[derive(Debug, serde::Serialize, serde::Deserialize)]\npub struct {name} {{\n"
            ),
            Go => format!("type {name} struct {{\n"),
        };
        let mut used = HashSet::new();
        for (key, samples) in fields {
            let missing = samples.len() < values.len();
            let base = identifier(key, true);
            let inner = self.infer(&samples, &format!("Model{base}"), depth + 1)?;
            let ty = if missing && lang != TypeScript {
                lang.optional(inner)
            } else {
                inner
            };
            match lang {
                TypeScript => {
                    let quoted = serde_json::to_string(key).map_err(super::error)?;
                    let mark = if missing { "?" } else { "" };
                    body.push_str(&format!("  {quoted}{mark}: {ty};\n"));
                }
                Rust => {
                    let field = fresh(&mut used, identifier(key, false));
                    if key != field {
                        body.push_str(&format!("    #[serde(rename = {key:?})]\n"));
                    }
                    if missing {
                        body.push_str("    #[serde(skip_serializing_if = \"Option::is_none\")]\n");
                    }
                    body.push_str(&format!("    pub {field}: {ty},\n"));
                }
                Go => {
                    let field = fresh(&mut used, base);
                    let suffix = if missing {
                        ",omitempty"
                    } else if key == "-" {
                        ","
                    } else {
                        ""
                    };
                    body.push_str(&format!("\t{field} {ty} `json:\"{key}{suffix}\"`\n"));
                }
            }
        }
        body.push('}');
        self.definitions.push(body);
        Ok(name)
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn merge_samples_and_escape_names() {
        let root: Value = serde_json::from_str(
            r#"{"rows":[{"type":"a","firstName":"李","x":null},{"type":"b","x":1}],"1a":"K"}"#,
        )
        .unwrap();
        let ts = generate(&root, TypeScript).unwrap();
        assert!(
            ts.contains("\"firstName\"?: string;") && ts.contains("\"x\": number | null;"),
            "{ts}"
        );
        let rust = generate(&root, Rust).unwrap();
        assert!(
            rust.contains("pub first_name: Option<String>")
                && rust.contains("pub type_: String")
                && rust.contains("pub x: Option<i64>"),
            "{rust}"
        );
        let go = generate(&root, Go).unwrap();
        assert!(
            go.contains("FirstName *string `json:\"firstName,omitempty\"`")
                && go.contains("X *int64"),
            "{go}"
        );
    }

    #[test]
    fn empty_and_hostile_inputs() {
        for (example, lang, expected) in [
            ("[]", TypeScript, "export type RootObject = Array<unknown>;"),
            (
                "[1,true]",
                Rust,
                "pub type RootObject = Vec<serde_json::Value>;",
            ),
            (r#"{"bad`name":42}"#, Go, "type RootObject = map[string]any"),
            ("null", TypeScript, "export type RootObject = null;"),
        ] {
            let root: Value = serde_json::from_str(example).unwrap();
            assert_eq!(generate(&root, lang).unwrap(), expected);
        }
        let hostile: Value =
            serde_json::from_str(r#"{"x\"} ;\nmod y {}":1,"x-":2,"x+":3}"#).unwrap();
        let rust = generate(&hostile, Rust).unwrap();
        assert!(!rust.contains("\nmod y"));
        assert!(rust.contains("pub x2: i64"));
    }
}
