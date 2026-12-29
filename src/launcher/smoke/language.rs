//! 在隔离配置中走实际的设置消息、持久化和工具索引更新路径。
use super::{Launcher, Msg, Run, Section, Step, after};
use crate::launcher::{OptionKey, library::Shelf};
use iced::Task;
use rtools_i18n::{language, languages, tr};
use std::{fs, path::PathBuf};

impl Run {
    pub(super) fn language_run(dir: PathBuf) -> Self {
        let pages = std::iter::once("language-home")
            .chain(languages().map(|(code, _)| code))
            .chain(["language-tools", "system"])
            .collect();
        Self {
            dir,
            pages,
            frame: 0,
            focus: vec![],
        }
    }
}

impl Launcher {
    pub(super) fn smoke_language(&mut self, next: Option<&'static str>) -> Task<Msg> {
        let Some(code) = next else {
            let run = self.smoke.as_ref().expect("language smoke");
            fs::write(
                run.dir.join("smoke.txt"),
                format!(
                    "frames={} languages={} system={}",
                    run.frame,
                    run.pages.join(","),
                    language()
                ),
            )
            .expect("write language diagnostics");
            return iced::exit();
        };
        let change = |code| Msg::Change(OptionKey::Language(code));
        let action = if code == "language-tools" {
            let _ = self.update(change("en"));
            self.update(Msg::Section(Section::Home))
        } else {
            let show = self.update(Msg::Section(Section::Settings));
            let switch = self.update(change(code));
            assert_eq!(rtools_store::load().settings.language, code);
            if code != "system" {
                assert_eq!(language(), code);
            }
            let pins = self.library.shelf(&self.state, Shelf::Pinned);
            assert_eq!(pins[0].name, tr("计算器"));
            assert_eq!(pins[0].target, "tool:calculator");
            Task::batch([show, switch])
        };
        Task::batch([action, after(420, Msg::Smoke(Step::Capture))])
    }
}
