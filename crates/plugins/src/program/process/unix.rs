use rtools_i18n::tr;
use std::{
    os::unix::process::CommandExt,
    process::{Child, Command},
};

pub(super) fn prepare(command: &mut Command) {
    command.process_group(0);
}

pub(super) struct Group(libc::pid_t);

pub(super) fn attach(child: &Child) -> Result<Group, String> {
    let pid = libc::pid_t::try_from(child.id()).map_err(|_| tr("无法取得插件进程组"))?;
    Ok(Group(pid))
}

impl Drop for Group {
    fn drop(&mut self) {
        // SAFETY: 进程由本次 spawn 分配了独立 PGID，未传递指针。仅清理仍在组内的子进程。
        unsafe { libc::killpg(self.0, libc::SIGKILL) };
    }
}
