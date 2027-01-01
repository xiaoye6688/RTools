# RTools 构建和发布

[GitHub Actions 工作流](../.github/workflows/rust-desktop.yml) 使用根目录 `Cargo.toml` 的 `[package].version`。同一版本只需要一个 Tag。以 `0.1.0` 为例，Windows 和 macOS 的全部文件都放入 `rust-v0.1.0` 对应的同一个 GitHub Release。

## 日常构建

工作流先在版本检查任务中运行[结构检查](check_layout.py)，核对手写文件的 450 行上限和功能库的依赖方向。两个平台的 Clippy 同时检查函数的 120 行上限。规则和本地命令见[开发约定](../AGENTS.md)。

推送到 `main` 或向它提交拉取请求时，Actions 通常会并行执行 Windows、macOS 的格式检查、Clippy、工作区测试、精简版主程序测试及四组标准版打包。标准版包含独立主窗口和在线插件市场。进入本次运行的 Artifacts 区域，按系统和架构下载测试包。每组都带有单独的 `.sha256` 文件，保留 14 天。普通推送和拉取请求不会发布版本。

当[变更检查](desktop_changes.py)能确认本次只修改了 `marketplace/plugins/` 下的投稿文件时，保留版本、结构、脚本和投稿校验，跳过桌面测试和打包。混合改动或无法确定变更范围时保留完整构建。Tag 始终按桌面发布规则处理，缺少安装包的纯投稿运行不能作为复用来源。

插件使用[单独的审核工作流](../.github/workflows/marketplace.yml)。完成[投稿预检](../marketplace/README.md)并合入主分支后，仓库所有者还需按[审核指南](../docs/marketplace-review.md)批准对应版本。插件上架不要求发布新版桌面应用。

工作流在安装 Rust 工具链后恢复依赖缓存。测试使用 `target`，打包使用脚本指定的 `target/packed`，按任务、系统和编译目标隔离。仅 `main` 的推送任务成功后写入缓存。首次构建、工具链变更或缓存失效时仍需编译依赖。查看各任务的 `Cache Rust` 步骤可以确认是否命中缓存。

| 构建目标 | Rust 编译目标 | 发行文件后缀 |
| --- | --- | --- |
| Windows x64 | `x86_64-pc-windows-msvc` | `windows-x64-setup.exe`、`windows-x64.zip` |
| Windows ARM64 | `aarch64-pc-windows-msvc` | `windows-arm64-setup.exe`、`windows-arm64.zip` |
| Mac Apple 芯片 | `aarch64-apple-darwin` | `macos-arm64.dmg` |
| Mac Intel | `x86_64-apple-darwin` | `macos-x64.dmg` |

## 发布一个版本

1. 确认要发布的提交包含工作流。升级时只调整根包的三段版本号，运行 `cargo check -p rtools` 更新根 `Cargo.lock`，一并提交。内部库可以保留各自版本。
2. 将提交推送到默认分支 `main`，检查日常构建和测试包。只在日常构建通过的提交上创建 Tag。
3. 在该提交上创建并推送一个新 Tag，例如 `rust-v0.1.0`。以下命令假设当前 HEAD 就是要发布的提交。

```bash
# 核对当前分支、提交和根包版本。只有准备正式发布时才执行后两行。
git status --short --branch
git log -1 --oneline
python3 packaging/release.py --tag rust-v0.1.0
git tag -a rust-v0.1.0 -m "RTools 0.1.0"
git push origin refs/tags/rust-v0.1.0
```

新 Tag 会先查找本仓库 `main` 上由同一工作流通过推送触发、提交 SHA 完全相同的成功运行。两个系统的测试和四个构建任务必须都已成功，四组产物还须匹配版本且未过期。符合条件时直接发布测试过的文件，本次运行的测试与打包矩阵会显示已跳过。未匹配、查询失败、缺少一组或产物过期时，自动对 Tag 执行完整测试和打包。

发布任务会检查下载产物的摘要、六个文件的名称和 SHA-256，再确认远端 Tag 仍指向该提交。下载后校验失败会阻止发布。最终生成一条含设备下载表、自动更新日志、六个安装或免安装文件及 `SHA256SUMS` 的 Release。

仅发布任务需要仓库 `contents: write` 权限，使用 GitHub 内置令牌。无需预先手动创建 Release，也无需单独创建 Windows 或 macOS Tag。版本不符、缺包或校验失败时不会发布。临时故障可以在原运行中重试失败的任务。若需改动已发布的程序，请递增版本并创建新 Tag，工作流不会覆盖已有 Release。

## 本地打包

[Windows 脚本](windows/README.md) 与 [macOS 脚本](macos/package.sh) 默认都输出到 `target/packed/dist`。以下命令在已安装稳定版 Rust、Python 3.11 以上版本和 Xcode Command Line Tools 的 Mac 上从仓库根目录运行。

```bash
# 安装两个编译目标，允许在同一台 Mac 上打包两个架构。
rustup target add aarch64-apple-darwin x86_64-apple-darwin
bash packaging/macos/package.sh arm64
bash packaging/macos/package.sh x64

# 可选的纯原生精简版不含在线市场，文件名带 -native。
bash packaging/macos/package.sh arm64 --native-only
```

macOS 在 Rust 编译期间并行准备临时 Python 虚拟环境、安装锁定版本和校验值的 dmgbuild 及其依赖，并使用 AppKit 生成普通及 Retina 背景。需要能访问 Python 软件源。编译和准备都成功后才会生成 DMG，直接写入访达布局，无需自动化控制权限。DMG 只显示左侧的应用和右侧的 Applications 快捷方式。更新时先退出正在运行的 RTools，再将应用拖到右侧。许可证、说明和示例保留在应用包的 Contents/Resources 目录。

Apple 芯片和 Intel 版的 DMG 均使用 ULMO（LZMA）压缩以减小下载体积。macOS 10.15 起原生支持该格式，覆盖 RTools 的最低系统版本 macOS 12。挂载和拷贝时可能需要更多时间。拖入“应用程序”后，RTools 直接运行本地副本，无需再次解压。

macOS 脚本会核对程序架构，写入应用图标、版本和最低系统版本，确认应用中的程序与编译产物逐字节相同，并检查 DMG。两个平台均不执行代码签名，macOS 也不提交 Apple 公证。

## 更新图标

修改 [SVG 原稿](../assets/rtools.svg) 后，在 Mac 上从仓库根目录运行以下命令。它生成应用和仓库首页使用的 PNG、Windows 多尺寸 ICO 和 Mac 的 ICNS。其他平台只生成 PNG 和 ICO。日常打包直接读取仓库里的图标。

```bash
# 提交原稿时一起更新 assets 里的三个导出文件。
cargo run --locked -p rtools --example export_icons
```

## 校验

```bash
# 在 Git 工作区根目录验证结构和发布规则。需要 Cargo 和 Python 3.11+，无需 GitHub 令牌。
python3 -B packaging/check_layout.py
python3 -B -m unittest discover -s packaging -p 'test_*.py'

# 下载后在文件所在目录校验手中的 DMG，替换为实际版本和架构。
shasum -a 256 RTools-0.1.0-macos-arm64.dmg
```

Windows 可用 `Get-FileHash -Algorithm SHA256 <文件路径>`。将结果与该版本 `SHA256SUMS` 中对应文件名的值比对。校验和用于确认文件传输完整性，不能代替发布者签名。
