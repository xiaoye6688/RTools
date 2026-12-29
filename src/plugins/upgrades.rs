//! 更新只采用在线的 RTools 目录。随附快照可供安装，不用于判断用户插件是否为最新版。

use super::{Feed, Listing, Msg, Page, Panel, Plugin, Source};
use crate::task::blocking;
use iced::Task;
use std::path::PathBuf;

#[derive(Clone, Debug)]
pub struct Report {
    items: Vec<Listing>,
    local: Vec<Plugin>,
    message: String,
}

fn check_versions(items: Vec<Listing>, local: Vec<Plugin>) -> Report {
    let count = local
        .iter()
        .filter_map(|p| p.receipt.as_ref())
        .filter(|r| items.iter().any(|i| i.updates(r)))
        .count();
    let message = if count == 0 {
        "当前在线目录中没有可用更新。".into()
    } else {
        format!("有 {count} 个插件可更新，请查看更新日志和权限。")
    };
    Report {
        items,
        local,
        message,
    }
}

impl Panel {
    pub(super) fn check(&mut self, dir: Option<PathBuf>) -> Task<Msg> {
        if self.busy() || !matches!(self.page, Page::Local) || self.removing.is_some() {
            return Task::none();
        }
        if !self
            .local
            .iter()
            .any(|p| p.receipt.is_some() && dir.as_ref().is_none_or(|d| d == &p.dir))
        {
            self.report = Some("没有通过 RTools 市场安装的插件。".into());
            return Task::none();
        }
        self.pending_details = dir;
        self.message = None;
        self.checking = true;
        self.report = Some("正在检查 RTools 插件更新…".into());
        let local = self.local.clone();
        blocking(
            move || Ok(check_versions(rtools_market::check_updates()?, local)),
            Msg::Checked,
        )
    }

    pub(super) fn checked(&mut self, result: Result<Report, String>) {
        self.checking = false;
        let requested = self.pending_details.take();
        let report = match result {
            Ok(report) => report,
            Err(error) => {
                self.report = Some(format!("检查更新失败 · {error}"));
                return;
            }
        };
        self.local = report.local;
        self.report = Some(report.message);
        // 回包时用户可能已经在浏览别的目录，不能让旧索引指向新条目。
        if !matches!(self.page, Page::Local) {
            return;
        }
        self.source = Source::RTools;
        self.offline = false;
        self.category.clear();
        self.feed = Feed::All;
        self.market = Some(report.items);
        if let Some(dir) = requested
            && let Some(plugin) = self.local.iter().find(|p| p.dir == dir)
            && let Some(receipt) = &plugin.receipt
        {
            if let Some(index) = self
                .market
                .iter()
                .flatten()
                .position(|i| i.updates(receipt))
            {
                self.filter.clear();
                self.page = Page::Details(index);
            } else {
                self.report = Some(format!("{} 在当前目录中没有可用更新。", plugin.item.name));
            }
        }
    }
}
