//! HTTPS 授权与重放日志只在 Rust 侧维护，脚本拿不到可修改的来源列表。
mod transport;

use crate::session::Grant;
use boa_engine::{
    Context, JsNativeError, JsResult, JsString, JsValue, NativeFunction, js_string,
    property::Attribute,
};
use rtools_i18n::tr;
use serde::{Deserialize, Serialize};
use sha2::{Digest, Sha256};
use std::cell::RefCell;

const MAX_REQUESTS: usize = 4;
const DENIED: &str = "本次运行未授权网络请求";

#[derive(Clone, Default, Serialize, Deserialize)]
pub(super) struct Log {
    entries: Vec<Entry>,
}

#[derive(Clone, Serialize, Deserialize)]
struct Entry {
    key: [u8; 32],
    result: Result<String, String>,
}

struct Client {
    origins: Vec<String>,
    log: Log,
    cursor: usize,
}

impl Client {
    fn call(
        &mut self,
        url: &str,
        body: Option<&str>,
        send: impl FnOnce(&[String], &str, Option<&str>) -> Result<String, String>,
    ) -> Result<String, String> {
        let key: [u8; 32] = Sha256::new()
            .chain_update(url.len().to_le_bytes())
            .chain_update(url)
            .chain_update([u8::from(body.is_some())])
            .chain_update(body.unwrap_or_default())
            .finalize()
            .into();
        // 每次点击都会重新执行入口和上一步回调。相同请求只发送一次，
        // 失败也缓存，因为超时不意味着服务端没有执行 POST。
        if let Some(entry) = self.log.entries[..self.cursor]
            .iter()
            .find(|e| e.key == key)
        {
            return entry.result.clone();
        }
        if let Some(previous) = self.log.entries.get(self.cursor) {
            if previous.key != key {
                return Err(tr("网络请求与操作历史不一致，请重新运行").into());
            }
            self.cursor += 1;
            return previous.result.clone();
        }
        if self.cursor >= MAX_REQUESTS {
            return Err(tr("每次运行最多发起 4 个不同的网络请求").into());
        }
        let result = send(&self.origins, url, body);
        self.log.entries.push(Entry {
            key,
            result: result.clone(),
        });
        self.cursor += 1;
        result
    }
}

// 每个工作进程用单独线程执行一次脚本。Boa 的同步原生函数仅在此线程上调用。
thread_local! {
    static CLIENT: RefCell<Option<Client>> = const { RefCell::new(None) };
}

pub(super) fn with_client<T>(
    grant: Option<&Grant>,
    history: &Log,
    render: impl FnOnce() -> Result<T, String>,
) -> Result<(T, Log), String> {
    let Some(grant) = grant.filter(|g| !g.origins.is_empty()) else {
        return render().map(|view| (view, Log::default()));
    };
    CLIENT.replace(Some(Client {
        origins: grant.origins.clone(),
        log: history.clone(),
        cursor: 0,
    }));
    let result = render();
    let client = CLIENT.take().ok_or(tr(DENIED))?;
    Ok((result?, client.log))
}

fn argument(value: Option<&JsValue>, limit: usize) -> JsResult<String> {
    let s = value
        .and_then(JsValue::as_string)
        .filter(|s| s.len() <= limit)
        .ok_or_else(|| JsNativeError::typ().with_message(tr("请求参数无效或过长")))?;
    s.to_std_string().map_err(|_| {
        JsNativeError::typ()
            .with_message(tr("请求参数编码无效"))
            .into()
    })
}

fn request(_: &JsValue, args: &[JsValue], _: &mut Context) -> JsResult<JsValue> {
    let url = argument(args.first(), 8192)?;
    let body = args
        .get(1)
        .map(|v| argument(Some(v), 64 * 1024))
        .transpose()?;
    CLIENT
        .with_borrow_mut(|slot| {
            let client = slot.as_mut().ok_or(tr(DENIED))?;
            client.call(&url, body.as_deref(), transport::request)
        })
        .map(|text| JsString::from(text).into())
        .map_err(|message| JsNativeError::error().with_message(message).into())
}

pub(super) fn install(cx: &mut Context, grant: Option<&Grant>) -> JsResult<()> {
    let input = match grant {
        Some(g) => JsValue::from_json(&g.input, cx)?,
        None => JsValue::null(),
    };
    cx.register_global_property(js_string!("__rtoolsInput"), input, Attribute::empty())?;
    if grant.is_some_and(|g| !g.origins.is_empty()) {
        cx.register_global_builtin_callable(
            js_string!("__rtoolsRequest"),
            2,
            NativeFunction::from_fn_ptr(request),
        )?;
    }
    Ok(())
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn replay_reuses_success_and_failure_and_rejects_changed_posts() {
        let mut client = Client {
            origins: vec!["https://example.org".to_owned()],
            log: Log::default(),
            cursor: 0,
        };
        let url = "https://example.org/test";
        let first = client.call(url, Some("42"), |_, _, _| Ok("sent".into()));
        let failed = client.call(url, None, |_, _, _| Err("lost".into()));
        client.cursor = 0;
        assert!(client.call(url, Some("43"), |_, _, _| panic!()).is_err());
        assert_eq!(client.call(url, Some("42"), |_, _, _| panic!()), first);
        assert_eq!(client.call(url, Some("42"), |_, _, _| panic!()), first);
        assert_eq!(client.call(url, None, |_, _, _| panic!()), failed);
        assert!(
            client
                .call(url, Some("43"), |_, _, _| Ok("ok".into()))
                .is_ok()
        );
        assert!(
            client
                .call(url, Some("44"), |_, _, _| Ok("ok".into()))
                .is_ok()
        );
        assert!(client.call(url, Some("45"), |_, _, _| panic!()).is_err());
    }
}
