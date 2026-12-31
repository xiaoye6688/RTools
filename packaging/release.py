"""在上传前检查统一版本和四种设备的发行文件。仅依赖 Python 3.11+ 标准库。"""

import argparse
import hashlib
import os
from pathlib import Path
import re
import tomllib


def check_version(version, tag):
    if not re.fullmatch(r"[0-9]+\.[0-9]+\.[0-9]+", version):
        raise ValueError(f"根 Cargo.toml 需要 x.y.z 版本号，实际为 {version}")
    if tag is not None and tag != f"rust-v{version}":
        raise ValueError(f"Tag {tag} 与根清单不符，应为 rust-v{version}")


# 文件清单同时用于完整性检查和 Release 下载表，避免两个地方分别维护。
DEVICES = {
    "Windows · Intel / AMD 64 位": ("windows-x64", ("-setup.exe", ".zip")),
    "Windows · ARM64": ("windows-arm64", ("-setup.exe", ".zip")),
    "macOS · Apple 芯片": ("macos-arm64", (".dmg",)),
    "macOS · Intel": ("macos-x64", (".dmg",)),
}
LABELS = {"-setup.exe": "安装包", ".zip": "免安装 ZIP", ".dmg": "DMG"}


def prepare_assets(directory, version, url):
    rows = ["| 设备 | 下载 |", "| --- | --- |"]
    checksums = []
    expected = set()
    for device, (platform, suffixes) in DEVICES.items():
        links = []
        for suffix in suffixes:
            name = f"RTools-{version}-{platform}{suffix}"
            package = directory / name
            checksum = directory / (name + ".sha256")
            expected.update([package, checksum])
            for path in (package, checksum):
                if path.is_symlink() or not path.is_file() or not path.stat().st_size:
                    raise ValueError(f"缺少有效文件 {path.name}")
            with package.open("rb") as stream:
                digest = hashlib.file_digest(stream, "sha256").hexdigest()
            line = f"{digest}  {name}"
            # read_text 将 Windows 的 CRLF 与 macOS 的 LF 统一。
            if checksum.read_text(encoding="ascii").splitlines() != [line]:
                raise ValueError(f"{name} 的 SHA-256 或文件名不匹配")
            checksums.append(line)
            links.append(f"[{LABELS[suffix]}]({url}/{name})")
        rows.append(f"| {device} | {' · '.join(links)} |")

    extra = set(directory.iterdir()) - expected
    if extra:
        raise ValueError(f"包含非预期文件 {sorted(p.name for p in extra)}")
    (directory / "SHA256SUMS").write_text("\n".join(checksums) + "\n", encoding="ascii")
    rows.extend([
        "",
        f"[下载 SHA-256 校验清单]({url}/SHA256SUMS)",
        "",
        "打开应用进入工作台，可以管理插件和设置。按 Option + 空格（Mac）或 Alt + 空格（Windows）唤起快捷搜索。",
        "",
        "RTools 插件市场支持 JS 和 WASM 插件，可按需开启插件自动更新。「我的插件」支持导入部分 uTools 文本插件。请仅安装可信插件。",
        "更新桌面应用前请先右键点击菜单栏或托盘图标，选择「退出 RTools」。",
        "",
        "以上安装包未做发布者签名。"
        "macOS 需要 12.0 或更高版本，应用未经 Apple 公证。",
    ])
    return "\n".join(rows)


def main():
    parser = argparse.ArgumentParser(description=__doc__)
    parser.add_argument("--tag")
    parser.add_argument("--assets", type=Path, help="合并后的四个构建产物目录")
    args = parser.parse_args()
    manifest = Path(__file__).resolve().parents[1] / "Cargo.toml"
    with manifest.open("rb") as stream:
        version = tomllib.load(stream)["package"]["version"]
    check_version(version, args.tag)
    if args.assets is None:
        print(version)
        return
    if not args.tag:
        parser.error("汇总发行文件时必须提供 --tag")
    repo = os.environ["GITHUB_REPOSITORY"]
    url = f"https://github.com/{repo}/releases/download/{args.tag}"
    print(prepare_assets(args.assets, version, url))


if __name__ == "__main__":
    main()
