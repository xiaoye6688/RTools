//! 原生工具目录。历史、快捷键和固定项共享相同的稳定标识。
pub const PREFIX: &str = "tool:";

#[derive(Clone, Copy, Debug)]
pub struct Tool {
    pub id: &'static str,
    pub name: &'static str,
    pub keywords: &'static str,
    pub icon: &'static [u8],
}

macro_rules! tools {
    ($($id:literal => ($name:literal, $keywords:literal)),+ $(,)?) => {
        pub const TOOLS: &[Tool] = &[
            $( Tool { id: $id, name: $name, keywords: $keywords,
                icon: include_bytes!(concat!("../../../assets/tools/", $id, ".svg")) }, )+
        ];
    }
}

tools! {
    "calculator" => ("计算器", "calc 计算 表达式 数学"),
    "memo" => ("便签", "notes 笔记 备忘录"),
    "todo" => ("待办事项", "todo 计划 任务 清单"),
    "qr-code" => ("二维码生成", "qr code 二维码"),
    "color-picker" => ("屏幕取色", "color picker 颜色转换 RGB HEX"),
    "file-compare" => ("文本对比", "diff 文件比较 差异"),
    "json-format" => ("JSON 格式化", "json 压缩 校验 美化"),
    "timestamp" => ("时间戳", "time 日期 时间 转换 Unix"),
    "crypto-tool" => ("编码与摘要", "hash 哈希 摘要 base64 编码 解码"),
    "clipboard" => ("剪贴板历史", "clipboard 剪贴 复制 粘贴"),
    "screenshot" => ("截图", "screenshot 屏幕 截屏"),
    "system-info" => ("系统信息", "system info 电脑 配置"),
    "plugins" => ("插件中心", "plugin wasm 插件市场"),
    "settings" => ("设置", "settings 偏好设置 快捷键 主题"),
}

pub fn get(id: &str) -> Option<&'static Tool> {
    TOOLS.iter().find(|t| t.id == id)
}

#[test]
fn builtin_ids_are_unique_and_assets_are_svg() {
    let mut seen = std::collections::HashSet::new();
    for t in TOOLS {
        assert!(seen.insert(t.id));
        assert!(std::str::from_utf8(t.icon).unwrap().contains("<svg"));
    }
}
