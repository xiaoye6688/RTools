//! 各服务的请求和响应契约。不要为请求实现 Debug，地址、请求头和正文均可能包含隐私数据。

use super::Provider;
use rtools_i18n::tr;
use serde_json::{Value, json};
use url::Url;

pub(super) struct Request {
    pub url: Url,
    pub body: Option<Value>,
    pub header: Option<(&'static str, String)>,
}

pub(super) fn prepare(
    provider: Provider,
    mut url: Url,
    key: Option<&str>,
    text: &str,
    target: &str,
) -> Result<Request, String> {
    if !matches!(target, "zh-CN" | "en" | "ja" | "ko" | "fr" | "de" | "es") {
        return Err(tr("请选择支持的目标语言").into());
    }
    if text.trim().is_empty() {
        return Err(tr("请先选择要翻译的文字").into());
    }
    if provider == Provider::MyMemory {
        if text.len() > 500 {
            return Err(tr("MyMemory 单次最多 500 字节，请缩短选文或更换服务").into());
        }
        let source = guess_source(text)
            .ok_or_else(|| tr("MyMemory 无法判断原文语言，请使用其他翻译服务"))?;
        if source == target {
            return Err(tr("MyMemory 推测原文与目标语言相同，请切换语言或服务").into());
        }
        url.query_pairs_mut()
            .append_pair("q", text)
            .append_pair("langpair", &format!("{source}|{target}"));
        return Ok(Request {
            url,
            body: None,
            header: None,
        });
    }
    if text.chars().count() > 5000 {
        return Err(tr("单次翻译最多 5000 个字符，请分段翻译").into());
    }
    let key = key.map(str::trim).filter(|k| !k.is_empty());
    if key.is_some_and(|k| k.len() > 2560 || !k.bytes().all(|c| c.is_ascii_graphic())) {
        return Err(tr("密钥过长或含有无效字符，请检查翻译设置").into());
    }
    let mut header = None;
    let body = match provider {
        Provider::Google => {
            let key = key.ok_or_else(|| tr("请在超级面板设置中添加 Google Cloud 翻译密钥"))?;
            header = Some(("X-Goog-Api-Key", key.into()));
            json!({"q":text, "target":target, "format":"text"})
        }
        Provider::LibreTranslate => {
            let target = if target == "zh-CN" { "zh" } else { target };
            let mut data = json!({"q":text, "source":"auto", "target":target, "format":"text"});
            if let Some(value) = key {
                data["api_key"] = value.into();
            }
            data
        }
        Provider::Custom => {
            header = key.map(|value| ("Authorization", format!("Bearer {value}")));
            json!({"text":text, "source":"auto", "target":target})
        }
        Provider::MyMemory => unreachable!("MyMemory 请求在上面单独构造"),
    };
    Ok(Request {
        url,
        body: Some(body),
        header,
    })
}

// MyMemory 需要显式指定源语言。先检查假名和韩文，避免把混用汉字的文本判成中文。
pub(super) fn guess_source(text: &str) -> Option<&'static str> {
    let (mut han, mut letters, mut latin) = (0, 0, false);
    for c in text.chars().take(2000) {
        match c {
            '\u{3041}'..='\u{30ff}' | '\u{ff66}'..='\u{ff9f}' => return Some("ja"),
            '\u{ac00}'..='\u{d7a3}' | '\u{1100}'..='\u{11ff}' | '\u{3131}'..='\u{318e}' => {
                return Some("ko");
            }
            '\u{3400}'..='\u{4dbf}' | '\u{4e00}'..='\u{9fff}' | '\u{20000}'..='\u{2ebef}' => {
                han += 1;
            }
            _ if c.is_alphabetic() => {
                letters += 1;
                latin |= c.is_ascii_alphabetic();
            }
            _ => (),
        }
    }
    if han * 3 > letters {
        Some("zh-CN")
    } else if latin {
        Some("en")
    } else {
        None
    }
}

pub(super) fn read(provider: Provider, bytes: &[u8]) -> Result<String, String> {
    let invalid = tr("翻译服务未返回有效译文，请检查接口配置");
    let data: Value = serde_json::from_slice(bytes).map_err(|_| invalid)?;
    if !data["error"].is_null() && data["error"] != false {
        return Err(tr("翻译服务报告错误，请检查密钥和服务配置").into());
    }
    let value = match provider {
        Provider::Google => &data["data"]["translations"][0]["translatedText"],
        Provider::MyMemory => {
            let status = &data["responseStatus"];
            if data["quotaFinished"] == true || status == 429 || status == "429" {
                return Err(tr("MyMemory 今日额度已用完，请稍后重试或更换服务").into());
            }
            if status != 200 && status != "200" {
                return Err(tr("MyMemory 未能翻译这段文字，请检查语言或更换服务").into());
            }
            &data["responseData"]["translatedText"]
        }
        Provider::LibreTranslate => &data["translatedText"],
        Provider::Custom => ["translatedText", "translation", "text"]
            .iter()
            .map(|field| &data[*field])
            .find(|value| value.is_string())
            .ok_or(invalid)?,
    };
    let text = value
        .as_str()
        .filter(|s| !s.trim().is_empty())
        .ok_or(invalid)?;
    if text.chars().count() > 20_000 {
        return Err(tr("译文过长，请分段翻译").into());
    }
    Ok(text.to_owned())
}
