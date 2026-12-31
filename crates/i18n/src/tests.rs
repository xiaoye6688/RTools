use super::*;
use std::fs;
use tempfile::tempdir;

#[test]
fn automatic_selection_observes_script_region_and_english_fallback() {
    let catalog = Catalog::builtin();
    for (tag, expected) in [
        ("zh", "zh-CN"),
        ("zh-SG", "zh-CN"),
        ("zh-hans-HK", "zh-CN"),
        ("zh-TW", "zh-TW"),
        ("zh_HK.UTF-8", "zh-TW"),
        ("zh-MO", "zh-TW"),
        ("zh-Hant-CN", "zh-TW"),
        ("zh-Hant", "zh-TW"),
        ("zh-CHT", "zh-TW"),
        ("es-MX", "es"),
        ("es-419", "es"),
        ("en-GB", "en"),
        ("de-AT", "de"),
        ("FR_ca", "fr"),
        ("ko-KR", "ko"),
        ("ja_JP.UTF-8", "ja"),
        ("xx", "en"),
        ("", "en"),
        ("C", "en"),
    ] {
        let i = catalog.choose("system", || Some(tag.to_owned()));
        assert_eq!(catalog.packs[i].code, expected, "{tag}");
    }
    assert_eq!(catalog.choose("system", || None), ENGLISH);
    assert_eq!(catalog.choose("unavailable", || Some("ja".into())), 3);
    assert_eq!(catalog.choose("zh-TW", || panic!("manual choice")), 1);
    assert_eq!(preference_code("de-AT"), "de");
    assert_eq!(preference_code("invalid"), "system");
}

#[test]
fn all_translations_keep_the_arguments() {
    let catalog = Catalog::builtin();
    let rows = include_str!(concat!(env!("OUT_DIR"), "/catalog.tsv"));
    for line in rows.lines() {
        let key = line.split('\t').next().unwrap().replace("\\n", "\n");
        for (index, (code, _)) in BUILTINS.iter().enumerate() {
            assert_eq!(catalog.resolve(code), Some(index));
            let value = catalog.lookup(index, &key);
            assert!(
                template::compatible(&key, value),
                "{code}: {key} -> {value}"
            );
        }
    }
}

#[test]
fn values_are_never_interpreted_as_placeholders() {
    assert_eq!(
        template::render("({1}) {0} {url}", &[&"{1} {}", &23]),
        "(23) {1} {} {url}"
    );
    assert!(!template::compatible("{} {}", "{0} {0}"));
    assert!(!template::compatible("{}", "{1}"));
    assert_eq!(trf!("{} {}", 1, "two"), "1 two");
}

#[test]
fn external_language_and_overrides_are_bounded_and_fall_back_per_key() {
    let dir = tempdir().unwrap();
    let write = |name: &str, body: &str| fs::write(dir.path().join(name), body).unwrap();
    write(
        "it.json",
        r#"{"name":"Italiano","strings":{"设置":"Impostazioni","已选 {} 项":"{1}","自定义":"Personalizza","__unknown_key__":"X","打开":""}}"#,
    );
    write(
        "fr-CA.json",
        r#"{"name":"Français canadien","strings":{"设置":"Réglages"}}"#,
    );
    write(
        "ja.json",
        r#"{"name":"Override","strings":{"设置":"環境設定"}}"#,
    );
    write("de.json", "bad JSON");
    write("bad_name.json", r#"{"name":"Name","strings":{"设置":"X"}}"#);
    write(
        "pt.json",
        &format!(
            r#"{{"name":"PT","strings":{{"设置":"X"}}}}{}"#,
            " ".repeat(512 * 1024)
        ),
    );
    write("nl.json", r#"{"name":"NL","strings":{"设置":"\u0000"}}"#);
    let catalog = Catalog::load(dir.path());
    assert_eq!(catalog.packs.len(), BUILTINS.len() + 2);
    let it = catalog.choose("system", || Some("it-IT".into()));
    assert_eq!(catalog.lookup(it, "设置"), "Impostazioni");
    assert_eq!(catalog.lookup(it, "已选 {} 项"), "{} selected");
    assert_eq!(catalog.lookup(it, "自定义"), "Personalizza");
    assert_eq!(catalog.lookup(it, "__unknown_key__"), "__unknown_key__");
    assert_eq!(catalog.lookup(it, "打开"), "Open");
    let fr = catalog.resolve("fr-CA").unwrap();
    assert_eq!(catalog.lookup(fr, "设置"), "Réglages");
    assert_eq!(catalog.lookup(fr, "打开"), "Ouvrir");
    let ja = catalog.resolve("ja").unwrap();
    assert_eq!(catalog.lookup(ja, "设置"), "環境設定");
    assert_eq!(catalog.packs[ja].name, "日本語");
    assert_eq!(
        catalog.lookup(catalog.resolve("de").unwrap(), "设置"),
        "Einstellungen"
    );
}

#[test]
fn active_language_is_visible_to_workers_and_can_follow_the_system_again() {
    select("es");
    assert_eq!(std::thread::spawn(|| tr("设置")).join().unwrap(), "Ajustes");
    select("system");
    let expected = catalog().choose("system", system::preferred);
    assert_eq!(language(), catalog().packs[expected].code);
}
