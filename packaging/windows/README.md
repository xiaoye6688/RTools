# Windows 发行包

默认包包含独立主窗口、在线插件市场和 WASM 支持。添加 `-NativeOnly` 可构建不含 JS 引擎和市场的精简版，文件名带 `-native`。两版共用应用标识、安装目录和用户数据，请按需选择其中一种。使用 `-SkipBuild` 时应先确认上次构建的特性与参数一致。

在仓库根目录用 PowerShell 7 执行打包脚本。默认先按 `Cargo.lock` 编译 Rust 发布版，再生成免安装 ZIP。脚本不会启动程序或运行安装向导。Windows 与 macOS 共用[同一发布流程](../README.md)。

```powershell
# 构建并生成 ZIP。需要已配置好的 Windows Rust 编译环境。
.\packaging\windows\package.ps1

# 若刚完成下面的编译，可复用同一份构建产物。
cargo build --locked --release --package rtools --target-dir target/packed
if ($LASTEXITCODE -eq 0) {
    .\packaging\windows\package.ps1 -SkipBuild
}
```

默认按本机工具链打包。`-SkipBuild` 直接读取 `target\packed\release\rtools.exe`。它不检查源码是否比程序新。更新代码后请重新编译。

### 指定 CPU 架构

用 `-Architecture x64` 或 `-Architecture arm64` 指定 MSVC 目标。编译 ARM64 还需安装 Visual Studio 的 ARM64 C++ 生成工具。显式指定架构后，程序路径为 `target\packed\<Rust 目标>\release\rtools.exe`。脚本会核对程序的 PE 架构，并将同一个程序写入 ZIP 和安装向导。

```powershell
# 首次为两个架构打包时安装目标标准库，以下示例使用 NSIS 的默认安装路径。
rustup target add x86_64-pc-windows-msvc aarch64-pc-windows-msvc
$compiler = Join-Path ${env:ProgramFiles(x86)} 'NSIS\makensis.exe'
.\packaging\windows\package.ps1 -Architecture x64 -Installer -MakeNsis $compiler
.\packaging\windows\package.ps1 -Architecture arm64 -Installer -MakeNsis $compiler
```

## 可选安装向导

传入 `-Installer` 同时生成多语言交互式安装向导。需要本地已有支持 Unicode 的 NSIS 3。脚本默认查找 PATH 中的 `makensis.exe`，也可以指定编译器的完整路径。

安装向导使用非固实 LZMA 逐文件压缩，减小下载体积。安装和升级时解压主程序会多花一点时间。升级时先完成解压，再请求运行中的 RTools 退出。此设置不改变 Rust 编译参数、安装后的程序或便携版 ZIP。

安装、升级和卸载每次启动时都会读取当前用户的 Windows 显示语言，无需手动选择。支持简体中文、繁体中文、英语、日语、韩语、法语、德语和西班牙语。台湾、香港、澳门使用繁体中文，新加坡使用简体中文。其他地区变体按主语言匹配，例如加拿大法语使用法语。没有匹配时使用英语。向导独立于应用内的语言设置。

```powershell
# 先完成上面的编译。将路径改为本机已安装的 NSIS 编译器。
.\packaging\windows\package.ps1 -SkipBuild -Installer -MakeNsis 'C:\Program Files (x86)\NSIS\makensis.exe'
```

首页显示应用版本和 CPU 架构，安装位置与安装选项分区排布。可以直接输入完整路径，也可以点「浏览」打开 Windows 文件夹选择器。在选择器中按 Alt + D，即可输入或粘贴完整路径，按 Enter 跳转。向导会区分首次安装、更新、重装和降级安装。可以直接运行安装包。确认后，向导先在目标目录暂存新版，再通过托盘窗口请求当前安装的 RTools 保存设置并退出。等待进程退出后才替换程序。路径不符或 12 秒内未退出时，可手动处理后重试或取消，向导不会强制结束进程。

- 首次安装默认使用 `%LOCALAPPDATA%\Programs\RTools`，重装会预填已登记的位置。浏览选择上级目录时会自动补上 `RTools` 子目录，例如选择 `D:\` 会填入 `D:\RTools`。当前安装目录或已有的 `RTools` 目录会直接沿用。手动输入会使用你填写的完整目录。新位置可以是当前用户有权写入的新建目录或空目录。
- 安装为当前用户创建开始菜单快捷方式和卸载项。
- 更改安装位置时，向导会先请求确认。完成后只移除原安装位置的 RTools 程序和卸载入口，保留设置、插件及其他文件。由安装器管理的快捷方式和指向原程序的开机启动记录会同步更新。
- 「创建桌面快捷方式」默认关闭。已有同名桌面快捷方式时保留原文件。卸载时仅在安装程序创建的桌面快捷方式修改时间未变时移除它。
- 「安装完成后打开 RTools」默认开启。取消勾选后，安装成功时停留在完成页，应用不会自动启动。
- 卸载前请从托盘退出 RTools。卸载会保留用户设置、插件和额外文件，仅在开机启动项仍指向本次安装的程序时移除该启动项。

### 维护安装语言包

标准页面和按钮使用 NSIS 自带的 MUI 语言表，自定义文案保存在 [languages](languages) 下，每种语言一个 UTF-8 文件。增加语言时，在 [languages.nsh](languages.nsh) 注册语言、字体和文案文件，保留英语作为首个回退包，并更新 [语言测试](../test_windows_languages.py) 的语言清单及匹配用例。翻译时保留安装位置变量 `$INSTDIR`，检查同一页的快捷键是否冲突。

```powershell
# 在仓库根目录运行。指向实际编译器路径后可同时运行无窗口 NSIS 夹具，无需修改系统语言或安装应用。
$env:MAKENSIS = Join-Path ${env:ProgramFiles(x86)} 'NSIS\makensis.exe'
py -3 -B -m unittest discover -s packaging -p 'test_windows*.py'
```

## 产物与校验

默认输出到 `target\packed\dist`，可用 `-OutputDirectory` 指定其他目录。文件名包含根清单中的版本号和程序 PE 文件头里的架构，例如 `RTools-0.1.0-windows-x64.zip` 和 `RTools-0.1.0-windows-x64-setup.exe`。

ZIP 中包含以下文件。脚本会逐项解压计算 SHA-256，与各自的源文件比对，通过后才替换上次生成的同名 ZIP。

- `rtools.exe`
- `LICENSE`
- `PHOSPHOR-LICENSE.txt`
- `README.md`
- `examples/ascii-uppercase/plugin.json`
- `examples/ascii-uppercase/plugin.wasm`

每个产物都有对应的 `.sha256` 文件。可用 `Get-FileHash -Algorithm SHA256` 核对传输后的文件内容。此脚本不做代码签名，文件摘要不能证明发布者身份。

解压后运行 `rtools.exe` 即可。免安装版默认仍使用 `%APPDATA%\RTools` 保存数据。示例插件不会自动安装。想试用时，将整个 `examples\ascii-uppercase` 文件夹复制到数据目录的 `wasm-plugins` 下，再刷新插件中心。
