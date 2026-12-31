use super::*;
use std::fs;

#[test]
fn unknown_managed_layouts_cannot_fall_back_to_direct_overwrite() {
    let root = tempfile::tempdir().unwrap();
    let tool = Tool::YtDlp;
    for dir in [
        "WinGet/Packages/unknown",
        "WindowsApps",
        "Scoop/shims",
        "Scripts",
        "Cellar/yt-dlp/1.0/bin",
        "pipx/bin",
        "Other.app/Contents/MacOS",
    ] {
        let file = root.path().join(dir).join(tool.filename());
        fs::create_dir_all(file.parent().unwrap()).unwrap();
        fs::write(&file, b"fixture").unwrap();
        assert_eq!(route(tool, &file), Routing::Blocked, "{dir}");
    }
    let file = root.path().join("bin").join(tool.filename());
    fs::create_dir_all(file.parent().unwrap()).unwrap();
    fs::write(&file, b"#!/usr/bin/python3\n").unwrap();
    assert_eq!(route(tool, &file), Routing::Blocked);
    fs::write(&file, b"fixture").unwrap();
    fs::write(root.path().join("pyvenv.cfg"), b"fixture").unwrap();
    assert_eq!(route(tool, &file), Routing::Blocked);
}

#[test]
fn commands_target_only_the_known_package_without_accepting_agreements() {
    let exe = Path::new("/fixture/manager");
    let args = |cmd: Command| {
        cmd.get_args()
            .map(|v| v.to_string_lossy())
            .collect::<Vec<_>>()
            .join(" ")
    };
    #[cfg(windows)]
    {
        assert_eq!(
            args(winget::command(Tool::Ffmpeg, exe)),
            "upgrade --id Gyan.FFmpeg --exact --source winget --scope user --silent --disable-interactivity"
        );
        assert_eq!(
            args(pip::command(exe)),
            "-I -m pip --isolated --disable-pip-version-check --no-input install --upgrade --only-binary=:all: --no-deps yt-dlp"
        );
    }
    #[cfg(unix)]
    assert_eq!(
        args(brew::command(Tool::YtDlp, exe)),
        "upgrade --formula --no-ask homebrew/core/yt-dlp"
    );
}

#[test]
#[ignore = "只读识别本机可选工具的包管理器，不启动程序、不更新、不显示个人路径"]
fn detect_installed_package_routes() {
    for tool in Tool::ALL {
        let Some(path) = installed::find_on_path(tool.name()) else {
            println!("{}: unavailable", tool.name());
            continue;
        };
        let label = match route(tool, &path) {
            Routing::Managed(package) => {
                assert_eq!(package.target().as_ref(), Some(&path));
                assert!(Path::new(package.command().get_program()).is_absolute());
                package.name()
            }
            Routing::Direct => "direct",
            Routing::Blocked => "blocked",
        };
        println!("{}: {label}", tool.name());
    }
}
