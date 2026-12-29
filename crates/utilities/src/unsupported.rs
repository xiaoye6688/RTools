const UNAVAILABLE: &str = "此功能目前支持 Windows 和 macOS";

pub(super) fn choose_plugin_manifest() -> Result<Option<std::path::PathBuf>, String> {
    Err(UNAVAILABLE.into())
}

pub fn system_info() -> String {
    format!(
        "系统  {}\n架构  {}\n可用逻辑核心  {}",
        std::env::consts::OS,
        std::env::consts::ARCH,
        super::logical_cores()
    )
}

pub fn auto_start_enabled() -> bool {
    false
}
pub fn set_auto_start(_: bool) -> Result<(), String> {
    Err(UNAVAILABLE.into())
}
pub(super) fn pick_color() -> Result<String, String> {
    Err(UNAVAILABLE.into())
}
pub(super) fn capture(_: bool) -> Result<Vec<u8>, String> {
    Err(UNAVAILABLE.into())
}
