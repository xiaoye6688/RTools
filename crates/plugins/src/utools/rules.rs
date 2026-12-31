//! 只解析文本规则。正则表达式留给用户显式启动的限时工作进程，不在搜索或预览时执行。
use super::{Feature, label, matches_platform};
use rtools_i18n::tr;
use serde::{Deserialize, Serialize};
use serde_json::Value;

#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
pub(super) struct Rule {
    kind: String,
    label: String,
    pattern: Option<String>,
    exclude: Option<String>,
    min: u64,
    max: u64,
    alias: bool,
}

impl Feature {
    pub(super) fn has_text_command(&self) -> bool {
        self.cmds.iter().any(|cmd| {
            !self
                .rules
                .iter()
                .any(|rule| rule.alias && rule.label == *cmd)
        })
    }
}

fn expression(value: &Value) -> Option<String> {
    let s = value.as_str()?;
    if s.len() > 4096 || s.contains('\0') {
        return None;
    }
    let (body, flags) = s.strip_prefix('/')?.rsplit_once('/')?;
    if body.is_empty() || !flags.bytes().all(|flag| b"igmsuy".contains(&flag)) {
        return None;
    }
    Some(s.to_owned())
}

fn length(value: Option<&Value>, default: u64) -> Option<u64> {
    value.map_or(Some(default), Value::as_u64)
}

fn parse(item: &Value) -> Option<Rule> {
    if !matches_platform(item.get("platform")) {
        return None;
    }
    let kind = item.get("type")?.as_str()?;
    let pattern = match kind {
        "regex" => Some(expression(item.get("match")?)?),
        "over" => None,
        _ => return None,
    };
    let min = length(item.get("minLength"), 1)?;
    let max = length(item.get("maxLength"), 65536)?.min(65536);
    if min > max {
        return None;
    }
    Some(Rule {
        kind: kind.into(),
        label: label(item.get("label")?, 80)?.into(),
        pattern,
        exclude: match item.get("exclude") {
            Some(value) => Some(expression(value)?),
            None => None,
        },
        min,
        max,
        alias: false,
    })
}

pub(super) fn collect(value: &Value, cmds: &mut Vec<String>) -> Result<Vec<Rule>, String> {
    let mut rules = Vec::new();
    let items = value
        .as_array()
        .map_or(std::slice::from_ref(value), Vec::as_slice);
    let text_count = cmds.len();
    for mut rule in items.iter().filter_map(parse) {
        if rules.len() >= 32 {
            return Err(tr("单个 uTools 功能最多支持 32 条不同的文本指令").into());
        }
        // 混合型功能保持原有文本命令；仅规则型功能显示规则标签作为手动入口。
        if text_count == 0 {
            rule.alias = true;
            if !cmds.contains(&rule.label) {
                cmds.push(rule.label.clone());
            }
        }
        rules.push(rule);
    }
    Ok(rules)
}
