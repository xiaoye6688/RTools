//! 仅在用户选择操作后将文字或文件交给对应工具。链接和原文不写入最近记录。
use super::{Item, Launcher, Msg, Page, Task, links, tool_item};
use crate::plugins;
use std::path::Path;

pub(super) fn image_file(path: &Path) -> bool {
    path.extension().is_some_and(|ext| {
        matches!(
            ext.to_ascii_lowercase().to_str(),
            Some("png" | "jpg" | "jpeg")
        )
    })
}

pub(super) fn suggested(text: &str) -> &'static str {
    let t = text.trim();
    if t.starts_with(['{', '[']) {
        "json-format"
    } else if t.len() <= 256
        && t.chars().any(|c| c.is_ascii_digit())
        && rtools_tools::calculate(t).is_some()
    {
        "calculator"
    } else {
        "qr-code"
    }
}

impl Launcher {
    pub(super) fn copy_selection(&mut self, result: bool) {
        let s = &mut self.panel.session;
        let value = if result {
            s.output.clone().unwrap_or_default()
        } else if s.files.is_empty() {
            s.input.text()
        } else {
            s.files
                .iter()
                .map(|p| p.to_string_lossy())
                .collect::<Vec<_>>()
                .join("\n")
        };
        if !value.is_empty() {
            s.notice = Some(
                rtools_clipboard::copy_text(&value)
                    .map_or_else(|err| err, |_| "已复制到剪贴板".into()),
            );
        }
    }

    pub(super) fn reveal_selection(&mut self) -> Task<Msg> {
        let Some(first) = self.panel.session.files.first() else {
            return Task::none();
        };
        self.handle(Msg::Reveal(Item {
            name: "文件位置".into(),
            target: first.to_string_lossy().into_owned(),
        }))
    }

    pub(super) fn open_panel_url(&mut self, url: String) -> Task<Msg> {
        self.launch(Item {
            name: "网页".into(),
            target: format!("{}{url}", links::PREFIX),
        })
    }

    pub(super) fn search_selection(&mut self) -> Task<Msg> {
        let input = self.panel.session.input.text();
        if input.trim().is_empty() {
            return Task::none();
        }
        if let Some(link) = web_action(input.trim()) {
            return self.launch(link);
        }
        self.panel.session.notice = Some("文字过长，请缩短后再搜索".into());
        Task::none()
    }

    pub(super) fn panel_tool(&mut self, id: &'static str) -> Task<Msg> {
        let files = self.panel.session.files.clone();
        if id == "super-panel" || rtools_builtin::get(id).is_none() {
            return Task::none();
        }
        if id == "archive"
            && !files.is_empty()
            && let Err(error) = self.archives.use_selection(&files)
        {
            self.panel.session.notice = Some(error);
            return Task::none();
        }
        let launch = self.launch(tool_item(id));
        let apply = if matches!(id, "ocr" | "image") && files.len() == 1 && image_file(&files[0]) {
            self.pictures.dropped(files[0].clone()).map(Msg::Pictures)
        } else {
            Task::none()
        };
        Task::batch([launch, apply])
    }

    pub(super) fn panel_plugin(&mut self, item: Item) -> Task<Msg> {
        if !self.plugin.entries().contains(&item) {
            return Task::none();
        }
        let input = self.panel.session.input.text();
        let show = self.launch(item.clone());
        if self
            .plugin
            .active_item()
            .is_none_or(|current| *current != item)
        {
            return show;
        }
        // 预填后仍须用户手动运行，绝不在选区变化时执行第三方脚本。
        #[cfg(feature = "legacy-js")]
        let msg = plugins::Msg::Input(input);
        #[cfg(not(feature = "legacy-js"))]
        let msg = plugins::Msg::Edit(iced::widget::text_editor::Action::Edit(
            iced::widget::text_editor::Edit::Paste(std::sync::Arc::new(input)),
        ));
        Task::batch([show, self.plugin.update(msg).map(Msg::Plugins)])
    }

    pub(in crate::launcher) fn drop_in_panel(&mut self, path: std::path::PathBuf) -> Task<Msg> {
        if self.page != Page::Super || !path.is_absolute() {
            return Task::none();
        }
        let session = &mut self.panel.session;
        if session.files.len() >= 64 || session.files.contains(&path) {
            return Task::none();
        }
        session.input = Default::default();
        session.files.push(path);
        self.panel.invalidate();
        Task::none()
    }
}

pub(super) fn web_action(text: &str) -> Option<Item> {
    match links::link(text) {
        Some(link) if link.name.starts_with("http") => Some(link),
        _ => links::link(&format!("g {text}")),
    }
}
