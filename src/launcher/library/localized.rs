//! 仅翻译内置的名称。应用、插件和用户文件使用各自原本的显示名。
use super::{Entry, Library, Shelf, tool_item};
use rtools_i18n::tr;
use rtools_store::Item;
use std::path::Path;

impl Library {
    /// 复用已解析的系统目标。切换语言时不再访问磁盘或重新扫描应用。
    pub(in crate::launcher) fn reload_language(&mut self) {
        self.tools = rtools_builtin::TOOLS
            .iter()
            .map(|tool| localized_entry(tool_item(tool.id), tool.name, Shelf::Tools, tool.keywords))
            .collect();
        self.system = self
            .system_sources
            .iter()
            .map(|app| {
                let alias = Path::new(&app.target)
                    .file_stem()
                    .and_then(|s| s.to_str())
                    .unwrap_or_default();
                let item = Item {
                    name: tr(&app.name).to_owned(),
                    target: app.target.clone(),
                };
                localized_entry(item, &app.name, Shelf::System, alias)
            })
            .collect();
    }

    /// 按稳定目标解析旧名称，不修改固定顺序、路径和持久记录。
    pub(in crate::launcher) fn saved_item(&self, item: &Item) -> Item {
        if let Some(entry) = self
            .tools
            .iter()
            .chain(&self.system)
            .find(|e| e.item.target == item.target)
        {
            return entry.item.clone();
        }
        #[cfg(target_os = "macos")]
        if item.target.ends_with(".app")
            && let Some(app) = self.apps.iter().find(|app| app.item.target == item.target)
        {
            return app.item.clone();
        }
        item.clone()
    }
}

fn localized_entry(item: Item, source: &str, category: Shelf, aliases: &str) -> Entry {
    if source == item.name {
        Entry::new(item, category, aliases)
    } else {
        Entry::new(item, category, &format!("{source} {aliases}"))
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use rtools_store::State;

    #[test]
    fn translated_names_keep_aliases_and_display_by_target_without_rewriting_history() {
        let old = tool_item("calculator");
        let current = Item {
            name: "Rechner".into(),
            target: old.target.clone(),
        };
        let mut state = State::default();
        state.toggle_pin(old.clone());
        state.record(old.clone());
        let library = Library {
            tools: vec![localized_entry(
                current.clone(),
                "计算器",
                Shelf::Tools,
                "calc 数学",
            )],
            ..Library::default()
        };
        for query in ["Rechner", "计算器", "jsq", "calc", "数学"] {
            let results = library.results(&state, query, None);
            let mut items = results.iter().filter(|i| i.target == old.target);
            assert_eq!(items.next(), Some(&current), "{query}");
            assert!(items.next().is_none());
        }
        for shelf in [Shelf::Pinned, Shelf::Recent] {
            assert_eq!(library.shelf(&state, shelf), std::slice::from_ref(&current));
        }
        assert_eq!(state.pins[0], old);
        assert_eq!(state.recent[0], old);
        let file = Item {
            name: old.name,
            target: "/docs/demo".into(),
        };
        assert_eq!(library.saved_item(&file), file);
    }
}
