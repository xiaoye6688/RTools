//! --smoke-utools 只在全新隔离目录运行内嵌的文本测试插件，不读取第三方插件。
use super::{Launcher, Msg, Step, after};
use crate::plugins::Msg as PluginMsg;
use iced::{Event, Task, window};
use std::fs;

pub(super) const PAGES: &[&str] = &[
    "utools-preview",
    "utools-preview-dark",
    "utools-installed",
    "utools-run",
    "utools-run-dark",
];
const QUERY: &str = "convert Hello 世界";

impl Launcher {
    pub(super) fn smoke_utools(&mut self, page: &'static str) -> Task<Msg> {
        if page.ends_with("-dark") {
            self.state.settings.theme = "dark".into();
            return after(360, Msg::Smoke(Step::Capture));
        }
        self.state.settings.theme = "light".into();
        let work = match page {
            "utools-preview" => {
                let _ = self.update(Msg::Plugins(PluginMsg::CancelRemove));
                let run = self.smoke.as_ref().expect("隔离配置");
                assert_eq!(rtools_store::data_dir(), run.dir);
                let dir = run.dir.join("utools-example");
                fs::create_dir(&dir).unwrap();
                let path = dir.join("plugin.json");
                fs::write(
                    &path,
                    include_str!("../../../crates/plugins/examples/utools-text/plugin.json"),
                )
                .unwrap();
                fs::write(
                    dir.join("preload.js"),
                    include_str!("../../../crates/plugins/examples/utools-text/preload.js"),
                )
                .unwrap();
                self.update(Msg::Window(
                    self.main_window.unwrap(),
                    Event::Window(window::Event::FileDropped(path)),
                ))
            }
            "utools-installed" => self.update(Msg::Plugins(PluginMsg::ConfirmImport)),
            "utools-run" => {
                self.query = QUERY.to_owned();
                let item = self.library.results(&self.state, QUERY, None).remove(0);
                assert_eq!(item.name, "文本小助手");
                let open = self.update(Msg::Launch(item));
                self.plugin.assert_utools_input(QUERY);
                let run = self.update(Msg::Plugins(PluginMsg::Run(None)));
                Task::batch([open, run])
            }
            _ => unreachable!(),
        };
        Task::batch([work, after(120, Msg::Smoke(Step::WaitUtools(page, 120)))])
    }

    pub(super) fn wait_utools(&self, page: &'static str, remaining: u8) -> Task<Msg> {
        if self.plugin.utools_ready(page) {
            return after(360, Msg::Smoke(Step::Capture));
        }
        assert!(remaining > 0, "uTools 自检超时 {page}");
        after(100, Msg::Smoke(Step::WaitUtools(page, remaining - 1)))
    }
}
