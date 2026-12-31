//! Optional, versioned local snapshot. Never follow a directory from the cache
//! while rebuilding. The first search revalidates hits and starts a fresh walk.
use super::{Entry, Exclusions, Folder, Snapshot, scan::Scan, scope};
use std::{
    fs::{self, File},
    io::{self, BufRead, BufReader, BufWriter, Read, Write},
    path::{Path, PathBuf},
    sync::Mutex,
    time::Duration,
};
use tempfile::NamedTempFile;

const VERSION: u8 = 1;
const MAX_FILE: u64 = 16 * 1024 * 1024;
const MAX_LINE: u64 = 64 * 1024;
static COMMIT: Mutex<()> = Mutex::new(());

pub(super) fn clear(path: &Path) -> io::Result<()> {
    let _guard = COMMIT.lock().unwrap_or_else(|e| e.into_inner());
    match fs::remove_file(path) {
        Err(e) if e.kind() == io::ErrorKind::NotFound => Ok(()),
        result => result,
    }
}

pub(super) fn load(
    path: &Path,
    roots: &[PathBuf],
    omitted: &[PathBuf],
    scan: &Scan,
) -> Option<Snapshot> {
    let meta = fs::symlink_metadata(path).ok()?;
    if !meta.is_file()
        || meta.len() > MAX_FILE
        || scope::excluded(&meta)
        || meta.modified().ok()?.elapsed().ok()? > Duration::from_secs(7 * 86400)
    {
        return None;
    }
    let mut input = BufReader::new(File::open(path).ok()?.take(MAX_FILE));
    let mut line = String::new();
    let mut next = || {
        line.clear();
        (&mut input).take(MAX_LINE).read_line(&mut line).ok()?;
        line.strip_suffix('\n').map(str::to_owned)
    };
    let expected = serde_json::to_string(&(VERSION, roots, omitted)).ok()?;
    if next()? != expected {
        return None;
    }
    let (count, truncated): (usize, bool) = serde_json::from_str(&next()?).ok()?;
    if count == 0 || count > super::MAX_ITEMS {
        return None;
    }
    let mut snapshot = Snapshot {
        cached: true,
        truncated,
        ..Default::default()
    };
    let mut page = Vec::with_capacity(super::PAGE_SIZE);
    let ignored = Exclusions::new(omitted);
    let mut folder = None;
    for idx in 0..count {
        if idx.is_multiple_of(256) {
            scan.active()?;
        }
        let mut record = next()?;
        if let Some(json) = record.strip_prefix('>') {
            let parent: PathBuf = serde_json::from_str(json).ok()?;
            if !scope::local_path(&parent)
                || !roots.iter().any(|r| parent.starts_with(r))
                || ignored.contains(&parent)
            {
                return None;
            }
            folder = Some(Folder::new(&parent));
            record = next()?;
        }
        let (label, dir, size, modified): (String, bool, u64, u64) =
            serde_json::from_str(&record).ok()?;
        if Path::new(&label).file_name()? != label.as_str()
            || scope::skip_name(&label)
            || label.contains(['\0', '/', '\\', ':'])
        {
            return None;
        }
        let parent = folder.as_ref()?;
        if dir && (scope::noisy_directory(&label) || ignored.contains(&parent.path.join(&label))) {
            return None;
        }
        let entry = Entry::new(parent, label.as_str().as_ref(), dir, size, modified);
        if !snapshot.push(&mut page, entry) {
            return None;
        }
    }
    if !page.is_empty() {
        snapshot.pages.push(page.into());
    }
    Some(snapshot)
}

pub(super) fn save(
    path: &Path,
    roots: &[PathBuf],
    omitted: &[PathBuf],
    snapshot: &Snapshot,
    scan: &Scan,
) -> io::Result<()> {
    let Some(dir) = path.parent() else {
        return Ok(());
    };
    if snapshot.count == 0 {
        let _guard = COMMIT.lock().unwrap_or_else(|e| e.into_inner());
        if scan.active().is_some() {
            let _ = fs::remove_file(path);
        }
        return Ok(());
    }
    fs::create_dir_all(dir)?;
    let mut tmp = NamedTempFile::new_in(dir)?;
    let mut out = BufWriter::new(tmp.as_file_mut());
    serde_json::to_writer(&mut out, &(VERSION, roots, omitted))?;
    writeln!(out)?;
    serde_json::to_writer(&mut out, &(snapshot.count, snapshot.truncated))?;
    writeln!(out)?;
    let mut parent = None;
    for page in &snapshot.pages {
        if scan.active().is_none() {
            return Ok(());
        }
        for entry in page.iter() {
            let folder = &entry.folder.path;
            if parent != Some(folder) {
                write!(out, ">")?;
                serde_json::to_writer(&mut out, folder)?;
                writeln!(out)?;
                parent = Some(folder);
            }
            let Some(name) = entry.file.to_str() else {
                return Ok(());
            };
            serde_json::to_writer(
                &mut out,
                &(name, entry.directory, entry.size, entry.modified),
            )?;
            writeln!(out)?;
        }
        if out.get_ref().metadata()?.len() + out.buffer().len() as u64 > MAX_FILE {
            return Ok(());
        }
    }
    out.flush()?;
    drop(out);
    let _guard = COMMIT.lock().unwrap_or_else(|e| e.into_inner());
    if scan.active().is_some() {
        tmp.persist(path)?;
    }
    Ok(())
}
