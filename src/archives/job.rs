//! 在工作线程中验证路径、压缩或解压，并在取消时回滚本次写入。

mod extract;

use super::{MAX_INPUTS, is_zip};

use rtools_i18n::{tr, trf};
use std::{
    collections::HashSet,
    fs::{self, File, Metadata},
    io::{self, BufWriter, Read, Write},
    path::{Component, Path, PathBuf},
    sync::{
        Arc,
        atomic::{AtomicBool, Ordering},
    },
};
use zip::{CompressionMethod, ZipWriter, write::SimpleFileOptions};

const MAX_COUNT: usize = 4096;
const MAX_BYTES: u64 = 256 * 1024 * 1024;
const MAX_DEPTH: usize = 24;

fn invalid(message: &str) -> io::Error {
    io::Error::new(io::ErrorKind::InvalidData, message)
}

// Treat names the same on both platforms. A Windows path parser must never
// interpret part of an archive entry as a drive, stream or device name.
fn portable_component(name: &str) -> bool {
    if name.is_empty()
        || name.len() > 255
        || name.ends_with(['.', ' '])
        || name.contains(['/', '\\', ':', '"', '<', '>', '|', '?', '*'])
        || name.chars().any(char::is_control)
    {
        return false;
    }
    let stem = name
        .split('.')
        .next()
        .unwrap_or_default()
        .trim_end()
        .to_ascii_uppercase();
    if matches!(
        stem.as_str(),
        "CON" | "PRN" | "AUX" | "NUL" | "CONIN$" | "CONOUT$" | "CLOCK$"
    ) {
        return false;
    }
    !stem
        .strip_prefix("COM")
        .or_else(|| stem.strip_prefix("LPT"))
        .is_some_and(|s| {
            s.chars().count() == 1
                && s.starts_with(|c: char| c.is_ascii_digit() || matches!(c, '¹' | '²' | '³'))
        })
}

fn validate_entry(name: &str) -> io::Result<()> {
    if name.len() > 1024
        || name.split('/').count() > MAX_DEPTH
        || !name.split('/').all(portable_component)
    {
        return Err(invalid(tr("不安全或过长的路径，目录最多 24 层")));
    }
    Ok(())
}

fn ordinary(path: &Path) -> io::Result<Metadata> {
    let meta = fs::symlink_metadata(path)?;
    #[cfg(windows)]
    {
        use std::os::windows::fs::MetadataExt;
        if meta.file_attributes() & 0x400 != 0 {
            return Err(invalid(tr("不支持符号链接或目录联接")));
        }
    }
    if !meta.is_dir() && !meta.is_file() {
        return Err(invalid(tr("不支持链接或特殊文件")));
    }
    Ok(meta)
}

fn check_path(path: &Path) -> io::Result<()> {
    if !path.is_absolute() || path.as_os_str().len() > 4096 {
        return Err(invalid(tr("请选择完整的本地路径")));
    }
    let mut at = PathBuf::new();
    for part in path.components() {
        at.push(part);
        match part {
            #[cfg(windows)]
            Component::Prefix(prefix)
                if matches!(
                    prefix.kind(),
                    std::path::Prefix::Disk(_) | std::path::Prefix::VerbatimDisk(_)
                ) => {}
            Component::RootDir => {}
            Component::Normal(name) if name.to_str().is_some_and(portable_component) => {
                ordinary(&at)?;
            }
            _ => return Err(invalid(tr("路径包含无效字符或相对目录"))),
        }
    }
    Ok(())
}

#[derive(Clone, Default)]
pub(super) struct Job(Arc<AtomicBool>);

impl Job {
    pub(super) fn cancel(&self) {
        self.0.store(true, Ordering::Relaxed);
    }
    pub(super) fn cancelled(&self) -> bool {
        self.0.load(Ordering::Relaxed)
    }
    fn check(&self) -> io::Result<()> {
        if self.cancelled() {
            return Err(io::Error::other(tr("操作已取消")));
        }
        Ok(())
    }
}

pub(super) fn run_job(
    unpack: bool,
    inputs: &[PathBuf],
    target: &Path,
    job: &Job,
) -> io::Result<String> {
    job.check()?;
    if inputs.is_empty() || inputs.len() > MAX_INPUTS || (unpack && inputs.len() != 1) {
        return Err(invalid(tr("请选择有效数量的来源文件")));
    }
    let parent = target
        .parent()
        .ok_or_else(|| invalid(tr("请选择有效的输出位置")))?;
    let filename = target
        .file_name()
        .and_then(|n| n.to_str())
        .ok_or_else(|| invalid(tr("无效的目标名称")))?;
    if !portable_component(filename) || (!unpack && !is_zip(target)) {
        return Err(invalid(tr("无效的输出文件名")));
    }
    check_path(parent)?;
    match fs::symlink_metadata(target) {
        Err(e) if e.kind() == io::ErrorKind::NotFound => {}
        Ok(_) => return Err(invalid(tr("目标已经存在，请更换输出名称"))),
        Err(e) => return Err(e),
    }
    for input in inputs {
        check_path(input)?;
    }
    let count = if unpack {
        extract::extract(&inputs[0], target, job)?
    } else {
        pack(inputs, parent, target, job)?
    };
    Ok(if unpack {
        trf!("已解压 {} 项", count)
    } else {
        trf!("已压缩 {} 项", count)
    })
}

#[derive(Default)]
struct Budget {
    names: HashSet<String>,
    total: u64,
}

impl Budget {
    fn reserve(&mut self, name: &str, size: u64) -> io::Result<()> {
        validate_entry(name)?;
        if self.names.len() >= MAX_COUNT || size > MAX_BYTES - self.total {
            return Err(invalid(tr("超过 4096 项或解压后 256 MiB 的安全限制")));
        }
        if !self.names.insert(name.to_lowercase()) {
            return Err(invalid(tr("存在同名项目，请检查文件名和大小写")));
        }
        self.total += size;
        Ok(())
    }
}

// Enforce a byte cap while streaming too, even if a source changes during
// compression or an archive lies about a member's size.
fn copy_exact(
    input: impl Read,
    output: &mut impl Write,
    expected: u64,
    job: &Job,
) -> io::Result<()> {
    struct Checked<'a, R>(&'a Job, R);
    impl<R: Read> Read for Checked<'_, R> {
        fn read(&mut self, buf: &mut [u8]) -> io::Result<usize> {
            self.0.check()?;
            self.1.read(buf)
        }
    }
    if io::copy(&mut Checked(job, input.take(expected + 1)), output)? != expected {
        return Err(invalid(tr("数据长度不符，压缩包已损坏或来源发生变动")));
    }
    Ok(())
}

struct Source {
    path: PathBuf,
    name: String,
    size: Option<u64>,
}

fn collect(
    path: &Path,
    prefix: &str,
    budget: &mut Budget,
    entries: &mut Vec<Source>,
    job: &Job,
) -> io::Result<()> {
    job.check()?;
    let part = path
        .file_name()
        .and_then(|n| n.to_str())
        .ok_or_else(|| invalid(tr("不支持该文件名")))?;
    let name = format!("{prefix}{part}");
    let meta = ordinary(path)?;
    let size = meta.is_file().then_some(meta.len());
    budget.reserve(&name, size.unwrap_or(0))?;
    entries.push(Source {
        path: path.to_owned(),
        name: name.clone(),
        size,
    });
    if meta.is_dir() {
        let child_prefix = format!("{name}/");
        for child in fs::read_dir(path)? {
            collect(&child?.path(), &child_prefix, budget, entries, job)?;
        }
    }
    Ok(())
}

fn pack(inputs: &[PathBuf], parent: &Path, target: &Path, job: &Job) -> io::Result<usize> {
    let mut entries = Vec::new();
    let mut budget = Budget::default();
    // Enumerate before creating any scratch files, including when the selected
    // output path happens to be inside an input directory.
    for path in inputs {
        collect(path, "", &mut budget, &mut entries, job)?;
    }
    let mut temp = tempfile::NamedTempFile::new_in(parent)?;
    let mut writer = ZipWriter::new(BufWriter::new(temp.as_file_mut()));
    let options = SimpleFileOptions::default().compression_method(CompressionMethod::Deflated);
    for entry in &entries {
        job.check()?;
        if let Some(size) = entry.size {
            check_path(&entry.path)?;
            let input = File::open(&entry.path)?;
            if !input.metadata()?.is_file() {
                return Err(invalid(tr("来源已发生变动")));
            }
            writer.start_file(&entry.name, options)?;
            copy_exact(input, &mut writer, size, job)?;
        } else {
            writer.add_directory(format!("{}/", entry.name), options)?;
        }
    }
    writer.finish()?.flush()?;
    temp.as_file().sync_all()?;
    job.check()?;
    temp.persist_noclobber(target).map_err(|e| e.error)?;
    Ok(entries.len())
}

#[cfg(test)]
mod tests;
