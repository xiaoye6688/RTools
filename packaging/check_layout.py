"""检查手写文件行数和工作区依赖方向。只读取本地 Git 文件清单和 Cargo 元数据。"""

import json
import os
from pathlib import Path
import subprocess
import sys


ROOT = Path(__file__).resolve().parents[1]
MAX_LINES = 450
SUFFIXES = {
    ".rs", ".js", ".mjs", ".cjs", ".ts", ".swift", ".m", ".mm", ".h", ".c", ".cpp",
    ".wat", ".py", ".sh", ".ps1", ".nsi", ".nsh", ".toml", ".yaml", ".yml", ".plist",
    ".json", ".md", ".txt", ".html", ".css", ".mts", ".cts", ".tsv",
}


def source_files(root):
    # 包含本地尚未暂存的新文件。NUL 分隔兼容中文、空格和带换行的文件名。
    names = subprocess.check_output(
        ["git", "ls-files", "-z", "--cached", "--others", "--exclude-standard"], cwd=root
    )
    for name in names.split(b"\0"):
        path = root / os.fsdecode(name)
        if path.suffix.lower() in SUFFIXES and not path.is_symlink() and path.is_file():
            yield path


def line_count(path):
    # 以物理行为准。CRLF 只算一行，末行即使没有换行符也计入。
    with path.open("rb") as source:
        return sum(1 for _ in source)


def check_lengths(paths, root):
    for path in paths:
        count = line_count(path)
        if count > MAX_LINES:
            yield f"{path.relative_to(root)} 有 {count} 行，超过 {MAX_LINES} 行，请按职责拆分。"


def check_dependencies(packages):
    # Cargo 已解析别名、可选依赖和平台条件。Linux 检查也能覆盖 Windows 和 macOS 声明。
    for package in packages:
        if package["name"] == "rtools":
            continue
        for dep in package["dependencies"]:
            name = dep["name"]
            if name in {"rtools", "iced"} or name.startswith("iced_"):
                yield f'{package["name"]} 直接依赖 {name}，请把桌面界面和适配代码放在根包 src/。'


def main():
    paths = sorted(source_files(ROOT))
    if not paths:
        raise SystemExit("没有找到源码，请在 RTools 的 Git 工作区中运行检查。")
    metadata = json.loads(subprocess.check_output(
        ["cargo", "metadata", "--format-version", "1", "--locked", "--offline", "--no-deps"],
        cwd=ROOT,
    ))
    problems = list(check_lengths(paths, ROOT))
    problems.extend(check_dependencies(metadata["packages"]))
    if problems:
        print("\n".join(problems), file=sys.stderr)
        return 1
    print(f"已检查 {len(paths)} 个文件的行数和工作区依赖方向。")
    return 0


if __name__ == "__main__":
    sys.exit(main())
