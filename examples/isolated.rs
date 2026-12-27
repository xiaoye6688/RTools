//! Manual desktop QA with a synthetic set of pins. Run after cargo build.
//! No hotkeys, application imports, clipboard capture or file indexing.
#![cfg_attr(windows, windows_subsystem = "windows")]
use std::{env, fs, process::Command};
use ztools_store::{Item, State};

fn main() -> Result<(), Box<dyn std::error::Error>> {
    let executable = env::current_exe()?;
    let build = executable.parent().unwrap().parent().unwrap();
    let dir = build.join("manual-qa");
    fs::create_dir_all(&dir)?;
    let file = dir.join("state.json");
    if !file.exists() {
        let mut state = State::default();
        state.settings.file_search = false;
        state.pins = [
            "calculator",
            "memo",
            "todo",
            "screenshot",
            "qr-code",
            "timestamp",
            "json-format",
            "file-compare",
            "color-picker",
        ]
        .into_iter()
        .map(|id| Item {
            name: ztools_builtin::get(id).unwrap().name.into(),
            target: format!("tool:{id}"),
        })
        .collect();
        serde_json::to_writer(fs::File::create_new(file)?, &state)?;
    }
    Command::new(build.join(format!("ztools-rust{}", env::consts::EXE_SUFFIX)))
        .env("ZTOOLS_NO_HOTKEYS", "1")
        .env("ZTOOLS_RUST_DATA_DIR", dir)
        .spawn()?
        .wait()?;
    Ok(())
}
