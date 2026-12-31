//! 隔离检查真实的主题切换、保存、系统明暗变化和多窗口渲染。
use super::{Launcher, Msg, Run, Section, Step, context_menu, tool_item};
use crate::launcher::OptionKey;
use iced::{Point, Task, theme::Mode};
use rtools_store::ColorScheme::{self, *};
use std::{fs, path::PathBuf};

#[derive(Clone, Copy)]
enum Scene {
    Search,
    Menu,
    Settings,
    Workspace,
}

use Scene::*;

// 同一组内容分别渲染深浅色，方便对照工具图标和控件状态。
const CASES: &[(&str, &str, ColorScheme, Mode, Scene)] = &[
    ("theme-iris", "鸢尾紫", Iris, Mode::Light, Search),
    ("theme-iris-dark", "鸢尾紫 · 深色", Iris, Mode::Dark, Search),
    ("theme-terra", "陶土橙", Terra, Mode::Light, Search),
    (
        "theme-terra-dark",
        "陶土橙 · 深色",
        Terra,
        Mode::Dark,
        Search,
    ),
    ("theme-mint", "薄荷青", Mint, Mode::Light, Search),
    ("theme-mint-dark", "薄荷青 · 深色", Mint, Mode::Dark, Search),
    ("theme-slate", "雾蓝灰", Slate, Mode::Light, Search),
    (
        "theme-slate-dark",
        "雾蓝灰 · 深色",
        Slate,
        Mode::Dark,
        Search,
    ),
    ("theme-menu", "右键菜单 · 浅色", Iris, Mode::Light, Menu),
    (
        "theme-menu-dark",
        "右键菜单 · 深色",
        Slate,
        Mode::Dark,
        Menu,
    ),
    (
        "theme-settings-iris",
        "设置 · 鸢尾紫",
        Iris,
        Mode::Light,
        Settings,
    ),
    (
        "theme-settings-terra",
        "设置 · 陶土橙",
        Terra,
        Mode::Dark,
        Settings,
    ),
    (
        "theme-settings-mint",
        "设置 · 薄荷青",
        Mint,
        Mode::Light,
        Settings,
    ),
    (
        "theme-settings-slate",
        "设置 · 雾蓝灰",
        Slate,
        Mode::Dark,
        Settings,
    ),
    (
        "theme-workspace",
        "工作台 · 浅色",
        Iris,
        Mode::Light,
        Workspace,
    ),
    (
        "theme-workspace-dark",
        "工作台 · 深色",
        Mint,
        Mode::Dark,
        Workspace,
    ),
];

pub(super) fn caption(name: &str) -> &'static str {
    CASES
        .iter()
        .find(|c| c.0 == name)
        .map_or("界面主题", |c| c.1)
}

impl Run {
    pub(super) fn theme_run(dir: PathBuf) -> Self {
        Self {
            dir,
            pages: CASES
                .iter()
                .map(|c| c.0)
                .chain(
                    crate::launcher::background::sample::PAGES
                        .iter()
                        .map(|c| c.0),
                )
                .collect(),
            frame: 0,
            focus: vec![],
        }
    }

    pub(super) fn is_theme_sample(&self) -> bool {
        self.pages.first() == Some(&CASES[0].0)
    }
}

impl Launcher {
    // 仅作用于当前隔离进程，复用各语言的主题和面板截图样例。
    pub(in crate::launcher) fn select_sample_language(&mut self) {
        assert!(self.smoke.is_some());
        if let Ok(code) = std::env::var("RTOOLS_SMOKE_LANGUAGE") {
            let language = rtools_i18n::preference_code(&code);
            self.state.settings.language = language.to_owned();
            rtools_i18n::select(language);
            self.library.reload_language();
        }
    }

    pub(in crate::launcher) fn prepare_theme_sample(&mut self) -> bool {
        if !self.smoke.as_ref().is_some_and(Run::is_theme_sample) {
            return false;
        }
        self.select_sample_language();
        self.apps_loading = false;
        self.state.recent = [
            "image",
            "memo",
            "ocr",
            "file-compare",
            "focus",
            "archive",
            "plugins",
        ]
        .map(tool_item)
        .into();
        self.state.pins = [
            "screenshot",
            "clipboard",
            "color-picker",
            "calendar",
            "qr-code",
            "json-format",
        ]
        .map(tool_item)
        .into();
        true
    }

    pub(super) fn smoke_theme(&mut self, frame: usize) -> Task<Msg> {
        let Some(&(_, _, scheme, mode, scene)) = CASES.get(frame) else {
            if let Some(&(page, _)) =
                crate::launcher::background::sample::PAGES.get(frame - CASES.len())
            {
                return self.smoke_background(page);
            }
            self.check_background_reset();
            let run = self.smoke.as_ref().expect("主题自检");
            fs::write(
                run.dir.join("smoke.txt"),
                format!(
                    "frames={frame} themes=4 modes=2 system=ok backgrounds=4 language={}",
                    rtools_i18n::language()
                ),
            )
            .expect("写入主题自检记录");
            return iced::exit();
        };
        let dark = mode == Mode::Dark;
        let appearance = match scene {
            Search | Settings => "system",
            _ if dark => "dark",
            _ => "light",
        };
        let _ = self.update(Msg::Change(OptionKey::Scheme(scheme)));
        let _ = self.update(Msg::Change(OptionKey::Appearance(appearance)));
        let saved = rtools_store::load().settings;
        assert_eq!(saved.theme, appearance);
        assert_eq!(saved.color_scheme, scheme);
        // 固定外观应忽略系统切换；跟随系统时设置项仍然是 system。
        let other = if dark { Mode::Light } else { Mode::Dark };
        let _ = self.update(Msg::SystemTheme(other));
        assert_eq!(self.theme().is_none(), appearance == "system");
        assert_eq!(
            self.content_theme().extended_palette().is_dark,
            if appearance == "system" { !dark } else { dark }
        );
        let _ = self.update(Msg::SystemTheme(mode));
        assert_eq!(self.content_theme().extended_palette().is_dark, dark);
        assert_eq!(self.state.settings.theme, appearance);

        let action = match scene {
            Search => {
                assert_eq!(self.items.first(), Some(&tool_item("image")));
                assert_eq!(
                    self.items.get(self.state.recent.len()),
                    Some(&tool_item("screenshot"))
                );
                self.select(self.state.recent.len())
            }
            Menu => {
                let _ = self.handle(Msg::CloseMenu);
                let open = self.handle(Msg::MenuAt(
                    context_menu::Target::Entry(2),
                    Point::new(256., 94.),
                ));
                let _ = self.handle(Msg::MenuHover(context_menu::Action::Open));
                open
            }
            Settings => self.update(Msg::Section(Section::Settings)),
            Workspace => self.update(Msg::Section(Section::Home)),
        };
        Task::batch([action, self.smoke_after(240, Step::Capture)])
    }
}
