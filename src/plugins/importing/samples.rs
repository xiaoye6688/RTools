//! 本机兼容性检查。每个样本使用全新的安装目录，不运行第三方脚本或网页。
use super::*;
use crate::plugins::catalog::discover_in;
use std::fs;

#[test]
#[ignore = "显式提供只含待检查目录和安装包的 RTOOLS_UTOOLS_SAMPLES"]
fn check_external_utools_imports() {
    let root = PathBuf::from(std::env::var_os("RTOOLS_UTOOLS_SAMPLES").expect("需要样本目录"));
    assert!(root.is_absolute());
    let mut paths: Vec<_> = fs::read_dir(root)
        .unwrap()
        .map(|item| item.unwrap().path())
        .collect();
    paths.sort();
    assert!(!paths.is_empty());
    let mut imported = 0;
    for (i, source) in paths.iter().enumerate() {
        let preview = match Import::preview(source) {
            Ok(value) => Arc::new(value),
            Err(reason) => {
                println!("sample {}: rejected · {reason}", i + 1);
                continue;
            }
        };
        let scratch = tempfile::tempdir().unwrap();
        let plugins = scratch.path().join("plugins");
        if source.is_dir() {
            let other = Import::preview(&source.join("plugin.json")).unwrap();
            assert_eq!(preview.id(), other.id());
        }
        let mut panel = Panel::with_plugins(vec![]);
        panel.previewed(panel.runner.revision, Ok(Some(preview.clone())));
        assert!(panel.importing.is_some());
        let _ = panel.view();
        let _ = panel.update(Msg::CancelImport);
        assert!(panel.importing.is_none() && !plugins.exists());

        preview.install(&plugins).unwrap();
        assert!(preview.install(&plugins).is_err());
        let found = discover_in(&plugins, &scratch.path().join("wasm"));
        assert_eq!(found.len(), 1);
        let mut panel = Panel::with_plugins(found);
        let target = format!("plugin:{}", preview.id());
        assert!(panel.entries().iter().any(|item| item.target == target));
        assert!(panel.commands().contains_key(&target));
        panel.previewed(panel.runner.revision, Ok(Some(preview.clone())));
        assert!(panel.importing.is_none());
        let _ = panel.open(Some(&target));
        let _ = panel.view();
        assert_eq!(panel.active_item().unwrap().target, target);
        assert!(!panel.runner.busy && panel.runner.result.is_none());
        let kind = if matches!(*preview, Import::Web(_)) {
            "web"
        } else {
            "text"
        };
        println!(
            "sample {}: {kind} · {} features",
            i + 1,
            preview.features().len()
        );
        imported += 1;
    }
    println!("imported {imported}/{}", paths.len());
}
