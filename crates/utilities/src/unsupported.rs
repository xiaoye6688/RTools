use rtools_i18n::{tr, trf};

const UNAVAILABLE: &str = "此功能目前支持 Windows 和 macOS";

pub(super) fn choose_settings_file() -> Result<Option<std::path::PathBuf>, String> {
    Err(tr(UNAVAILABLE).into())
}

pub(super) fn choose_background_image() -> Result<Option<std::path::PathBuf>, String> {
    Err(tr(UNAVAILABLE).into())
}

pub(super) fn choose_plugin_manifest() -> Result<Option<std::path::PathBuf>, String> {
    Err(tr(UNAVAILABLE).into())
}

pub(super) fn choose_plugin_files(_: &[String]) -> Result<Vec<std::path::PathBuf>, String> {
    Err(tr(UNAVAILABLE).into())
}

pub fn system_info() -> String {
    trf!(
        "系统  {}\n架构  {}\n可用逻辑核心  {}",
        std::env::consts::OS,
        std::env::consts::ARCH,
        super::logical_cores()
    )
}

pub fn auto_start_status() -> Result<crate::AutoStartStatus, String> {
    Err(tr(UNAVAILABLE).into())
}
pub(super) fn write_auto_start(_: bool) -> Result<(), String> {
    Err(tr(UNAVAILABLE).into())
}
pub(super) fn pick_color() -> Result<String, String> {
    Err(tr(UNAVAILABLE).into())
}
pub(super) fn capture(_: bool) -> Result<Vec<u8>, String> {
    Err(tr(UNAVAILABLE).into())
}
pub(super) fn capture_frame(_: usize) -> Result<crate::ScreenFrame, String> {
    Err(tr(UNAVAILABLE).into())
}
