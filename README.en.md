<p align="center">
  <img src="assets/rtools.png" width="88" alt="RTools icon">
</p>
<h1 align="center">RTools</h1>
<p align="center"><a href="README.md">简体中文</a> · <strong>English</strong></p>
<p align="center">An open-source desktop launcher for Windows and macOS, built in Rust.</p>
<p align="center">
  <a href="https://github.com/xiaoye6688/RTools/releases/latest"><strong>Download the latest release</strong></a> ·
  <a href="#getting-started">Get started</a> ·
  <a href="#documentation">Documentation</a> ·
  <a href="https://github.com/xiaoye6688/RTools/releases">Release notes</a>
</p>

Press a shortcut to find apps and files. With text or files selected, open the Super Panel to see relevant actions next to your pointer.

![RTools Workspace](docs/workspace-en.png)

## Download and install

On [GitHub Releases](https://github.com/xiaoye6688/RTools/releases/latest), choose the file for your system and processor.

| System | Platform in the filename | Installation |
| --- | --- | --- |
| Windows | `windows-x64` for Intel / AMD, `windows-arm64` for ARM | Run the `-setup.exe` installer or extract the ZIP and open `rtools.exe`. |
| macOS 12 or later | `macos-arm64` for Apple silicon, `macos-x64` for Intel | Open the DMG and drag RTools to Applications. |

Packages are unsigned, and the macOS app is not notarized by Apple. [Verify your download](packaging/README.md#校验) against `SHA256SUMS` from the same release. Before upgrading, quit RTools from the system tray or menu bar.

## Getting started

Double-click RTools to open the Workspace and manage plugins and settings. These shortcuts keep working after you close the main window.

| Action | Windows | macOS |
| --- | --- | --- |
| Quick search | **Alt + Space** | **Option + Space** |
| Super Panel | Alt + Shift + Space | Option + Shift + Space |

### Quick search

Type an app name, pinyin initials or a filename. Use the arrow keys to select a result and Enter to open it. Right-click a result to pin it to Home. Press Esc to hide the search bar.

Adjust the local index in **Settings**. You can also use a running copy of Everything or Windows Search on Windows, or Spotlight on Mac. Try `report ext:pdf`.

If a shortcut conflicts with another app, change it in **Settings** in the main window. You can also enable double-tapping Alt or Option to open Quick search. Double-tapping Option on Mac requires Input Monitoring permission.

Open **Settings → Storage** to see how much space each category uses. Choose **Data folder** to browse your files, or select FFmpeg or yt-dlp to locate the executable RTools uses. Quit RTools and back up important data before removing files.

### Super Panel and translation

Select text or files, then press the panel shortcut or click the middle mouse button. In **Super Panel**, choose [how to open the panel and which translation service to use](docs/super-panel.md). Auto-translation is off by default. When enabled, opening the panel sends selected text to your chosen service.

<p align="center">
  <a href="docs/search-dark-en.png"><img src="docs/search-dark-en.png" width="56%" alt="Quick search and pinned items in dark mode"></a>
  <a href="docs/panel-files-en.png"><img src="docs/panel-files-en.png" width="41%" alt="Super Panel actions for a selected file"></a>
</p>

## Documentation

- **Using RTools** · [Tool reference](crates/tools/README.md) · [Language packs](docs/languages.md) · [Local settings files and WebDAV sync](docs/settings-sync.md) · [Clipboard history](crates/clipboard/README.md) · [Data import and recovery](crates/store/README.md)
- **Plugins** · [Plugin Store](crates/market/README.md) · [Import uTools plugins](crates/plugins/README.md#导入-utools-插件) · [Local development](docs/local-plugins.md) · [WASM API](crates/wasm/README.md)
- **Contributing** · [Submit a plugin](marketplace/README.md) · [Review process](docs/marketplace-review.md) · [Architecture](docs/architecture.md) · [Development guidelines](AGENTS.md)

## Build and verify

Install stable Rust and run `cargo run --locked -p rtools` from the repository root. See [build prerequisites and checks](docs/verification.md), [packaging and releases](packaging/README.md) and [Windows installers](packaging/windows/README.md).

### Run isolated tests

```sh
cargo run --locked -p rtools -- --smoke-test
```

Tests render offscreen by default and can run alongside your regular instance. Open the `index.html` path printed in the terminal to review the screenshots. [Test options and output directory](docs/verification.md#运行隔离测试)

## License

RTools is licensed under the [GNU GPL v3.0](LICENSE).
Tool icons use Bold glyphs from [Phosphor Icons](https://github.com/phosphor-icons/core) under the [MIT license](assets/tools/PHOSPHOR-LICENSE.txt).
