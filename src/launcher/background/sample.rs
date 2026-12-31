//! 使用隔离目录的合成图，不展开原生选择器或读取用户壁纸。
use super::{Event::*, Launcher, Msg, Surface};
use crate::launcher::{Section, smoke::Step};
use iced::Task;
use std::{fs, path::Path};

pub(in crate::launcher) const PAGES: &[(&str, &str)] = &[
    ("background-search", "搜索背景"),
    ("background-blur", "搜索背景 · 调整模糊"),
    ("background-reload", "从本地偏好恢复"),
    ("background-panel", "超级面板背景"),
    ("background-tool", "内置工具背景"),
    ("background-main", "主窗口背景"),
    ("background-settings", "自定义背景与透明度"),
    ("background-error", "换图失败保留原图"),
    ("background-reset", "单独重置一个界面"),
];

fn fixture(path: &Path) {
    // 生成有清晰边缘的色带，模糊前后可直接比较。
    let png = image::RgbImage::from_fn(640, 400, |x, y| {
        let u = x as f32 / 640.;
        let v = y as f32 / 400.;
        let ridge = 0.46 + (u * 5.1).cos() * 0.14 - u * 0.23;
        let color = if v < ridge {
            [142, 171, 254]
        } else if v < ridge + 0.17 {
            [83, 96, 203]
        } else if v < ridge + 0.36 + (u * 6.).sin() * 0.09 {
            [161, 111, 218]
        } else {
            [247, 180, 141]
        };
        image::Rgb(color)
    });
    let file = fs::File::create_new(path).expect("创建专用背景样例");
    png.write_to(&mut std::io::BufWriter::new(file), image::ImageFormat::Png)
        .unwrap();
}

impl Launcher {
    pub(in crate::launcher) fn check_background_reset(&self) {
        let slot = &self.background_ui.slots[&Surface::Search];
        assert!(!slot.loading && slot.photo.is_none() && slot.error.is_none());
        assert_eq!(
            self.state.settings.backgrounds[Surface::Search],
            Default::default()
        );
    }

    pub(in crate::launcher) fn smoke_background(&mut self, page: &str) -> Task<Msg> {
        use Surface::*;
        let path = self
            .smoke
            .as_ref()
            .expect("背景自检")
            .dir
            .join("fixture.png");
        let task = match page {
            "background-search" => {
                fixture(&path);
                self.state.settings.theme = "light".into();
                self.state.settings.color_scheme = rtools_store::ColorScheme::Iris;
                let close = self.close_main();
                let show = self.show();
                let _ = self.background_event(Window(Search, 85));
                let _ = self.background_event(Image(Search, 35));
                let load = self.background_event(Import(Search, path));
                Task::batch([close, show, load])
            }
            "background-blur" => {
                assert!(self.background_ui.slots[&Search].photo.is_some());
                let _ = self.background_event(Blur(Search, 8));
                self.background_event(Blur(Search, 57))
            }
            "background-reload" => {
                let saved = rtools_store::load().settings.backgrounds;
                assert_eq!(saved[Search].image.as_ref(), Some(&path));
                assert_eq!(saved[Search].window_opacity, 85);
                assert_eq!(saved[Search].blur, 57);
                self.state.settings.backgrounds = saved;
                self.background_ui = Default::default();
                self.restore_backgrounds()
            }
            "background-panel" => {
                assert!(self.background_ui.slots[&Search].photo.is_some());
                self.query = "翻译 Good morning".into();
                let open = self.manual_panel();
                assert_eq!(self.popup_surface(), Panel);
                let load = self.background_event(Import(Panel, path));
                Task::batch([open, load])
            }
            "background-tool" => {
                let open = self.open_tool("calculator", None);
                assert_eq!(self.popup_surface(), Tool);
                let example = self.update(Msg::Toolkit(crate::toolkit::Msg::Example(
                    "sqrt(144) + 2^3",
                )));
                let _ = self.background_event(Image(Tool, 25));
                let load = self.background_event(Import(Tool, path));
                Task::batch([open, example, load])
            }
            "background-main" => {
                let open = self.update(Msg::Section(Section::Home));
                let _ = self.background_event(Window(Main, 92));
                let load = self.background_event(Import(Main, path));
                Task::batch([open, load])
            }
            "background-settings" => {
                let open = self.update(Msg::Section(Section::Settings));
                let _ = self.background_event(Edit(Search));
                Task::batch([open, self.restore_backgrounds()])
            }
            "background-error" => {
                assert!(
                    Surface::ALL
                        .iter()
                        .all(|t| self.background_ui.slots[t].photo.is_some())
                );
                let _ = self.background_event(Blur(Search, 27));
                self.background_event(Import(Search, path.with_file_name("missing.jpg")))
            }
            "background-reset" => {
                let original = &self.background_ui.slots[&Search];
                assert!(original.error.is_some() && original.photo.is_some());
                assert_eq!(original.photo.as_ref().unwrap().blur, 27);
                let late = self.background_event(Import(Search, path));
                let _ = self.background_event(Reset(Search));
                let saved = rtools_store::load().settings.backgrounds;
                assert_eq!(saved[Search], Default::default());
                assert_eq!(saved[Main].window_opacity, 92);
                assert!(saved[Panel].image.is_some() && saved[Tool].image.is_some());
                late
            }
            _ => unreachable!(),
        };
        Task::batch([task, self.smoke_after(900, Step::Capture)])
    }
}
