//! 隔离自检只用固定样本。不会读取选区、系统凭据或访问翻译服务。
use super::preferences::models::Action;
use super::{Event, Launcher, Msg, Section, Selection, Service, Task, preferences::Change};
use crate::launcher::{after, smoke::Step};

impl Launcher {
    pub(in crate::launcher) fn panel_sample(&mut self, page: &str) -> Task<Msg> {
        assert!(self.smoke.is_some());
        let action = match page {
            "super-text" => {
                self.query = "翻译 Build small tools that work beautifully together.".into();
                let task = self.manual_panel();
                assert_eq!(
                    self.panel.input(),
                    "Build small tools that work beautifully together."
                );
                task
            }
            "super-result" => {
                self.state.settings.theme = "dark".into();
                self.state.settings.super_panel.translator.service = Service::Memory.id().into();
                self.panel.session.translating = true;
                self.panel.finish(
                    self.panel.revision,
                    Ok("做一些小巧的工具，让它们默契配合。".into()),
                );
                assert!(self.panel.session.output.is_some());
                Task::none()
            }
            "super-reuse" => {
                let task = self.panel_action(Event::UseTranslation);
                assert_eq!(self.panel.input(), "做一些小巧的工具，让它们默契配合。");
                assert!(self.panel.session.previous.is_some() && !self.panel.session.translating);
                task
            }
            "super-files" => {
                let _ = self.panel_action(Event::RestoreOriginal);
                assert_eq!(
                    self.panel.input(),
                    "Build small tools that work beautifully together."
                );
                self.state.settings.theme = "light".into();
                let task = self.present_panel(
                    Ok(Selection::Files(vec![
                        "/Users/Demo/Pictures/设计稿.png".into(),
                    ])),
                    false,
                );
                assert_eq!(self.panel.session.files.len(), 1);
                assert!(self.panel.session.output.is_none());
                task
            }
            "super-settings" => {
                self.state.settings.super_panel.translator = Default::default();
                self.open_section(Section::Super, None)
            }
            "super-models" => {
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
            _ => unreachable!(),
        };
        Task::batch([action, after(650, Msg::Smoke(Step::Capture))])
    }
}
