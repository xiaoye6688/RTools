//! Manual end-to-end smoke test. Supply a trusted plugin directory explicitly.
use rtools_plugins::{discover, render_in, run_worker_if_requested, with_input};
use std::path::PathBuf;
use std::process::ExitCode;
use std::time::Instant;

fn main() -> ExitCode {
    if run_worker_if_requested() {
        return ExitCode::SUCCESS;
    }
    let mut args = std::env::args_os().skip(1);
    let Some(root) = args.next().map(PathBuf::from) else {
        eprintln!("Usage: check_plugins <trusted-root> [id [query [row-index ...]]]");
        return ExitCode::FAILURE;
    };
    let chosen = args.next().and_then(|s| s.into_string().ok());
    let query = args.next().and_then(|s| s.into_string().ok());
    let indices: Vec<String> = args.map(|s| s.to_string_lossy().into_owned()).collect();
    let mut tested = 0;
    let mut failures = 0;
    let scratch = tempfile::tempdir().expect("temporary plugin storage");
    for plugin in discover(&root) {
        if chosen.as_ref().is_some_and(|id| id != &plugin.id) {
            continue;
        }
        tested += 1;
        let input = query.as_deref().unwrap_or(match plugin.id.as_str() {
            "calculator" => "1+2",
            "timestamp" => "1700000000",
            "json-format" => r#"{"name":"ztools","test":true}"#,
            "color-picker" => "#00FF00",
            "memo" | "todo" | "qr-code" => "ZTools",
            _ => "",
        });
        let mut action = None;
        let mut steps = indices.iter();
        loop {
            let timer = Instant::now();
            match render_in(scratch.path(), &plugin.dir, input, action.as_deref()) {
                Ok(view) => {
                    println!(
                        "{} {:?} {} [{}] {} {} png={} copy={:?}",
                        plugin.id,
                        timer.elapsed(),
                        view.title,
                        view.rows.len(),
                        view.text.chars().take(180).collect::<String>(),
                        view.notice,
                        view.image.as_ref().map_or(0, Vec::len),
                        view.copy
                            .as_ref()
                            .map(|s| s.chars().take(90).collect::<String>())
                    );
                    if view.rows.is_empty() && view.text.is_empty() {
                        failures += 1;
                    }
                    let count = if chosen.is_some() { 32 } else { 3 };
                    for (i, row) in view.rows.iter().take(count).enumerate() {
                        println!(
                            "  {i} {} {} {}",
                            if row.action.is_some() { ">" } else { "-" },
                            row.title.chars().take(100).collect::<String>(),
                            row.subtitle.chars().take(80).collect::<String>()
                        );
                    }
                    let Some(step) = steps.next() else { break };
                    let (index, input) = step
                        .split_once('=')
                        .map_or((step.as_str(), None), |(n, s)| (n, Some(s)));
                    let index: usize = index.parse().expect("expected row index");
                    action = view.rows.get(index).and_then(|row| {
                        let token = row.action.as_ref()?;
                        if let Some(input) = input {
                            if !row.editable {
                                return None;
                            }
                            with_input(token, input).ok()
                        } else if row.editable {
                            None
                        } else {
                            Some(token.clone())
                        }
                    });
                    if action.is_none() {
                        eprintln!("{} row {index} has no action", plugin.id);
                        failures += 1;
                        break;
                    }
                }
                Err(error) => {
                    failures += 1;
                    eprintln!("{} failed: {error}", plugin.id);
                    break;
                }
            }
        }
    }
    println!("{tested} plugins, {failures} failures");
    if tested == 0 || failures > 0 {
        ExitCode::FAILURE
    } else {
        ExitCode::SUCCESS
    }
}
