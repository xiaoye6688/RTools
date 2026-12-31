//! 隐藏或最小化后仍会收到更新，但不一定有绘制机会来淘汰渲染缓存。
use super::{Launcher, Msg, Run, Size, State, Surface, desktop, mpsc};
use crate::launcher::smoke::search;
use std::{env, process, time::Instant};
use sysinfo::{Pid, ProcessRefreshKind, ProcessesToUpdate, System};

#[test]
fn idle_layout_memory_stays_bounded() {
    // 只统计这一个测试，避免并发解码、渲染等测试的分配影响结果。
    const CHILD: &str = "RTOOLS_TEST_IDLE_LAYOUT";
    if env::var_os(CHILD).is_none() {
        let dir = tempfile::tempdir().unwrap();
        let output = process::Command::new(env::current_exe().unwrap())
            .args(["idle_layout_memory_stays_bounded", "--nocapture"])
            .env(CHILD, "1")
            .env("RTOOLS_DATA_DIR", dir.path())
            .env("RTOOLS_NO_HOTKEYS", "1")
            .output()
            .unwrap();
        println!("{}", String::from_utf8_lossy(&output.stdout));
        assert!(
            output.status.success(),
            "{}",
            String::from_utf8_lossy(&output.stderr)
        );
        return;
    }

    let run = Run {
        dir: env::var_os("RTOOLS_DATA_DIR").unwrap().into(),
        pages: search::PAGES.to_vec(),
        frame: 0,
        focus: Vec::new(),
    };
    let (mut app, _) = Launcher::new(
        State::default(),
        Ok(mpsc::channel().1),
        Some(run),
        desktop::LaunchMode::Interactive,
    );
    assert!(app.offscreen);
    let _ = app.show();
    let _ = app.present_main();
    assert!(!app.visible);
    let window = app.window;
    let main = app.main_window.unwrap();
    assert!(app.view(window).as_widget().children().is_empty());
    assert!(!app.view(main).as_widget().children().is_empty());
    let mut popup = Surface::new(Size::new(760., 426.));
    let mut hub = Surface::new(Size::new(1020., 680.));
    let hidden = measure(&mut app, &mut popup, window, "隐藏搜索窗");
    let workspace = measure(&mut app, &mut hub, main, "工作台");
    let _ = app.show();
    assert!(!app.view(window).as_widget().children().is_empty());
    let reopened = measure(&mut app, &mut popup, window, "重新唤起");
    // 允许字体、分配器等少量波动，但不能按更新次数累积整张 1 MiB 图片。
    for growth in [hidden, workspace, reopened] {
        assert!(growth < 16 * 1024 * 1024, "重复布局新增了 {growth} 字节");
    }
}

fn measure(app: &mut Launcher, surface: &mut Surface, id: iced::window::Id, label: &str) -> u64 {
    let mut system = System::new();
    let mut step = || {
        let _ = app.update(Msg::Tick);
        surface.cache = surface.layout(app, id).into_cache();
    };
    for _ in 0..5 {
        step();
    }
    let before = memory(&mut system);
    let start = Instant::now();
    for _ in 0..100 {
        step();
    }
    let elapsed = start.elapsed();
    let growth = memory(&mut system).saturating_sub(before);
    println!("{label} 100 次更新：{growth} 字节，{elapsed:?}");
    growth
}

fn memory(system: &mut System) -> u64 {
    let pid = Pid::from_u32(process::id());
    system.refresh_processes_specifics(
        ProcessesToUpdate::Some(&[pid]),
        true,
        ProcessRefreshKind::nothing().without_tasks().with_memory(),
    );
    let process = system.process(pid).unwrap();
    // Windows 上 sysinfo 的 virtual_memory 对应 PrivateUsage，不受工作集修剪影响。
    let bytes = if cfg!(windows) {
        process.virtual_memory()
    } else {
        process.memory()
    };
    assert!(bytes > 0);
    bytes
}
