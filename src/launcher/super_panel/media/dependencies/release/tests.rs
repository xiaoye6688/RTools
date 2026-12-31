use super::*;
use std::io::Cursor;

fn fixture(bytes: &[u8]) -> Release {
    Release {
        version: "9.1".into(),
        size: bytes.len() as u64,
        tool: Tool::Ffmpeg,
        url: String::new(),
        digest: format!("{:x}", Sha256::digest(bytes)),
        entry: None,
    }
}

#[test]
fn restrict_asset_redirects_and_sizes() {
    assert!(http::cdn("https://release-assets.githubusercontent.com/file?sig=x").is_some());
    for url in [
        "http://release-assets.githubusercontent.com/file",
        "https://user@objects.githubusercontent.com/file",
        "https://objects.githubusercontent.com:8000/file",
        "https://objects.githubusercontent.com.invalid/file",
        "https://github.com/other/repo",
    ] {
        assert!(http::cdn(url).is_none());
    }
    assert_eq!(download_size(0, Some(45)).unwrap(), 45);
    assert_eq!(download_size(45, None).unwrap(), 45);
    assert!(download_size(45, Some(44)).is_err());
    assert!(download_size(0, Some(MAX_DOWNLOAD + 1)).is_err());
}

#[test]
fn bad_digest_truncation_and_cancel_do_not_leave_files() {
    let dir = tempfile::tempdir().unwrap();
    let dest = dir.path().join("ffmpeg.exe");
    let progress = Progress::default();
    let data = b"fixture";
    let release = fixture(data);
    for invalid in [b"another".as_slice(), b"short", b"too long"] {
        assert!(save(&release, &dest, invalid, release.size, &progress).is_err());
    }
    progress
        .cancel
        .store(true, std::sync::atomic::Ordering::Release);
    assert!(save(&release, &dest, data.as_slice(), 0, &progress).is_err());
    assert_eq!(dir.path().read_dir().unwrap().count(), 0);
    let progress = Progress::default();
    save(&release, &dest, data.as_slice(), 0, &progress).unwrap();
    std::fs::write(&dest, "keep").unwrap();
    assert!(save(&release, &dest, data.as_slice(), 0, &progress).is_err());
    assert_eq!(std::fs::read(dest).unwrap(), b"keep");
}

#[test]
fn extract_only_verified_exact_path() {
    let dir = tempfile::tempdir().unwrap();
    let dest = dir.path().join("ffmpeg.exe");
    let progress = Progress::default();
    let mut zip = zip::ZipWriter::new(Cursor::new(Vec::new()));
    for (name, data) in [
        ("pkg/bin/ffmpeg.exe", "fixture"),
        ("../ffmpeg.exe", "other"),
        ("ffprobe.exe", "probe"),
    ] {
        zip.start_file(name, zip::write::SimpleFileOptions::default())
            .unwrap();
        zip.write_all(data.as_bytes()).unwrap();
    }
    let bytes = zip.finish().unwrap().into_inner();
    let mut release = fixture(&bytes);
    for entry in ["../ffmpeg.exe", "ffmpeg.exe", "bin/ffmpeg.exe"] {
        release.entry = Some(entry.into());
        assert!(save(&release, &dest, bytes.as_slice(), 0, &progress).is_err());
    }
    release.entry = Some("pkg/bin/ffmpeg.exe".into());
    save(&release, &dest, bytes.as_slice(), 0, &progress).unwrap();
    assert_eq!(std::fs::read(dest).unwrap(), b"fixture");
    assert_eq!(dir.path().read_dir().unwrap().count(), 1);
}
