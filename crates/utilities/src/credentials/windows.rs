//! 按当前 Windows 用户保存通用凭据，持久化范围仅为本机。

use super::{MAX_BYTES, SERVICE};
use rtools_i18n::{tr, trf};
use std::ptr::null_mut;
use windows_sys::Win32::{
    Foundation::{ERROR_ACCESS_DENIED, ERROR_NOT_FOUND, GetLastError},
    Security::Credentials::{
        CRED_MAX_CREDENTIAL_BLOB_SIZE, CRED_PERSIST_LOCAL_MACHINE, CRED_TYPE_GENERIC, CREDENTIALW,
        CredDeleteW, CredFree, CredReadW, CredWriteW,
    },
};

const _: () = assert!(MAX_BYTES <= CRED_MAX_CREDENTIAL_BLOB_SIZE as usize);

fn target(account: &str) -> Vec<u16> {
    format!("{SERVICE}:{account}")
        .encode_utf16()
        .chain([0])
        .collect()
}

fn failure(code: u32) -> String {
    if code == ERROR_ACCESS_DENIED {
        return tr("Windows 凭据管理器拒绝了请求，请检查访问权限").into();
    }
    trf!("无法访问 Windows 凭据管理器（{}）", code)
}

fn missing(code: u32) -> Result<(), String> {
    if code == ERROR_NOT_FOUND {
        Ok(())
    } else {
        Err(failure(code))
    }
}

pub(super) fn read(account: &str) -> Result<Option<Vec<u8>>, String> {
    let name = target(account);
    let mut result = null_mut();
    // SAFETY: name 以 NUL 结尾，输出指针在调用期间有效。成功时返回单块系统分配的缓冲区。
    if unsafe { CredReadW(name.as_ptr(), CRED_TYPE_GENERIC, 0, &mut result) } == 0 {
        // SAFETY: 在失败调用所在的线程上立即读取错误码。
        return missing(unsafe { GetLastError() }).map(|()| None);
    }
    // SAFETY: CredReadW 成功后各字段由 result 指向的同一内存块持有，直至 CredFree。
    let item = unsafe { result.as_ref() }.ok_or(tr("系统凭据读取失败"))?;
    let len = item.CredentialBlobSize as usize;
    let saved = if item.CredentialBlob.is_null() || !(1..=MAX_BYTES).contains(&len) {
        Err(tr("翻译密钥大小异常，请重新保存").into())
    } else {
        // SAFETY: 已检查非空和系统报告的长度，仅在缓冲区释放前复制该范围。
        Ok(Some(
            unsafe { std::slice::from_raw_parts(item.CredentialBlob, len) }.to_vec(),
        ))
    };
    // SAFETY: result 是 CredReadW 的返回块，内部指针不独立释放。
    unsafe { CredFree(result.cast()) };
    saved
}

pub(super) fn write(account: &str, value: &[u8]) -> Result<(), String> {
    let mut name = target(account);
    let credential = CREDENTIALW {
        Type: CRED_TYPE_GENERIC,
        TargetName: name.as_mut_ptr(),
        CredentialBlobSize: value.len() as u32,
        CredentialBlob: value.as_ptr().cast_mut(),
        Persist: CRED_PERSIST_LOCAL_MACHINE,
        ..Default::default()
    };
    // SAFETY: CredWriteW 仅读取输入结构，name 和已限长的 value 在同步调用期间始终有效。
    if unsafe { CredWriteW(&credential, 0) } == 0 {
        // SAFETY: 在失败调用所在的线程上立即读取错误码。
        return Err(failure(unsafe { GetLastError() }));
    }
    Ok(())
}

pub(super) fn remove(account: &str) -> Result<(), String> {
    let name = target(account);
    // SAFETY: name 经过标识校验、以 NUL 结尾且在调用期间有效。
    if unsafe { CredDeleteW(name.as_ptr(), CRED_TYPE_GENERIC, 0) } == 0 {
        // SAFETY: 在失败调用所在的线程上立即读取错误码。
        return missing(unsafe { GetLastError() });
    }
    Ok(())
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn target_is_terminated_and_not_found_is_distinct_from_denial() {
        assert_eq!(
            String::from_utf16(&target("sample")).unwrap(),
            "RTools.translation:sample\0"
        );
        assert_eq!(missing(ERROR_NOT_FOUND), Ok(()));
        assert!(missing(ERROR_ACCESS_DENIED).is_err());
    }
}
