use super::{Entry, PathBuf};
use crate::{MAX_BYTES, MAX_ENTRIES, MAX_PINS};
use rtools_i18n::tr;
use std::{
    collections::HashSet,
    fs::{self, File, OpenOptions},
    io::{self, Read, Write},
    path::Path,
    ptr::{null, null_mut},
    sync::{
        Arc, Mutex,
        mpsc::{self, Receiver, SyncSender, TrySendError},
    },
    thread::{self, JoinHandle},
    time::{SystemTime, UNIX_EPOCH},
};
use windows_sys::Win32::{
    Foundation::LocalFree,
    Security::Cryptography::{
        CRYPT_INTEGER_BLOB, CRYPTPROTECT_UI_FORBIDDEN, CryptProtectData, CryptUnprotectData,
    },
};

pub(crate) const FILE_NAME: &str = "clipboard-v1.bin";
const MAX_ARCHIVE: usize = MAX_BYTES + 4 * 1024 * 1024;
const TIMESTAMPS: &[u8] = b"RTools-time-v1";
const READ_FAILURE: &str = "无法读取加密剪贴板历史，已保留原文件。清空历史后可重新保存";
const WRITE_FAILURE: &str = "无法保存加密剪贴板历史，请检查数据目录权限";
const NO_WORKER: &str = "剪贴板存储任务不可用，本次更改未保存";

pub(crate) struct Store {
    // At most one pending snapshot in addition to an active write. Entry clones
    // share the potentially large image/text payload through Arc.
    pending: Arc<Mutex<Option<Vec<Entry>>>>,
    updates: Option<SyncSender<()>>,
    worker: Option<JoinHandle<()>>,
    errors: Receiver<String>,
    blocked: bool,
}

impl Store {
    pub(crate) fn open(dir: PathBuf) -> (Self, Vec<Entry>, Option<String>) {
        let path = dir.join(FILE_NAME);
        let (entries, mut error) = match load(&path) {
            Ok(entries) => (entries, None),
            Err(_) => (Vec::new(), Some(tr(READ_FAILURE).to_string())),
        };
        let blocked = error.is_some();
        let (updates, rx) = mpsc::sync_channel(1);
        let (tx, errors) = mpsc::channel();
        let pending = Arc::new(Mutex::new(None::<Vec<Entry>>));
        let snapshots = Arc::clone(&pending);
        let worker = thread::Builder::new()
            .name("clipboard-save".into())
            .spawn(move || {
                while rx.recv().is_ok() {
                    let snapshot = snapshots.lock().unwrap().take();
                    if let Some(entries) = snapshot
                        && save(&path, &entries).is_err()
                    {
                        let _ = tx.send(tr(WRITE_FAILURE).to_string());
                    }
                }
            })
            .ok();
        if worker.is_none() {
            error = Some(tr(NO_WORKER).into());
        }
        let store = Self {
            pending,
            updates: Some(updates),
            worker,
            errors,
            blocked,
        };
        (store, entries, error)
    }

    pub(crate) fn save(&mut self, entries: &[Entry]) -> Result<(), String> {
        if self.blocked {
            return Err(tr(READ_FAILURE).into());
        }
        *self.pending.lock().unwrap() = Some(entries.to_vec());
        match self.updates.as_ref().unwrap().try_send(()) {
            Ok(()) | Err(TrySendError::Full(())) => Ok(()),
            Err(TrySendError::Disconnected(())) => Err(tr(NO_WORKER).into()),
        }
    }

    pub(crate) fn clear(&mut self) -> Result<(), String> {
        self.blocked = false;
        self.save(&[])
    }

    pub(crate) fn failure(&self) -> Option<String> {
        self.errors.try_iter().last()
    }
}

impl Drop for Store {
    fn drop(&mut self) {
        // Closing the channel drains any last snapshot before normal application exit.
        drop(self.updates.take());
        if let Some(worker) = self.worker.take() {
            let _ = worker.join();
        }
    }
}

fn load(path: &Path) -> Result<Vec<Entry>, ()> {
    let file = match File::open(path) {
        Ok(file) => file,
        Err(e) if e.kind() == io::ErrorKind::NotFound => return Ok(Vec::new()),
        Err(_) => return Err(()),
    };
    let mut bytes = Vec::new();
    file.take(MAX_ARCHIVE as u64 + 1)
        .read_to_end(&mut bytes)
        .map_err(|_| ())?;
    let payload = protect(&bytes, false)?;
    let (mut entries, extra): (Vec<Entry>, _) =
        postcard::take_from_bytes(&payload).map_err(|_| ())?;
    if entries.len() > MAX_ENTRIES || entries.iter().map(Entry::cost).sum::<usize>() > MAX_BYTES {
        return Err(());
    }
    // 旧版只有 Vec<Entry>。时间表追加在同一个加密载荷末尾，不更改条目原有编码。
    if !extra.is_empty() {
        let times = extra.strip_prefix(TIMESTAMPS).ok_or(())?;
        if times.len() != entries.len() * 8 {
            return Err(());
        }
        for (entry, value) in entries.iter_mut().zip(times.as_chunks::<8>().0) {
            let seconds = u64::from_le_bytes(*value);
            entry.copied_at = (seconds != 0).then_some(seconds);
        }
    }
    let mut ids = HashSet::new();
    let mut pins = 0;
    for (index, entry) in entries.iter_mut().enumerate() {
        if !entry.rebuild() || !ids.insert(entry.id) {
            return Err(());
        }
        if entry.pinned {
            if index != pins || pins == MAX_PINS {
                return Err(());
            }
            pins += 1;
        }
    }
    Ok(entries)
}

fn save(path: &Path, entries: &[Entry]) -> Result<(), ()> {
    if entries.is_empty() {
        return match fs::remove_file(path) {
            Ok(()) => Ok(()),
            Err(e) if e.kind() == io::ErrorKind::NotFound => Ok(()),
            Err(_) => Err(()),
        };
    }
    let mut payload = postcard::to_allocvec(entries).map_err(|_| ())?;
    payload.extend_from_slice(TIMESTAMPS);
    for entry in entries {
        payload.extend_from_slice(&entry.copied_at.unwrap_or(0).to_le_bytes());
    }
    let encrypted = protect(&payload, true)?;
    fs::create_dir_all(path.parent().ok_or(())?).map_err(|_| ())?;
    let nonce = SystemTime::now()
        .duration_since(UNIX_EPOCH)
        .map_err(|_| ())?
        .as_nanos();
    let tmp = path.with_extension(format!("{}.{nonce}.tmp", std::process::id()));
    let mut file = OpenOptions::new()
        .create_new(true)
        .write(true)
        .open(&tmp)
        .map_err(|_| ())?;
    let written = file.write_all(&encrypted).and_then(|_| file.sync_all());
    drop(file);
    if written.and_then(|_| fs::rename(&tmp, path)).is_err() {
        let _ = fs::remove_file(&tmp);
        return Err(());
    }
    Ok(())
}

fn protect(input: &[u8], encrypt: bool) -> Result<Vec<u8>, ()> {
    if input.is_empty() || input.len() > MAX_ARCHIVE {
        return Err(());
    }
    let data = CRYPT_INTEGER_BLOB {
        cbData: input.len() as u32,
        pbData: input.as_ptr().cast_mut(),
    };
    let mut output = CRYPT_INTEGER_BLOB {
        cbData: 0,
        pbData: null_mut(),
    };
    // SAFETY: DPAPI only reads the input. It allocates the result with LocalAlloc.
    // The default protection scope is the current user. UI prompts are forbidden.
    unsafe {
        let ok = if encrypt {
            CryptProtectData(
                &data,
                null(),
                null(),
                null(),
                null(),
                CRYPTPROTECT_UI_FORBIDDEN,
                &mut output,
            )
        } else {
            CryptUnprotectData(
                &data,
                null_mut(),
                null(),
                null(),
                null(),
                CRYPTPROTECT_UI_FORBIDDEN,
                &mut output,
            )
        };
        if ok == 0 || output.pbData.is_null() {
            return Err(());
        }
        let len = output.cbData as usize;
        let result =
            (len <= MAX_ARCHIVE).then(|| std::slice::from_raw_parts(output.pbData, len).to_vec());
        LocalFree(output.pbData.cast());
        result.ok_or(())
    }
}

#[test]
fn legacy_encrypted_entries_load_without_fabricating_times() {
    use crate::{content::Content, tests::Sandbox};
    let dir = Sandbox::new();
    let path = dir.0.join(FILE_NAME);
    // v1 按 ID、固定状态、内容依次序列化，不包含标题或时间。
    let legacy = vec![
        (7_u64, true, Content::Text("保留收藏".into())),
        (3_u64, false, Content::Text("旧记录".into())),
    ];
    let original = postcard::to_allocvec(&legacy).unwrap();
    fs::write(&path, protect(&original, true).unwrap()).unwrap();
    let mut entries = load(&path).unwrap();
    assert_eq!(entries.len(), 2);
    assert!(entries[0].pinned && entries[0].copied_at.is_none());
    entries[0].copied_at = Some(1000);
    save(&path, &entries).unwrap();
    let decrypted = protect(&fs::read(&path).unwrap(), false).unwrap();
    assert!(decrypted.starts_with(&original));
    let loaded = load(&path).unwrap();
    assert_eq!((loaded[0].id, loaded[0].copied_at), (7, Some(1000)));
    assert_eq!(loaded[1].copied_at, None);
    assert_eq!(loaded[1].full_text(), Some("旧记录"));
    let damaged = &decrypted[..decrypted.len() - 1];
    fs::write(&path, protect(damaged, true).unwrap()).unwrap();
    assert!(load(&path).is_err());
}
