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
    "calculator" => ("计算器", "calc 计算 表达式 数学 单位换算 进制转换 人民币大写 中文数字 角度制"),
    "memo" => ("便签", "notes 笔记 备忘录 记事本"),
    "todo" => ("待办事项", "todo 计划 任务 清单"),
    "qr-code" => ("二维码工具", "qr code 二维码生成 识别二维码 二维码识别 扫码 解码 WiFi Wi-Fi 无线网络 分享密码"),
    "color-picker" => ("屏幕取色", "color picker 取色器 颜色转换 配色 对比度 RGB HEX HSL CMYK OKLCH"),
    "file-compare" => ("文本对比", "diff 文件比较 文件对比 文本比较 差异 忽略空白"),
    "json-format" => ("JSON 工具", "JSON 格式化 json 压缩 校验 美化 转义 反转义 按键排序 JSON 路径 TypeScript 接口 Rust Go 结构体"),
    "timestamp" => ("时间戳", "time 日期 时间 转换 Unix 毫秒 世界时钟 时区"),
    "crypto-tool" => ("编码与解码", "编码与摘要 编解码 编码 解码 encode decode Base64 URL Hex Unicode hash 哈希 摘要 SHA MD5 HMAC UUID"),
    "clipboard" => ("剪贴板历史", "clipboard 剪贴 复制 粘贴"),
    "screenshot" => ("截图", "screenshot 屏幕 截屏 区域截图 全屏截图"),
    "system-info" => ("系统信息", "system info 电脑 配置"),
    "ocr" => ("图片转文字", "ocr 识别 截图提取文字"),
    "image" => ("图片转换", "image jpg jpeg png 图片压缩 尺寸 缩放"),
    "snippets" => ("常用文本", "snippets 文本片段 快捷短语 快捷回复"),
    "emoji" => ("表情符号", "emoji 颜文字 符号"),
    "archive" => ("ZIP 压缩解压", "ZIP 压缩 zip 解压 解压缩 打包 归档 压缩包 unzip"),
    "monitor" => ("进程与资源", "monitor 任务管理器 进程 结束进程 CPU 内存"),
    "calendar" => ("日历", "calendar 日程 月历 日期"),
    "focus" => ("专注计时", "focus 番茄钟 计时器 休息 倒计时"),
    "super-panel" => ("超级面板", "super panel 翻译 划词 translate translation 谷歌 翻译器"),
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
