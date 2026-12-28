//! One-way import of public launcher data from an existing ZTools profile.
//! Never point a LevelDB engine at the live profile: even opening it can write a
//! lock, recover a log, or compact tables. Only a memory snapshot is opened.

use super::{Item, MAX_BYTES, Note, State, Todo, read_bounded, target_key};
use serde_json::Value;
use std::{borrow::Cow, cmp::Reverse, collections::HashMap, fs, io::Write, path::Path};

pub(super) fn import(root: &Path) -> State {
    let data = root.join("DataV2");
    let mut state = State::default();
    let config = read_json(&data.join("user_settings.json")).unwrap_or_default();
    let plugins = read_json(&data.join("plugin_state.json")).unwrap_or_default();
    state.pins = pins(&config["super_panel"], &plugins);
    if let Some(theme @ ("dark" | "light" | "system")) = config["ui"]["theme"].as_str() {
        state.settings.theme = theme.into();
    }
    if let Some(key) = config["hotkey"]["global"].as_str() {
        state.settings.double_alt = key.eq_ignore_ascii_case("DoubleAlt");
    }
    if let Some(config) = read_json(&data.join("triggers.json"))
        && let Some(triggers) = config["triggers"].as_array().or_else(|| config.as_array())
        && let Some(hotkey) = triggers.iter().find(|t| t["id"] == "global_wake_hotkey")
        && let Some(key) = hotkey["config"]["key"].as_str()
    {
        state.settings.double_alt =
            hotkey["enabled"] != false && key.eq_ignore_ascii_case("DoubleAlt");
    }

    let browser_dir = root.join("ElectronProfile/Local Storage/leveldb");
    let [recent, old_notes, old_todos] = browser_data(&browser_dir);
    if let Some(Value::Object(entries)) = recent {
        let pins = state
            .pins
            .iter()
            .rev()
            .map(|item| (target_key(&item.target), item))
            .collect();
        let mut ordered = entries
            .into_iter()
            .filter_map(|(id, usage)| {
                let last = usage["lastUsed"].as_u64().filter(|t| *t > 0)?;
                let item = recent_item(&id, &usage["meta"], &pins, &plugins)?;
                Some((Reverse(last), item))
            })
            .collect::<Vec<_>>();
        ordered.sort_by_key(|(last, _)| *last);
        state.recent = ordered.into_iter().map(|(_, item)| item).collect();
    }

    let db = data.join("LevelDB");
    if let Some(notes) = plugin_data(&db.join("memo"), b"ls:memo.items.v1").or(old_notes)
        && let Some(items) = notes.as_array()
    {
        state.notes = items
            .iter()
            .filter_map(|v| {
                let title = v["title"].as_str().unwrap_or_default();
                let body = v["content"].as_str().unwrap_or_default();
                (!title.is_empty() || !body.is_empty()).then(|| Note {
                    title: title.into(),
                    body: body.into(),
                })
            })
            .collect();
    }
    if let Some(todos) = plugin_data(&db.join("todo"), b"ls:todo.items.v1").or(old_todos)
        && let Some(items) = todos.as_array()
    {
        state.todos = items
            .iter()
            .filter_map(|v| {
                Some(Todo {
                    title: v["title"].as_str().filter(|s| !s.trim().is_empty())?.into(),
                    done: v["completed"].as_bool().unwrap_or(false),
                })
            })
            .collect();
    }
    state.normalize();
    state
}

fn read_json(path: &Path) -> Option<Value> {
    serde_json::from_slice(&read_bounded(path).ok()?).ok()
}

fn pins(panel: &Value, plugins: &Value) -> Vec<Item> {
    let decoded = panel
        .as_str()
        .and_then(|v| serde_json::from_str::<Value>(v).ok());
    let panel = decoded.as_ref().unwrap_or(panel);
    let mut items = Vec::new();
    // V2 supersedes per-plugin flags. Importing those again would resurrect
    // items the user has explicitly unpinned since the schema change.
    if panel["pinnedSchemaVersion"].as_u64().unwrap_or_default() < 2
        && let Some(records) = plugins.as_object()
    {
        items.extend(
            records
                .iter()
                .filter(|(_, state)| state["pinned"] == true)
                .take(10_000)
                .filter_map(|(id, _)| plugin(id, plugins, true)),
        );
    }
    if let Some(entries) = panel["pinnedEntries"].as_array() {
        items.extend(
            entries
                .iter()
                .take(10_000)
                .filter_map(|entry| pin(entry, plugins)),
        );
    }
    items
}

fn pin(entry: &Value, plugins: &Value) -> Option<Item> {
    match entry["kind"].as_str()? {
        "file" => file(
            entry["path"].as_str()?,
            ["name", "title", "fileName"]
                .iter()
                .find_map(|key| entry[key].as_str()),
        ),
        "plugin" | "plugin-feature" => plugin(entry["pluginId"].as_str()?, plugins, true),
        "builtin" if entry["commandKey"] == "system-settings" => {
            plugin("system-settings", plugins, false)
        }
        "system-tool" => system_tool(entry["toolId"].as_str()?),
        _ => None,
    }
}

fn recent_item(
    id: &str,
    meta: &Value,
    pins: &HashMap<Cow<'_, str>, &Item>,
    plugins: &Value,
) -> Option<Item> {
    if let Some(path) = id.strip_prefix("file:") {
        if meta["path"].as_str() == Some(path) && meta["name"].is_string() {
            return file(path, meta["name"].as_str());
        }
        return pins.get(target_key(path).as_ref()).copied().cloned();
    }
    if let Some(tool) = id.strip_prefix("system-tool:") {
        return system_tool(tool);
    }
    // Feature-specific commands are not replayed. Open their parent plugin.
    let id = id.split_once(':').map_or(id, |(plugin, _)| plugin);
    plugin(id, plugins, false)
        .or_else(|| pins.get(format!("plugin:{id}").as_str()).copied().cloned())
}

fn system_tool(id: &str) -> Option<Item> {
    let app = rtools_catalog::legacy_system_app(id)?;
    Some(Item {
        name: app.name,
        target: app.target,
    })
}

fn plugin(id: &str, plugins: &Value, pinned: bool) -> Option<Item> {
    if plugins[id]["revoked"] == true || plugins[id]["enabled"] == false {
        return None;
    }
    let title = match id {
        "calculator" => "计算器",
        "json-format" => "JSON 格式化",
        "timestamp" => "时间戳",
        "crypto-tool" => "编码与摘要",
        "qr-code" => "二维码",
        "file-compare" => "文本对比",
        "color-picker" => "屏幕取色与配色",
        "memo" => "便签",
        "todo" => "待办清单",
        "system-settings" => {
            return Some(Item {
                name: "设置".into(),
                target: "tool:settings".into(),
            });
        }
        _ if (pinned || plugins[id].is_object()) && valid_id(id) => {
            return Some(Item {
                name: id.into(),
                target: format!("plugin:{id}"),
            });
        }
        _ => return None,
    };
    Some(Item {
        name: title.into(),
        target: format!("tool:{id}"),
    })
}

fn valid_id(id: &str) -> bool {
    id.len() <= 128
        && id.as_bytes().first().is_some_and(u8::is_ascii_alphanumeric)
        && !id.contains("..")
        && id
            .bytes()
            .all(|c| c.is_ascii_alphanumeric() || b"._-".contains(&c))
}

fn file(path: &str, name: Option<&str>) -> Option<Item> {
    if path.chars().any(char::is_control) || path.contains('"') {
        return None;
    }
    let target = Path::new(path);
    if cfg!(windows)
        && let Some(id) = path.strip_prefix("shell:AppsFolder\\")
    {
        let (family, app) = id.split_once('!')?;
        if !valid_id(family) || !valid_id(app) {
            return None;
        }
    } else {
        // Only local absolute paths; never accept a URL, a command line,
        // a network/device path, or a Windows alternate data stream.
        if !target.is_absolute()
            || path.starts_with("//")
            || target
                .components()
                .any(|c| c == std::path::Component::ParentDir)
        {
            return None;
        }
        if cfg!(windows)
            && (!path.as_bytes()[0].is_ascii_alphabetic()
                || path.as_bytes().get(1) != Some(&b':')
                || path[2..].contains(':'))
        {
            return None;
        }
    }
    let name = name
        .filter(|s| !s.trim().is_empty() && !s.chars().any(char::is_control))
        .or_else(|| target.file_name()?.to_str())
        .unwrap_or(path);
    Some(Item {
        name: name.into(),
        target: path.into(),
    })
}

fn plugin_data(dir: &Path, key: &[u8]) -> Option<Value> {
    std::panic::catch_unwind(|| {
        let mut db = snapshot(dir)?;
        serde_json::from_slice(&db.get(key)?).ok()
    })
    .ok()
    .flatten()
}

fn browser_data(dir: &Path) -> [Option<Value>; 3] {
    std::panic::catch_unwind(|| {
        let mut db = snapshot(dir)?;
        let mut get = |key: &str| {
            let bytes = db.get(format!("_ztools://web\0\x01{key}").as_bytes())?;
            let (kind, data) = bytes.split_first()?;
            // Chromium storage uses a leading byte for Latin-1 or UTF-16LE.
            let json = match kind {
                1 => data.iter().copied().map(char::from).collect::<String>(),
                0 if data.len() % 2 == 0 => {
                    let units = data
                        .as_chunks::<2>()
                        .0
                        .iter()
                        .copied()
                        .map(u16::from_le_bytes);
                    char::decode_utf16(units)
                        .collect::<Result<String, _>>()
                        .ok()?
                }
                _ => return None,
            };
            serde_json::from_str::<Value>(&json).ok()
        };
        Some([
            get("ztools_command_frecency"),
            get("raycast_memo.items.v1").or_else(|| get("ztools_memo_items")),
            get("raycast_todo.items.v1"),
        ])
    })
    .ok()
    .flatten()
    .unwrap_or_default()
}

fn snapshot(dir: &Path) -> Option<rusty_leveldb::DB> {
    let mut opts = rusty_leveldb::in_memory();
    opts.create_if_missing = false;
    let virtual_dir = Path::new("ztools-legacy-snapshot");
    let mut remaining = MAX_BYTES;
    for entry in fs::read_dir(dir).ok()? {
        let entry = entry.ok()?;
        if !entry.file_type().ok()?.is_file() {
            continue;
        }
        let name = entry.file_name().into_string().ok()?;
        let number = |s: &str| !s.is_empty() && s.bytes().all(|c| c.is_ascii_digit());
        if name != "CURRENT"
            && !name.strip_prefix("MANIFEST-").is_some_and(number)
            && !matches!(name.split_once('.'), Some((n, "log" | "ldb" | "sst")) if number(n))
        {
            continue;
        }
        if entry.metadata().ok()?.len() > remaining {
            return None;
        }
        let bytes = read_bounded(&entry.path()).ok()?;
        remaining = remaining.checked_sub(bytes.len() as u64)?;
        if name == "CURRENT" {
            let manifest = std::str::from_utf8(&bytes).ok()?.trim();
            if !manifest.strip_prefix("MANIFEST-").is_some_and(number) {
                return None;
            }
        }
        opts.env
            .open_writable_file(&virtual_dir.join(name))
            .ok()?
            .write_all(&bytes)
            .ok()?;
    }
    rusty_leveldb::DB::open(virtual_dir, opts).ok()
}
