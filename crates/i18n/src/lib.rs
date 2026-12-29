//! 界面文案和按当前用户显示语言选择的语言包。与翻译工具的目标语言独立。
mod packs;
mod system;
mod template;

use packs::Catalog;
use std::{
    path::Path,
    sync::{
        OnceLock,
        atomic::{AtomicUsize, Ordering},
    },
};

/// 顺序与 locales/*.tsv 的列一致。菜单保留各自的语言自称，便于切回。
const BUILTINS: [(&str, &str); 8] = [
    ("zh-CN", "简体中文"),
    ("zh-TW", "繁體中文"),
    ("en", "English"),
    ("ja", "日本語"),
    ("ko", "한국어"),
    ("fr", "Français"),
    ("de", "Deutsch"),
    ("es", "Español"),
];
const ENGLISH: usize = 2;
static CATALOG: OnceLock<Catalog> = OnceLock::new();
// 未启动桌面应用的库调用和测试使用原始文案。切换只改变索引，不替换正在借用的字符串。
static ACTIVE: AtomicUsize = AtomicUsize::new(0);

fn catalog() -> &'static Catalog {
    CATALOG.get_or_init(Catalog::builtin)
}

/// 主程序在创建窗口、托盘和后台任务之前调用一次。只读取指定目录的本地 JSON。
pub fn initialize(directory: &Path, preference: &str) {
    CATALOG.get_or_init(|| Catalog::load(directory));
    select(preference);
}

/// 返回可选语言的 BCP 47 标签及自称，顺序固定，外部语言追加到末尾。
pub fn languages() -> impl Iterator<Item = (&'static str, &'static str)> {
    catalog()
        .packs
        .iter()
        .map(|pack| (pack.code.as_str(), pack.name.as_str()))
}

/// 返回正在显示的语言代码，供插件和界面使用。
pub fn language() -> &'static str {
    &catalog().packs[ACTIVE.load(Ordering::Relaxed)].code
}

/// 选择界面语言。system 或失效的手动选择会重新读取系统语言，最终回退到英语。
pub fn select(preference: &str) {
    let catalog = catalog();
    let index = catalog.choose(preference, system::preferred);
    ACTIVE.store(index, Ordering::Relaxed);
}

/// 返回手动选择对应的已安装语言。缺失或无效的设置在界面上显示为跟随系统。
pub fn preference_code(preference: &str) -> &'static str {
    let catalog = catalog();
    catalog
        .resolve(preference)
        .map_or("system", |i| catalog.packs[i].code.as_str())
}

/// 仅用于应用自有文案。查无词条时保留原文，不翻译文件名、用户输入或插件输出。
pub fn tr(source: &str) -> &str {
    catalog().lookup(ACTIVE.load(Ordering::Relaxed), source)
}

/// 格式化已翻译的模板。插入的值按原样输出，内部花括号不参与二次替换。
#[doc(hidden)]
pub fn interpolate(source: &str, args: &[&dyn std::fmt::Display]) -> String {
    template::render(tr(source), args)
}

/// 源文使用顺序占位符 {}，译文需要改序时可用 {1}、{0}。
#[macro_export]
macro_rules! trf {
    ($source:expr, $($value:expr),+ $(,)?) => {
        $crate::interpolate($source, &[$(&$value as &dyn ::std::fmt::Display),+])
    };
}

#[cfg(test)]
mod tests;
