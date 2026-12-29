use super::*;
use crate::plugins::{Output, catalog::discover_in};
use rtools_plugins::View;
use std::{fs, path::Path};

fn panel() -> Panel {
    let mut panel = Panel::with_plugins(vec![]);
    panel.sample_file_plugin();
    panel.file_menu.clear();
    let _ = panel.open(Some("plugin:photo-info"));
    panel
}

#[test]
fn only_joined_plugins_see_matching_extensions_and_launch_without_reading() {
    let mut panel = panel();
    let files = vec![PathBuf::from("missing.PnG"), PathBuf::from("missing.jpg")];
    assert!(panel.file_entries(&files).is_empty());
    let _ = panel.update(Msg::Access(Access::ToggleMenu));
    assert_eq!(panel.file_menu, ["plugin:photo-info"]);
    assert!(panel.text_entries().is_empty());
    assert!(
        panel
            .file_entries(&["x.jpg".into(), "x.txt".into()])
            .is_empty()
    );
    let item = panel.file_entries(&files).pop().unwrap();
    let _ = panel.update(Msg::Input("旧命令".into()));
    panel.attach_files(&item, files.clone());
    assert!(panel.runner.input.is_empty());
    assert_eq!(panel.runner.grant.files, files);
    assert!(!panel.runner.busy);
    let _ = panel.view();
    let _ = panel.update(Msg::Run(None));
    let rev = panel.runner.revision;
    assert!(panel.runner.grant.confirming && !panel.runner.busy);
    let _ = panel.view();
    let _ = panel.update(Msg::Run(None));
    assert!(!panel.runner.busy);
    let _ = panel.update(Msg::Access(Access::Cancel));
    let _ = panel.update(Msg::Run(None));
    let _ = panel.update(Msg::Access(Access::Approve(rev)));
    assert!(!panel.runner.busy);
    let _ = panel.update(Msg::Access(Access::Approve(panel.runner.revision)));
    assert!(panel.runner.busy);
    let _ = panel.open(None);
    assert!(panel.runner.grant.files.is_empty());
    assert!(!panel.runner.busy);
}

#[test]
fn pinning_is_an_optional_request_and_stale_results_are_ignored() {
    let mut panel = panel();
    let output = Output::new(View {
        pin_requested: true,
        ..Default::default()
    })
    .unwrap();
    let rev = panel.runner.revision;
    let _ = panel.update(Msg::Rendered(rev, Ok(output.clone())));
    assert!(panel.pin_requested());
    let _ = panel.update(Panel::dismiss_pin());
    assert!(!panel.pin_requested());
    let _ = panel.open(None);
    let _ = panel.update(Msg::Rendered(rev, Ok(output)));
    assert!(!panel.pin_requested());
}

#[test]
fn installed_local_samples_offer_their_declared_controls_without_running() {
    let path = Path::new(env!("CARGO_MANIFEST_DIR")).join("crates/plugins/examples/local-tools");
    let mut panel = Panel::with_plugins(discover_in(&path, &path.join("absent")));
    let entries = panel.entries();
    assert_eq!(entries.len(), 7);
    assert!(panel.commands().contains_key("plugin:image-viewer"));
    for item in entries {
        let _ = panel.open(Some(&item.target));
        let _ = panel.view();
        let _ = panel.update(Msg::Run(None));
        assert!(panel.runner.grant.confirming);
        assert!(!panel.runner.busy);
        let _ = panel.view();
    }
}

#[test]
#[ignore = "需要本机 Node.js，在独立进程内切换宿主语言"]
fn native_receives_the_selected_language_on_every_run() {
    const CHILD: &str = "RTOOLS_TEST_PLUGIN_LANGUAGE_CHILD";
    if std::env::var_os(CHILD).is_none() {
        // 切换的是整个进程的界面语言，避免影响并发运行的其他界面测试。
        let status = std::process::Command::new(std::env::current_exe().unwrap())
            .args([
                "--ignored",
                "native_receives_the_selected_language_on_every_run",
            ])
            .env(CHILD, "1")
            .status()
            .unwrap();
        assert!(status.success());
        return;
    }
    let tmp = tempfile::tempdir().unwrap();
    #[cfg(windows)]
    let root = tmp.path().to_owned();
    #[cfg(not(windows))]
    let root = tmp.path().canonicalize().unwrap();
    let dir = root.join("example");
    fs::create_dir(&dir).unwrap();
    fs::write(
        dir.join("plugin.json"),
        r#"{"id":"locale","name":"Locale","type":"node","entry":"index.mjs","permissions":["native"]}"#,
    )
    .unwrap();
    fs::write(
        dir.join("index.mjs"),
        r#"import { readFileSync } from "node:fs";
        const {language} = JSON.parse(readFileSync(0, "utf8"));
        process.stdout.write(language + "/" + process.env.RTOOLS_LANGUAGE);"#,
    )
    .unwrap();
    let plugin = discover_in(&root, &root.join("missing")).pop().unwrap();
    for tag in [
        "zh-CN", "zh-TW", "en", "ja", "ko", "fr", "de", "es", "system",
    ] {
        rtools_i18n::select(tag);
        let language = rtools_i18n::language();
        if tag != "system" {
            assert_eq!(language, tag);
        }
        assert_ne!(language, "system");
        let grant = Grant {
            confirming: true,
            ..Default::default()
        };
        let output = plugin.execute_with("", None, grant).unwrap();
        let expected = format!("{language}/{language}");
        assert_eq!(output.view.copy.as_deref(), Some(expected.as_str()));
    }
}

#[test]
fn cancelled_download_creates_no_directories_and_cannot_be_replayed() {
    let tmp = tempfile::tempdir().unwrap();
    let dir = tmp.path().join("video");
    fs::create_dir(&dir).unwrap();
    let manifest = serde_json::json!({
        "id":"video", "name":"视频处理", "type":"node", "entry":"index.js",
        "permissions":["native", "files.read", "files.path"], "fileTypes":["mp4"],
        "tools":[{"name":"ffmpeg", "url":"https://example.invalid/tool", "sha256":"a".repeat(64)}]
    });
    fs::write(dir.join("plugin.json"), manifest.to_string()).unwrap();
    fs::write(dir.join("index.js"), "throw 'do not run'").unwrap();
    let mut panel = Panel::with_plugins(discover_in(tmp.path(), &tmp.path().join("absent")));
    let _ = panel.open(Some("plugin:video"));
    let _ = panel.view();
    let _ = panel.update(Msg::Access(Access::Install(0)));
    assert!(panel.runner.grant.confirming && !panel.runner.busy);
    assert_eq!(panel.runner.grant.install, Some(0));
    let _ = panel.view();
    let rev = panel.runner.revision;
    let _ = panel.update(Msg::Run(None));
    assert!(!panel.runner.busy);
    let _ = panel.update(Msg::Access(Access::Cancel));
    let _ = panel.update(Msg::Access(Access::Install(0)));
    let _ = panel.update(Msg::Access(Access::Approve(rev)));
    assert!(panel.runner.grant.confirming && !panel.runner.busy);
    let _ = panel.update(Msg::Access(Access::Cancel));
    assert!(panel.runner.grant.install.is_none());
    assert!(!dir.join(".rtools").exists());
}

#[test]
fn ambiguous_ids_never_route_to_a_different_copy() {
    let tmp = tempfile::tempdir().unwrap();
    for name in ["first", "second"] {
        let dir = tmp.path().join(name);
        fs::create_dir(&dir).unwrap();
        fs::write(
            dir.join("plugin.json"),
            r#"{"id":"same","name":"测试","entry":"index.js"}"#,
        )
        .unwrap();
        fs::write(dir.join("index.js"), "throw 'do not run'").unwrap();
    }
    let mut panel = Panel::with_plugins(discover_in(tmp.path(), &tmp.path().join("absent")));
    assert!(panel.entries().is_empty());
    let _ = panel.open(Some("plugin:same"));
    assert!(panel.active_item().is_none());
}

fn prepare_ffmpeg(root: &Path, sample: &str) -> rtools_plugins::tools::Paths {
    let dir = root.join("demo");
    let sample = Path::new(env!("CARGO_MANIFEST_DIR"))
        .join("crates/plugins/examples/local-tools")
        .join(sample);
    fs::create_dir(&dir).unwrap();
    for name in ["plugin.json", "index.mjs"] {
        fs::copy(sample.join(name), dir.join(name)).unwrap();
    }
    let paths = rtools_plugins::tools::prepare(&dir).unwrap();
    let tool = format!("ffmpeg{}", std::env::consts::EXE_SUFFIX);
    fs::copy(
        std::env::var_os("RTOOLS_TEST_FFMPEG").unwrap(),
        paths.tools.join(tool),
    )
    .unwrap();
    paths
}

#[test]
#[ignore = "需要显式提供已安装的 FFmpeg 和本机 Node.js"]
fn local_ffmpeg_converts_a_synthetic_image_in_private_storage() {
    let tmp = tempfile::tempdir().unwrap();
    #[cfg(windows)]
    let root = tmp.path().to_owned();
    #[cfg(not(windows))]
    let root = tmp.path().canonicalize().unwrap();
    let paths = prepare_ffmpeg(&root, "ffmpeg-thumbnail");
    let source = root.join("test.png");
    image::RgbImage::from_pixel(640, 320, image::Rgb([22, 130, 212]))
        .save(&source)
        .unwrap();
    let plugin = discover_in(&root, &root.join("missing")).pop().unwrap();
    let mut grant = Grant {
        files: vec![source],
        ..Default::default()
    };
    assert!(plugin.execute_with("", None, grant.clone()).is_err());
    grant.confirming = true;
    let output = plugin.execute_with("", None, grant).unwrap();
    assert!(
        output
            .view
            .copy
            .as_deref()
            .unwrap()
            .contains(".rtools/data/thumbnail-")
    );
    let result = fs::read_dir(paths.data)
        .unwrap()
        .next()
        .unwrap()
        .unwrap()
        .path();
    assert_eq!(image::image_dimensions(result).unwrap(), (320, 160));
}

#[test]
#[ignore = "需要显式提供已安装的 FFmpeg 和本机 Node.js"]
fn local_ffmpeg_converts_video_using_source_path_and_cache() {
    let tmp = tempfile::tempdir().unwrap();
    #[cfg(windows)]
    let root = tmp.path().to_owned();
    #[cfg(not(windows))]
    let root = tmp.path().canonicalize().unwrap();
    let paths = prepare_ffmpeg(&root, "ffmpeg-remux");
    let source = root.join("示例 (1) & 2.mp4");
    let ffmpeg = std::env::var_os("RTOOLS_TEST_FFMPEG").unwrap();
    let status = std::process::Command::new(&ffmpeg)
        .args(["-nostdin", "-v", "error", "-f", "lavfi", "-i"])
        .args(["color=c=blue:s=160x90:d=0.4", "-c:v", "mpeg4", "-n"])
        .arg(&source)
        .status()
        .unwrap();
    assert!(status.success());
    let original = fs::read(&source).unwrap();
    let plugin = discover_in(&root, &root.join("missing")).pop().unwrap();
    let grant = Grant {
        files: vec![source.clone()],
        confirming: true,
        ..Default::default()
    };
    let output = plugin.execute_with("", None, grant).unwrap();
    let message = output.view.copy.as_deref().unwrap();
    assert!(message.contains(".rtools/data/video-"), "{message}");
    assert_eq!(fs::read(source).unwrap(), original);
    assert_eq!(fs::read_dir(paths.cache).unwrap().count(), 0);
    let dir = fs::read_dir(paths.data).unwrap().next().unwrap().unwrap();
    let status = std::process::Command::new(ffmpeg)
        .args(["-nostdin", "-v", "error", "-xerror", "-i"])
        .arg(dir.path().join("video.mkv"))
        .args(["-f", "null", "-"])
        .status()
        .unwrap();
    assert!(status.success());
}
