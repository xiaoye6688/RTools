//! 隔离自检只用固定样本。不会读取选区、系统凭据或访问翻译服务。
use super::preferences::models::Action;
use super::{
    Event, Launcher, Msg, Page, Section, Selection, Service, Task, TranslationMode,
    preferences::Change,
};
use crate::launcher::smoke::Step;
use crate::pictures::Msg as Picture;
use iced::keyboard::{Key, Modifiers, key::Named};
use std::io::Write;

impl Launcher {
    pub(in crate::launcher) fn panel_sample(&mut self, page: &str) -> Task<Msg> {
        assert!(self.smoke.is_some());
        let action = match page {
            "super-text" => {
                self.select_sample_language();
                self.query = "翻译 Build small tools that work beautifully together.".into();
                let task = self.manual_panel();
                assert_eq!(
                    self.panel.input(),
                    "Build small tools that work beautifully together."
                );
                task
            }
            "super-auto" => self.sample_translation(),
            "super-consent" | "super-activity" | "super-retry" => self.sample_short_word(page),
            "super-result" => self.sample_expanded_translation(),
            "super-reuse" => {
                let task = self.panel_action(Event::UseTranslation);
                assert_eq!(self.panel.input(), "做一些小巧的工具，让它们默契配合。");
                assert!(self.panel.session.previous.is_some() && !self.panel.session.translating);
                task
            }
            "super-files" => self.sample_file_menu(),
            #[cfg(feature = "legacy-js")]
            "super-plugin" => {
                // 只使用模拟文件名。走真实的插件入口，验证未获授权时不会读盘。
                let path = std::path::PathBuf::from("设计稿.png");
                self.panel
                    .replace(Ok(Selection::Files(vec![path])), super::Language::Smart);
                let item = self.panel_file_plugins().pop().expect("图片插件");
                let task = self.panel_plugin(item);
                self.plugin.check_sample_input(false);
                task
            }
            #[cfg(feature = "legacy-js")]
            "super-permission" => {
                let task = self.update(Msg::Plugins(crate::plugins::Msg::Run(None)));
                self.plugin.check_sample_input(true);
                task
            }
            "super-convert" => self.sample_conversion(),
            "super-images" => {
                let paths = ["海报.png", "设计稿.png", "图标.png"].map(|name| {
                    let folder = if cfg!(windows) {
                        r"D:\示例图片"
                    } else {
                        "/Users/Demo/Pictures"
                    };
                    std::path::Path::new(folder).join(name)
                });
                self.present_panel(Ok(Selection::Files(paths.into())), false)
            }
            "super-batch" => self.sample_first_action("image"),
            "super-pair" => self.sample_text_files(),
            "super-compare" => self.sample_first_action("file-compare"),
            "super-json" => {
                let input = r#"{"product":"RTools","tools":["翻译","图片转换"]}"#;
                let task = self.present_panel(Ok(Selection::Text(input.into())), false);
                assert!(
                    self.panel_text_plugins(input)
                        .iter()
                        .all(|p| p.target != "plugin:photo-info")
                );
                task
            }
            "super-format" => self.sample_first_action("json-format"),
            "super-document" | "super-hashes" | "super-video" | "super-audio" | "super-url" => {
                self.sample_file_actions(page)
            }
            "super-formats" => {
                self.panel.file_page(super::files::Page::Inspecting);
                let task = self.panel_action(Event::Inspected(
                    self.panel.revision,
                    Ok(super::online::sample_info()),
                ));
                assert_eq!(self.panel_choices().len(), 3);
                task
            }
            "super-empty" => self.present_panel(Ok(Selection::Empty), false),
            "super-empty-up" | "super-compact" | "super-compact-dark" | "super-grid-key"
            | "super-unconfigured" => self.sample_shortcuts(page),
            "super-settings" | "super-update" | "super-confirm" | "super-models" | "super-ai" => {
                self.sample_settings(page)
            }
            _ => unreachable!(),
        };
        let capture = if matches!(page, "super-compare" | "super-format") {
            self.capture_drawn()
        } else {
            // 设置页在单独的主窗口中，等窗口创建完成后再取得对应的窗口 ID。
            self.smoke_after(650, Step::Capture)
        };
        Task::batch([action, capture])
    }

    fn sample_settings(&mut self, page: &str) -> Task<Msg> {
        match page {
            "super-settings" => {
                #[cfg(windows)]
                self.check_panel_dismissal();
                self.state.settings.super_panel = Default::default();
                let _ = self.panel_action(Event::Configure(Change::Gesture("middle-hold")));
                assert_eq!(self.state.settings.super_panel.gesture, "middle-hold");
                self.open_section(Section::Super, None)
            }
            "super-update" | "super-confirm" => {
                self.panel
                    .dependencies
                    .sample_update(page == "super-confirm");
                Task::none()
            }
            "super-models" => {
                self.panel.dependencies.samples();
                for change in [
                    Change::Provider(Service::Chat),
                    Change::Prompt("保留代码、产品名和 Markdown 格式。".into()),
                    Change::Auto(true),
                ] {
                    let _ = self.configure_panel(change);
                }
                assert!(self.panel.draft.config.automatic);
                assert!(!self.state.settings.super_panel.translator.automatic);
                let task = self.panel.draft.sample_models();
                assert!(self.panel.draft.config.ai["chat"].model.is_empty());
                task
            }
            "super-ai" => {
                let _ = self.configure_panel(Change::Models(Action::Filter("transl".into())));
                assert_eq!(self.panel.draft.models.matches().len(), 3);
                let _ =
                    self.configure_panel(Change::Models(Action::Pick("demo-translator".into())));
                assert_eq!(self.panel.draft.config.ai["chat"].model, "demo-translator");
                assert!(!self.panel.draft.models.open);
                Task::none()
            }
            _ => unreachable!("仅处理面板设置"),
        }
    }

    fn sample_shortcuts(&mut self, page: &str) -> Task<Msg> {
        assert!(self.offscreen && self.page == Page::Super && self.panel.session.is_empty());
        match page {
            "super-empty-up" => {
                self.panel.direction = rtools_desktop::PanelDirection::Up;
                let entries = self.panel_choices();
                assert_eq!(
                    entries
                        .iter()
                        .filter(|e| matches!(e.event, Event::Pin(_)))
                        .count(),
                    5
                );
            }
            "super-compact" => {
                let full = self.panel_size();
                self.panel.direction = rtools_desktop::PanelDirection::Down;
                self.state.pins.clear();
                let entries = self.panel_choices();
                assert_eq!(entries.len(), 6);
                assert!(
                    entries[..5]
                        .iter()
                        .all(|e| matches!(e.event, Event::Tool(_)))
                );
                assert!(matches!(entries[5].event, Event::Customize));
                assert!(self.panel_size().1 < full.1);
            }
            "super-compact-dark" => self.state.settings.theme = "dark".into(),
            "super-grid-key" => {
                for key in [Named::ArrowDown, Named::ArrowRight, Named::ArrowDown] {
                    let _ = self.panel_key(Key::Named(key), Modifiers::empty());
                }
                assert_eq!(self.panel.session.highlighted, Some(4));
            }
            "super-unconfigured" => {
                self.state.settings.theme = "light".into();
                self.state.settings.super_panel.tools.clear();
                assert!(self.panel.paste(Ok("   Hello   ".into())));
                assert_eq!(self.panel.input(), "   Hello   ");
                assert!(!self.panel.session.translating);
                let task = self.panel_action(Event::Clear);
                assert!(self.panel.session.highlighted.is_none());
                assert_eq!(self.panel_choices().len(), 1);
                assert!(matches!(self.panel_choices()[0].event, Event::Customize));
                return task;
            }
            _ => unreachable!(),
        }
        Task::none()
    }

    #[cfg(windows)]
    fn check_panel_dismissal(&mut self) {
        use crate::launcher::search_title;
        use rtools_desktop::{Event::OutsidePanel, launcher_is_tool_window};

        // 不注册系统钩子，直接把托盘线程的按下通知交给真实快捷窗。
        assert!(self.offscreen || launcher_is_tool_window(search_title()));
        self.focused = false;
        let id = self.panel.opening;
        let _ = self.handle(Msg::Native(OutsidePanel(id.wrapping_sub(1))));
        assert!(self.visible && self.page == Page::Super);
        let _ = self.handle(Msg::Native(OutsidePanel(id)));
        assert!(
            !self.visible
                && self.page == Page::Home
                && (self.offscreen || !launcher_is_tool_window(search_title()))
        );
    }

    fn sample_translation(&mut self) -> Task<Msg> {
        self.state.settings.super_panel.translator.service = Service::Memory.id().into();
        self.panel.begin_translation(TranslationMode::Automatic);
        let loading = self.panel_size();
        let task = self.panel_action(Event::Translated(
            self.panel.revision,
            Ok("做一些小巧的工具，让它们默契配合。".into()),
        ));
        assert_eq!(self.panel_size(), loading);
        task
    }

    fn sample_expanded_translation(&mut self) -> Task<Msg> {
        #[cfg(windows)]
        assert!(
            self.offscreen
                || rtools_desktop::launcher_is_tool_window(crate::launcher::search_title())
        );
        self.state.settings.theme = "dark".into();
        let before = self.panel_size();
        let task = self.panel_action(Event::ToggleResult);
        assert!(self.panel_size().1 > before.1);
        task
    }

    fn sample_file_actions(&mut self, page: &str) -> Task<Msg> {
        use super::files::Action;
        let english = rtools_i18n::language().starts_with("en");
        let file = |name: &str| {
            let base = if cfg!(windows) {
                r"D:\示例"
            } else {
                "/Users/Demo"
            };
            Ok(Selection::Files(vec![
                std::path::Path::new(base).join(name),
            ]))
        };
        match page {
            "super-document" => {
                self.state.settings.theme = "dark".into();
                let task = self.present_panel(
                    file(if english {
                        "Guide.pdf"
                    } else {
                        "产品说明.pdf"
                    }),
                    false,
                );
                let _ = self.panel_key(Key::Named(Named::ArrowDown), Modifiers::empty());
                let _ = self.panel_key(Key::Named(Named::ArrowDown), Modifiers::empty());
                assert_eq!(self.panel.session.highlighted, Some(1));
                assert!(matches!(
                    self.panel_choices()[1].event,
                    Event::File(_, Action::Hash)
                ));
                task
            }
            "super-hashes" => {
                // 使用相同扩展名，防止菜单因切换为图片而重新排列。
                let dir = &self.smoke.as_ref().unwrap().dir;
                let fixture = dir.join("sample.pdf");
                #[cfg(target_os = "macos")]
                let fixture = dir
                    .canonicalize()
                    .unwrap()
                    .join(fixture.file_name().unwrap());
                std::fs::File::create_new(&fixture)
                    .unwrap()
                    .write_all(b"abc")
                    .unwrap();
                let display = std::mem::replace(&mut self.panel.session.files[0], fixture);
                let task = self.panel_key(Key::Named(Named::Enter), Modifiers::empty());
                self.panel.session.files[0] = display;
                task
            }
            "super-video" => {
                assert!(
                    self.panel
                        .digest_text(0)
                        .is_some_and(|s| s.starts_with("ba7816bf"))
                );
                self.state.settings.theme = "light".into();
                self.state.settings.super_panel.ffmpeg = true;
                let task = self.present_panel(
                    file(if english {
                        "Travel.mp4"
                    } else {
                        "旅行短片.mp4"
                    }),
                    false,
                );
                self.state.settings.super_panel.ffmpeg = false;
                assert!(
                    !self
                        .panel_choices()
                        .iter()
                        .any(|c| matches!(c.event, Event::File(_, Action::Video | Action::Audio)))
                );
                self.state.settings.super_panel.ffmpeg = true;
                assert!(matches!(
                    self.panel_choices()[0].event,
                    Event::File(_, Action::Video)
                ));
                task
            }
            "super-audio" => {
                let task = self.file_action(Action::Audio);
                assert_eq!(self.panel_choices().len(), 4);
                task
            }
            "super-url" => {
                self.state.settings.super_panel.yt_dlp = true;
                let task = self.present_panel(
                    Ok(Selection::Text("https://example.org/watch?v=demo".into())),
                    false,
                );
                self.state.settings.super_panel.yt_dlp = false;
                assert!(
                    !self
                        .panel_choices()
                        .iter()
                        .any(|c| matches!(c.event, Event::File(_, Action::Inspect)))
                );
                self.state.settings.super_panel.yt_dlp = true;
                assert!(
                    self.panel_choices()
                        .iter()
                        .any(|c| matches!(c.event, Event::File(_, Action::Inspect)))
                );
                task
            }
            _ => unreachable!(),
        }
    }

    fn sample_file_menu(&mut self) -> Task<Msg> {
        self.state.settings.theme = "light".into();
        let path = if cfg!(windows) {
            r"D:\示例图片\设计稿.png"
        } else {
            "/Users/Demo/Pictures/设计稿.png"
        };
        #[cfg(feature = "legacy-js")]
        {
            self.plugin.sample_file_plugin();
            self.library.update_plugins(&self.plugin);
        }
        let task = self.present_panel(Ok(Selection::Files(vec![path.into()])), false);
        assert_eq!(self.panel.session.files.len(), 1);
        assert!(self.panel.session.output.is_none());
        #[cfg(feature = "legacy-js")]
        assert!(self.panel_choices().iter().any(|choice| {
            matches!(
                &choice.event,
                Event::Plugin(item, revision)
                    if item.target == "plugin:photo-info"
                        && *revision == self.panel.revision
            )
        }));
        task
    }

    fn sample_first_action(&mut self, expected: &'static str) -> Task<Msg> {
        assert_eq!(self.panel.session.highlighted, None);
        let _ = self.panel_key(Key::Named(Named::ArrowDown), Modifiers::empty());
        // 菜单方向或排序发生变化时，在按回车前拦下外部操作。
        let index = self.panel.session.highlighted.expect("示例操作应已选中");
        assert!(matches!(self.panel_choices()[index].event, Event::Tool(id) if id == expected));
        let action = self.panel_key(Key::Named(Named::Enter), Modifiers::empty());
        assert!(self.page == Page::Tool(expected));
        action
    }

    fn sample_conversion(&mut self) -> Task<Msg> {
        // 读取本次自检生成的 PNG。传回界面时仍用示例文件名，截图不含本机目录。
        let dir = &self.smoke.as_ref().expect("isolated smoke test").dir;
        let fixture = dir.join("super-text.png");
        let display = std::mem::replace(&mut self.panel.session.files[0], fixture.clone());
        self.sample_first_action("image").map(move |msg| match msg {
            Msg::Pictures(Picture::Loaded(ticket, path, result)) => {
                assert!(path.as_ref() == Some(&fixture) && result.is_ok());
                Msg::Pictures(Picture::Loaded(ticket, Some(display.clone()), result))
            }
            other => other,
        })
    }

    fn sample_text_files(&mut self) -> Task<Msg> {
        let dir = &self.smoke.as_ref().expect("isolated smoke test").dir;
        let files =
            [("原文.txt", "选中文字"), ("校订.txt", "选中文字或文件")].map(|(name, text)| {
                let path = dir.join(name);
                std::fs::File::create_new(&path)
                    .and_then(|mut file| file.write_all(text.as_bytes()))
                    .expect("write panel fixture");
                path
            });
        let task = self.present_panel(Ok(Selection::Files(files.into())), false);
        assert!(!self.panel_choices().iter().any(|choice| {
            matches!(&choice.event, Event::Plugin(item, _) if item.target == "plugin:photo-info")
        }));
        task
    }
}
