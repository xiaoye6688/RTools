//! Keep unsupported platforms buildable for shared core tests.
use crate::App;
pub fn scan_apps() -> Vec<App> {
    Vec::new()
}
pub fn system_apps() -> Vec<App> {
    Vec::new()
}
pub fn icon_png(_: &str, _: u32) -> Option<Vec<u8>> {
    None
}
pub fn open(_: &str) -> Result<(), String> {
    Err(rtools_i18n::tr("当前系统没有可用的应用适配器").into())
}
pub fn reveal(target: &str) -> Result<(), String> {
    open(target)
}
