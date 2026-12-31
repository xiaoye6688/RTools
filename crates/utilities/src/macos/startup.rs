//! 登录时由 launchd 传入后台参数。保留 macOS 12 和未签名应用的用户级配置。
use crate::{AutoStartStatus, launch_agent::LaunchAgent};
use objc2::{available, rc::autoreleasepool};
use objc2_foundation::NSURL;
use objc2_service_management::{SMAppService, SMAppServiceStatus};
use rtools_i18n::tr;
use std::{env, path::Path};

fn agent() -> Result<LaunchAgent, String> {
    let home = env::home_dir().ok_or_else(|| tr("用户目录不可用").to_owned())?;
    let exe = env::current_exe().map_err(|e| e.to_string())?;
    LaunchAgent::new(&home, &exe)
}

fn approval(status: SMAppServiceStatus) -> AutoStartStatus {
    match status {
        SMAppServiceStatus::Enabled => AutoStartStatus::Enabled,
        SMAppServiceStatus::RequiresApproval => AutoStartStatus::RequiresApproval,
        // 新文件可能要到下次登录才被系统发现，不能据此宣称已启用或重复创建。
        _ => AutoStartStatus::Unconfirmed,
    }
}

/// 只读检查本程序的配置和 macOS 13 起的后台运行许可，配置冲突时返回错误。
pub fn auto_start_status() -> Result<AutoStartStatus, String> {
    let agent = agent()?;
    if !agent.registered()? {
        return Ok(AutoStartStatus::Disabled);
    }
    if !available!(macos = 13.0) {
        return Ok(AutoStartStatus::Enabled);
    }
    autoreleasepool(|_| {
        let url = NSURL::from_file_path(&agent.file).ok_or(tr("启动目录无效"))?;
        // SAFETY: 已检查系统版本，URL 对象由此作用域持有，调用只同步查询授权。
        Ok(approval(unsafe { SMAppService::statusForLegacyURL(&url) }))
    })
}

fn temporary_location(exe: &Path) -> bool {
    exe.components()
        .any(|c| c.as_os_str() == "AppTranslocation")
        || exe.starts_with("/Volumes/RTools/RTools.app")
}

pub(crate) fn write_auto_start(enabled: bool) -> Result<(), String> {
    if enabled && temporary_location(&env::current_exe().map_err(|e| e.to_string())?) {
        return Err(tr("请先将 RTools 拖到“应用程序”并从那里打开").into());
    }
    agent()?.write(enabled)
}

/// 用户点击时打开“登录项”设置，不更改系统许可。旧版系统没有该入口。
pub fn open_login_settings() -> Result<(), String> {
    if !available!(macos = 13.0) {
        return Err(tr("此工具暂不可用").into());
    }
    dispatch2::DispatchQueue::main().exec_async(|| {
        // SAFETY: 仅在受支持系统的主队列调用，无借用对象或返回值。
        unsafe { SMAppService::openSystemSettingsLoginItems() };
    });
    Ok(())
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn approval_is_distinct_from_pending_discovery_and_permission_denial() {
        use SMAppServiceStatus as Status;
        assert_eq!(approval(Status::Enabled), AutoStartStatus::Enabled);
        assert_eq!(
            approval(Status::RequiresApproval),
            AutoStartStatus::RequiresApproval
        );
        for pending in [Status::NotFound, Status::NotRegistered] {
            assert_eq!(approval(pending), AutoStartStatus::Unconfirmed);
        }
    }

    #[test]
    fn installer_and_translocated_paths_do_not_make_valid_login_items() {
        let path = "RTools.app/Contents/MacOS/rtools";
        for dir in [
            "/Volumes/RTools",
            "/private/var/folders/ab/AppTranslocation/id/d",
        ] {
            assert!(temporary_location(&Path::new(dir).join(path)));
        }
        assert!(!temporary_location(&Path::new("/Applications").join(path)));
    }
}
