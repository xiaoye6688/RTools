//! Windows 的启动项只作用于登录用户，不创建系统服务或请求提权。
use rtools_i18n::{tr, trf};
use std::{ffi::OsStr, os::windows::ffi::OsStrExt, path::Path, ptr::null_mut};
use windows_sys::Win32::{
    Foundation::{ERROR_FILE_NOT_FOUND, ERROR_SUCCESS},
    Storage::FileSystem::GetDiskFreeSpaceExW,
    System::{
        Registry::{
            HKEY, HKEY_CURRENT_USER, HKEY_LOCAL_MACHINE, REG_SZ, RRF_RT_REG_SZ, RegDeleteKeyValueW,
            RegGetValueW, RegSetKeyValueW,
        },
        SystemInformation::{GetTickCount64, GlobalMemoryStatusEx, MEMORYSTATUSEX},
    },
    UI::WindowsAndMessaging::{
        GetSystemMetrics, SM_CMONITORS, SM_CXVIRTUALSCREEN, SM_CYVIRTUALSCREEN,
    },
};

use super::{gib, logical_cores};

mod manifest;
mod screen;
pub(super) use manifest::{choose_plugin_files, choose_plugin_manifest};
pub(super) use screen::{capture, pick_color};

const STARTUP_KEY: &str = r"Software\Microsoft\Windows\CurrentVersion\Run";
const STARTUP_VALUE: &str = "RTools";

fn wide(text: &str) -> Vec<u16> {
    text.encode_utf16().chain([0]).collect()
}

fn registry_text(hive: HKEY, key: &str, value: &str) -> Result<Option<String>, String> {
    // 只查询短字符串。错误与值不存在分开处理，读取失败时不覆盖它。
    let mut buf = [0u16; 1024];
    let mut len = size_of_val(&buf) as u32;
    let result = unsafe {
        RegGetValueW(
            hive,
            wide(key).as_ptr(),
            wide(value).as_ptr(),
            RRF_RT_REG_SZ,
            null_mut(),
            buf.as_mut_ptr().cast(),
            &mut len,
        )
    };
    match result {
        ERROR_SUCCESS => {
            let units = buf.iter().position(|&u| u == 0).unwrap_or(buf.len());
            Ok(Some(String::from_utf16_lossy(&buf[..units])))
        }
        ERROR_FILE_NOT_FOUND => Ok(None),
        code => Err(trf!(
            "读取注册表失败：{}",
            std::io::Error::from_raw_os_error(code as i32)
        )),
    }
}

fn startup_command(exe: &Path) -> Result<String, String> {
    let path = exe.to_str().ok_or(tr("无法读取程序路径"))?;
    if !exe.is_absolute() || path.contains(['\0', '"']) {
        return Err(tr("开机启动需要有效的绝对路径").into());
    }
    let cmd = format!("\"{path}\" --background");
    // Windows Run 项的命令行长度受限。拒绝截断，避免启动错误的程序。
    if cmd.encode_utf16().count() > 260 {
        return Err(tr("程序路径过长，无法写入 Windows 启动项").into());
    }
    Ok(cmd)
}

fn current_command() -> Result<String, String> {
    startup_command(&std::env::current_exe().map_err(|e| e.to_string())?)
}

/// 查询当前可执行文件的登录启动项，不修改注册表。
pub fn auto_start_enabled() -> bool {
    matches!(
        (current_command(), registry_text(HKEY_CURRENT_USER, STARTUP_KEY, STARTUP_VALUE)),
        (Ok(cmd), Ok(Some(saved))) if cmd.eq_ignore_ascii_case(&saved)
    )
}

fn startup_change(current: Option<&str>, command: &str, enabled: bool) -> Result<bool, String> {
    if current.is_some_and(|text| !text.eq_ignore_ascii_case(command)) {
        return Err(tr("同名启动项已指向其他程序，请先在系统设置中检查").into());
    }
    Ok(current.is_some() != enabled)
}

/// 只在用户明确切换开机启动时调用。不会操作原版 ZTools 的注册表值。
pub fn set_auto_start(enabled: bool) -> Result<(), String> {
    let key = wide(STARTUP_KEY);
    let name = wide(STARTUP_VALUE);
    let current = registry_text(HKEY_CURRENT_USER, STARTUP_KEY, STARTUP_VALUE)?;
    let command = current_command()?;
    if !startup_change(current.as_deref(), &command, enabled)? {
        return Ok(());
    }
    let result = if enabled {
        let value = wide(&command);
        unsafe {
            RegSetKeyValueW(
                HKEY_CURRENT_USER,
                key.as_ptr(),
                name.as_ptr(),
                REG_SZ,
                value.as_ptr().cast(),
                size_of_val(value.as_slice()) as u32,
            )
        }
    } else {
        unsafe { RegDeleteKeyValueW(HKEY_CURRENT_USER, key.as_ptr(), name.as_ptr()) }
    };
    if result != ERROR_SUCCESS && (enabled || result != ERROR_FILE_NOT_FOUND) {
        return Err(trf!(
            "修改开机启动失败：{}",
            std::io::Error::from_raw_os_error(result as i32)
        ));
    }
    let actual = registry_text(HKEY_CURRENT_USER, STARTUP_KEY, STARTUP_VALUE)?;
    if actual != enabled.then_some(command) {
        return Err(tr("开机启动写入后校验失败").into());
    }
    Ok(())
}

/// 仅提供本地硬件概览，不查询序列号、用户名、网络地址等身份信息。
pub fn system_info() -> String {
    let query = |key: &str, item: &str| {
        registry_text(HKEY_LOCAL_MACHINE, key, item)
            .ok()
            .flatten()
            .unwrap_or_default()
    };
    let os = r"SOFTWARE\Microsoft\Windows NT\CurrentVersion";
    let build = query(os, "CurrentBuildNumber");
    let mut product = query(os, "ProductName");
    if build.parse::<u32>().unwrap_or(0) >= 22000 {
        product = product.replace("Windows 10", "Windows 11");
    }
    if product.is_empty() {
        product = "Windows".into();
    }
    let cpu = query(
        r"HARDWARE\DESCRIPTION\System\CentralProcessor\0",
        "ProcessorNameString",
    );
    let mut lines = vec![
        trf!(
            "操作系统    {} {}  ({})",
            product,
            query(os, "DisplayVersion"),
            build
        ),
        trf!(
            "处理器    {}    {}    {} 个可用逻辑核心",
            cpu.trim(),
            std::env::consts::ARCH,
            logical_cores()
        ),
    ];
    let mut memory = MEMORYSTATUSEX {
        dwLength: size_of::<MEMORYSTATUSEX>() as u32,
        ..Default::default()
    };
    if unsafe { GlobalMemoryStatusEx(&mut memory) } != 0 {
        lines.push(trf!(
            "物理内存    {}    可用 {}",
            gib(memory.ullTotalPhys),
            gib(memory.ullAvailPhys)
        ));
    }
    if let Some(root) = std::env::var_os("SystemRoot") {
        let dir: Vec<u16> = OsStr::new(&root).encode_wide().chain([0]).collect();
        let (mut available, mut total) = (0_u64, 0_u64);
        if unsafe { GetDiskFreeSpaceExW(dir.as_ptr(), &mut available, &mut total, null_mut()) } != 0
        {
            lines.push(trf!(
                "系统磁盘    {}    可用 {}",
                gib(total),
                gib(available)
            ));
        }
    }
    let (screens, w, h, mins) = unsafe {
        (
            GetSystemMetrics(SM_CMONITORS),
            GetSystemMetrics(SM_CXVIRTUALSCREEN),
            GetSystemMetrics(SM_CYVIRTUALSCREEN),
            GetTickCount64() / 60_000,
        )
    };
    lines.push(trf!("显示器    {} 台    桌面 {} × {}", screens, w, h));
    lines.push(trf!(
        "运行时间    {} 天 {} 小时 {} 分钟",
        mins / 1440,
        mins / 60 % 24,
        mins % 60
    ));
    lines.join("\n")
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn login_change_is_idempotent_and_preserves_other_programs() {
        let cmd = r#""G:\Apps\ZTools.exe" --background"#;
        assert_eq!(startup_change(None, cmd, false), Ok(false));
        assert_eq!(startup_change(None, cmd, true), Ok(true));
        assert_eq!(startup_change(Some(cmd), cmd, false), Ok(true));
        assert_eq!(startup_change(Some(cmd), cmd, true), Ok(false));
        let other = Some(r#""G:\Other\ZTools.exe" --background"#);
        assert!(startup_change(other, cmd, false).is_err());
        assert!(startup_change(other, cmd, true).is_err());
    }

    #[test]
    fn login_command_is_quoted_and_background_only() {
        let command = startup_command(Path::new(r"G:\常用工具\My App\RTools.exe")).unwrap();
        assert_eq!(command, r#""G:\常用工具\My App\RTools.exe" --background"#);
    }

    #[test]
    fn login_command_does_not_accept_relative_or_truncated_paths() {
        assert!(startup_command(Path::new("ztools.exe")).is_err());
        assert!(startup_command(Path::new("C:\\a\" --run")).is_err());
        let long = format!("C:\\{}\\ztools.exe", "应用".repeat(126));
        assert!(startup_command(Path::new(&long)).is_err());
    }
}
