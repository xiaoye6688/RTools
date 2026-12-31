//! Standalone Win32 fixture for packaging/test_windows_upgrade.py. No tray or visible UI.
#![windows_subsystem = "windows"]

use std::ffi::c_void;
use std::ptr::{null, null_mut};
use std::time::{Duration, Instant};
use std::{env, fs, thread};

type Handle = *mut c_void;
type WindowProc = unsafe extern "system" fn(Handle, u32, usize, isize) -> isize;

#[repr(C)]
struct WindowClass {
    style: u32,
    procedure: WindowProc,
    class_extra: i32,
    window_extra: i32,
    instance: Handle,
    icon: Handle,
    cursor: Handle,
    background: Handle,
    menu: *const u16,
    name: *const u16,
}

#[link(name = "kernel32")]
unsafe extern "system" {
    fn GetModuleHandleW(name: *const u16) -> Handle;
}

#[link(name = "user32")]
unsafe extern "system" {
    fn DefWindowProcW(window: Handle, message: u32, w: usize, l: isize) -> isize;
    fn RegisterClassW(class: *const WindowClass) -> u16;
    fn CreateWindowExW(
        ex_style: u32,
        class: *const u16,
        title: *const u16,
        style: u32,
        x: i32,
        y: i32,
        width: i32,
        height: i32,
        owner: Handle,
        menu: Handle,
        instance: Handle,
        param: Handle,
    ) -> Handle;
    fn PeekMessageW(msg: *mut c_void, window: Handle, min: u32, max: u32, remove: u32) -> i32;
    fn DestroyWindow(window: Handle) -> i32;
}

fn main() {
    let exe = env::current_exe().expect("fixture path");
    let dir = exe.parent().expect("fixture folder");
    let Some(name) = env::args().nth(1) else {
        fs::write(dir.join("restarted"), []).expect("record restart");
        return;
    };
    assert!(name.starts_with("RTools.Test.Upgrade."));
    let name = name.encode_utf16().chain([0]).collect::<Vec<_>>();
    // SAFETY: null selects this process's module, which lives through exit.
    let instance = unsafe { GetModuleHandleW(null()) };
    let class = WindowClass {
        style: 0,
        procedure: DefWindowProcW,
        class_extra: 0,
        window_extra: 0,
        instance,
        icon: null_mut(),
        cursor: null_mut(),
        background: null_mut(),
        menu: null(),
        name: name.as_ptr(),
    };
    // SAFETY: The class name and callback remain live until the creating thread destroys
    // the invisible window. No application data or real broker class is registered.
    let window = unsafe {
        assert_ne!(RegisterClassW(&class), 0);
        CreateWindowExW(
            0,
            class.name,
            null(),
            0,
            0,
            0,
            0,
            0,
            null_mut(),
            null_mut(),
            instance,
            null_mut(),
        )
    };
    assert!(!window.is_null());
    fs::write(dir.join("ready"), []).expect("signal ready");
    let deadline = Instant::now() + Duration::from_secs(20);
    let mut closing = false;
    while Instant::now() < deadline && !dir.join("stop").exists() {
        let mut message = [0usize; 16];
        // SAFETY: A pointer-aligned buffer exceeds sizeof(MSG) on both Win32 and Win64.
        // Only the test window's WM_CLOSE messages are removed on its owner thread.
        if unsafe { PeekMessageW(message.as_mut_ptr().cast(), window, 16, 16, 1) } != 0 {
            fs::write(dir.join("requested"), []).expect("record request");
            if !dir.join("refuse").exists() {
                closing = true;
                break;
            }
        }
        thread::sleep(Duration::from_millis(10));
    }
    // SAFETY: This is the creator thread and the handle is destroyed exactly once.
    unsafe { DestroyWindow(window) };
    if closing {
        // Keep the executable locked after FindWindow stops finding it.
        thread::sleep(Duration::from_millis(400));
        fs::write(dir.join("saved"), []).expect("record save");
    }
}
