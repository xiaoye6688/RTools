//! 翻译和模型列表共用同一个服务地址。凭据始终按用户填写的地址分隔。
use super::Format;
use crate::{Provider, service_url};
use rtools_i18n::tr;
use sha2::{Digest, Sha256};
use url::Url;

const MISMATCH: &str = "完整接口路径与所选格式或模型不符，请检查接口地址";

pub(super) struct Endpoint {
    original: Url,
    format: Format,
    prefix: String,
    fixed_model: Option<String>,
}

impl Endpoint {
    pub(super) fn new(format: Format, address: &str) -> Result<Self, String> {
        let original = service_url(Provider::Custom, address)?;
        let path = original.path().trim_end_matches('/');
        let (prefix, fixed_model) = split_path(format, path)?;
        Ok(Self {
            original,
            format,
            prefix,
            fixed_model,
        })
    }

    pub(super) fn account(&self) -> String {
        let protocol = match self.format {
            Format::Chat => "chat",
            Format::Responses => "responses",
            Format::Claude => "claude",
            Format::Gemini => "gemini",
        };
        format!(
            "ai-{protocol}-{:x}",
            Sha256::digest(self.original.as_str().as_bytes())
        )
    }

    pub(super) fn validate_model<'a>(&self, model: &'a str) -> Result<&'a str, String> {
        let model = model_id(self.format, model)?;
        if self.fixed_model.as_deref().is_some_and(|id| id != model) {
            return Err(tr(MISMATCH).into());
        }
        Ok(model)
    }

    pub(super) fn generation(self, model: &str) -> Url {
        let suffix = match self.format {
            Format::Chat => "/chat/completions",
            Format::Responses => "/responses",
            Format::Claude => "/messages",
            Format::Gemini => &format!("/models/{model}:generateContent"),
        };
        self.route(suffix)
    }

    pub(super) fn models(self) -> Url {
        self.route("/models")
    }

    fn route(mut self, suffix: &str) -> Url {
        self.original.set_path(&format!("{}{suffix}", self.prefix));
        self.original
    }
}

// 完整地址只替换已知末尾路由。保留中转前缀、版本以及完整地址中有意省略的版本号。
fn split_path(format: Format, path: &str) -> Result<(String, Option<String>), String> {
    for (expected, suffix) in [
        (Format::Chat, "/chat/completions"),
        (Format::Responses, "/responses"),
        (Format::Claude, "/messages"),
    ] {
        if let Some(prefix) = path.strip_suffix(suffix) {
            if format != expected {
                return Err(tr(MISMATCH).into());
            }
            return Ok((prefix.into(), None));
        }
    }
    if let Some(route) = path.strip_suffix(":generateContent") {
        let (prefix, model) = route.rsplit_once("/models/").ok_or_else(|| tr(MISMATCH))?;
        if format != Format::Gemini || model.contains('/') {
            return Err(tr(MISMATCH).into());
        }
        return Ok((prefix.into(), Some(model_id(format, model)?.into())));
    }
    let last = path.rsplit('/').next().unwrap_or_default();
    let version = if last
        .strip_prefix('v')
        .is_some_and(|v| v.starts_with(|c: char| c.is_ascii_digit()))
    {
        ""
    } else if format == Format::Gemini {
        "/v1beta"
    } else {
        "/v1"
    };
    Ok((format!("{path}{version}"), None))
}

pub(super) fn model_id(format: Format, model: &str) -> Result<&str, String> {
    let model = model.trim();
    if model.is_empty() || model.len() > 256 || model.chars().any(char::is_control) {
        return Err(tr("请填写有效的模型 ID，最多 256 字节").into());
    }
    if format != Format::Gemini {
        return Ok(model);
    }
    // Gemini 模型是路径的一段，不能让它增加路径、替换目标主机或引入查询参数。
    let model = model.strip_prefix("models/").unwrap_or(model);
    if model.is_empty()
        || matches!(model, "." | "..")
        || !model
            .bytes()
            .all(|c| c.is_ascii_alphanumeric() || b"_-.".contains(&c))
    {
        return Err(tr("请填写 Gemini 模型名称，不要包含路径或参数").into());
    }
    Ok(model)
}
