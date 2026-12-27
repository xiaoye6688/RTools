//! Read-only native smoke test. No application names or paths are printed.
use std::{collections::HashSet, time::Instant};
use ztools_catalog::{App, icon_png, scan_apps, system_apps, with_icon_session};

fn check(label: &str, entries: &[&App]) {
    let start = Instant::now();
    let mut valid = 0;
    let mut hashes = HashSet::new();
    for app in entries {
        if let Some(icon) = icon_png(&app.target, 48)
            && icon.starts_with(b"\x89PNG\r\n\x1a\n")
        {
            valid += 1;
            hashes.insert(icon);
        }
    }
    println!(
        "{label}: {valid}/{} PNGs, {} unique images, {:?}",
        entries.len(),
        hashes.len(),
        start.elapsed()
    );
    assert!(
        entries.is_empty() || valid > 0,
        "no native icons for {label}"
    );
}

fn main() {
    let start = Instant::now();
    let apps = scan_apps();
    println!(
        "Catalog: {} applications in {:?}",
        apps.len(),
        start.elapsed()
    );
    let (store, desktop): (Vec<_>, Vec<_>) = apps
        .iter()
        .partition(|app| app.target.starts_with("shell:"));
    with_icon_session(|| {
        check("applications", &desktop);
        check("AppsFolder", &store);
        check("system", &system_apps().iter().collect::<Vec<_>>());
    });
}
