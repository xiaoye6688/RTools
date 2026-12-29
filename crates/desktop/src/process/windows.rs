use super::{CHANGED, PROTECTED, UNAVAILABLE};
use std::{
    os::windows::io::{AsRawHandle, FromRawHandle, OwnedHandle},
    ptr,
};
use windows_sys::Win32::{
    Foundation::{FILETIME, HANDLE},
    Security::{
        EqualSid, GetTokenInformation, IsWellKnownSid, SECURITY_MAX_SID_SIZE, TOKEN_QUERY,
        TOKEN_USER, TokenUser, WinLocalServiceSid, WinLocalSystemSid, WinNetworkServiceSid,
    },
    System::Threading::{
        GetCurrentProcess, GetProcessTimes, IsProcessCritical, OpenProcess, OpenProcessToken,
        PROCESS_QUERY_LIMITED_INFORMATION, PROCESS_TERMINATE, TerminateProcess,
    },
};

// TOKEN_USER 中的 SID 指向同一个输出缓冲区尾部，保存比较期间不得移动该缓冲区。
#[repr(C)]
struct Owner {
    user: TOKEN_USER,
    storage: [u8; SECURITY_MAX_SID_SIZE as usize],
}

fn owner(process: HANDLE) -> Result<Box<Owner>, String> {
    let mut token = ptr::null_mut();
    // SAFETY: process 来自当前进程伪句柄或本次持有的进程句柄，成功时返回独占令牌句柄。
    if unsafe { OpenProcessToken(process, TOKEN_QUERY, &mut token) } == 0 {
        return Err(UNAVAILABLE.into());
    }
    // SAFETY: 成功打开的令牌仅交给一个 OwnedHandle，函数返回时自动释放。
    let token = unsafe { OwnedHandle::from_raw_handle(token) };
    let mut owner = Box::new(Owner {
        user: TOKEN_USER::default(),
        storage: [0; SECURITY_MAX_SID_SIZE as usize],
    });
    let mut written = 0;
    // SAFETY: 缓冲区按 TOKEN_USER 对齐并预留了最大 SID 空间，长度以字节传入。
    let ok = unsafe {
        GetTokenInformation(
            token.as_raw_handle(),
            TokenUser,
            ptr::from_mut(owner.as_mut()).cast(),
            size_of::<Owner>() as u32,
            &mut written,
        )
    };
    if ok == 0 || owner.user.User.Sid.is_null() {
        return Err(UNAVAILABLE.into());
    }
    Ok(owner)
}

fn check_owner(process: HANDLE) -> Result<(), String> {
    // SAFETY: 当前进程伪句柄仅作查询，无需关闭。
    let this = owner(unsafe { GetCurrentProcess() })?;
    let other = owner(process)?;
    let sid = other.user.User.Sid;
    // SAFETY: 两个 SID 均由系统成功填充，且位于仍然存活的各自 Box 分配中。
    let allowed = unsafe {
        EqualSid(this.user.User.Sid, sid) != 0
            && IsWellKnownSid(sid, WinLocalSystemSid) == 0
            && IsWellKnownSid(sid, WinLocalServiceSid) == 0
            && IsWellKnownSid(sid, WinNetworkServiceSid) == 0
    };
    if !allowed {
        return Err(PROTECTED.into());
    }
    Ok(())
}

fn unix_seconds(time: FILETIME) -> Option<u64> {
    // 与 sysinfo 的 start_time 保持一致。FILETIME 是从 1601 年开始的 100 纳秒数。
    let ticks = (u64::from(time.dwHighDateTime) << 32) | u64::from(time.dwLowDateTime);
    (ticks / 10_000_000).checked_sub(11_644_473_600)
}

fn check_instance(process: HANDLE, started: u64) -> Result<(), String> {
    let mut created = FILETIME::default();
    let mut exited = FILETIME::default();
    let mut kernel = FILETIME::default();
    let mut user = FILETIME::default();
    // SAFETY: 句柄在调用期间有效，四个 FILETIME 分别指向独立的本地输出对象。
    if unsafe { GetProcessTimes(process, &mut created, &mut exited, &mut kernel, &mut user) } == 0 {
        return Err(UNAVAILABLE.into());
    }
    if unix_seconds(created) != Some(started) {
        return Err(CHANGED.into());
    }
    let mut critical = 0;
    // SAFETY: 使用同一进程句柄查询系统标记。无法确认时拒绝结束。
    if unsafe { IsProcessCritical(process, &mut critical) } == 0 || critical != 0 {
        return Err(PROTECTED.into());
    }
    Ok(())
}

pub(super) fn end(pid: u32, started: u64) -> Result<(), String> {
    let access = PROCESS_QUERY_LIMITED_INFORMATION | PROCESS_TERMINATE;
    // SAFETY: 仅申请查询和结束单个目标所需的权限，句柄不可继承。
    let raw = unsafe { OpenProcess(access, 0, pid) };
    if raw.is_null() {
        return Err(UNAVAILABLE.into());
    }
    // SAFETY: 非空句柄由本次 OpenProcess 创建，所有返回路径均由 OwnedHandle 关闭。
    let process = unsafe { OwnedHandle::from_raw_handle(raw) };
    check_owner(process.as_raw_handle())?;
    check_instance(process.as_raw_handle(), started)?;
    // SAFETY: 使用已验证的同一个句柄，即使 PID 已被复用也不会指向另一进程。
    if unsafe { TerminateProcess(process.as_raw_handle(), 1) } == 0 {
        return Err(UNAVAILABLE.into());
    }
    Ok(())
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn filetime_matches_sysinfo_seconds_without_rounding_up() {
        let ticks = (11_644_473_600_u64 + 1_700_000_000) * 10_000_000 + 9_999_999;
        let time = FILETIME {
            dwLowDateTime: ticks as u32,
            dwHighDateTime: (ticks >> 32) as u32,
        };
        assert_eq!(unix_seconds(time), Some(1_700_000_000));
        assert_eq!(unix_seconds(FILETIME::default()), None);
    }
}
