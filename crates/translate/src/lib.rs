//! 超级面板的翻译接口。一次请求只访问所选服务，失败时不切换到其他提供方。

#![forbid(unsafe_code)]

pub mod ai;
mod protocol;
mod transport;

#[cfg(test)]
mod tests;

use rtools_i18n::tr;
use serde::{Deserialize, Serialize};
use sha2::{Digest, Sha256};
use url::{Host, Url};

/// Google 为 Cloud Translation Basic，MyMemory 为免密钥短文本服务。
#[derive(Default, Debug, Copy, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub enum Provider {
    #[default]
    Google,
    MyMemory,
    LibreTranslate,
    Custom,
}

/// 根据文字脚本在本地推测原文语言。拉丁字母只能提示英语，无法区分其他西文。
/// 仅用于界面建议，不应据此更改用户保存的目标语言。
pub fn source_hint(text: &str) -> Option<&'static str> {
    protocol::guess_source(text)
}

/// 智能目标语言只检查开头 2000 个字符。中文为主时选英语，否则选简体中文。
/// 与 MyMemory 的源语言判断共用规则，避免混合文本产生相同的源语言和目标语言。
pub fn smart_target(text: &str) -> &'static str {
    if source_hint(text) == Some("zh-CN") {
        "en"
    } else {
        "zh-CN"
    }
}

const GOOGLE: &str = "https://translation.googleapis.com/language/translate/v2";
const MEMORY: &str = "https://api.mymemory.translated.net/get";

/// 验证服务地址并生成系统凭据账户名。内置服务的地址固定，自定义服务按完整地址隔离。
pub fn account(provider: Provider, endpoint: &str) -> Result<String, String> {
    let url = service_url(provider, endpoint)?;
    let name = match provider {
        Provider::Google => "google",
        Provider::MyMemory => "mymemory",
        Provider::LibreTranslate => "libretranslate",
        Provider::Custom => "custom",
    };
    Ok(format!(
        "{name}-{:x}",
        Sha256::digest(url.as_str().as_bytes())
    ))
}

fn service_url(provider: Provider, endpoint: &str) -> Result<Url, String> {
    let address = match provider {
        Provider::Google => GOOGLE,
        Provider::MyMemory => MEMORY,
        _ => endpoint.trim(),
    };
    let invalid = tr("请填写完整的翻译接口地址，不含账号、密码、查询参数或片段");
    let (_, rest) = address.split_once("://").ok_or(invalid)?;
    let authority = rest.split('/').next().ok_or(invalid)?;
    if address.len() > 2048
        || address.contains(['\\', '?', '#'])
        || address.chars().any(|c| c.is_whitespace() || c.is_control())
        || authority.is_empty()
        || authority.contains('@')
    {
        return Err(invalid.into());
    }
    let url = Url::parse(address).map_err(|_| invalid)?;
    if !url.username().is_empty() || url.password().is_some() || url.port() == Some(0) {
        return Err(invalid.into());
    }
    if !url.has_host() || (url.scheme() != "https" && !(is_local(&url) && url.scheme() == "http")) {
        return Err(tr("翻译接口必须使用 HTTPS，仅本机回环地址允许 HTTP").into());
    }
    Ok(url)
}

fn is_local(url: &Url) -> bool {
    match url.host() {
        Some(Host::Ipv4(ip)) => ip.is_loopback(),
        Some(Host::Ipv6(ip)) => ip.is_loopback(),
        Some(Host::Domain("localhost")) => true,
        _ => false,
    }
}

/// 标为本地的服务仅可使用本机回环地址，远程兼容端点须单独选择。
pub fn require_local(endpoint: &str) -> Result<(), String> {
    if is_local(&service_url(Provider::Custom, endpoint)?) {
        Ok(())
    } else {
        Err(tr("Ollama 本地仅支持本机地址，远程服务请选择 OpenAI 兼容").into())
    }
}

/// 仅向用户选择的服务发送文本，不读取本机密钥或自动回退。调用方须在工作线程运行。
/// MyMemory 使用 GET，选文将出现在服务端请求路径中。其他提供方使用 JSON 请求体。
/// 服务拒绝、输入超限、网络或格式异常时返回不含密钥、地址或正文的提示。
pub fn translate(
    provider: Provider,
    endpoint: &str,
    key: Option<&str>,
    text: &str,
    target: &str,
) -> Result<String, String> {
    let url = service_url(provider, endpoint)?;
    let request = protocol::prepare(provider, url, key, text, target)?;
    let bytes = transport::send(request)?;
    protocol::read(provider, &bytes)
}
