//! Windows 的启动项只作用于登录用户，不创建系统服务或请求提权。
use rtools_i18n::trf;
use std::{ffi::OsStr, os::windows::ffi::OsStrExt, ptr::null_mut};
use windows_sys::Win32::{
    Foundation::{ERROR_FILE_NOT_FOUND, ERROR_SUCCESS},
    Storage::FileSystem::GetDiskFreeSpaceExW,
    System::{
        Registry::{HKEY, HKEY_LOCAL_MACHINE, RRF_RT_REG_SZ, RegGetValueW},
        SystemInformation::{GetTickCount64, GlobalMemoryStatusEx, MEMORYSTATUSEX},
    },
    UI::WindowsAndMessaging::{
        GetSystemMetrics, SM_CMONITORS, SM_CXVIRTUALSCREEN, SM_CYVIRTUALSCREEN,
    },
};

use super::{gib, logical_cores};

mod folder;
pub(super) use folder::choose_search_folder;
mod manifest;
mod screen;
mod startup;
pub(super) use manifest::{
    choose_background_image, choose_plugin_files, choose_plugin_manifest, choose_settings_file,
};
pub(super) use screen::{capture, capture_frame, pick_color};

pub use startup::auto_start_status;
pub(super) use startup::write_auto_start;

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
