use std::{
    path::{Component, Path, PathBuf, Prefix},
    ptr,
    sync::OnceLock,
};
use windows::{
    Win32::{
        Foundation::RPC_E_CHANGED_MODE,
        System::Com::{
            CLSCTX_INPROC_SERVER, CLSCTX_LOCAL_SERVER, COINIT_APARTMENTTHREADED, CoCreateInstance,
            CoInitializeEx, CoTaskMemFree, CoUninitialize,
        },
        UI::{
            Shell::{
                AO_NONE, ApplicationActivationManager, FOLDERID_System, FOLDERID_Windows,
                IApplicationActivationManager, KF_FLAG_DEFAULT, SHGetKnownFolderPath,
                SHOpenFolderAndSelectItems, SHParseDisplayName, ShellExecuteW,
            },
            WindowsAndMessaging::SW_SHOWNORMAL,
        },
    },
    core::{GUID, HSTRING, PWSTR, w},
};

mod catalog;
mod icons;
mod system;

pub use catalog::scan_apps;
pub use icons::icon_png;
pub use system::{legacy_system_app, system_apps};

/// A balanced apartment on the calling thread. Existing MTA clients own their
/// initialization and must not receive an extra CoUninitialize.
pub(super) struct Apartment(bool);
impl Apartment {
    pub(super) fn init() -> Option<Self> {
        let result = unsafe { CoInitializeEx(None, COINIT_APARTMENTTHREADED) };
        (result.is_ok() || result == RPC_E_CHANGED_MODE).then_some(Self(result.is_ok()))
    }
}
impl Drop for Apartment {
    fn drop(&mut self) {
        if self.0 {
            unsafe { CoUninitialize() };
        }
    }
}

/// Ownership of the COM-allocated, NUL-terminated string is transferred here.
unsafe fn take_wide(value: PWSTR) -> Option<String> {
    if value.is_null() {
        return None;
    }
    let text = unsafe { value.to_string() }.ok();
    unsafe { CoTaskMemFree(Some(value.0.cast())) };
    text
}

fn known_folder(id: &GUID) -> Option<PathBuf> {
    unsafe { take_wide(SHGetKnownFolderPath(id, KF_FLAG_DEFAULT, None).ok()?).map(PathBuf::from) }
}

const APPS_PREFIX: &str = "shell:AppsFolder\\";

fn valid_store_id(id: &str) -> bool {
    id.len() <= 256
        && id.split_once('!').is_some_and(|(package, app)| {
            !package.is_empty() && !app.is_empty() && !app.contains('!')
        })
        && !id.contains("..")
        && id
            .bytes()
            .all(|byte| byte.is_ascii_alphanumeric() || b"._-!".contains(&byte))
}

fn allowed(target: &str) -> bool {
    if let Some(id) = target.strip_prefix(APPS_PREFIX) {
        return valid_store_id(id);
    }
    let path = Path::new(target);
    if !path.is_absolute() {
        return system::known_virtual(target);
    }
    // Reject Win32 device namespaces before probing the filesystem. Local,
    // UNC and verbatim disk paths remain valid for user-selected files.
    let Some(Component::Prefix(prefix)) = path.components().next() else {
        return false;
    };
    match prefix.kind() {
        Prefix::Disk(_) | Prefix::VerbatimDisk(_) => path.exists(),
        Prefix::UNC(server, _) | Prefix::VerbatimUNC(server, _) => {
            server != "." && server != "?" && path.exists()
        }
        _ => false,
    }
}

pub fn open(target: &str) -> Result<(), String> {
    if !allowed(target) {
        return Err(rtools_i18n::tr("应用或文件已失效，请刷新列表").into());
    }
    let _com = Apartment::init().ok_or_else(|| rtools_i18n::tr("Windows Shell 初始化失败"))?;
    if let Some(id) = target.strip_prefix(APPS_PREFIX) {
        // Ask Windows to activate the package directly. Some packaged desktop
        // apps only implement a Shell verb, so retain the normal Shell fallback.
        if activate_package(id).is_ok() {
            return Ok(());
        }
    }
    let result = if target == system::ENVIRONMENT {
        // The executable, working directory and argument are all fixed.
        let file = HSTRING::from(system_dir().join("rundll32.exe").as_os_str());
        let dir = HSTRING::from(system_dir().as_os_str());
        unsafe {
            ShellExecuteW(
                None,
                None,
                &file,
                w!("sysdm.cpl,EditEnvironmentVariables"),
                &dir,
                SW_SHOWNORMAL,
            )
        }
    } else {
        // Use the default verb. Windows handles existing .lnk arguments and
        // elevation requirements without interpreting target as a command.
        let value = HSTRING::from(target);
        unsafe { ShellExecuteW(None, None, &value, None, None, SW_SHOWNORMAL) }
    };
    let status = result.0 as isize;
    if status > 32 {
        Ok(())
    } else {
        Err(rtools_i18n::trf!(
            "Windows 无法打开该项目（错误 {}）",
            status
        ))
    }
}

fn activate_package(id: &str) -> windows::core::Result<u32> {
    unsafe {
        let manager: IApplicationActivationManager = CoCreateInstance(
            &ApplicationActivationManager,
            None,
            CLSCTX_LOCAL_SERVER | CLSCTX_INPROC_SERVER,
        )?;
        manager.ActivateApplication(&HSTRING::from(id), None, AO_NONE)
    }
}

pub fn reveal(target: &str) -> Result<(), String> {
    if !allowed(target) || system::known_virtual(target) {
        return Err(rtools_i18n::tr("项目没有可显示的文件位置").into());
    }
    let _com = Apartment::init().ok_or_else(|| rtools_i18n::tr("Windows Shell 初始化失败"))?;
    let mut pidl = ptr::null_mut();
    let value = HSTRING::from(target);
    unsafe {
        SHParseDisplayName(&value, None, &mut pidl, 0, None).map_err(|e| e.to_string())?;
        if pidl.is_null() {
            return Err(rtools_i18n::tr("文件位置不可用").into());
        }
        let result = SHOpenFolderAndSelectItems(pidl, None, 0);
        CoTaskMemFree(Some(pidl.cast()));
        result.map_err(|e| e.to_string())
    }
}

fn windows_dir() -> &'static Path {
    static ROOT: OnceLock<PathBuf> = OnceLock::new();
    ROOT.get_or_init(|| {
        known_folder(&FOLDERID_Windows).unwrap_or_else(|| PathBuf::from(r"C:\Windows"))
    })
}

fn system_dir() -> &'static Path {
    static SYSTEM: OnceLock<PathBuf> = OnceLock::new();
    SYSTEM.get_or_init(|| {
        known_folder(&FOLDERID_System).unwrap_or_else(|| windows_dir().join("System32"))
    })
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn store_target_must_be_one_package_and_app_id() {
        assert!(allowed(
            r"shell:AppsFolder\Microsoft.WindowsTerminal_8wekyb3d8bbwe!App"
        ));
        for invalid in [
            "",
            "pkg",
            "pkg!",
            "!app",
            "p!a!b",
            "..!app",
            r"pkg!..\bin",
            "pkg!x y",
            "pkg!app&other",
            "id!app\"argument",
            "pkg!app:uri",
            "包!应用",
        ] {
            assert!(!allowed(&format!("{APPS_PREFIX}{invalid}")), "{invalid:?}");
        }
        assert!(!valid_store_id(&format!("pkg!{}", "a".repeat(260))));
    }

    #[test]
    fn no_raw_shell_commands_or_arbitrary_uris() {
        for invalid in [
            "cmd.exe /C anything",
            "file:///C:/Windows",
            "ms-settings:display?param=value",
            "ms-settings:startupapps?extra=1",
            "ms-settings:unknown",
            "shell:startup",
            r"shell:MyComputerFolder\..",
            "https://example.test",
            r"\\.\PhysicalDrive0",
            r"\\?\GLOBALROOT\Device",
            r"\\.\pipe\name",
            "//./PhysicalDrive0",
            r".\relative.exe",
            "ztools:environment-variables --extra",
        ] {
            assert!(!allowed(invalid), "{invalid:?}");
        }
        assert!(allowed("ms-settings:display"));
        assert!(allowed("ms-settings:startupapps"));
        assert!(allowed(system::ENVIRONMENT));
    }
}
