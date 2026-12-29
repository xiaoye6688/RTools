//! 更新只采用在线的 RTools 目录。随附快照可供安装，不用于判断用户插件是否为最新版。

use super::{
    Feed, Listing, Msg, Page, Panel, Plugin, State,
    catalog::{discover, root},
};
use crate::task::blocking;
use iced::Task;
use rtools_i18n::{tr, trf};
use rtools_market::{
    UpdateMode,
    managed::{self, Receipt},
};
use std::path::PathBuf;

#[derive(Clone, Debug)]
pub struct Report {
    items: Vec<Listing>,
    local: Vec<Plugin>,
    message: String,
}

fn update_count(items: &[Listing], local: &[Plugin]) -> usize {
    local
        .iter()
        .filter_map(|p| p.receipt.as_ref())
        .filter(|r| items.iter().any(|item| item.updates(r)))
        .count()
}

fn check_versions(items: Vec<Listing>, local: Vec<Plugin>) -> Report {
    let count = update_count(&items, &local);
    let message = if count == 0 {
        tr("当前在线目录中没有可用更新。").into()
    } else {
        trf!("有 {} 个插件可更新，请查看更新日志和权限。", count)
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
            self.report = Some(tr("没有通过 RTools 市场安装的插件。").into());
            return Task::none();
        }
        self.pending_details = dir;
        self.message = None;
        self.checking = true;
        self.report = Some(tr("正在检查 RTools 插件更新…").into());
        let local = self.local.clone();
        blocking(
            move || Ok(check_versions(rtools_market::check_updates()?, local)),
            Msg::Checked,
        )
    }

    pub(super) fn checked(&mut self, result: Result<Report, String>) {
        self.checking = false;
        self.updating.clear();
        let requested = self.pending_details.take();
        let report = match result {
            Ok(report) => report,
            Err(error) => {
                self.report = Some(trf!("检查更新失败 · {}", error));
                return;
            }
        };
        self.local = report.local;
        self.report = Some(report.message);
        // 回包时用户可能已经在浏览别的目录，不能让旧索引指向新条目。
        if self.listing || !matches!(self.page, Page::Local) {
            return;
        }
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
                self.report = Some(trf!("{} 在当前目录中没有可用更新。", plugin.item.name));
            }
        }
    }
}

struct Upgrade {
    item: Listing,
    dir: PathBuf,
    previous: Receipt,
}

impl Upgrade {
    fn install(&self) -> Result<(), String> {
        // 在取包之前先排除已修改的目录。真正切换时安装器会再次验证。
        if managed::inspect(&self.dir)?.as_ref() != Some(&self.previous) {
            return Err(tr("本地安装已变化，请刷新").into());
        }
        rtools_market::update(
            &self.item,
            &root(self.item.runtime),
            &self.previous,
            UpdateMode::Automatic,
        )?;
        Ok(())
    }
}

fn run_batch(jobs: &[Upgrade], mut install: impl FnMut(&Upgrade) -> Result<(), String>) -> String {
    let mut failures = 0;
    let mut first = None;
    for job in jobs {
        if let Err(error) = install(job) {
            failures += 1;
            first.get_or_insert_with(|| format!("{} · {error}", job.item.name));
        }
    }
    let mut status = trf!("已自动更新 {} 个插件。", jobs.len() - failures);
    if let Some(reason) = first {
        status.push(' ');
        status.push_str(&trf!("另有 {} 个未更新，{}", failures, reason));
    }
    status
}

impl Panel {
    pub(super) fn configure_updates(&mut self, enabled: bool) -> Task<Msg> {
        if self.busy() || self.removing.is_some() || !matches!(self.page, Page::Local) {
            return Task::none();
        }
        self.auto_update = enabled;
        self.report = Some(
            if enabled {
                tr("已开启，将在启动时及运行期间每 6 小时检查一次。")
            } else {
                tr("已关闭自动更新。")
            }
            .into(),
        );
        self.schedule()
    }

    pub(super) fn schedule(&mut self) -> Task<Msg> {
        if !self.auto_update
            || self.busy()
            || self.importing.is_some()
            || self.removing.is_some()
            || !self
                .local
                .iter()
                .any(|p| p.receipt.is_some() && p.state == State::Enabled)
        {
            return Task::none();
        }
        self.checking = true;
        self.report = Some(tr("正在检查 RTools 插件更新…").into());
        blocking(rtools_market::check_updates, Msg::Available)
    }

    fn candidates(&self, items: &[Listing]) -> Vec<Upgrade> {
        items
            .iter()
            .filter_map(|item| {
                let plugin = self.local_plugin(item)?;
                let previous = plugin.receipt.as_ref()?;
                if plugin.state != State::Enabled
                    || !item.updates(previous)
                    || item.requests_more(previous)
                    || self.active_item() == Some(&plugin.item)
                    || self.runner.busy
                {
                    return None;
                }
                Some(Upgrade {
                    item: item.clone(),
                    dir: plugin.dir.clone(),
                    previous: previous.clone(),
                })
            })
            .collect()
    }

    pub(super) fn available(&mut self, result: Result<Vec<Listing>, String>) -> Task<Msg> {
        let items = match result {
            Ok(items) => items,
            Err(e) => {
                self.checked(Err(e));
                return Task::none();
            }
        };
        let jobs = self.candidates(&items);
        if !self.auto_update || jobs.is_empty() {
            self.checked(Ok(check_versions(items, self.local.clone())));
            return Task::none();
        }
        // 目录查询期间仍可打开插件。收到目录后跳过正在使用的插件，仅锁定本批目标。
        self.updating = jobs.iter().map(|job| job.dir.clone()).collect();
        self.report = Some(trf!("正在更新 {} 个插件…", jobs.len()));
        blocking(
            move || {
                let mut message = run_batch(&jobs, Upgrade::install);
                let local = discover();
                let pending = update_count(&items, &local);
                if pending > 0 {
                    message.push(' ');
                    message.push_str(&trf!("仍有 {} 个版本可手动查看。", pending));
                }
                Ok(Report {
                    items,
                    local,
                    message,
                })
            },
            Msg::Checked,
        )
    }
}

#[cfg(test)]
mod tests;
