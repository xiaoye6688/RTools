//! 预览和运行共用同一套静态解析规则。工作进程中的 require 只查表，不接触文件系统。
use super::{Archive, MAX_SCRIPT_BYTES, archive, check_entry, check_file, read_file};
use crate::{package::MAX_MODULES, utools::script};
use rtools_i18n::{tr, trf};
use std::{
    collections::{BTreeMap, VecDeque},
    fs,
    io::ErrorKind,
    path::Path,
};

pub(crate) type Imports = BTreeMap<String, BTreeMap<String, String>>;

#[derive(Default)]
pub(crate) struct Graph {
    pub(crate) files: BTreeMap<String, String>,
    pub(crate) imports: Imports,
}

type Reader<'a> = dyn FnMut(&str, usize) -> Result<Option<String>, String> + 'a;

pub(super) fn packed(archive: &mut Archive, entry: &str) -> Result<Graph, String> {
    collect(entry, &mut |name, limit| {
        archive
            .contains(name)
            .then(|| archive.text(name, limit))
            .transpose()
    })
}

pub(crate) fn local(root: &Path, entry: &str) -> Result<Graph, String> {
    check_entry(root, entry)?;
    collect(entry, &mut |name, limit| {
        let mut path = root.to_path_buf();
        let mut parts = name.split('/').peekable();
        while let Some(part) = parts.next() {
            path.push(part);
            match fs::symlink_metadata(&path) {
                Err(e) if e.kind() == ErrorKind::NotFound => return Ok(None),
                Err(e) => return Err(e.to_string()),
                Ok(meta) if parts.peek().is_none() && meta.is_dir() => return Ok(None),
                Ok(_) => check_file(&path, parts.peek().is_some())?,
            }
        }
        read_file(&path, limit).map(Some)
    })
}

fn error(name: &str) -> String {
    trf!("不支持此模块或插件包中缺少依赖：{}", name)
}

fn valid(name: &str) -> bool {
    name.len() <= 512
        && name.split('/').count() <= 10
        && name
            .split('/')
            .all(|s| !s.starts_with('.') && archive::valid_name(s))
}

// 只在插件内部消解相对路径，模块名和目录均采用斜线分隔。
fn relative(base: &str, request: &str) -> Option<String> {
    if request.starts_with('/') || request.contains([':', '\\']) {
        return None;
    }
    let mut parts: Vec<_> = base.split('/').filter(|s| !s.is_empty()).collect();
    for part in request.split('/') {
        match part {
            "." | "" => continue,
            ".." => {
                parts.pop()?;
            }
            _ => parts.push(part),
        }
    }
    let path = parts.join("/");
    valid(&path).then_some(path)
}

struct Collector<'a> {
    graph: Graph,
    remaining: usize,
    probes: usize,
    pending: VecDeque<String>,
    read: &'a mut Reader<'a>,
}

impl Collector<'_> {
    // 每个文件最多保留一次。深度、查找次数和累计字节数均有上限。
    fn include(&mut self, name: &str) -> Result<bool, String> {
        if self.graph.files.contains_key(name) {
            return Ok(true);
        }
        if !valid(name)
            || !(name.ends_with(".js") || name.ends_with(".cjs") || name.ends_with(".json"))
        {
            return Err(error(name));
        }
        self.probes += 1;
        if self.probes > 1024 {
            return Err(tr("插件目录条目过多").into());
        }
        let Some(content) = (self.read)(name, self.remaining)? else {
            return Ok(false);
        };
        if self.graph.files.len() >= MAX_MODULES {
            return Err(tr("插件脚本数量过多").into());
        }
        if self
            .graph
            .files
            .keys()
            .any(|n| n.eq_ignore_ascii_case(name))
        {
            return Err(tr("插件包路径不安全或存在同名文件").into());
        }
        self.remaining -= content.len();
        if name.ends_with(".json") {
            serde_json::from_str::<serde_json::Value>(content.trim_start_matches('\u{feff}'))
                .map_err(|_| error(name))?;
        } else {
            self.pending.push_back(name.to_owned());
        }
        self.graph.files.insert(name.to_owned(), content);
        Ok(true)
    }

    fn file(&mut self, base: &str) -> Result<Option<String>, String> {
        if [".js", ".cjs", ".json"]
            .iter()
            .any(|ext| base.ends_with(ext))
            && self.include(base)?
        {
            return Ok(Some(base.to_owned()));
        }
        for ext in [".js", ".json", ".cjs"] {
            let name = format!("{base}{ext}");
            if self.include(&name)? {
                return Ok(Some(name));
            }
        }
        Ok(None)
    }

    fn resolve(&mut self, parent: &str, request: &str) -> Result<String, String> {
        let builtin = request.strip_prefix("node:").unwrap_or(request);
        if matches!(
            builtin,
            "path" | "path/posix" | "path/win32" | "querystring" | "buffer"
        ) || request == "electron"
        {
            return Ok(format!(":{builtin}"));
        }
        let base = if request.starts_with("./") || request.starts_with("../") {
            let dir = parent.rsplit_once('/').map_or("", |(dir, _)| dir);
            relative(dir, request).ok_or_else(|| error(request))?
        } else {
            // 不向上查找宿主的 node_modules，也不搜索 NODE_PATH 或系统安装目录。
            if !valid(request)
                || matches!(
                    request.split('/').next(),
                    Some(
                        "fs" | "child_process"
                            | "net"
                            | "http"
                            | "https"
                            | "os"
                            | "process"
                            | "worker_threads"
                            | "vm"
                            | "tls"
                            | "dgram"
                            | "module"
                            | "cluster"
                    )
                )
            {
                return Err(error(request));
            }
            format!("node_modules/{request}")
        };
        if let Some(name) = self.file(&base)? {
            return Ok(name);
        }
        let package = format!("{base}/package.json");
        if self.include(&package)? {
            let meta: serde_json::Value =
                serde_json::from_str(self.graph.files[&package].trim_start_matches('\u{feff}'))
                    .map_err(|_| error(request))?;
            if let Some(path) = meta["main"].as_str() {
                let main = relative(&base, path).ok_or_else(|| error(request))?;
                if let Some(name) = self.file(&main)? {
                    return Ok(name);
                }
                if let Some(name) = self.file(&format!("{main}/index"))? {
                    return Ok(name);
                }
            }
        }
        if let Some(name) = self.file(&format!("{base}/index"))? {
            return Ok(name);
        }
        if request == "lodash" {
            return Ok(":lodash".to_owned());
        }
        Err(error(request))
    }
}

fn collect<'a>(entry: &str, read: &'a mut Reader<'a>) -> Result<Graph, String> {
    let mut state = Collector {
        graph: Graph::default(),
        remaining: MAX_SCRIPT_BYTES,
        probes: 0,
        pending: VecDeque::new(),
        read,
    };
    if !state.include(entry)? {
        return Err(tr("找不到插件入口脚本或脚本为空").into());
    }
    let mut links = 0;
    while let Some(parent) = state.pending.pop_front() {
        let Some(requests) = script::requests(&state.graph.files[&parent])? else {
            continue;
        };
        links += requests.len();
        if links > 512 {
            return Err(tr("插件脚本数量过多").into());
        }
        let mut resolved = BTreeMap::new();
        for request in requests {
            let target = state.resolve(&parent, &request)?;
            resolved.insert(request, target);
        }
        state.graph.imports.insert(parent, resolved);
    }
    Ok(state.graph)
}

#[cfg(test)]
mod tests;
