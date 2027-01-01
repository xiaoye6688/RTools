//! Windows system tools and the exact virtual targets allowed by the launcher.
use super::{APPS_PREFIX, known_folder, system_dir, windows_dir};
use crate::App;
use windows::Win32::UI::Shell::FOLDERID_LocalAppData;

pub(super) const ENVIRONMENT: &str = "rtools:environment-variables";

#[derive(Clone, Copy)]
enum Location {
    Windows(&'static str),
    System(&'static str),
    Virtual(&'static str),
    Terminal,
}
use Location::*;

type Tool = (&'static str, Location);

// 仅接受明确列出的虚拟目标，禁止附加用户提供的参数。
const TOOLS: &[Tool] = &[
    ("控制面板", Virtual("shell:ControlPanelFolder")),
    ("Windows 设置", Virtual("ms-settings:")),
    ("此电脑", Virtual("shell:MyComputerFolder")),
    ("文件资源管理器", Windows("explorer.exe")),
    (
        "Windows PowerShell",
        System(r"WindowsPowerShell\v1.0\powershell.exe"),
    ),
    ("命令提示符", System("cmd.exe")),
    ("Windows 终端", Terminal),
    ("注册表编辑器", Windows("regedit.exe")),
    ("任务管理器", System("Taskmgr.exe")),
    ("计算机管理", System("compmgmt.msc")),
    ("设备管理器", System("devmgmt.msc")),
    ("磁盘管理", System("diskmgmt.msc")),
    ("服务", System("services.msc")),
    ("事件查看器", System("eventvwr.msc")),
    ("任务计划程序", System("taskschd.msc")),
    ("系统信息", System("msinfo32.exe")),
    ("资源监视器", System("resmon.exe")),
    ("性能监视器", System("perfmon.exe")),
    ("系统属性", System("sysdm.cpl")),
    ("高级系统设置", System("SystemPropertiesAdvanced.exe")),
    ("环境变量", Virtual(ENVIRONMENT)),
    ("程序和功能", System("appwiz.cpl")),
    ("Windows 功能", System("OptionalFeatures.exe")),
    ("网络连接", System("ncpa.cpl")),
    ("防火墙", System("firewall.cpl")),
    ("电源选项", System("powercfg.cpl")),
    ("声音", System("mmsys.cpl")),
    ("显示设置", Virtual("ms-settings:display")),
    ("蓝牙和设备", Virtual("ms-settings:bluetooth")),
    ("打印机和扫描仪", Virtual("ms-settings:printers")),
    ("日期和时间", Virtual("ms-settings:dateandtime")),
    ("语言和区域", Virtual("ms-settings:regionlanguage")),
    ("用户账户", Virtual("ms-settings:yourinfo")),
    ("已安装的应用", Virtual("ms-settings:appsfeatures")),
    ("启动应用", Virtual("ms-settings:startupapps")),
    ("默认应用", Virtual("ms-settings:defaultapps")),
    ("Windows 更新", Virtual("ms-settings:windowsupdate")),
    ("Windows 安全中心", Virtual("ms-settings:windowsdefender")),
    ("通知", Virtual("ms-settings:notifications")),
    ("存储", Virtual("ms-settings:storagesense")),
    ("疑难解答", Virtual("ms-settings:troubleshoot")),
    ("远程桌面设置", Virtual("ms-settings:remotedesktop")),
    ("恢复", Virtual("ms-settings:recovery")),
    ("回收站", Virtual("shell:RecycleBinFolder")),
    ("记事本", System("notepad.exe")),
    ("计算器", System("calc.exe")),
    ("系统配置", System("msconfig.exe")),
    ("远程桌面连接", System("mstsc.exe")),
    ("截图工具", System("SnippingTool.exe")),
    ("画图", System("mspaint.exe")),
    ("本地组策略编辑器", System("gpedit.msc")),
];

pub(super) fn known_virtual(target: &str) -> bool {
    TOOLS
        .iter()
        .any(|&(_, loc)| matches!(loc, Virtual(uri) if target == uri))
}

fn resolve(&(name, location): &Tool) -> Option<App> {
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

#[cfg(test)]
mod tests {
    use super::*;
    use std::collections::HashSet;

    #[test]
    fn system_tools_have_unique_names_and_allowed_targets() {
        let mut names = HashSet::new();
        let mut targets = HashSet::new();
        for tool @ &(name, _) in TOOLS {
            assert!(names.insert(name), "duplicate system tool {name}");
            if let Some(item) = resolve(tool) {
                assert!(super::super::allowed(&item.target));
                assert!(targets.insert(item.target.to_lowercase()));
            }
        }
        assert!(targets.contains("shell:mycomputerfolder"));
        assert!(targets.contains("ms-settings:windowsupdate"));
        assert!(targets.contains("rtools:environment-variables"));
    }
}
