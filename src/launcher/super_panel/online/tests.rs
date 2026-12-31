use super::*;
use serde_json::json;

const URL: &str = "https://example.org/watch?v=1";

fn sample() -> serde_json::Value {
    json!({"title":"测试 1", "duration":21.6, "availability":"public",
        "formats":[
            {"format_id":"18","ext":"mp4","protocol":"https","height":360,"vcodec":"h264","acodec":"aac","filesize":1048576},
            {"format_id":"137","ext":"mp4","protocol":"https","height":1080,"vcodec":"h264","acodec":"none"},
            {"format_id":"140","ext":"m4a","protocol":"https","vcodec":"none","acodec":"aac"}
        ]
    })
}

fn decode(data: serde_json::Value, ffmpeg: bool) -> Result<Info, String> {
    formats::decode(
        &serde_json::to_vec(&data).unwrap(),
        &Url::parse(URL).unwrap(),
        ffmpeg,
    )
}

#[test]
fn matches_public_links_offline_and_rejects_credentials_devices_and_local_addresses() {
    for value in [
        URL,
        "  https://例子.中国/视频  ",
        "HTTP://www.example.org/@demo",
    ] {
        assert!(accepts(value), "{value}");
    }
    for value in [
        "https://alice@example.com/x",
        "http://@example.org/",
        "file:///home/movie.mp4",
        "http://localhost:8080/",
        "https://a.localhost./",
        "http://router.local",
        "http://intranet",
        "http://127.1",
        "http://2130706433",
        "http://192.168.1.2",
        "http://169.254.169.254/",
        "http://100.64.0.1",
        "https://[::1]/",
        "http://[::ffff:127.0.0.1]",
        "http://[fe80::1]/",
        "https://example.com/a\nhttps://example.com/b",
        "http:///example.org/",
        r"https://example.org\@another",
        "--exec something",
    ] {
        assert!(!accepts(value), "{value}");
    }
}

#[test]
fn lists_combined_formats_and_exact_audio_pairs_only_with_ffmpeg() {
    let direct = decode(sample(), false).unwrap();
    assert_eq!(direct.title, "测试 1");
    assert_eq!(direct.duration, Some(22));
    assert_eq!(direct.formats.len(), 1);
    assert_eq!(direct.formats[0].label, "MP4 · 360p · 1.0 MiB");
    assert_eq!(direct.formats[0].id, "best[format_id='18']");
    let all = decode(sample(), true).unwrap();
    assert_eq!(all.formats.len(), 2);
    assert_eq!(
        all.formats[0].id,
        "bestvideo[format_id='137']+bestaudio[format_id='140']"
    );
    assert_eq!(all.formats[0].ext, "mp4");
    assert!(all.formats[0].merge);
    let mut split = sample();
    split["formats"].as_array_mut().unwrap().remove(0);
    assert!(decode(split, false).is_err());
}

#[test]
fn refuses_live_restricted_and_unusable_formats() {
    for (key, value) in [
        ("is_live", json!(true)),
        ("entries", json!([])),
        ("has_drm", json!(true)),
        ("_type", json!("playlist")),
        ("availability", json!("subscriber_only")),
    ] {
        let mut data = sample();
        data[key] = value;
        assert!(decode(data, true).is_err());
    }
    for (key, value) in [
        ("format_id", json!("18']+best")),
        ("url", json!("http://127.0.0.1/secret")),
        ("has_drm", json!(true)),
        ("protocol", json!("file")),
        ("ext", json!("exe")),
    ] {
        let mut data = sample();
        data["formats"][0][key] = value;
        assert!(decode(data, false).is_err());
    }
}

#[test]
fn cancellation_and_stale_format_do_not_start_any_program() {
    let f = decode(sample(), false).unwrap().formats.remove(0);
    let stop = AtomicBool::new(true);
    assert!(inspect(URL, &stop).is_err());
    assert!(download(URL, &f, &stop).is_err());
    assert!(download("https://example.org/other", &f, &AtomicBool::new(false)).is_err());
}

#[test]
fn saves_only_a_complete_video_and_never_replaces_a_name() {
    let mut f = decode(sample(), false).unwrap().formats.remove(0);
    f.title = r#"../../bad\name?*.exe"#.into();
    let tmp = tempfile::tempdir().unwrap();
    let stage = tempfile::tempdir_in(tmp.path()).unwrap();
    let output = stage.path().join("video.mp4");
    let cancel = AtomicBool::new(false);
    let finish = || publish(stage.path(), tmp.path(), &f, &cancel);
    fs::write(&output, []).unwrap();
    assert!(finish().is_err());
    for bytes in [b"one", b"two"] {
        fs::write(&output, bytes).unwrap();
        finish().unwrap();
    }
    let mut paths = fs::read_dir(tmp.path())
        .unwrap()
        .map(|p| p.unwrap().path())
        .filter(|p| p.is_file())
        .collect::<Vec<_>>();
    assert_eq!(paths.len(), 2);
    assert!(paths.iter().all(|p| p.extension().unwrap() == "mp4"));
    paths.sort();
    assert_ne!(fs::read(&paths[0]).unwrap(), fs::read(&paths[1]).unwrap());
}
