//! 文件内容校验。MD5 和 SHA-1 仅供兼容既有校验清单。
use md5::Md5;
use rtools_i18n::tr;
use sha1::Sha1;
use sha2::{Digest, Sha256};
use std::{
    fs::File,
    io::{self, Read, Seek},
    sync::atomic::{AtomicBool, Ordering},
};

const CHUNK: usize = 64 * 1024;

/// 同一次读取所得的字节数及小写十六进制摘要。
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct FileHashes {
    pub bytes: u64,
    pub md5: String,
    pub sha1: String,
    pub sha256: String,
}

/// 在工作线程从头读取已授权的普通文件，计算后关闭句柄。
/// 文件不可读、长度或修改时间发生变化时失败。每块之间检查取消，返回 Interrupted。
pub fn file_hashes(mut file: File, cancel: &AtomicBool) -> io::Result<FileHashes> {
    check_cancelled(cancel)?;
    let before = file.metadata()?;
    if !before.is_file() {
        return Err(io::Error::new(
            io::ErrorKind::InvalidInput,
            tr("请选择普通文件，不能是目录或链接。"),
        ));
    }
    file.rewind()?;
    let hashes = read_hashes(&mut file, before.len(), cancel)?;
    let after = file.metadata()?;
    if before.len() != after.len() || before.modified()? != after.modified()? {
        return Err(changed());
    }
    Ok(hashes)
}

fn changed() -> io::Error {
    io::Error::new(
        io::ErrorKind::InvalidData,
        tr("读取期间文件发生变化，请重新选择"),
    )
}

fn check_cancelled(cancel: &AtomicBool) -> io::Result<()> {
    if cancel.load(Ordering::Relaxed) {
        return Err(io::Error::new(io::ErrorKind::Interrupted, tr("已取消")));
    }
    Ok(())
}

fn read_hashes(mut input: impl Read, expected: u64, cancel: &AtomicBool) -> io::Result<FileHashes> {
    let mut md5 = Md5::new();
    let mut sha1 = Sha1::new();
    let mut sha256 = Sha256::new();
    let mut buffer = vec![0; CHUNK];
    let mut bytes = 0;
    loop {
        check_cancelled(cancel)?;
        let n = match input.read(&mut buffer) {
            Ok(0) => break,
            Ok(n) => n,
            Err(error) if error.kind() == io::ErrorKind::Interrupted => continue,
            Err(error) => return Err(error),
        };
        bytes += n as u64;
        if bytes > expected {
            return Err(changed());
        }
        md5.update(&buffer[..n]);
        sha1.update(&buffer[..n]);
        sha256.update(&buffer[..n]);
    }
    if bytes != expected {
        return Err(changed());
    }
    Ok(FileHashes {
        bytes,
        md5: format!("{:x}", md5.finalize()),
        sha1: format!("{:x}", sha1.finalize()),
        sha256: format!("{:x}", sha256.finalize()),
    })
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn hashes_the_entire_file_even_when_the_cursor_has_moved() {
        let path = std::path::Path::new(env!("CARGO_MANIFEST_DIR")).join("Cargo.toml");
        let mut file = File::open(path).unwrap();
        file.read_exact(&mut [0; 4]).unwrap();
        let actual = file_hashes(file, &AtomicBool::new(false)).unwrap();
        let data = include_bytes!("../Cargo.toml");
        assert_eq!(actual.bytes, data.len() as u64);
        assert_eq!(actual.sha256, format!("{:x}", Sha256::digest(data)));
    }

    #[test]
    fn empty_binary_and_partial_final_chunks_match_one_shot_checksums() {
        for len in [0, 1, CHUNK, CHUNK * 2 + 5] {
            let data = (0..len).map(|i| i as u8).collect::<Vec<_>>();
            let hashes = read_hashes(&data[..], len as u64, &AtomicBool::new(false)).unwrap();
            assert_eq!(hashes.bytes, len as u64);
            assert_eq!(hashes.md5, format!("{:x}", Md5::digest(&data)));
            assert_eq!(hashes.sha1, format!("{:x}", Sha1::digest(&data)));
            assert_eq!(hashes.sha256, format!("{:x}", Sha256::digest(&data)));
        }
    }

    #[test]
    fn rejects_truncation_growth_and_cancellation_between_reads() {
        let cancel = AtomicBool::new(false);
        for expected in [2, 4] {
            let err = read_hashes(&b"abc"[..], expected, &cancel).unwrap_err();
            assert_eq!(err.kind(), io::ErrorKind::InvalidData);
        }
        struct StopAfterFirst<'a>(&'a AtomicBool);
        impl Read for StopAfterFirst<'_> {
            fn read(&mut self, buf: &mut [u8]) -> io::Result<usize> {
                assert!(!self.0.swap(true, Ordering::Relaxed));
                Ok(buf.len())
            }
        }
        let err = read_hashes(StopAfterFirst(&cancel), u64::MAX, &cancel).unwrap_err();
        assert_eq!(err.kind(), io::ErrorKind::Interrupted);
    }
}
