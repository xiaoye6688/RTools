//! 列表只属于当前服务的编辑草稿。修改地址或密钥会取消请求并销毁列表。
use super::{
    Arc, AtomicBool, Change, Draft, Event, Msg, Ordering, Service, Task, Translator, blocking,
    translation,
};
use iced::widget::operation;
use rtools_i18n::tr;

#[cfg(test)]
mod tests;

pub(in crate::launcher::super_panel) const SEARCH: &str = "translator-model-filter";
pub(in crate::launcher::super_panel) const PAGE: usize = 4;

#[derive(Clone)]
pub(in crate::launcher) enum Action {
    Fetch,
    Loaded(Arc<AtomicBool>, Result<Vec<String>, String>),
    Cancel,
    Toggle,
    Filter(String),
    Page(usize),
    Pick(String),
}

#[derive(Default)]
pub(in crate::launcher::super_panel) struct Picker {
    pub items: Vec<String>,
    pub open: bool,
    pub query: String,
    pub page: usize,
    pub error: Option<String>,
    pending: Option<Arc<AtomicBool>>,
}

impl Drop for Picker {
    fn drop(&mut self) {
        self.cancel();
    }
}

impl Picker {
    pub fn loading(&self) -> bool {
        self.pending.is_some()
    }

    fn cancel(&mut self) {
        if let Some(token) = self.pending.take() {
            token.store(true, Ordering::Release);
        }
    }

    pub(super) fn close(&mut self) {
        self.cancel();
        self.open = false;
        self.query.clear();
        self.page = 0;
        self.error = None;
    }

    pub fn matches(&self) -> Vec<&str> {
        let query = self.query.trim().to_lowercase();
        self.items
            .iter()
            .map(String::as_str)
            .filter(|s| query.is_empty() || s.to_lowercase().contains(&query))
            .collect()
    }

    fn start(&mut self) -> Arc<AtomicBool> {
        self.close();
        let token = Arc::new(AtomicBool::new(false));
        self.pending = Some(token.clone());
        token
    }

    fn loaded(
        &mut self,
        token: &Arc<AtomicBool>,
        result: Result<Vec<String>, String>,
    ) -> Task<Msg> {
        if !self
            .pending
            .as_ref()
            .is_some_and(|active| Arc::ptr_eq(active, token))
        {
            return Task::none();
        }
        self.pending = None;
        match result {
            Ok(items) if !items.is_empty() => {
                self.items = items;
                self.open = true;
                return operation::focus(SEARCH);
            }
            Ok(_) => self.error = Some(tr("服务没有返回模型，可手动填写模型 ID").into()),
            Err(e) => self.error = Some(e),
        }
        Task::none()
    }
}

impl Draft {
    fn fetch_models(&mut self) -> Task<Msg> {
        if self.testing || self.saving || self.models.loading() || self.service().format().is_none()
        {
            return Task::none();
        }
        self.report = None;
        let key = match self.checked_key() {
            Ok(key) => key,
            Err(e) => {
                self.models.error = Some(e);
                return Task::none();
            }
        };
        let mut config = self.config.clone();
        if self.forget {
            // 仅本次请求忽略系统凭据。实际移除仍需用户点保存。
            config.accounts.clear();
        }
        let token = self.models.start();
        let cancel = token.clone();
        blocking(
            move || translation::models(&config, &key, &cancel),
            move |result| {
                Msg::Super(Event::Configure(Change::Models(Action::Loaded(
                    token, result,
                ))))
            },
        )
    }

    pub(super) fn model_action(&mut self, action: Action, saved: &Translator) -> Task<Msg> {
        match action {
            Action::Fetch => return self.fetch_models(),
            Action::Loaded(token, result) => return self.models.loaded(&token, result),
            Action::Cancel => self.models.cancel(),
            Action::Toggle if self.models.open => self.models.close(),
            Action::Toggle
                if !self.testing && !self.models.items.is_empty() && !self.models.loading() =>
            {
                self.models.open = true;
                return operation::focus(SEARCH);
            }
            Action::Filter(value) if self.models.open => {
                self.models.query = value;
                self.models.page = 0;
            }
            Action::Page(page)
                if self.models.open && page < self.models.matches().len().div_ceil(PAGE) =>
            {
                self.models.page = page;
            }
            Action::Pick(id) if self.models.open && self.models.items.contains(&id) => {
                // 完整 Gemini 地址固定了模型。不要自动改写地址或迁移密钥。
                let endpoint = self.endpoint().trim().trim_end_matches('/');
                if self.service() == Service::Gemini
                    && endpoint.ends_with(":generateContent")
                    && !endpoint.ends_with(&format!("/models/{id}:generateContent"))
                {
                    self.models.error =
                        Some(tr("此地址已指定模型，切换模型请先改填基础地址并确认密钥").into());
                    return Task::none();
                }
                self.update(Change::Model(id), saved);
            }
            _ => (),
        }
        Task::none()
    }

    /// 自检使用固定列表，复用真实的异步回调和选择逻辑，不触发网络访问。
    pub(in crate::launcher::super_panel) fn sample_models(&mut self) -> Task<Msg> {
        let token = self.models.start();
        let items = [
            "demo-translator",
            "demo-translator-mini",
            "demo-translator-pro",
            "demo-vision",
            "example-chat",
            "example-language",
            "example-mini",
        ]
        .map(String::from)
        .into();
        self.models.loaded(&token, Ok(items))
    }
}

impl super::Panel {
    pub(in crate::launcher) fn dismiss_models(&mut self) {
        self.draft.models.close();
    }
}
