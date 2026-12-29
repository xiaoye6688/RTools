//! 通过公开接口验证桌面进程启动和语言切换，全局语言不会影响其他测试进程。
use rtools_i18n::{initialize, language, languages, select, tr, trf};
use std::fs;
use tempfile::tempdir;

#[test]
fn installed_pack_is_selectable_and_survives_switching_to_builtin_languages() {
    let directory = tempdir().unwrap();
    let path = directory.path().join("it.json");
    let data = r#"{
        "name": "Italiano",
        "strings": {
            "设置": "Impostazioni",
            "界面语言": "Lingua",
            "已选 {} 项": "{} selezionati",
            "保存": "Invalido {}"
        }
    }"#;
    fs::write(&path, data).unwrap();
    initialize(directory.path(), "it-IT");
    assert_eq!(language(), "it");
    assert!(languages().any(|entry| entry == ("it", "Italiano")));
    assert_eq!(tr("界面语言"), "Lingua");
    assert_eq!(trf!("已选 {} 项", 3), "3 selezionati");
    assert_eq!(tr("保存"), "Save");
    let italian = tr("设置");
    select("zh-Hant-HK");
    assert_eq!(tr("设置"), "設定");
    assert_eq!(italian, "Impostazioni");
    select("it");
    assert_eq!(tr("设置"), italian);
    assert_eq!(fs::read_to_string(path).unwrap(), data);
}
