//! 单次、单进程的结束请求。调用者负责先显示进程名和 PID，等待用户确认。

#[cfg(target_os = "macos")]
mod macos;
#[cfg(windows)]
mod windows;

const CHANGED: &str = "进程已退出或发生变化，请刷新后重试";
const PROTECTED: &str = "不能结束系统关键进程、其他用户的进程或 RTools 自身";
const UNAVAILABLE: &str = "进程已退出或没有操作权限，请刷新后重试";

/// 请求结束当前用户的一个进程，`started` 是采样时的 Unix 启动秒数。
/// 无法核验目标身份或没有权限时返回错误，不提权、不递归结束子进程。
/// 成功仅表示系统已接受请求，是否退出仍需下一次采样确认。
pub fn end_process(pid: u32, started: u64) -> Result<(), String> {
    request_end(pid, started).map_err(crate::localize_error)
}

fn request_end(pid: u32, started: u64) -> Result<(), String> {
    if pid <= 1 || pid == std::process::id() || (cfg!(windows) && pid == 4) {
        return Err(PROTECTED.into());
    }
    if started == 0 {
        return Err(CHANGED.into());
    }
    #[cfg(target_os = "macos")]
    return macos::end(pid, started);
    #[cfg(windows)]
    return windows::end(pid, started);
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn rejects_reserved_ids_self_and_unknown_start_time() {
        for pid in [0, 1, std::process::id()] {
            assert_eq!(end_process(pid, 1).unwrap_err(), PROTECTED);
        }
        #[cfg(windows)]
        assert_eq!(end_process(4, 1).unwrap_err(), PROTECTED);
        assert_eq!(end_process(u32::MAX, 0).unwrap_err(), CHANGED);
    }
}
