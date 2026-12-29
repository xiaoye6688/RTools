//! 服务调用不重定向，不把请求地址、密钥、选文或远端错误详情放进提示。

use crate::protocol::Request;
use rtools_i18n::{tr, trf};
use std::time::Duration;
use ureq::{
    RequestBuilder,
    http::HeaderValue,
    tls::{RootCerts, TlsConfig, TlsProvider},
};

const MAX_RESPONSE: u64 = 256 * 1024;

pub(super) fn send(request: Request) -> Result<Vec<u8>, String> {
    exchange(request, Duration::from_secs(15), false, MAX_RESPONSE)
}

pub(super) fn send_ai(request: Request, anthropic: bool) -> Result<Vec<u8>, String> {
    exchange(request, Duration::from_secs(45), anthropic, MAX_RESPONSE)
}

pub(super) fn models(
    request: Request,
    timeout: Duration,
    anthropic: bool,
) -> Result<Vec<u8>, String> {
    // 兼容服务未必支持分页，有些模型列表包含大量上下文和价格等额外字段。
    exchange(request, timeout, anthropic, 2 * 1024 * 1024)
}

fn authenticated<B>(
    mut builder: RequestBuilder<B>,
    header: Option<(&'static str, String)>,
    anthropic: bool,
) -> Result<RequestBuilder<B>, String> {
    if anthropic {
        builder = builder.header("anthropic-version", "2023-06-01");
    }
    if let Some((name, value)) = header {
        let mut header = HeaderValue::from_str(&value).map_err(|_| tr("密钥格式无效"))?;
        header.set_sensitive(true);
        builder = builder.header(name, header);
    }
    Ok(builder)
}

fn exchange(
    request: Request,
    timeout: Duration,
    anthropic: bool,
    limit: u64,
) -> Result<Vec<u8>, String> {
    let tls = TlsConfig::builder()
        .provider(TlsProvider::NativeTls)
        .root_certs(RootCerts::PlatformVerifier)
        .build();
    let mut builder = ureq::Agent::config_builder()
        .tls_config(tls)
        .https_only(request.url.scheme() == "https")
        .max_redirects(0)
        .timeout_global(Some(timeout));
    // 本机服务的凭据和文本不能经由外部代理转发。
    if super::is_local(&request.url) {
        builder = builder.proxy(None);
    }
    let agent = builder.build().new_agent();
    let url = request.url.as_str();
    let response = if let Some(body) = request.body {
        let post = agent.post(url).header("Content-Type", "application/json");
        authenticated(post, request.header, anthropic)?.send(body.to_string())
    } else {
        authenticated(agent.get(url), request.header, anthropic)?.call()
    };
    let mut response = response.map_err(|error| match error {
        ureq::Error::Timeout(_) => tr("服务请求超时，请稍后再试").to_string(),
        ureq::Error::StatusCode(401 | 403) => tr("翻译服务拒绝访问，请检查密钥和授权").into(),
        ureq::Error::StatusCode(429) => tr("请求过多或额度不足，请稍后再试").into(),
        ureq::Error::StatusCode(status) => trf!("翻译服务返回 HTTP {}", status),
        _ => tr("无法连接翻译服务，请检查网络、接口地址或系统证书").into(),
    })?;
    if response.status().is_redirection() {
        return Err(tr("翻译服务要求重定向，请直接填写最终接口地址").into());
    }
    if !response.status().is_success() {
        return Err(tr("翻译服务响应异常").into());
    }
    response
        .body_mut()
        .with_config()
        .limit(limit)
        .read_to_vec()
        .map_err(|_| tr("服务响应过大或传输中断").into())
}
