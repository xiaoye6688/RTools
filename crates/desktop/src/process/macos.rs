use super::{CHANGED, PROTECTED, UNAVAILABLE};
use std::mem::MaybeUninit;

// <sys/proc_info.h> 里的 pbi_flags。系统进程和改变过特权的进程都不允许操作。
const PROC_FLAG_SYSTEM: u32 = 0x1;
const PROC_FLAG_INEXIT: u32 = 0x4;
const PROC_FLAG_PSUGID: u32 = 0x2000;

fn process_info(pid: libc::pid_t) -> Result<libc::proc_bsdinfo, String> {
    let mut info = MaybeUninit::<libc::proc_bsdinfo>::uninit();
    let size = size_of::<libc::proc_bsdinfo>() as i32;
    // SAFETY: PROC_PIDTBSDINFO 写入指定大小的 proc_bsdinfo，缓冲区在整个调用中有效。
    let written = unsafe {
        libc::proc_pidinfo(
            pid,
            libc::PROC_PIDTBSDINFO,
            0,
            info.as_mut_ptr().cast(),
            size,
        )
    };
    if written != size {
        return Err(UNAVAILABLE.into());
    }
    // SAFETY: 内核已写入完整结构，所有字段均为整数或整数数组。
    Ok(unsafe { info.assume_init() })
}

pub(super) fn end(pid: u32, started: u64) -> Result<(), String> {
    // 绝不把无符号 PID 强转成负数，kill 的负参数会向进程组发信号。
    let target = libc::pid_t::try_from(pid).map_err(|_| CHANGED)?;
    // SAFETY: getuid 和 geteuid 无参数，仅读取本进程的身份。
    let (uid, effective) = unsafe { (libc::getuid(), libc::geteuid()) };
    let info = process_info(target)?;
    if info.pbi_pid != pid
        || info.pbi_start_tvsec != started
        || info.pbi_status == libc::SZOMB
        || info.pbi_flags & PROC_FLAG_INEXIT != 0
    {
        return Err(CHANGED.into());
    }
    if uid == 0
        || effective != uid
        || info.pbi_ruid != uid
        || info.pbi_uid != uid
        || info.pbi_svuid != uid
        || info.pbi_flags & (PROC_FLAG_SYSTEM | PROC_FLAG_PSUGID) != 0
    {
        return Err(PROTECTED.into());
    }
    // SAFETY: 目标 PID 大于 1，紧接身份校验发送一次 SIGTERM，不升级为 SIGKILL。
    if unsafe { libc::kill(target, libc::SIGTERM) } != 0 {
        return Err(UNAVAILABLE.into());
    }
    Ok(())
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::process::end_process;
    use std::{os::unix::process::ExitStatusExt, process::Command};

    #[test]
    fn rejects_process_group_signals() {
        assert_eq!(end_process(u32::MAX, 1).unwrap_err(), CHANGED);
    }

    #[test]
    fn verifies_the_snapshot_before_signalling_a_test_child() {
        let mut child = Command::new("/bin/sleep").arg("3").spawn().unwrap();
        let pid = child.id();
        let info = process_info(pid.try_into().unwrap()).unwrap();
        let started = info.pbi_start_tvsec;
        assert_eq!(end_process(pid, started + 1).unwrap_err(), CHANGED);
        assert!(child.try_wait().unwrap().is_none());
        if info.pbi_uid == 0 {
            assert_eq!(end_process(pid, started).unwrap_err(), PROTECTED);
            child.wait().unwrap();
            return;
        }
        end_process(pid, started).unwrap();
        assert_eq!(child.wait().unwrap().signal(), Some(libc::SIGTERM));
    }
}
