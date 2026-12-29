//! 仅在用户选择操作后将文字或文件交给对应工具。链接和原文不写入最近记录。
use super::{Item, Launcher, Msg, Page, Session, Task, links, tool_item};
use crate::plugins;
use rtools_i18n::tr;
use std::path::{Path, PathBuf};

fn extension_is(path: &Path, extensions: &[&str]) -> bool {
    path.extension()
        .is_some_and(|ext| extensions.iter().any(|s| ext.eq_ignore_ascii_case(s)))
}

fn text_file(path: &Path) -> bool {
    const TEXT: &[&str] = &[
        "txt", "md", "csv", "tsv", "log", "json", "xml", "yaml", "yml", "toml", "ini", "html",
        "css", "js", "ts", "rs", "py", "java", "sql", "sh", "ps1",
    ];
    extension_is(path, TEXT)
}

fn single_zip(files: &[PathBuf]) -> bool {
    matches!(files, [file] if extension_is(file, &["zip"]))
}

// 菜单只使用选区已有的信息。文件内容由用户选定的工具异步读取和验证。
fn file_tools(files: &[PathBuf]) -> Vec<(&'static str, &'static str)> {
    let mut actions = Vec::new();
    if single_zip(files) {
        return vec![("archive", tr("解压 ZIP"))];
    }
    match files {
        [] => return actions,
        [image] if extension_is(image, &["png", "jpg", "jpeg"]) => {
            let convert = if extension_is(image, &["png"]) {
                tr("转为 JPG")
            } else {
                tr("转为 PNG")
            };
            actions.extend([
                ("image", convert),
                ("ocr", tr("提取文字")),
                ("qr-code", tr("识别二维码")),
            ]);
        }
        [file] if text_file(file) => {
            if extension_is(file, &["json"]) {
                actions.push(("json-format", tr("格式化 JSON")));
            }
            actions.extend([
                ("crypto-tool", tr("编码与解码")),
                ("file-compare", tr("文本对比")),
            ]);
        }
        [a, b] if text_file(a) && text_file(b) => actions.push(("file-compare", tr("文本对比"))),
        [_, _, ..]
            if files
                .iter()
                .all(|p| extension_is(p, &["png", "jpg", "jpeg"])) =>
        {
            actions.push(("image", tr("批量转换图片")));
        }
        _ => {}
    }
    actions.push(("archive", tr("压缩为 ZIP")));
    actions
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

impl Session {
    pub(super) fn file_tools(&self) -> Vec<(&'static str, &'static str)> {
        if self.with_folder {
            vec![("archive", tr("压缩为 ZIP"))]
        } else {
            file_tools(&self.files)
        }
    }

    pub(super) fn copy_label(&self, lower_card: bool) -> &'static str {
        self.copy_messages(lower_card).0
    }

    // 按钮和完成提示分别翻译，避免拼接动词时受目标语言语序影响。
    fn copy_messages(&self, lower_card: bool) -> (&'static str, &'static str) {
        if !self.files.is_empty() {
            (tr("复制路径"), tr("已复制路径到剪贴板"))
        } else if self.secondary_text().is_none() {
            (tr("复制文字"), tr("已复制到剪贴板"))
        } else if lower_card == self.previous.is_some() {
            // 复用后，原文移到下方卡片，译文成为上方输入。
            (tr("复制原文"), tr("已复制原文到剪贴板"))
        } else {
            (tr("复制译文"), tr("已复制译文到剪贴板"))
        }
    }

    pub(super) fn copy_value(&self, lower_card: bool) -> String {
        if lower_card {
            self.secondary_text().unwrap_or_default().to_owned()
        } else if self.files.is_empty() {
            self.input.text()
        } else {
            self.files
                .iter()
                .map(|p| p.to_string_lossy())
                .collect::<Vec<_>>()
                .join("\n")
        }
    }
}

impl Launcher {
    pub(super) fn copy_selection(&mut self, lower_card: bool) {
        let s = &mut self.panel.session;
        let value = s.copy_value(lower_card);
        if !value.is_empty() {
            s.notice = Some(match rtools_clipboard::copy_text(&value) {
                Ok(()) => s.copy_messages(lower_card).1.to_owned(),
                Err(err) => err,
            });
        }
    }

    pub(super) fn reveal_selection(&mut self) -> Task<Msg> {
        let Some(first) = self.panel.session.files.first() else {
            return Task::none();
        };
        self.handle(Msg::Reveal(Item {
            name: tr("文件位置").into(),
            target: first.to_string_lossy().into_owned(),
        }))
    }

    pub(super) fn open_panel_url(&mut self, url: String) -> Task<Msg> {
        self.launch(Item {
            name: tr("网页").into(),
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
        self.panel.session.notice = Some(tr("文字过长，请缩短后再搜索").into());
        Task::none()
    }

    pub(super) fn panel_tool(&mut self, id: &'static str) -> Task<Msg> {
        if id == "super-panel" || rtools_builtin::get(id).is_none() {
            return Task::none();
        }
        let session = &self.panel.session;
        let files = &session.files;
        // 常用工具也走同一入口。未匹配文件类型的工具仍可打开，不读入不兼容的选区。
        if !session.file_tools().iter().any(|(tool, _)| *tool == id) {
            return self.launch(tool_item(id));
        }
        if id == "archive" {
            let unzip = !session.with_folder && single_zip(files);
            let selected = match self.archives.prepare_selection(files, unzip) {
                Ok(selected) => selected,
                Err(error) => {
                    self.panel.session.notice = Some(error);
                    return Task::none();
                }
            };
            let launch = self.launch(tool_item(id));
            self.archives.use_selection(selected);
            return launch;
        }
        let files = files.clone();
        let launch = self.launch(tool_item(id));
        let apply = match (id, files.as_slice()) {
            ("image", [image]) => self
                .pictures
                .convert_selected(image.clone())
                .map(Msg::Pictures),
            ("image", [_, _, ..]) => self.pictures.convert_batch(files).map(Msg::Pictures),
            ("ocr", [image]) => self.pictures.dropped(image.clone()).map(Msg::Pictures),
            ("qr-code" | "json-format" | "crypto-tool" | "file-compare", _) => {
                // dropped 在发起异步读取前预留输入槽，两份文本始终按选区顺序对比。
                Task::batch(files.into_iter().map(|path| self.tools.dropped(path)))
                    .map(Msg::Toolkit)
            }
            _ => Task::none(),
        };
        Task::batch([launch, apply])
    }

    #[cfg(feature = "legacy-js")]
    pub(super) fn panel_file_plugins(&self) -> Vec<Item> {
        let selection = &self.panel.session;
        if selection.with_folder || selection.files.is_empty() {
            return Vec::new();
        }
        self.plugin.file_entries(&selection.files)
    }

    pub(super) fn panel_text_plugins(&self, input: &str) -> Vec<Item> {
        if !self.panel.session.files.is_empty()
            || !self.library.has_plugins()
            || input.trim().is_empty()
        {
            return Vec::new();
        }
        #[cfg(feature = "legacy-js")]
        return self.plugin.text_entries();
        #[cfg(not(feature = "legacy-js"))]
        self.plugin.entries()
    }

    pub(super) fn panel_plugin(&mut self, item: Item) -> Task<Msg> {
        // 插件可能在菜单显示后被移除、停用或退出超级面板。启动前再校验一次。
        #[cfg(feature = "legacy-js")]
        if !self.panel.session.files.is_empty() {
            if !self.panel_file_plugins().contains(&item) {
                return Task::none();
            }
            // 启动会收起选区。仅把路径交给运行页，授权之前不读文件内容。
            let files = self.panel.session.files.clone();
            let show = self.launch(item.clone());
            if self.plugin.active_item() == Some(&item) {
                self.plugin.attach_files(&item, files);
            }
            return show;
        }
        let input = self.panel.session.input.text();
        if !self.panel_text_plugins(&input).contains(&item) {
            return Task::none();
        }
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

    pub(in crate::launcher) fn drop_in_panel(&mut self, path: PathBuf) -> Task<Msg> {
        if self.page != Page::Super || !path.is_absolute() {
            return Task::none();
        }
        let session = &mut self.panel.session;
        if session.files.len() >= 64 || session.files.contains(&path) {
            return Task::none();
        }
        session.input = Default::default();
        session.preview = false;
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

#[cfg(test)]
mod tests {
    use super::*;

    fn actions(names: &[&str]) -> Vec<(&'static str, &'static str)> {
        file_tools(&names.iter().map(PathBuf::from).collect::<Vec<_>>())
    }

    #[test]
    fn single_image_prioritizes_the_other_format() {
        assert_eq!(
            actions(&["设计稿.PNG"]),
            [
                ("image", "转为 JPG"),
                ("ocr", "提取文字"),
                ("qr-code", "识别二维码"),
                ("archive", "压缩为 ZIP"),
            ]
        );
        for name in ["photo.jpg", "photo.JpEg"] {
            assert_eq!(actions(&[name])[0], ("image", "转为 PNG"));
        }
    }

    #[test]
    fn only_image_sets_offer_batch_conversion() {
        for images in [&["a.png", "b.PNG"][..], &["a.jpg", "b.JPEG", "c.png"]] {
            assert_eq!(
                actions(images),
                [("image", "批量转换图片"), ("archive", "压缩为 ZIP")]
            );
        }
        assert_eq!(actions(&["a.png", "b.txt"]), [("archive", "压缩为 ZIP")]);
        let folder = Session {
            files: vec!["图片.zip".into()],
            with_folder: true,
            ..Session::default()
        };
        assert_eq!(folder.file_tools(), [("archive", "压缩为 ZIP")]);
    }

    #[test]
    fn text_actions_respect_the_number_of_inputs() {
        assert_eq!(
            actions(&["settings.Json"]),
            [
                ("json-format", "格式化 JSON"),
                ("crypto-tool", "编码与解码"),
                ("file-compare", "文本对比"),
                ("archive", "压缩为 ZIP"),
            ]
        );
        assert_eq!(actions(&["readme.md"])[0].0, "crypto-tool");
        assert_eq!(
            actions(&["原文.TXT", "译文.md"]),
            [("file-compare", "文本对比"), ("archive", "压缩为 ZIP")]
        );
    }

    #[test]
    fn zip_extraction_only_applies_to_one_zip() {
        assert!(actions(&[]).is_empty());
        assert_eq!(actions(&["资料.ZiP"]), [("archive", "解压 ZIP")]);
        for names in [
            &["照片"][..],
            &["report.pdf"],
            &["a.txt", "b.zip"],
            &["a.txt", "b.txt", "c.txt"],
        ] {
            assert_eq!(actions(names), [("archive", "压缩为 ZIP")]);
        }
    }
}
