use super::*;
use std::process::{Command, Stdio};

#[test]
fn suggest_targets_only_for_compatible_selections() {
    let movie = PathBuf::from("clip.MoV");
    let song = PathBuf::from("audio.mp3");
    assert!(formats(&[]).is_empty());
    assert!(formats(&[movie.clone(), "text.md".into()]).is_empty());
    let video = formats(std::slice::from_ref(&movie));
    assert!(video.contains(&Format::Mp4));
    assert!(video.contains(&Format::WebM));
    assert!(!video.contains(&Format::Mov));
    assert!(video.contains(&Format::M4a));
    assert!(!formats(std::slice::from_ref(&song)).contains(&Format::Mp3));
    let mixed = formats(&[song, movie]);
    assert_eq!(mixed.len(), 4);
    assert!(mixed.iter().all(|f| !f.is_video()));
}

#[test]
fn never_overwrites_and_preserves_dotted_names() {
    let root = tempfile::tempdir().unwrap();
    let source = root.path().join("源.一.mkv");
    let existing = source.with_extension("wav");
    fs::write(&existing, b"original").unwrap();
    let temp = tempfile::NamedTempFile::new_in(root.path())
        .unwrap()
        .into_temp_path();
    fs::write(&temp, b"new").unwrap();
    let name = save(temp, &source, "wav", &AtomicBool::new(false)).unwrap();
    assert_eq!(name, "源.一 (2).wav");
    assert_eq!(fs::read(existing).unwrap(), b"original");
    assert_eq!(fs::read(root.path().join(name)).unwrap(), b"new");
}

#[test]
fn cancellation_leaves_no_partial_files() {
    let root = tempfile::tempdir().unwrap();
    let source = root.path().join("test.mp4");
    let temp = tempfile::NamedTempFile::new_in(root.path())
        .unwrap()
        .into_temp_path();
    let stopped = AtomicBool::new(true);
    assert!(save(temp, &source, "wav", &stopped).is_err());
    assert!(convert(&[source], Format::Wav, &stopped).is_err());
    assert!(fs::read_dir(root.path()).unwrap().next().is_none());
}

fn ffmpeg_command(bin: &Path) -> Command {
    let mut cmd = Command::new(bin);
    #[cfg(windows)]
    {
        use std::os::windows::process::CommandExt;
        cmd.creation_flags(0x08000000);
    }
    cmd.stdin(Stdio::null()).env_remove("FFREPORT").args([
        "-nostdin",
        "-loglevel",
        "error",
        "-xerror",
        "-n",
    ]);
    cmd
}

// 仅显式运行。由本地 FFmpeg 生成短测试图和静音，既不读取真实选区也不联网。
#[test]
#[ignore = "requires local FFmpeg with video encoders"]
fn local_transcodes_and_batch_failures() {
    let root = tempfile::tempdir().unwrap();
    let source = root.path().join("测试 clip.mkv");
    let bin = find_tool("ffmpeg").unwrap();
    let status = ffmpeg_command(&bin)
        .args(["-f", "lavfi", "-i", "testsrc2=size=64x64:rate=10"])
        .args(["-f", "lavfi", "-i", "anullsrc=r=44100:cl=stereo"])
        .args(["-t", "0.3", "-c:v", "ffv1", "-c:a", "pcm_s16le"])
        .arg(&source)
        .status()
        .unwrap();
    assert!(status.success());
    let cancel = AtomicBool::new(false);
    let files = std::slice::from_ref(&source);
    for target in formats(files) {
        let output = source.with_extension(target.label().to_ascii_lowercase());
        convert(files, target, &cancel).unwrap_or_else(|e| panic!("{target:?} {e}"));
        assert!(output.metadata().unwrap().len() > 0);
        // 重新解码并强制要求预期轨道，区分创建空壳文件和实质转换成功。
        let mut decode = ffmpeg_command(&bin);
        decode.arg("-i").arg(&output).args(["-map", "0:a:0"]);
        if target.is_video() {
            decode.args(["-map", "0:V:0"]);
        }
        assert!(decode.args(["-f", "null", "-"]).status().unwrap().success());
    }
    let fake = root.path().join("playlist.mp4");
    fs::write(&fake, "ffconcat version 1.0\nfile '测试 clip.mkv'\n").unwrap();
    let mixed = [source.with_extension("wav"), fake];
    assert!(convert(&mixed, Format::Mp3, &cancel).is_err());
    assert!(root.path().join("测试 clip (2).mp3").is_file());
    assert!(!root.path().join("playlist.mp3").exists());
    assert_eq!(fs::read_dir(root.path()).unwrap().count(), 10);
}
