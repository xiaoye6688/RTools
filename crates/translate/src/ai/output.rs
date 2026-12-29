//! 只认各协议的最终文本字段。服务端错误正文可能包含用户原文或凭据，不能回显。

use super::Format;
use rtools_i18n::tr;
use serde_json::Value;

const INVALID: &str = "没有收到有效译文，请核对接口格式、模型和服务状态";
const INCOMPLETE: &str = "模型未完成翻译，请缩短原文或检查服务限制";

pub(super) fn read(format: Format, data: &[u8]) -> Result<String, String> {
    let value: Value = serde_json::from_slice(data).map_err(|_| tr(INVALID))?;
    if !value["error"].is_null() {
        return Err(tr(INVALID).into());
    }
    let mut text = String::new();
    match format {
        Format::Chat => {
            let choice = &value["choices"][0];
            complete(&choice["finish_reason"], &["stop"])?;
            let message = &choice["message"];
            if message["refusal"].is_string() {
                return Err(tr(INCOMPLETE).into());
            }
            let content = &message["content"];
            match content.as_str() {
                Some(value) => text.push_str(value),
                None => collect(&mut text, content, "text"),
            }
        }
        Format::Responses => {
            complete(&value["status"], &["completed"])?;
            if let Some(items) = value["output"].as_array() {
                for item in items {
                    if item["type"] == "message"
                        && item["role"].as_str().is_none_or(|s| s == "assistant")
                        && item["phase"] != "commentary"
                    {
                        complete(&item["status"], &["completed"])?;
                        collect(&mut text, &item["content"], "output_text");
                    }
                }
            } else if let Some(simple) = value["output_text"].as_str() {
                text.push_str(simple);
            }
        }
        Format::Claude => {
            complete(&value["stop_reason"], &["end_turn", "stop_sequence"])?;
            collect(&mut text, &value["content"], "text");
        }
        Format::Gemini => {
            let candidate = &value["candidates"][0];
            complete(&candidate["finishReason"], &["STOP"])?;
            if let Some(parts) = candidate["content"]["parts"].as_array() {
                for part in parts {
                    if part["thought"] != true
                        && let Some(s) = part["text"].as_str()
                    {
                        text.push_str(s);
                    }
                }
            }
        }
    }
    visible_text(&text)
}

fn visible_text(text: &str) -> Result<String, String> {
    // 部分兼容接口把推理片段包在正文开头。位置异常或标签不配对时不显示这次结果。
    let mut result = text.trim();
    let tags = [("<think>", "</think>"), ("<thinking>", "</thinking>")];
    while let Some((body, end)) = tags
        .iter()
        .find_map(|(start, end)| result.strip_prefix(start).map(|body| (body, end)))
    {
        let (_, tail) = body.split_once(end).ok_or_else(|| tr(INCOMPLETE))?;
        result = tail.trim_start();
    }
    if tags
        .iter()
        .any(|(start, end)| result.contains(start) || result.contains(end))
    {
        return Err(tr(INCOMPLETE).into());
    }
    if result.is_empty() {
        return Err(tr(INVALID).into());
    }
    Ok(result.to_owned())
}

fn complete(reason: &Value, allowed: &[&str]) -> Result<(), String> {
    if reason.is_null() || reason.as_str().is_some_and(|s| allowed.contains(&s)) {
        Ok(())
    } else {
        Err(tr(INCOMPLETE).into())
    }
}

fn collect(text: &mut String, parts: &Value, kind: &str) {
    if let Some(parts) = parts.as_array() {
        for part in parts {
            if part["type"] == kind
                && let Some(s) = part["text"].as_str()
            {
                text.push_str(s);
            }
        }
    }
}
