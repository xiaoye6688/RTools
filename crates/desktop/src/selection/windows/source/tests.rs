//! 真实 Windows 选区回归。只使用本测试进程创建的控件，子进程只认测试宿主 PID。
use super::SelectionSource;
use crate::Selection;
use std::{
    process::Command,
    ptr::null_mut,
    time::{Duration, Instant},
};
use windows_sys::{
    Win32::{
        Foundation::HWND,
        System::LibraryLoader::GetModuleHandleW,
        UI::{
            Controls::EM_SETSEL,
            Input::KeyboardAndMouse::{GetFocus, SetFocus},
            WindowsAndMessaging::*,
        },
    },
    core::w,
};

const OWNER: &str = "RTOOLS_SELECTION_TEST_OWNER";
const CASE: &str = "RTOOLS_SELECTION_TEST_CASE";

struct Fixture(HWND);

impl Fixture {
    fn new() -> Self {
        // SAFETY: 系统预定义窗口类，所有字符串静态有效，父窗口归测试线程所有。
        let window = unsafe {
            CreateWindowExW(
                WS_EX_APPWINDOW,
                w!("STATIC"),
                w!("RTools 选区自检"),
                WS_OVERLAPPEDWINDOW,
                40,
                40,
                420,
                126,
                null_mut(),
                null_mut(),
                GetModuleHandleW(null_mut()),
                null_mut(),
            )
        };
        assert!(!window.is_null());
        Self(window)
    }

    fn exercise(&self, case: &str) {
        let style = if case == "password" {
            ES_PASSWORD
        } else {
            ES_NOHIDESEL
        };
        // SAFETY: 只为测试自己的 EDIT 设置选区。所有操作均在控件的所属线程执行。
        let input = unsafe {
            let input = CreateWindowExW(
                0,
                w!("EDIT"),
                w!("Start RTools 示例 end"),
                WS_CHILD | WS_VISIBLE | style as u32,
                12,
                14,
                360,
                32,
                self.0,
                null_mut(),
                GetModuleHandleW(null_mut()),
                null_mut(),
            );
            assert!(!input.is_null());
            ShowWindow(self.0, SW_SHOW);
            SetForegroundWindow(self.0);
            // 通过后台终端运行时，Windows 可能拒绝前台请求。只等待用户激活测试窗。
            let deadline = Instant::now() + Duration::from_secs(45);
            while GetForegroundWindow() != self.0 {
                assert!(Instant::now() < deadline, "测试窗口没有获得焦点");
                pump_messages();
            }
            // 让异步激活消息先到达父窗，避免它覆盖刚设置到子控件的焦点。
            let settled = Instant::now() + Duration::from_millis(200);
            while Instant::now() < settled {
                pump_messages();
            }
            SetFocus(input);
            SendMessageW(input, EM_SETSEL, 6, if case == "caret" { 6 } else { 15 });
            assert_eq!(GetFocus(), input);
            input
        };
        read_in_child(case);
        // SAFETY: input 是本轮创建的子控件，执行后不再访问。
        unsafe { DestroyWindow(input) };
    }
}

impl Drop for Fixture {
    fn drop(&mut self) {
        // SAFETY: 本测试的父窗口只在创建它的线程销毁一次。
        unsafe { DestroyWindow(self.0) };
    }
}

fn read_in_child(case: &str) {
    let mut worker = Command::new(std::env::current_exe().unwrap())
        .args(["native_edit_selection", "--ignored", "--nocapture"])
        .env(OWNER, std::process::id().to_string())
        .env(CASE, case)
        .spawn()
        .unwrap();
    let deadline = Instant::now() + Duration::from_secs(10);
    loop {
        if let Some(status) = worker.try_wait().unwrap() {
            assert!(status.success(), "选区用例未通过 {case}");
            break;
        }
        if Instant::now() > deadline {
            let _ = worker.kill();
            let _ = worker.wait();
            panic!("选区子进程未退出");
        }
        pump_messages();
    }
}

fn pump_messages() {
    let mut msg = MSG::default();
    // SAFETY: UIA 请求由创建测试控件的线程分发，仅处理本线程的队列。
    unsafe {
        while PeekMessageW(&mut msg, null_mut(), 0, 0, PM_REMOVE) != 0 {
            TranslateMessage(&msg);
            DispatchMessageW(&msg);
        }
    }
    std::thread::sleep(Duration::from_millis(4));
}

#[test]
#[ignore = "需要交互式 Windows 会话，显示仅含固定样本的 EDIT 窗口"]
fn native_edit_selection() {
    if let Ok(pid) = std::env::var(OWNER) {
        let source = SelectionSource::capture().expect("没有外部前台窗口");
        assert_eq!(
            source.process.to_string(),
            pid,
            "焦点不在测试窗口，终止读取"
        );
        let selected = source.read().expect("选区读取失败");
        match std::env::var(CASE).unwrap().as_str() {
            "text" => assert_eq!(selected, Selection::Text("RTools 示例".into())),
            "caret" | "password" => assert_eq!(selected, Selection::Empty),
            _ => panic!("未知样例"),
        }
        return;
    }
    let fixture = Fixture::new();
    for case in ["text", "caret", "password"] {
        fixture.exercise(case);
    }
}
