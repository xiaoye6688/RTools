//! Narrow helpers for data conversion. No paths, URLs, object handles or host
//! callbacks cross this boundary. All values are copied into the Boa context.
use base64::{
    Engine,
    engine::general_purpose::{STANDARD, STANDARD_NO_PAD},
};
use boa_engine::{
    Context, JsArgs, JsNativeError, JsResult, JsString, JsValue, NativeFunction, js_string,
    object::builtins::{JsArrayBuffer, JsUint8Array},
    property::Attribute,
};
use chrono::{DateTime, Offset};
use chrono_tz::Tz;
use rtools_i18n::tr;

fn invalid() -> JsNativeError {
    JsNativeError::typ().with_message(tr("无效的参数或编码"))
}

fn encode(_: &JsValue, args: &[JsValue], cx: &mut Context) -> JsResult<JsValue> {
    let text = args
        .get_or_undefined(0)
        .to_string(cx)?
        .to_std_string_lossy();
    Ok(JsUint8Array::from_iter(text.bytes(), cx)?.into())
}

fn decode(_: &JsValue, args: &[JsValue], cx: &mut Context) -> JsResult<JsValue> {
    let bytes =
        JsUint8Array::from_object(args.get_or_undefined(0).as_object().ok_or_else(invalid)?)?;
    let begin = bytes.byte_offset(cx)?;
    let end = begin
        .checked_add(bytes.byte_length(cx)?)
        .ok_or_else(invalid)?;
    let buffer = JsArrayBuffer::from_object(bytes.buffer(cx)?.as_object().ok_or_else(invalid)?)?;
    let data = buffer.data().ok_or_else(invalid)?;
    let data = data.get(begin..end).ok_or_else(invalid)?;
    let text = String::from_utf8_lossy(data);
    if args.get_or_undefined(1).to_boolean() && matches!(text, std::borrow::Cow::Owned(_)) {
        return Err(invalid().into());
    }
    Ok(JsString::from(text.trim_start_matches('\u{feff}')).into())
}

fn btoa(_: &JsValue, args: &[JsValue], cx: &mut Context) -> JsResult<JsValue> {
    let text = args
        .get_or_undefined(0)
        .to_string(cx)?
        .to_std_string_lossy();
    let bytes: Vec<u8> = text
        .chars()
        .map(u8::try_from)
        .collect::<Result<_, _>>()
        .map_err(|_| invalid())?;
    Ok(JsString::from(STANDARD.encode(bytes)).into())
}

fn atob(_: &JsValue, args: &[JsValue], cx: &mut Context) -> JsResult<JsValue> {
    let mut text = args
        .get_or_undefined(0)
        .to_string(cx)?
        .to_std_string_lossy();
    text.retain(|c| !c.is_ascii_whitespace());
    let bytes = STANDARD
        .decode(&text)
        .or_else(|_| STANDARD_NO_PAD.decode(text))
        .map_err(|_| invalid())?;
    let binary: String = bytes.into_iter().map(char::from).collect();
    Ok(JsString::from(binary).into())
}

fn random_bytes(_: &JsValue, args: &[JsValue], cx: &mut Context) -> JsResult<JsValue> {
    let count = args
        .get_or_undefined(0)
        .as_i32()
        .filter(|n| (0..=65536).contains(n))
        .ok_or_else(invalid)?;
    let mut bytes = vec![0u8; count as usize];
    getrandom::fill(&mut bytes).map_err(|_| invalid())?;
    Ok(JsUint8Array::from_iter(bytes, cx)?.into())
}

fn offset(_: &JsValue, args: &[JsValue], _: &mut Context) -> JsResult<JsValue> {
    let zone = args
        .get_or_undefined(0)
        .as_string()
        .ok_or_else(invalid)?
        .to_std_string_lossy()
        .parse::<Tz>()
        .map_err(|_| invalid())?;
    let ms = args
        .get_or_undefined(1)
        .as_number()
        .filter(|n| n.is_finite())
        .ok_or_else(invalid)?;
    let time = DateTime::from_timestamp_millis(ms as i64).ok_or_else(invalid)?;
    Ok(time
        .with_timezone(&zone)
        .offset()
        .fix()
        .local_minus_utc()
        .into())
}

pub(super) fn install(cx: &mut Context) -> JsResult<()> {
    let zone = iana_time_zone::get_timezone()
        .ok()
        .filter(|s| s.parse::<Tz>().is_ok())
        .unwrap_or_else(|| "UTC".to_owned());
    cx.register_global_property(
        js_string!("__timeZone"),
        JsString::from(zone),
        Attribute::empty(),
    )?;
    for (name, arity, callback) in [
        ("__encodeUtf8", 1, NativeFunction::from_fn_ptr(encode)),
        ("__decodeUtf8", 2, NativeFunction::from_fn_ptr(decode)),
        ("__zoneOffset", 2, NativeFunction::from_fn_ptr(offset)),
        (
            "__randomBytes",
            1,
            NativeFunction::from_fn_ptr(random_bytes),
        ),
        ("btoa", 1, NativeFunction::from_fn_ptr(btoa)),
        ("atob", 1, NativeFunction::from_fn_ptr(atob)),
    ] {
        cx.register_global_builtin_callable(JsString::from(name), arity, callback)?;
    }
    Ok(())
}
