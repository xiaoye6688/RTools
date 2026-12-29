//! 在写文件前验证整个压缩包。解压失败时只移除本次操作创建的路径。

use super::{Budget, Job, MAX_BYTES, MAX_COUNT, copy_exact, invalid, is_zip, ordinary};
use rtools_i18n::tr;
use std::{
    collections::HashSet,
    fs::{self, File},
    io::{self, BufReader, BufWriter, Read, Seek, SeekFrom, Write},
    path::{Path, PathBuf},
};
use zip::{CompressionMethod, ZipArchive};

// Reject excessive central-directory metadata *before* ZipArchive allocates
// its entry table. This tool only handles ordinary single-volume ZIPs.
fn check_directory(file: &mut File) -> io::Result<usize> {
    let len = file.metadata()?.len();
    if !(22..=MAX_BYTES + 16 * 1024 * 1024).contains(&len) {
        return Err(invalid(tr("压缩包为空、损坏或大于 272 MiB")));
    }
    let mut tail = vec![0; len.min(22 + 65535) as usize];
    file.seek(SeekFrom::End(-(tail.len() as i64)))?;
    file.read_exact(&mut tail)?;
    let pos = tail
        .windows(4)
        .rposition(|p| p == b"PK\x05\x06")
        .filter(|&i| i + 22 <= tail.len())
        .ok_or_else(|| invalid(tr("不是有效的标准 ZIP 文件")))?;
    let end = &tail[pos..];
    let short = |i| u16::from_le_bytes([end[i], end[i + 1]]) as usize;
    let size = u32::from_le_bytes(end[12..16].try_into().unwrap()) as u64;
    let start = u32::from_le_bytes(end[16..20].try_into().unwrap()) as u64;
    let count = short(10);
    if short(20) + 22 != end.len()
        || end[4..8] != [0; 4]
        || short(8) != count
        || !(1..=MAX_COUNT).contains(&count)
        || size > 8 * 1024 * 1024
        || start + size != len - end.len() as u64
        || (pos >= 20 && &tail[pos - 20..pos - 16] == b"PK\x06\x07")
    {
        return Err(invalid(tr(
            "仅支持单卷普通 ZIP，最多 4096 个非重复条目，不支持空包和 ZIP64",
        )));
    }
    file.rewind()?;
    Ok(count)
}

// Reserve the destination atomically. Keep track of the entries we actually
// created so rollback cannot recursively delete unrelated files.
struct OutputTree {
    root: PathBuf,
    paths: Vec<(PathBuf, bool)>,
    dirs: HashSet<PathBuf>,
}

impl OutputTree {
    fn new(target: &Path) -> io::Result<Self> {
        fs::create_dir(target)?;
        Ok(Self {
            root: target.to_owned(),
            paths: vec![(target.to_owned(), true)],
            dirs: HashSet::new(),
        })
    }
    fn add(&mut self, name: &str, directory: bool) -> io::Result<Option<File>> {
        if !ordinary(&self.root)?.is_dir() {
            return Err(invalid(tr("目标目录已发生变动")));
        }
        let mut at = self.root.clone();
        let mut parts = name.split('/').peekable();
        while let Some(part) = parts.next() {
            at.push(part);
            if !directory && parts.peek().is_none() {
                let file = File::create_new(&at)?;
                self.paths.push((at, false));
                return Ok(Some(file));
            }
            if !self.dirs.contains(&at) {
                if self.dirs.len() >= MAX_COUNT {
                    return Err(invalid(tr("解压目录数超过安全限制")));
                }
                fs::create_dir(&at)?;
                self.paths.push((at.clone(), true));
                self.dirs.insert(at.clone());
            } else if !ordinary(&at)?.is_dir() {
                return Err(invalid(tr("目标目录已发生变动")));
            }
        }
        Ok(None)
    }
}

impl Drop for OutputTree {
    fn drop(&mut self) {
        for (path, directory) in self.paths.iter().rev() {
            if *directory {
                let _ = fs::remove_dir(path);
            } else {
                let _ = fs::remove_file(path);
            }
        }
    }
}

pub(super) fn extract(source: &Path, target: &Path, job: &Job) -> io::Result<usize> {
    if !is_zip(source) || !ordinary(source)?.is_file() {
        return Err(invalid(tr("请选择一个 .zip 文件")));
    }
    let mut file = File::open(source)?;
    let count = check_directory(&mut file)?;
    let mut archive = ZipArchive::new(BufReader::new(file))?;
    if archive.len() != count
        || archive.has_duplicate_names()
        || archive.has_overlapping_entries()?
    {
        return Err(invalid(tr("压缩包内有重复或重叠的条目")));
    }
    let mut budget = Budget::default();
    let mut entries = Vec::with_capacity(count);
    for i in 0..count {
        job.check()?;
        let entry = archive.by_index_data(i)?;
        let raw = entry.name()?;
        let mode = entry.unix_mode().unwrap_or_default() & 0o170000;
        let directory = entry.is_dir();
        if entry.encrypted()
            || entry.is_symlink()
            || !matches!(
                entry.compression(),
                CompressionMethod::Stored | CompressionMethod::Deflated
            )
            || !matches!(mode, 0 | 0o040000 | 0o100000)
            || (mode == 0o040000 && !directory)
            || (directory && (entry.size() != 0 || !raw.ends_with('/')))
            || entry.enclosed_name().is_none()
            || raw.as_bytes() != entry.name_raw()
        {
            return Err(invalid(tr(
                "包含链接、特殊文件、加密条目或不支持的编码和压缩方式",
            )));
        }
        let name = raw.strip_suffix('/').unwrap_or(&raw);
        budget.reserve(name, entry.size())?;
        entries.push((name.to_owned(), directory, entry.size()));
    }

    let mut tree = OutputTree::new(target)?;
    for (i, (name, directory, size)) in entries.iter().enumerate() {
        job.check()?;
        if let Some(file) = tree.add(name, *directory)? {
            let mut output = BufWriter::new(file);
            copy_exact(archive.by_index(i)?, &mut output, *size, job)?;
            output.flush()?;
        }
    }
    job.check()?;
    tree.paths.clear();
    Ok(count)
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn cancel_interrupts_transfer_and_cleanup_preserves_unrelated_files() {
        let tmp = tempfile::tempdir().unwrap();
        let root = tmp.path().canonicalize().unwrap();
        let target = root.join("out");
        let job = Job::default();
        let mut tree = OutputTree::new(&target).unwrap();
        let mut file = tree.add("generated/data.txt", false).unwrap().unwrap();
        fs::write(target.join("unrelated.txt"), "untouched").unwrap();
        job.clone().cancel();
        assert!(copy_exact(&b"data"[..], &mut file, 4, &job).is_err());
        drop(file);
        drop(tree);
        assert!(!target.join("generated").exists());
        assert_eq!(
            fs::read_to_string(target.join("unrelated.txt")).unwrap(),
            "untouched"
        );
    }
}
