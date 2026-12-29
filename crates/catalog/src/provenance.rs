//! 保留下载来源，打开文件时由操作系统执行正常的安全检查。

use std::path::Path;

/// 为已校验的本地临时文件写入系统下载标记。传入公开的原始 HTTPS 下载地址。
/// 文件不是常规文件、来源不合法或系统拒绝写入时返回错误，调用方应停止发布该文件。
pub fn mark(path: &Path, url: &str) -> Result<(), String> {
    if !path.symlink_metadata().is_ok_and(|m| m.is_file()) {
        return Err("下载临时文件无效".into());
    }
    // 忽略临时请求参数，避免签名和令牌进入系统来源记录。
    let source = url.split_once(['?', '#']).map_or(url, |(base, _)| base);
    let host = source
        .strip_prefix("https://")
        .and_then(|s| s.split('/').next());
    if host.is_none_or(|h| h.is_empty() || h.contains('@')) || source.contains(char::is_control) {
        return Err("下载来源无效".into());
    }
    write_marker(path, source)
}

#[cfg(target_os = "macos")]
fn write_marker(path: &Path, source: &str) -> Result<(), String> {
    use objc2::{rc::autoreleasepool, runtime::AnyObject};
    use objc2_core_services::{
        kLSQuarantineDataURLKey, kLSQuarantineTypeKey, kLSQuarantineTypeWebDownload,
    };
    use objc2_foundation::{NSDictionary, NSString, NSURL, NSURLQuarantinePropertiesKey};

    autoreleasepool(|_| {
        let file = NSURL::from_file_path(path).ok_or("下载文件路径无效")?;
        let url = NSURL::URLWithString(&NSString::from_str(source)).ok_or("下载来源无效")?;
        // SAFETY: 系统的隔离属性常量在进程内始终有效。按 LSQuarantine.h 的类型要求，
        // 字典同时持有网页下载类型 NSString 和来源 NSURL，直到同步设置属性结束。
        unsafe {
            let keys: [&NSString; 2] = [
                kLSQuarantineTypeKey.as_ref(),
                kLSQuarantineDataURLKey.as_ref(),
            ];
            let kind: &NSString = kLSQuarantineTypeWebDownload.as_ref();
            let properties = NSDictionary::<NSString, AnyObject>::from_slices(&keys, &[kind, &url]);
            file.setResourceValue_forKey_error(Some(&properties), NSURLQuarantinePropertiesKey)
                .map_err(|_| "macOS 无法标记下载来源".into())
        }
    })
}

#[cfg(windows)]
fn write_marker(path: &Path, source: &str) -> Result<(), String> {
    // 使用文件的 NTFS 备用数据流，不修改安装包的内容。
    let mut stream = path.as_os_str().to_os_string();
    stream.push(":Zone.Identifier");
    let marker = format!("[ZoneTransfer]\r\nZoneId=3\r\nHostUrl={source}\r\n");
    std::fs::write(stream, marker)
        .map_err(|_| "Windows 无法标记下载来源，请使用 NTFS 下载目录".into())
}

#[cfg(not(any(windows, target_os = "macos")))]
fn write_marker(_: &Path, _: &str) -> Result<(), String> {
    Err("当前系统不支持标记下载来源".into())
}

#[cfg(all(test, any(windows, target_os = "macos")))]
mod tests {
    use super::*;
    use std::{fs, io::Write};

    #[test]
    fn download_mark_preserves_the_payload() {
        let path = std::env::temp_dir().join(format!("rtools-mark-{}.tmp", std::process::id()));
        let mut file = fs::File::create_new(&path).unwrap();
        file.write_all(b"fixture").unwrap();
        assert!(mark(&path, "https://example.org/\r\nZoneId=0").is_err());
        let result = mark(&path, "https://example.org/file?token=private#fragment");
        let payload = fs::read(&path);
        #[cfg(target_os = "macos")]
        let marker = std::process::Command::new("/usr/bin/xattr")
            .args(["-p", "com.apple.quarantine"])
            .arg(&path)
            .output();
        #[cfg(windows)]
        let marker = fs::read_to_string(format!("{}:Zone.Identifier", path.display()));
        drop(file);
        fs::remove_file(path).unwrap();
        result.unwrap();
        assert_eq!(payload.unwrap(), b"fixture");
        #[cfg(target_os = "macos")]
        assert!(!marker.unwrap().stdout.is_empty());
        #[cfg(windows)]
        assert_eq!(
            marker.unwrap(),
            "[ZoneTransfer]\r\nZoneId=3\r\nHostUrl=https://example.org/file\r\n"
        );
    }
}
