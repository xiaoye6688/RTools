//! System tools and the stable IDs used by existing pinned entries.
use super::{APPS_PREFIX, known_folder, system_dir, windows_dir};
use crate::App;
use windows::Win32::UI::Shell::FOLDERID_LocalAppData;

pub(super) const ENVIRONMENT: &str = "ztools:environment-variables";

#[derive(Clone, Copy)]
enum Location {
    Windows(&'static str),
    System(&'static str),
    Virtual(&'static str),
    Terminal,
}
use Location::*;

type Tool = (&'static str, &'static str, Location);

// Keep the same top results as the original launcher. Only listed non-file
// targets can reach the Shell. Never append user-provided settings suffixes.
const TOOLS: &[Tool] = &[
    (
        "control_panel",
        "控制面板",
        Virtual("shell:ControlPanelFolder"),
    ),
    ("settings", "Windows 设置", Virtual("ms-settings:")),
    ("this_pc", "此电脑", Virtual("shell:MyComputerFolder")),
    ("file_explorer", "文件资源管理器", Windows("explorer.exe")),
    (
        "powershell",
        "Windows PowerShell",
        System(r"WindowsPowerShell\v1.0\powershell.exe"),
    ),
    ("command_prompt", "命令提示符", System("cmd.exe")),
    ("windows_terminal", "Windows 终端", Terminal),
    ("registry_editor", "注册表编辑器", Windows("regedit.exe")),
    ("task_manager", "任务管理器", System("Taskmgr.exe")),
    ("computer_management", "计算机管理", System("compmgmt.msc")),
    ("device_manager", "设备管理器", System("devmgmt.msc")),
    ("disk_management", "磁盘管理", System("diskmgmt.msc")),
    ("services", "服务", System("services.msc")),
    ("event_viewer", "事件查看器", System("eventvwr.msc")),
    ("task_scheduler", "任务计划程序", System("taskschd.msc")),
    ("system_information", "系统信息", System("msinfo32.exe")),
    ("resource_monitor", "资源监视器", System("resmon.exe")),
    ("performance_monitor", "性能监视器", System("perfmon.exe")),
    ("system_properties", "系统属性", System("sysdm.cpl")),
    (
        "advanced_system_properties",
        "高级系统设置",
        System("SystemPropertiesAdvanced.exe"),
    ),
    ("environment_variables", "环境变量", Virtual(ENVIRONMENT)),
    ("programs_features", "程序和功能", System("appwiz.cpl")),
    (
        "optional_features",
        "Windows 功能",
        System("OptionalFeatures.exe"),
    ),
    ("network_connections", "网络连接", System("ncpa.cpl")),
    ("firewall", "防火墙", System("firewall.cpl")),
    ("power_options", "电源选项", System("powercfg.cpl")),
    ("sound", "声音", System("mmsys.cpl")),
    ("display", "显示设置", Virtual("ms-settings:display")),
    ("bluetooth", "蓝牙和设备", Virtual("ms-settings:bluetooth")),
    (
        "printers",
        "打印机和扫描仪",
        Virtual("ms-settings:printers"),
    ),
    (
        "date_time",
        "日期和时间",
        Virtual("ms-settings:dateandtime"),
    ),
    (
        "region_language",
        "语言和区域",
        Virtual("ms-settings:regionlanguage"),
    ),
    ("user_accounts", "用户账户", Virtual("ms-settings:yourinfo")),
    ("apps", "已安装的应用", Virtual("ms-settings:appsfeatures")),
    (
        "startup_apps",
        "启动应用",
        Virtual("ms-settings:startupapps"),
    ),
    (
        "default_apps",
        "默认应用",
        Virtual("ms-settings:defaultapps"),
    ),
    (
        "windows_update",
        "Windows 更新",
        Virtual("ms-settings:windowsupdate"),
    ),
    (
        "windows_security",
        "Windows 安全中心",
        Virtual("ms-settings:windowsdefender"),
    ),
    (
        "notifications",
        "通知",
        Virtual("ms-settings:notifications"),
    ),
    ("storage", "存储", Virtual("ms-settings:storagesense")),
    (
        "troubleshoot",
        "疑难解答",
        Virtual("ms-settings:troubleshoot"),
    ),
    (
        "remote_desktop",
        "远程桌面设置",
        Virtual("ms-settings:remotedesktop"),
    ),
    ("recovery", "恢复", Virtual("ms-settings:recovery")),
    ("recycle_bin", "回收站", Virtual("shell:RecycleBinFolder")),
    ("notepad", "记事本", System("notepad.exe")),
    ("calculator", "计算器", System("calc.exe")),
    ("system_configuration", "系统配置", System("msconfig.exe")),
    ("remote_desktop_client", "远程桌面连接", System("mstsc.exe")),
    ("snipping", "截图工具", System("SnippingTool.exe")),
    ("paint", "画图", System("mspaint.exe")),
    ("group_policy", "本地组策略编辑器", System("gpedit.msc")),
];

pub(super) fn known_virtual(target: &str) -> bool {
    TOOLS
        .iter()
        .any(|&(_, _, loc)| matches!(loc, Virtual(uri) if target == uri))
}

fn resolve(&(_, name, location): &Tool) -> Option<App> {
    let path = match location {
        Virtual(uri) => return Some(App::new(name, uri)),
        Terminal => {
            let dir = known_folder(&FOLDERID_LocalAppData)?.join(r"Microsoft\WindowsApps");
            let pkg = [
                "Microsoft.WindowsTerminal_8wekyb3d8bbwe",
                "Microsoft.WindowsTerminalPreview_8wekyb3d8bbwe",
            ]
            .into_iter()
            .find(|package| dir.join(package).is_dir())?;
            return Some(App::new(name, format!("{APPS_PREFIX}{pkg}!App")));
        }
        Windows(file) => windows_dir().join(file),
        System(file) => system_dir().join(file),
    };
    path.is_file()
        .then(|| App::new(name, path.to_string_lossy()))
}

pub fn system_apps() -> Vec<App> {
    TOOLS.iter().filter_map(resolve).collect()
}

pub fn legacy_system_app(id: &str) -> Option<App> {
    TOOLS.iter().find(|(key, ..)| *key == id).and_then(resolve)
}

#[cfg(test)]
mod tests {
    use super::*;
    use std::collections::HashSet;

    #[test]
    fn unique_ids_round_trip_pinned_items() {
        let mut ids = HashSet::new();
        let mut targets = HashSet::new();
        for tool @ &(id, _, _) in TOOLS {
            assert!(ids.insert(id), "duplicate system tool ID {id}");
            if let Some(item) = resolve(tool) {
                assert!(targets.insert(item.target.to_lowercase()));
                assert!(super::super::allowed(&item.target));
                assert_eq!(legacy_system_app(id), Some(item));
            }
        }
        assert_eq!(
            legacy_system_app("this_pc").unwrap().target,
            "shell:MyComputerFolder"
        );
        assert_eq!(
            legacy_system_app("windows_update").unwrap().target,
            "ms-settings:windowsupdate"
        );
    }
}
