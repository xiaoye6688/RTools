//! 桌面面板共享的阻塞任务适配器。结果只通过消息回到界面。

use iced::Task;

/// 把普通的同步操作适配为面板消息。
pub(crate) fn blocking<Msg: Send + 'static, T: Send + 'static>(
    job: impl FnOnce() -> Result<T, String> + Send + 'static,
    done: impl FnOnce(Result<T, String>) -> Msg + Send + 'static,
) -> Task<Msg> {
    Task::perform(run_blocking(job), done)
}

/// 供需要先等待窗口隐藏等异步步骤的任务复用。业务错误保持原样。
pub(crate) async fn run_blocking<T: Send + 'static>(
    job: impl FnOnce() -> Result<T, String> + Send + 'static,
) -> Result<T, String> {
    tokio::task::spawn_blocking(job)
        .await
        .map_err(|_| rtools_i18n::tr("后台任务未完成，请重试").to_owned())?
}

#[cfg(test)]
mod tests {
    use super::run_blocking;
    use std::thread;

    #[test]
    fn blocking_work_leaves_the_caller_thread_and_preserves_domain_errors() {
        let runtime = tokio::runtime::Builder::new_current_thread()
            .build()
            .unwrap();
        let worker = runtime
            .block_on(run_blocking(|| Ok(thread::current().id())))
            .unwrap();
        assert_ne!(worker, thread::current().id());

        let result = runtime.block_on(run_blocking(|| Err::<(), _>("文件已存在".into())));
        assert_eq!(result.unwrap_err(), "文件已存在");
    }
}
