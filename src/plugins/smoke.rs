//! 为 --smoke-market 和 --smoke-utools 检查隔离目录内的随附样例。

use super::{Msg, Page, Panel, State};

const SAMPLE: &str = "tag-dedupe";

impl Panel {
    pub(crate) fn sample_file_plugin(&mut self) {
        let target = "plugin:photo-info".to_owned();
        self.file_menu.push(target.clone());
        self.local.push(super::Plugin {
            item: rtools_store::Item {
                name: "图片信息".into(),
                target,
            },
            extension: rtools_plugins::extension::Extension {
                files: true,
                screenshot: true,
                kind: rtools_plugins::extension::Kind::Webview,
                entry: "index.html".into(),
                file_types: vec!["png".into(), "jpg".into()],
                ..Default::default()
            },
            dir: Default::default(),
            description: "查看图片尺寸和文件信息，支持 PNG 和 JPG。".into(),
            state: State::Manual,
            receipt: None,
            runtime: super::Runtime::Js,
            utools: false,
            commands: vec![],
        });
    }

    pub(crate) fn check_sample_input(&self, confirming: bool) {
        assert!(
            self.active_item()
                .is_some_and(|p| p.target == "plugin:photo-info")
        );
        assert_eq!(
            self.runner.grant.files,
            [std::path::PathBuf::from("设计稿.png")]
        );
        assert_eq!(self.runner.grant.confirming, confirming);
        assert!(!self.runner.busy && self.runner.result.is_none());
    }

    pub(crate) fn prepare_bundled_market(&mut self) {
        assert!(self.local.is_empty() && !self.busy());
        self.market = Some(rtools_market::bundled().expect("随附目录可读取"));
        self.offline = true;
    }

    pub(crate) fn sample_details(&self) -> Msg {
        let index = self
            .market
            .as_ref()
            .and_then(|items| items.iter().position(|item| item.id == SAMPLE))
            .expect("随附目录包含标签去重插件");
        Msg::Details(index)
    }

    pub(crate) fn sample_install(&self) -> Msg {
        let Page::Details(index) = self.page else {
            panic!("未打开随附样例详情");
        };
        let item = self.listing(index).expect("样例详情有效");
        assert_eq!(item.id, SAMPLE);
        assert!(self.offline && self.can_install(item));
        Msg::Install
    }

    pub(crate) fn sample_installed(&self) -> bool {
        if self.installing.is_some() {
            return false;
        }
        assert_eq!(self.local.len(), 1, "随附样例安装失败：{:?}", self.message);
        let plugin = &self.local[0];
        let receipt = plugin.receipt.as_ref().expect("已生成 RTools 安装记录");
        assert_eq!(receipt.id, SAMPLE);
        assert_eq!(plugin.state, State::Enabled);
        true
    }

    pub(crate) fn sample_removal(&self) -> Msg {
        assert!(matches!(self.page, Page::Local) && self.sample_installed());
        Msg::Remove(self.local[0].dir.clone())
    }

    pub(crate) fn check_remove_prompt(&self) {
        assert_eq!(self.removing.as_ref(), Some(&self.local[0].dir));
    }

    pub(crate) fn assert_utools_input(&self, input: &str) {
        assert!(matches!(&self.page, Page::Runner(p) if p.utools));
        assert_eq!(self.runner.input, input);
        assert!(!self.runner.busy && self.runner.result.is_none());
    }

    pub(crate) fn utools_ready(&self, page: &str) -> bool {
        if self.busy() {
            return false;
        }
        let success = match page {
            "utools-guide" => matches!(self.page, Page::ImportGuide) && self.importing.is_none(),
            "utools-preview" => self
                .importing
                .as_ref()
                .is_some_and(|p| p.name() == "文本小助手"),
            "utools-installed" => self
                .local
                .iter()
                .any(|p| p.utools && p.item.name == "文本小助手"),
            "utools-run" => self.runner.row(0).is_some_and(|r| r.title == "HELLO 世界"),
            _ => false,
        };
        assert!(success, "uTools 自检失败 {page} {:?}", self.message);
        true
    }
}
