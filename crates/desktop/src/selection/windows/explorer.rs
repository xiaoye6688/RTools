//! 只取前台资源管理器或桌面中可见且获得焦点的文件视图。

use super::{Foreground, Request, Selection};
use ::windows::{
    Win32::{
        Foundation::HWND,
        System::{
            Com::{
                CLSCTX_LOCAL_SERVER, CoCreateInstance, CoTaskMemFree, IDispatch, IServiceProvider,
            },
            SystemServices::{SFGAO_FLAGS, SFGAO_FOLDER, SFGAO_STREAM},
            Variant::VARIANT,
        },
        UI::{
            Shell::{
                CSIDL_DESKTOP, IFolderView2, IShellBrowser, IShellItem, IShellWindows,
                IWebBrowserApp, SID_STopLevelBrowser, SIGDN_FILESYSPATH, SWC_DESKTOP,
                SWFO_NEEDDISPATCH, ShellWindows,
            },
            WindowsAndMessaging::{GetClassNameW, IsChild, IsWindowVisible},
        },
    },
    core::Interface,
};
use std::path::{Component, Path, PathBuf, Prefix};

const MAX_FILES: u32 = 64;
const ERROR: &str = "无法读取选中的文件";

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
enum Host {
    Explorer,
    Desktop,
}

fn shell_host(class: &str) -> Option<Host> {
    match class {
        "CabinetWClass" | "ExploreWClass" => Some(Host::Explorer),
        "Progman" | "WorkerW" => Some(Host::Desktop),
        _ => None,
    }
}

fn host_of(window: HWND) -> Option<Host> {
    let mut name = [0; 64];
    // SAFETY: 只读取当前窗口的类名，系统按可写缓冲区长度限制输出。
    let length = unsafe { GetClassNameW(window, &mut name) };
    shell_host(&String::from_utf16_lossy(&name[..length as usize]))
}

fn focused_view(item: &IDispatch, source: Foreground) -> Option<IFolderView2> {
    // SAFETY: 所有接口和窗口句柄仅在本线程的 COM 会话内使用。
    unsafe {
        let provider: IServiceProvider = item.cast().ok()?;
        let browser: IShellBrowser = provider.QueryService(&SID_STopLevelBrowser).ok()?;
        let view = browser.QueryActiveShellView().ok()?;
        let hwnd = view.GetWindow().ok()?;
        // 多个标签的顶层 HWND 可以相同。焦点必须在这个可见列表内，排除地址栏与搜索框。
        if hwnd.0.is_null()
            || !IsWindowVisible(hwnd).as_bool()
            || !IsChild(source.window, hwnd).as_bool()
            || !(hwnd == source.focus || IsChild(hwnd, source.focus).as_bool())
        {
            return None;
        }
        view.cast().ok()
    }
}

fn active_view(
    shell: &IShellWindows,
    host: Host,
    request: &Request,
) -> Result<Option<IFolderView2>, String> {
    request.check()?;
    // SAFETY: COM 输出值在本线程持有，索引取自 Shell 集合；读取选区前还要验证活动视图。
    unsafe {
        if host == Host::Desktop {
            // 桌面视图可能由 WorkerW 承载，以实际视图的父子关系和焦点为准。
            let mut handle = 0;
            let desktop = shell.FindWindowSW(
                &VARIANT::from(CSIDL_DESKTOP as i32),
                &VARIANT::default(),
                SWC_DESKTOP,
                &mut handle,
                SWFO_NEEDDISPATCH,
            );
            return Ok(desktop
                .ok()
                .and_then(|item| focused_view(&item, request.source)));
        }
        for index in 0..shell.Count().map_err(|_| ERROR)? {
            request.check()?;
            if let Ok(item) = shell.Item(&VARIANT::from(index))
                && let Ok(app) = item.cast::<IWebBrowserApp>()
                && app
                    .HWND()
                    .is_ok_and(|hwnd| hwnd.0 == request.source.window.0 as isize)
                && let Some(view) = focused_view(&item, request.source)
            {
                return Ok(Some(view));
            }
        }
    }
    Ok(None)
}

fn local_or_unc(path: &Path) -> bool {
    let Some(Component::Prefix(prefix)) = path.components().next() else {
        return false;
    };
    path.is_absolute()
        && matches!(
            prefix.kind(),
            Prefix::Disk(_) | Prefix::VerbatimDisk(_) | Prefix::UNC(..) | Prefix::VerbatimUNC(..)
        )
}

fn path_of(item: &IShellItem) -> Option<PathBuf> {
    // SAFETY: GetDisplayName 成功返回的 NUL 结尾字符串由调用方持有，复制后释放一次。
    unsafe {
        let raw = item.GetDisplayName(SIGDN_FILESYSPATH).ok()?;
        if raw.is_null() {
            return None;
        }
        let value = raw.to_string();
        CoTaskMemFree(Some(raw.0.cast()));
        let path = PathBuf::from(value.ok()?);
        // 不访问路径或网络共享。虚拟项和设备路径不作为普通文件处理。
        local_or_unc(&path).then_some(path)
    }
}

fn is_directory(flags: SFGAO_FLAGS) -> bool {
    // Windows 的 ZIP 文件夹同时具备数据流，仍可作为普通的压缩文件处理。
    flags.contains(SFGAO_FOLDER) && !flags.contains(SFGAO_STREAM)
}

pub(super) fn selection(request: &Request) -> Result<Selection, String> {
    request.check()?;
    let Some(host) = host_of(request.source.window) else {
        return Ok(Selection::Empty);
    };
    // SAFETY: 调用方在此工作线程初始化 COM，仅在有效索引范围内取得文件对象。
    unsafe {
        let shell: IShellWindows =
            CoCreateInstance(&ShellWindows, None, CLSCTX_LOCAL_SERVER).map_err(|_| ERROR)?;
        if let Some(view) = active_view(&shell, host, request)? {
            request.check()?;
            // false 禁止在无选择时自动返回当前目录。
            let Ok(items) = view.GetSelection(false) else {
                return Ok(Selection::Empty);
            };
            let count = items.GetCount().map_err(|_| ERROR)?;
            if count > MAX_FILES {
                return Err("一次最多选择 64 个文件或文件夹".into());
            }
            if count == 0 {
                return Ok(Selection::Empty);
            }
            let mut files = Vec::with_capacity(count as usize);
            let mut with_folder = false;
            for i in 0..count {
                request.check()?;
                let item = items.GetItemAt(i).map_err(|_| ERROR)?;
                let path =
                    path_of(&item).ok_or("选区包含没有可用路径的项目，请选择普通文件或文件夹")?;
                if !with_folder && path.extension().is_some() {
                    with_folder = item
                        .GetAttributes(SFGAO_FOLDER | SFGAO_STREAM)
                        .is_ok_and(is_directory);
                }
                files.push(path);
            }
            return Ok(if with_folder {
                Selection::WithFolder(files)
            } else {
                Selection::Files(files)
            });
        }
    }
    Ok(Selection::Empty)
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn shell_archives_are_files_and_dotted_directories_are_not() {
        assert!(is_directory(SFGAO_FOLDER));
        assert!(!is_directory(SFGAO_FOLDER | SFGAO_STREAM));
        assert!(!is_directory(SFGAO_STREAM));
    }

    #[test]
    fn only_shell_hosts_can_request_a_file_view() {
        for name in ["Progman", "WorkerW"] {
            assert_eq!(shell_host(name), Some(Host::Desktop));
        }
        for name in ["CabinetWClass", "ExploreWClass"] {
            assert_eq!(shell_host(name), Some(Host::Explorer));
        }
        for name in ["", "Shell_TrayWnd", "Notepad", "Edit"] {
            assert_eq!(shell_host(name), None);
        }
    }

    #[test]
    fn only_filesystem_targets_are_accepted() {
        for path in [r"C:\Users\Documents\中文.txt", r"\\server\share\folder"] {
            assert!(local_or_unc(Path::new(path)));
        }
        for path in [
            r"relative\file",
            "shell:AppsFolder",
            r"\\.\COM1",
            r"C:relative",
        ] {
            assert!(!local_or_unc(Path::new(path)));
        }
    }
}
