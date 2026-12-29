//! 按模块合并语言资源，打包程序无需额外复制或查找语言包。
use std::{collections::HashSet, env, fs, io, path::PathBuf};

fn main() -> io::Result<()> {
    println!("cargo:rerun-if-changed=locales");
    let mut files = Vec::new();
    for entry in fs::read_dir("locales")? {
        let path = entry?.path();
        if path.extension().is_some_and(|ext| ext == "tsv") {
            files.push(path);
        }
    }
    files.sort();
    let mut keys = HashSet::new();
    let mut catalog = String::new();
    for path in files {
        let content = fs::read_to_string(&path)?;
        for (line, row) in content.lines().enumerate() {
            assert!(
                row.split('\t').count() == 8 && row.split('\t').all(|s| !s.trim().is_empty()),
                "{}:{} needs eight translations",
                path.display(),
                line + 1
            );
            let key = row.split_once('\t').expect("checked TSV width").0;
            assert!(
                keys.insert(key.to_owned()),
                "{}:{} duplicate key {key:?}",
                path.display(),
                line + 1
            );
            catalog.push_str(row);
            catalog.push('\n');
        }
    }
    let out = PathBuf::from(env::var_os("OUT_DIR").expect("Cargo build directory"));
    fs::write(out.join("catalog.tsv"), catalog)
}
