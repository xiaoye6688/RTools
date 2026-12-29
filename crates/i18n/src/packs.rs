use super::{BUILTINS, ENGLISH, template};
use serde::Deserialize;
use std::{borrow::Cow, collections::HashMap, fs, io::Read, path::Path};

const TABLE: &str = include_str!(concat!(env!("OUT_DIR"), "/catalog.tsv"));
const MAX_SIZE: u64 = 512 * 1024;
const MAX_FILES: usize = 32;

type Row = [Cow<'static, str>; BUILTINS.len()];

pub(super) struct Catalog {
    pub packs: Vec<Pack>,
    rows: HashMap<Cow<'static, str>, Row>,
}

#[derive(Deserialize)]
pub(super) struct Pack {
    #[serde(skip)]
    pub code: String,
    pub name: String,
    strings: HashMap<String, String>,
    #[serde(skip)]
    fallback: usize,
}

fn cell(raw: &'static str) -> Cow<'static, str> {
    if raw.contains("\\n") {
        Cow::Owned(raw.replace("\\n", "\n"))
    } else {
        Cow::Borrowed(raw)
    }
}

impl Catalog {
    pub fn builtin() -> Self {
        let rows = TABLE
            .lines()
            .map(|line| {
                let mut columns = line.split('\t').map(cell);
                let row: Row = std::array::from_fn(|_| columns.next().expect("checked TSV width"));
                (row[0].clone(), row)
            })
            .collect();
        let packs = BUILTINS
            .iter()
            .enumerate()
            .map(|(fallback, &(code, name))| Pack {
                code: code.to_owned(),
                name: name.to_owned(),
                strings: HashMap::new(),
                fallback,
            })
            .collect();
        Self { rows, packs }
    }

    pub fn load(directory: &Path) -> Self {
        let mut catalog = Self::builtin();
        let Ok(entries) = fs::read_dir(directory) else {
            return catalog;
        };
        // 不跟随文件符号链接，不递归，不通过语言标签拼接路径。
        let mut paths: Vec<_> = entries
            .flatten()
            .filter(|e| e.file_type().is_ok_and(|t| t.is_file()))
            .map(|e| e.path())
            .filter(|path| path.extension().is_some_and(|ext| ext == "json"))
            .take(MAX_FILES)
            .collect();
        paths.sort();
        for path in paths {
            catalog.add_pack(&path);
        }
        catalog
    }

    fn add_pack(&mut self, path: &Path) -> Option<()> {
        let code = path.file_stem()?.to_str()?;
        if !valid_tag(code) || self.exact(code).is_some_and(|i| i >= BUILTINS.len()) {
            return None;
        }
        let mut bytes = Vec::new();
        fs::File::open(path)
            .ok()?
            .take(MAX_SIZE + 1)
            .read_to_end(&mut bytes)
            .ok()?;
        if bytes.len() as u64 > MAX_SIZE {
            return None;
        }
        let mut pack: Pack = serde_json::from_slice(&bytes).ok()?;
        if pack.name.trim().is_empty()
            || pack.name.chars().count() > 32
            || pack.name.contains(char::is_control)
        {
            return None;
        }
        pack.strings.retain(|key, value| {
            self.rows.contains_key(key.as_str())
                && !value.trim().is_empty()
                && value.len() <= 4096
                && !value.contains('\0')
                && template::compatible(key, value)
        });
        if pack.strings.is_empty() {
            return None;
        }
        if let Some(index) = self.exact(code) {
            self.packs[index].strings = pack.strings;
        } else {
            pack.code = code.to_owned();
            let parent = self.resolve(code).unwrap_or(ENGLISH);
            pack.fallback = self.packs[parent].fallback;
            self.packs.push(pack);
        }
        Some(())
    }

    fn exact(&self, tag: &str) -> Option<usize> {
        self.packs
            .iter()
            .position(|p| p.code.eq_ignore_ascii_case(tag))
    }

    pub fn choose(&self, preference: &str, system: impl FnOnce() -> Option<String>) -> usize {
        self.resolve(preference)
            .or_else(|| system().and_then(|tag| self.resolve(&tag)))
            .unwrap_or(ENGLISH)
    }

    pub fn resolve(&self, tag: &str) -> Option<usize> {
        if tag.len() > 128 {
            return None;
        }
        let tag = tag
            .trim()
            .split(['.', '@'])
            .next()?
            .replace('_', "-")
            .to_ascii_lowercase();
        if let Some(index) = self.exact(&tag) {
            return Some(index);
        }
        let mut parts = tag.split('-');
        let language = parts.next()?;
        if language == "zh" {
            // 脚本优先于地区，例如 zh-Hans-HK。忽略后续的 Unicode 扩展。
            let mut traditional = false;
            for part in parts.take_while(|p| p.len() > 1) {
                match part {
                    "hans" | "chs" => return self.exact("zh-CN"),
                    "hant" | "cht" => return self.exact("zh-TW"),
                    "tw" | "hk" | "mo" => traditional = true,
                    _ => {}
                }
            }
            return self.exact(if traditional { "zh-TW" } else { "zh-CN" });
        }
        // 优先使用用户安装的脚本/地区变体，然后使用基础语言。
        let mut prefix = tag.as_str();
        while let Some((shorter, _)) = prefix.rsplit_once('-') {
            if let Some(index) = self.exact(shorter) {
                return Some(index);
            }
            prefix = shorter;
        }
        None
    }

    pub fn lookup<'a>(&'a self, index: usize, source: &'a str) -> &'a str {
        let pack = &self.packs[index];
        if let Some(value) = pack.strings.get(source) {
            return value;
        }
        self.rows
            .get(source)
            .map_or(source, |row| &row[pack.fallback])
    }
}

fn valid_tag(code: &str) -> bool {
    let mut parts = code.split('-');
    let base = parts.next().unwrap_or_default();
    code.len() <= 63
        && (2..=3).contains(&base.len())
        && base.bytes().all(|c| c.is_ascii_alphabetic())
        && parts.all(|s| (2..=8).contains(&s.len()) && s.bytes().all(|c| c.is_ascii_alphanumeric()))
}
