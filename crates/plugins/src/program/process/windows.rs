use rtools_i18n::tr;
use std::{
    os::windows::{
        io::{AsRawHandle, FromRawHandle, OwnedHandle},
        process::CommandExt,
    },
    process::{Child, Command},
    ptr,
};
use windows_sys::Win32::{
    Foundation::INVALID_HANDLE_VALUE,
    System::{
        Diagnostics::ToolHelp::{
            CreateToolhelp32Snapshot, TH32CS_SNAPTHREAD, THREADENTRY32, Thread32First, Thread32Next,
        },
        JobObjects::{
            AssignProcessToJobObject, CreateJobObjectW, JOB_OBJECT_LIMIT_KILL_ON_JOB_CLOSE,
            JOBOBJECT_EXTENDED_LIMIT_INFORMATION, JobObjectExtendedLimitInformation,
            SetInformationJobObject,
        },
        Threading::{
            CREATE_NO_WINDOW, CREATE_SUSPENDED, GetProcessIdOfThread, OpenThread, ResumeThread,
            THREAD_QUERY_LIMITED_INFORMATION, THREAD_SUSPEND_RESUME,
        },
    },
};

pub(super) fn prepare(command: &mut Command) {
    // 让插件在 Job 限制生效之后才开始运行，避免启动阶段的子进程逃离回收范围。
    command.creation_flags(CREATE_NO_WINDOW | CREATE_SUSPENDED);
}

pub(super) fn attach(child: &Child) -> Result<OwnedHandle, String> {
    let mut limits = JOBOBJECT_EXTENDED_LIMIT_INFORMATION::default();
    limits.BasicLimitInformation.LimitFlags = JOB_OBJECT_LIMIT_KILL_ON_JOB_CLOSE;
    // SAFETY: 默认安全属性、不命名。子进程由调用方持有，limits 仅在调用期间借用。
    // 唯一的 Job 句柄交给 OwnedHandle，退出或错误路径关闭它都会终止组内进程。
    let job = unsafe {
        let raw = CreateJobObjectW(ptr::null(), ptr::null());
        if raw.is_null() {
            return Err(tr("无法创建插件进程组").into());
        }
        let job = OwnedHandle::from_raw_handle(raw);
        if SetInformationJobObject(
            raw,
            JobObjectExtendedLimitInformation,
            ptr::from_ref(&limits).cast(),
            size_of_val(&limits) as u32,
        ) == 0
            || AssignProcessToJobObject(raw, child.as_raw_handle()) == 0
        {
            return Err(tr("无法设置插件进程组").into());
        }
        job
    };
    resume_child(child.id())?;
    Ok(job)
}

fn resume_child(pid: u32) -> Result<(), String> {
    // 当前稳定 Rust 版本还不能从 Child 直接取得主线程句柄。
    let mut entry = THREADENTRY32 {
        dwSize: size_of::<THREADENTRY32>() as u32,
        ..Default::default()
    };
    // SAFETY: 快照和线程的有效句柄立刻交由 OwnedHandle 释放。entry 在枚举期间有效；
    // 打开后再次核对线程所属进程，只恢复本次创建的挂起线程。
    unsafe {
        let snapshot = CreateToolhelp32Snapshot(TH32CS_SNAPTHREAD, 0);
        if snapshot == INVALID_HANDLE_VALUE {
            return Err(tr("无法查询插件线程").into());
        }
        let snapshot = OwnedHandle::from_raw_handle(snapshot);
        let mut found = Thread32First(snapshot.as_raw_handle(), &mut entry);
        while found != 0 {
            if entry.th32OwnerProcessID == pid {
                let raw = OpenThread(
                    THREAD_SUSPEND_RESUME | THREAD_QUERY_LIMITED_INFORMATION,
                    0,
                    entry.th32ThreadID,
                );
                if !raw.is_null() {
                    let thread = OwnedHandle::from_raw_handle(raw);
                    if GetProcessIdOfThread(thread.as_raw_handle()) == pid
                        && ResumeThread(thread.as_raw_handle()) == 1
                    {
                        return Ok(());
                    }
                }
            }
            found = Thread32Next(snapshot.as_raw_handle(), &mut entry);
        }
    }
    Err(tr("无法启动插件主线程").into())
}
