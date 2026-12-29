//! 先完整验证随附目录，再单独检查 ZTools V2 在线目录。整个过程中不启动插件。

use super::{Launcher, Msg, Section, Step, after};
use crate::plugins::Msg as PluginMsg;
use iced::Task;
use rtools_market::Source;

pub(super) const PAGES: &[&str] = &[
    "rtools-market",
    "rtools-market-dark",
    "rtools-detail",
    "rtools-detail-dark",
    "rtools-installed",
    "rtools-installed-dark",
    "rtools-remove",
    "rtools-remove-dark",
    "market",
];

impl Launcher {
    pub(super) fn smoke_market(&mut self, page: &str) -> Task<Msg> {
        // 同一页面直接切换主题，避免第二次安装或重复触发网络请求。
        if page.ends_with("-dark") {
            self.state.settings.theme = "dark".into();
            return after(360, Msg::Smoke(Step::Capture));
        }
        self.state.settings.theme = "light".into();
        let action = match page {
            "rtools-market" => {
                assert_eq!(self.section, Section::Plugins);
                self.plugin.prepare_bundled_market();
                self.update(Msg::Section(Section::Market))
            }
            "rtools-detail" => {
                assert_eq!(self.section, Section::Market);
                self.update(Msg::Plugins(self.plugin.sample_details()))
            }
            "rtools-installed" => {
                let run = self.smoke.as_ref().expect("当前为隔离自检");
                assert_eq!(rtools_store::data_dir(), run.dir);
                return Task::batch([
                    self.update(Msg::Plugins(self.plugin.sample_install())),
                    after(100, Msg::Smoke(Step::WaitInstall)),
                ]);
            }
            "rtools-remove" => {
                assert_eq!(self.section, Section::Plugins);
                let action = self.update(Msg::Plugins(self.plugin.sample_removal()));
                self.plugin.check_remove_prompt();
                action
            }
            "market" => {
                let _ = self.update(Msg::Plugins(PluginMsg::CancelRemove));
                let open = self.update(Msg::Section(Section::Market));
                let switch = self.update(Msg::Plugins(PluginMsg::Source(Source::ZTools)));
                assert!(self.plugin.loading_market(), "未开始读取 ZTools 目录");
                return Task::batch([open, switch, after(150, Msg::Smoke(Step::WaitMarket))]);
            }
            _ => unreachable!("unknown market page: {page}"),
        };
        Task::batch([action, after(360, Msg::Smoke(Step::Capture))])
    }

    pub(super) fn wait_for_sample(&mut self) -> Task<Msg> {
        if !self.plugin.sample_installed() {
            return after(100, Msg::Smoke(Step::WaitInstall));
        }
        Task::batch([
            self.update(Msg::Plugins(PluginMsg::Installed)),
            after(360, Msg::Smoke(Step::Capture)),
        ])
    }
}
