//! 用户主动获取的模型目录。只使用已校验的服务地址，翻页只接受游标，绝不跟随服务端提供的链接。
use super::{Endpoint, Format, Request, endpoint::model_id, transport};
use rtools_i18n::tr;
use serde_json::Value;
use std::{
    collections::{BTreeSet, HashSet},
    sync::atomic::{AtomicBool, Ordering},
    time::{Duration, Instant},
};
use url::Url;

#[cfg(test)]
mod network;
#[cfg(test)]
mod tests;

const MAX_PAGES: usize = 20;
const MAX_MODELS: usize = 5000;
const TIMEOUT: Duration = Duration::from_secs(20);
const INVALID: &str = "服务没有返回有效的模型列表，请检查接口格式或手动填写模型 ID";
const EXCESS: &str = "服务返回的模型列表过长，请手动填写模型 ID";
const TIMEOUT_ERROR: &str = "获取模型列表超时，请稍后重试";

/// 只验证接口格式和地址，无须预先填写模型。与翻译请求共用原地址的凭据标识。
pub fn model_account(format: Format, endpoint: &str) -> Result<String, String> {
    Ok(Endpoint::new(format, endpoint)?.account())
}

/// 仅从所选服务读取模型 ID，在工作线程调用，不发送翻译内容或模型提示。
/// 若接口不受支持、请求被取消、分页异常或没有候选模型，返回不含服务端内容的提示。
pub fn list_models(
    format: Format,
    endpoint: &str,
    key: Option<&str>,
    cancelled: &AtomicBool,
) -> Result<Vec<String>, String> {
    let base = Endpoint::new(format, endpoint)?.models();
    let header = format.header(key)?;
    let deadline = Instant::now() + TIMEOUT;
    let mut models = BTreeSet::new();
    let mut seen = HashSet::new();
    let mut cursor = None;
    for _ in 0..MAX_PAGES {
        let timeout = remaining(deadline, cancelled)?;
        let request = Request {
            url: page_url(format, base.clone(), cursor.as_deref()),
            header: header.clone(),
            body: None,
        };
        let bytes = transport::models(request, timeout, format == Format::Claude)?;
        remaining(deadline, cancelled)?;
        let next = parse_page(format, &bytes, &mut models)?;
        let Some(token) = next else {
            if models.is_empty() {
                return Err(tr("没有可选模型，请检查授权或手动填写模型 ID").into());
            }
            return Ok(models.into_iter().collect());
        };
        if !seen.insert(token.clone()) {
            return Err(tr("模型服务返回了重复的分页标记，请手动填写模型 ID").into());
        }
        cursor = Some(token);
    }
    Err(tr(EXCESS).into())
}

fn remaining(deadline: Instant, cancelled: &AtomicBool) -> Result<Duration, String> {
    if cancelled.load(Ordering::Acquire) {
        return Err(tr("已取消").into());
    }
    deadline
        .checked_duration_since(Instant::now())
        .filter(|d| !d.is_zero())
        .ok_or_else(|| tr(TIMEOUT_ERROR).into())
}

fn page_url(format: Format, mut url: Url, cursor: Option<&str>) -> Url {
    let parameter = match format {
        Format::Gemini => {
            url.query_pairs_mut().append_pair("pageSize", "100");
            "pageToken"
        }
        Format::Claude => {
            url.query_pairs_mut().append_pair("limit", "100");
            "after_id"
        }
        // 兼容只接受无参数 GET /models 的中转站和 Ollama。
        Format::Chat | Format::Responses => "after",
    };
    if let Some(token) = cursor {
        url.query_pairs_mut().append_pair(parameter, token);
    }
    url
}

fn parse_page(
    format: Format,
    bytes: &[u8],
    models: &mut BTreeSet<String>,
) -> Result<Option<String>, String> {
    let payload: Value = serde_json::from_slice(bytes).map_err(|_| tr(INVALID))?;
    if !payload["error"].is_null() {
        return Err(tr(INVALID).into());
    }
    let collection = if format == Format::Gemini {
        "models"
    } else {
        "data"
    };
    let entries = payload[collection].as_array().ok_or_else(|| tr(INVALID))?;
    for entry in entries {
        if let Some(id) = candidate(format, entry) {
            models.insert(id.into());
            if models.len() > MAX_MODELS {
                return Err(tr(EXCESS).into());
            }
        }
    }
    if format == Format::Gemini {
        match &payload["nextPageToken"] {
            Value::Null => Ok(None),
            Value::String(token) if token.is_empty() => Ok(None),
            token => cursor(token).map(Some),
        }
    } else {
        match &payload["has_more"] {
            Value::Null | Value::Bool(false) => Ok(None),
            Value::Bool(true) => cursor(&payload["last_id"]).map(Some),
            _ => Err(tr(INVALID).into()),
        }
    }
}

fn cursor(value: &Value) -> Result<String, String> {
    let token = value.as_str().ok_or_else(|| tr(INVALID))?;
    if token.trim().is_empty() || token.len() > 1024 || token.chars().any(char::is_control) {
        return Err(tr(INVALID).into());
    }
    Ok(token.to_owned())
}

fn candidate(format: Format, entry: &Value) -> Option<&str> {
    let raw = if format == Format::Gemini {
        if !entry["supportedGenerationMethods"]
            .as_array()?
            .iter()
            .any(|v| v == "generateContent")
        {
            return None;
        }
        entry["name"].as_str()?
    } else {
        entry["id"].as_str()?
    };
    if raw.chars().any(|c| c.is_whitespace() || c.is_control()) {
        return None;
    }
    model_id(format, raw).ok()
}
