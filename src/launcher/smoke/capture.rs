//! 用合成图片走真实的选区、裁切、二维码识别和返回流程。只保存当前进程的渲染帧。
use super::{Launcher, Msg, Page, Step, after};
use crate::launcher::{
    screenshot::{Command, Event},
    search_title,
};
use crate::toolkit::Msg as Tool;
use iced::{Point, Size, Task, widget::image::Handle, window};
use rtools_desktop as desktop;

pub(super) const PAGES: &[&str] = &[
    "capture-select",
    "capture-toolbar",
    "capture-qr",
    "capture-back",
    "capture-convert",
    "capture-convert-back",
    "capture-direct",
];

fn sample_png() -> Vec<u8> {
    rtools_tools::qr_png("RTools · 本地识别").expect("生成样例二维码")
}

fn sample_frame() -> Handle {
    let qr = image::load_from_memory(&sample_png()).expect("读取样例二维码");
    let qr = qr
        .resize_exact(360, 360, image::imageops::FilterType::Nearest)
        .into_rgba8();
    let mut frame = image::RgbaImage::from_pixel(1600, 1000, image::Rgba([208, 226, 246, 255]));
    image::imageops::replace(&mut frame, &qr, 620, 320);
    Handle::from_rgba(1600, 1000, frame.into_raw())
}

impl Launcher {
    pub(super) fn smoke_capture(&mut self, page: Option<&str>) -> Task<Msg> {
        match page {
            Some("capture-select") => {
                let _ = self.open_tool("screenshot", None);
                self.capturing = true;
                self.visible = false;
                self.focused = false;
                let display = if self.offscreen {
                    0
                } else {
                    desktop::hide(search_title());
                    desktop::capture_display()
                };
                let open = self.screen_event(Event::Frozen(display, Ok(sample_frame())));
                Task::batch([open, self.smoke_after(950, Step::Capture)])
            }
            Some("capture-toolbar") => {
                let editor = self.shot.editor.as_ref().expect("打开截图选区");
                window::size(editor.id).map(|size| Msg::Smoke(Step::SelectArea(size)))
            }
            Some("capture-qr") => {
                assert!(self.tools.screenshot_bytes().is_none());
                let scan = self.screen_event(Event::Run(Command::Qr));
                Task::batch([scan, after(120, Msg::Smoke(Step::WaitQr(60)))])
            }
            Some("capture-back") => {
                assert!(self.shot.editor.is_none() && !self.capturing);
                let back = self.update(Msg::Back);
                assert_eq!(self.page, Page::Tool("screenshot"));
                let bytes = self.tools.screenshot_bytes().expect("识别返回后保留选区");
                let cropped = image::load_from_memory(&bytes).expect("读取裁切图");
                assert_eq!((cropped.width(), cropped.height()), (640, 500));
                Task::batch([back, self.capture_drawn()])
            }
            Some("capture-convert") => {
                let convert = self.update(Msg::Toolkit(Tool::ScreenshotTo("image")));
                assert_eq!(self.page, Page::Tool("image"));
                // 加载后用样例名替代默认输出目录，不能把本机路径写进截图。
                let name = Msg::Pictures(crate::pictures::Msg::Output("选区图片.png".into()));
                convert
                    .chain(Task::done(name))
                    .chain(self.smoke_after(300, Step::Capture))
            }
            Some("capture-convert-back") => {
                let png = self.pictures.previous_screenshot().expect("保留已裁切截图");
                assert_eq!(image::load_from_memory(&png).unwrap().width(), 640);
                let back = self.update(Msg::Back);
                assert!(!self.capturing && self.page == Page::Tool("screenshot"));
                Task::batch([back, self.capture_drawn()])
            }
            Some("capture-direct") => {
                assert!(self.tools.screenshot_bytes().is_some());
                let open = self.open_tool("qr-code", None);
                let _ = self.update(Msg::Toolkit(Tool::Capture(true)));
                assert!(!self.capturing && self.tools.recognized_qr().is_none());
                let scan = self.update(Msg::Captured(Ok(sample_png())));
                Task::batch([open, scan, after(120, Msg::Smoke(Step::WaitQr(60)))])
            }
            None => {
                assert!(self.tools.screenshot_bytes().is_none());
                let run = self.smoke.as_ref().expect("隔离自检");
                std::fs::write(
                    run.dir.join("smoke.txt"),
                    format!(
                        "frames={} capture={} (fixtures)\n",
                        run.frame,
                        run.pages.join(",")
                    ),
                )
                .expect("写入截图检查结果");
                iced::exit()
            }
            _ => unreachable!(),
        }
    }

    pub(super) fn smoke_select_area(&mut self, size: Size) -> Task<Msg> {
        let at = |x: f32, y: f32| Point::new(x * size.width, y * size.height);
        // 反向拖选，移动选区，再从右下角放大。
        for (from, to) in [
            (at(0.66, 0.68), at(0.28, 0.22)),
            (at(0.45, 0.45), at(0.47, 0.48)),
            (at(0.68, 0.71), at(0.70, 0.75)),
        ] {
            let _ = self.screen_event(Event::Press(from, size));
            let _ = self.screen_event(Event::Drag(to));
            let _ = self.screen_event(Event::Release(to));
        }
        self.smoke_after(400, Step::Capture)
    }
}
