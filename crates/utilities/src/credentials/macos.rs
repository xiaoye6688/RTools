//! 只使用通用密码项。系统授权提示和钥匙串锁定由 macOS 处理。

use super::SERVICE;
use rtools_i18n::{tr, trf};
use security_framework::{
    base::Error,
    passwords::{PasswordOptions, delete_generic_password, generic_password, set_generic_password},
};
use security_framework_sys::base::{errSecAuthFailed, errSecItemNotFound};

fn failure(error: Error) -> String {
    let code = error.code();
    if code == errSecAuthFailed {
        return tr("钥匙串拒绝了请求，请核对 RTools 的访问权限").into();
    }
    trf!("无法访问 macOS 钥匙串，请检查解锁状态和授权（{}）", code)
}

fn optional<T>(result: Result<T, Error>) -> Result<Option<T>, String> {
    match result {
        Ok(value) => Ok(Some(value)),
        Err(error) if error.code() == errSecItemNotFound => Ok(None),
        Err(error) => Err(failure(error)),
    }
}

pub(super) fn read(account: &str) -> Result<Option<Vec<u8>>, String> {
    let query = PasswordOptions::new_generic_password(SERVICE, account);
    optional(generic_password(query))
}

pub(super) fn write(account: &str, value: &[u8]) -> Result<(), String> {
    set_generic_password(SERVICE, account, value).map_err(failure)
}

pub(super) fn remove(account: &str) -> Result<(), String> {
    optional(delete_generic_password(SERVICE, account)).map(|_| ())
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn denied_access_is_distinct_from_missing_entry() {
        assert_eq!(optional(Ok(12)), Ok(Some(12)));
        assert_eq!(
            optional::<()>(Err(Error::from_code(errSecItemNotFound))),
            Ok(None)
        );
        assert!(optional::<()>(Err(Error::from_code(errSecAuthFailed))).is_err());
    }
}
