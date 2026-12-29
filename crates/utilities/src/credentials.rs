//! 翻译服务的系统凭据。只在工作线程调用，系统可能要求用户授权。
//! 调用方使用服务标识和端点摘要作为账户名，不要传入完整网址或密钥。

use rtools_i18n::{tr, trf};
#[cfg(target_os = "macos")]
mod macos;
#[cfg(target_os = "macos")]
use macos as platform;
#[cfg(windows)]
mod windows;
#[cfg(windows)]
use windows as platform;

#[cfg(any(windows, target_os = "macos"))]
const SERVICE: &str = "RTools.translation";
// 两个平台统一遵循 Windows 通用凭据的字节数限制。
const MAX_BYTES: usize = 2560;

fn check_account(account: &str) -> Result<(), String> {
    if account.is_empty() || account.len() > 128 || !account.bytes().all(|c| c.is_ascii_graphic()) {
        return Err(tr("翻译服务凭据标识无效").into());
    }
    Ok(())
}

fn check_value(value: &str) -> Result<(), String> {
    if value.len() > MAX_BYTES {
        return Err(trf!("翻译密钥不能超过 {} 字节", MAX_BYTES));
    }
    if value.trim().is_empty() || value.chars().any(char::is_control) {
        return Err(tr("翻译密钥不能为空或包含控制字符").into());
    }
    Ok(())
}

/// 从当前用户的系统凭据中读取翻译密钥。仅在找不到该项时返回 `Ok(None)`。
pub fn read(account: &str) -> Result<Option<String>, String> {
    check_account(account)?;
    let Some(bytes) = platform::read(account)? else {
        return Ok(None);
    };
    let value = String::from_utf8(bytes).map_err(|_| tr("翻译密钥编码无效，请重新保存"))?;
    check_value(&value)?;
    Ok(Some(value))
}

/// 创建或替换当前服务的密钥。保存失败时不会回退到明文文件。
pub fn write(account: &str, value: &str) -> Result<(), String> {
    check_account(account)?;
    check_value(value)?;
    platform::write(account, value.as_bytes())
}

/// 仅删除指定服务的密钥。已不存在时也视为成功。
pub fn remove(account: &str) -> Result<(), String> {
    check_account(account)?;
    platform::remove(account)
}

#[cfg(not(any(windows, target_os = "macos")))]
mod platform {
    use rtools_i18n::tr;

    const UNAVAILABLE: &str = "当前平台不支持保存翻译密钥";

    pub(super) fn read(_: &str) -> Result<Option<Vec<u8>>, String> {
        Err(tr(UNAVAILABLE).into())
    }
    pub(super) fn write(_: &str, _: &[u8]) -> Result<(), String> {
        Err(tr(UNAVAILABLE).into())
    }
    pub(super) fn remove(_: &str) -> Result<(), String> {
        Err(tr(UNAVAILABLE).into())
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn account_rejects_truncation_and_nulls_before_platform_calls() {
        assert!(check_account("custom:0123456789abcdef").is_ok());
        assert!(check_account(&"a".repeat(128)).is_ok());
        for invalid in ["", " ", "bad\0label", "abc def", "二", &"a".repeat(129)] {
            assert!(check_account(invalid).is_err());
        }
    }

    #[test]
    fn validates_utf8_byte_limit_without_echoing_input() {
        let full = "é".repeat(MAX_BYTES / 2);
        assert!(check_value(&full).is_ok());
        assert!(check_value(&(full + "a")).is_err());
        for invalid in ["", "  ", "sample\r\ntext", "sample\0text"] {
            assert!(!check_value(invalid).unwrap_err().contains("sample"));
        }
    }
}
