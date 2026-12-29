//! 只读取当前连接。所有平台调用在工作线程执行，凭据不得用于日志或历史记录。
#[cfg(target_os = "macos")]
mod macos;
#[cfg(target_os = "macos")]
use macos as platform;
#[cfg(windows)]
mod windows;
#[cfg(windows)]
use windows as platform;

/// 只在 Wi-Fi 分享模式尝试填入名称。未连接或无权限时保留手填入口。
pub fn current_ssid() -> Result<String, String> {
    platform::current_ssid()
        .and_then(validate_name)
        .map_err(crate::localize_error)
}

/// 用户主动点击读取后，允许系统显示获取当前网络名称所需的授权提示。
pub fn request_ssid() -> Result<String, String> {
    #[cfg(target_os = "macos")]
    return platform::request_ssid()
        .and_then(validate_name)
        .map_err(crate::localize_error);
    #[cfg(windows)]
    current_ssid()
}

/// 用户主动请求后才能调用。只接受与当前连接精确一致的名称，失败时可改为手填。
pub fn current_password(ssid: &str) -> Result<String, String> {
    read_password(ssid).map_err(crate::localize_error)
}

fn read_password(ssid: &str) -> Result<String, String> {
    validate_name(ssid.to_owned())?;
    let password = platform::current_password(ssid)?;
    if password.is_empty() || password.len() > 64 || password.contains(['\0', '\r', '\n']) {
        return Err("当前网络没有可用的共享密码，请手动输入".into());
    }
    Ok(password)
}

fn validate_name(name: String) -> Result<String, String> {
    if name.is_empty() || name.len() > 32 || name.contains(['\0', '\r', '\n']) {
        return Err("当前 Wi-Fi 名称无法用于二维码，请手动输入".into());
    }
    Ok(name)
}

#[test]
fn preserve_ssid_spaces_and_check_byte_length_before_accessing_credentials() {
    let name = " 测试网络 ".to_owned();
    assert_eq!(validate_name(name.clone()), Ok(name));
    for invalid in ["".into(), "换行\n".into(), "名".repeat(11)] {
        assert!(validate_name(invalid).is_err());
    }
}
