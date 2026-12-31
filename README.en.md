<p align="center">
  <img src="assets/rtools.png" width="104" alt="RTools icon">
</p>
<h1 align="center">RTools</h1>
<p align="center"><a href="README.md">简体中文</a> · <strong>English</strong></p>
<p align="center">Find apps and files with a shortcut. Get everyday tasks done in the Workspace.</p>
<p align="center">
  <a href="https://github.com/xiaoye6688/RTools/releases">Download RTools</a> ·
  <a href="#quick-search">Quick search</a> ·
  <a href="docs/super-panel.md">Super Panel and translation</a> ·
  <a href="crates/market/README.md">Plugin Store</a> ·
  <a href="crates/plugins/README.md">Develop and import plugins</a> ·
  <a href="packaging/README.md">Build and release</a>
</p>

RTools is an open-source desktop launcher for Windows and macOS. Press **Option + Space** on a Mac or **tap Alt twice** on Windows to search for apps, files, and plugins. Double-click the app icon to open the Workspace in its own window. You’ll find 20 built-in tools, including Notes, Calendar, and Image to text, plus a sidebar for managing plugins and settings.

![RTools Workspace](docs/workspace-en.png)

## Download and install

Choose a release on [GitHub Releases](https://github.com/xiaoye6688/RTools/releases). Under that release, look for the file that matches your operating system and processor.

| Device | Platform in filename | Installation |
| --- | --- | --- |
| Windows on 64-bit Intel or AMD | `windows-x64` | Run the `-setup.exe` installer or extract the ZIP |
| Windows on ARM64 | `windows-arm64` | Run the `-setup.exe` installer or extract the ZIP |
| Mac with Apple silicon | `macos-arm64` | Open the DMG and drag the app to Applications |
| Intel-based Mac | `macos-x64` | Open the DMG and drag the app to Applications |

Automated releases ship the standard edition with the Plugin Store. The Mac version requires macOS 12.0 or later. Neither platform’s packages carry a publisher signature, and Apple has not notarized the macOS app. Your system may warn that it can’t verify the developer. You can check the downloaded files against `SHA256SUMS` from the same release.

### Interface language

Both the standard and lightweight editions use your account’s display language by default. RTools includes Simplified Chinese, Traditional Chinese, English, Japanese, Korean, French, German, and Spanish. It matches your language on first launch and when you upgrade from an older version. If there’s no match, it uses English.

In the main window, go to **Settings → Language** to change languages. RTools remembers your choice across launches. Select **System default** to read the system language again. See [Local language packs](docs/languages.md) to add a language or edit a translation. The interface language and the Super Panel’s translation target are independent.

The Windows installer, updater, and uninstaller check your Windows display language each time they open. On Mac, the DMG uses an arrow to show where to drag the app. Finder displays copy and replace dialogs in your language. Quit the previous version before updating.

### Themes and appearance

Under **Settings → Theme**, choose **Iris**, **Terracotta**, **Mint**, or **Slate blue**. Iris and Mint use softly colored tool icons, Terracotta keeps the original colors, and Slate blue uses monochrome icons. Apps and plugins keep their own icons. You can also open Settings directly from the right side of the Quick search box.

Under **Appearance**, independently choose **System default**, **Light**, or **Dark**. Changes take effect immediately and persist across launches. When you upgrade from an older version, RTools starts with Iris and keeps your light or dark mode preference.

Under **Settings → Theme → Background & opacity**, you can customize Quick search, the main window, the Super Panel, and built-in tools separately. You can restore the defaults for each one independently.

- Choose or drop a local PNG or JPEG file up to 32 MiB and 32 megapixels. RTools saves only the file path. If you move or delete the original, select an image again. **Remove image** leaves the original file untouched.
- **Image opacity** and **Background blur** both range from 0% to 100%. Lower Image opacity to fade just the picture.
- **Window opacity** defaults to 100% and can go as low as 30%. It affects text and controls as well as the background, even if you haven’t chosen an image. It leaves the screenshot selection overlay unchanged.

| Quick search · Slate blue in dark mode | Background & opacity |
| --- | --- |
| [![Recent, Pinned, and Built-in tools in dark Quick search](docs/search-dark-en.png)](docs/search-dark-en.png) | [![Adjusting background blur and window opacity for Quick search](docs/background-en.png)](docs/background-en.png) |

### Check for app updates

Since version 0.1.3, both editions check for the [latest stable release on GitHub](https://github.com/xiaoye6688/RTools/releases/latest) every 12 hours by default. Click the update notice in the lower-left corner of the main window or check manually in Settings. If you’re on 0.1.3, you still need to download the update in your browser. Starting with 0.1.4, you can use these options.

- **Update now** downloads the macOS DMG or Windows installer for your processor directly in RTools. On Windows you can also choose **Get portable ZIP**. Use the button next to the progress bar to cancel. If the download fails, you can retry.
- **Remind in 24 h** hides the notice for a day. Update checks continue.
- **Skip version** hides the notice for this release only. You’ll see a notice when the next release arrives. Both reminder choices survive a restart. Use **Check for updates** at any time to view a hidden release without turning its reminders back on.
- **Release notes** opens the GitHub release notes in your browser. If there’s no package RTools can verify, check the release page for other downloads.

After downloading, RTools verifies the file size and SHA-256 checksum and saves the file in your system’s Downloads folder. Existing files with the same name are preserved. Choose **Show file** to locate it or **Open installer** to open it with your operating system. Quit RTools from the menu bar or system tray before installing over an existing copy. RTools never installs or replaces itself automatically.

RTools checks the version linked from the latest stable GitHub release. It requests checksums and package sizes only for a newer version. The GitHub REST API is a fallback, with its own rate limit.

At startup, RTools reuses results from the past 12 hours. It retries ordinary network failures after two hours, and you can also refresh manually. When both sources are rate limited, RTools waits quietly in the background. Click **Check for updates** to see the next retry time in your local time zone. Restarting or clicking repeatedly won’t send extra requests. You can still read the release notes while you wait. If a check fails, RTools only shows newer releases verified within the past seven days. It won’t report “You’re up to date” based on stale data.

You can turn off **Automatically check for updates** in Settings and still check manually. RTools requests only public release information. It compares versions and selects packages locally, so you don’t need a GitHub account. Manage plugin updates separately in **My plugins**.

## Editions and runtime requirements

RTools uses Rust, Iced, and native system APIs. Everyday searches, built-in tools, and declarative plugins work without Node.js, Electron, or an extra browser. Only certain local extensions require the system WebView, Node.js, or a Rust toolchain.

| Edition | Tool and plugin support | Run command |
| --- | --- | --- |
| Standard (default) | Built-in tools, the independent Plugin Store, WASM and JS plugins, some uTools text and web plugins, and [local extensions](docs/local-plugins.md) | `cargo run --locked --release -p rtools` |
| Lightweight (native only) | Built-in Rust tools and WASM text plugins, without a JS engine or online store | `cargo run --locked --release -p rtools --no-default-features` |

Both editions share settings, a user data directory, and a single-instance lock. Quit the running edition from the system tray or menu bar before switching. On Windows, extract the portable ZIP and run `rtools.exe`. The installer defaults to a dedicated folder for the current user. If you’re running the earlier ZTools Rust preview, quit it before starting RTools.

## Getting started

Double-click the app to open the main window. The Workspace groups built-in tools by purpose. Use the sidebar to open the Plugin Store, My plugins, Super Panel, or Settings. You can resize the main window, and it keeps your place when you switch apps. Quick search stays available after you close the main window.

### Launch at login

In the main window, turn on **Settings → Launch at login**. This setting is off by default and applies only to your account. The next time you sign in, RTools runs in the Windows system tray or Mac menu bar. If RTools is already running, another background launch won’t open a window. You can still double-click the app to bring up the main window.

- On Windows, manage startup apps under **Settings → Apps → Startup**. On Mac, drag RTools to Applications before opening it. On macOS 13 and later, check that it can run in the background under **System Settings → General → Login Items**.
- If the system has disabled the startup entry, click **System Settings** and allow RTools. The Settings page refreshes when you return. Click **Remove** to unregister the entry. RTools displays a pending message while it waits for system confirmation.
- If you use the portable edition, turn off the switch before moving the app, then turn it back on from the new location. If an entry with the same name points to a different program, RTools leaves it intact and asks you to check it.

### Super Panel and translation

In Settings, click **Customize** next to **Search shortcut** or **Panel shortcut**. Press a key combination or select the modifiers and main key on screen. Press Enter to save or Esc to cancel. The two shortcuts must use different combinations. If registration fails, RTools keeps the previous shortcut. **Reset to default** resets only the shortcut you’re editing.

Under **Super Panel → Activation**, choose **Middle click**, **Hold middle button** (press the scroll wheel), **Hold right button**, or **Mouse off**. Both hold gestures take about 450 milliseconds. Releasing early, dragging, or scrolling cancels the gesture. The active app also receives the mouse input. Use the panel shortcut if you’re on a Mac trackpad or a context menu gets in the way.

Press **Option + Shift + Space** on Mac or **Alt + Shift + Space** on Windows to open the Super Panel. It opens near the pointer and expands upward near the bottom of the screen. Click an icon or use the arrow keys and Enter.

With nothing selected, the three-column grid shows favorite tools and items pinned to Home. Choose **+ Customize** to change the tools or click the magnifying glass to open Quick search.

![Default Super Panel grid](docs/panel-en.png)

Select text to translate or transform it. With files selected, the panel lists relevant actions. Copy paths or names, calculate hashes, add files to quick launch, or convert PNG, JPG, WebP and BMP images. On Mac, reading the selection requires Accessibility permission. You can also paste text with Ctrl / ⌘ + V or drop files onto the empty panel.

Under **Super Panel → Optional media plugins**, switch FFmpeg and yt-dlp on or off independently. Install the tools separately. Select a video to convert it or extract audio, or select a public link and choose **Inspect video** to see available formats. Downloads start only after you choose a format.

![File actions](docs/panel-files-en.png)　![Video actions](docs/panel-video-en.png)

By default, choose the translation action marked **MyMemory** to translate a short passage inside the panel, or choose **Web translation** to open Google Translate in your browser. Auto-translate is off by default. Once you enable it and save, select text and open the panel to see a one-line translation at the bottom. Click the line to expand it or use the copy button to copy the full translation. In the main window’s Super Panel settings, you can also configure Google Cloud Translation Basic, LibreTranslate, Custom JSON, OpenAI-compatible APIs, Responses, Claude, Gemini, or a local Ollama instance. See the [guide to API setup and translating selected text](docs/super-panel.md).

To set up AI translation, enter the API URL and API key, then click **Get models** to search for and select a model. You can also type the model ID. Try **Test translation** and check the result before saving.

### Install and update plugins

The **Plugin Store** offers JS and WASM plugins reviewed independently by RTools. Search by name, author, or description, or filter by **Featured**, **Latest**, **Updates**, or category. Open a plugin’s details to review its version, permissions, and changelog before installing. If the online catalog is unavailable, you can still use the bundled plugins for removing duplicate tags (标签去重), counting characters (字数统计), and converting English text to uppercase (英文转大写).

In **My plugins**, you can enable, disable, update, or uninstall store plugins. **Auto-update is off by default.** When you turn it on, RTools checks immediately, then at startup and every six hours while running. You must approve new permissions manually. You manage locally imported plugins yourself.

### Develop local plugins

In **My plugins**, open **Plugin folder**. Give each plugin its own `plugins/<plugin-folder>/` directory containing `plugin.json` and an entry file. Refresh the plugin list, then search by plugin name or command. From the plugin’s run page, you can pin it to the Quick search home page. You can add plugins that declare supported file types to the Super Panel individually. To try one, copy the [image viewer example](crates/plugins/examples/local-tools/image-viewer/).

The standard edition supports custom HTML/CSS/JS windows, specific HTTPS origins, selected files, and screen captures of a selected area. Web windows use Windows WebView2 or macOS WKWebView on demand. **Node.js, TypeScript, and Rust plugins run with your account’s system permissions.** Check their code and dependencies before each run. Plugins manage tools such as FFmpeg themselves. RTools doesn’t bundle them. See the [developer guide and six examples](docs/local-plugins.md).

### Import uTools plugins

In **My plugins**, click **Import uTools plugin** and choose `plugin.json`, an unencrypted `.upx`, or a `.zip`. You can also drop the file or plugin folder onto the page. Check the commands and runtime before confirming. Try [文本小助手 (Text Helper)](crates/plugins/examples/utools-text/). Type `convert Hello 世界` in Quick search, open the plugin, and click **Run**. The first result should be `HELLO 世界`.

Text plugins support list templates, selected text, regular expressions, and loading bundled JS and JSON files with `require`. Local pages open offline in the system WebView. Newly imported pages can save local data when closed normally. No plugin code runs during preview. Only a subset of Node.js and Electron APIs is available. Encrypted packages, native modules and unrestricted system access are unsupported. See [Supported APIs and examples](crates/plugins/README.md). Developers can follow the [submission guide](marketplace/README.md) to submit an RTools plugin for [manual review](docs/marketplace-review.md) before publication.

### Quick search

1. On Windows, tap Alt twice by default. If you turn off the double tap, the default shortcut is Ctrl + Space. On macOS, use Option + Space by default. Double-tapping Option requires Input Monitoring permission. You can use a custom search shortcut alongside the double tap, or click the system tray or menu bar icon.
2. The window opens on the display under the pointer, about a quarter of the way down the usable area. Type an app name, pinyin initials, or an expression. Use the arrow keys to select a result and Enter to open it. Click outside to hide the window. Esc takes you back from a tool or hides the window from Home.
3. Right-click an icon and choose **Pin to Home** or **Unpin**. You can also press Ctrl + P to toggle a pin, or drop local files and folders onto Home. Home holds up to 18 pins in rows of nine. The second row appears with the tenth pin and folds away when you return to nine. When you clear all pins, the Add control and one empty row remain. Drag items between rows to reorder them. Press Ctrl + 1 through Ctrl + 9 to open the first nine pins. On Mac, use Command instead of Ctrl.
4. Click **Show** or **All** next to a group to browse **Recent**, **Pinned**, **Apps**, **System tools**, **Built-in tools**, or **My plugins**. Use the scroll wheel, Page Up, or Page Down to change pages.
5. Click **Main window** in the upper right and choose **Settings** in the sidebar. You can also search for “Settings” or press Command + Comma on Mac or Ctrl + Comma on Windows.

Right-click menus are available in the Workspace, on the Quick search home page, in categories, and in search results. For local apps and files, you can reveal the item in your file manager or copy its path. For URLs, you can copy the link. Remove individual entries from **Recent** or move a **Pinned** item to the top. Use ↑ and ↓ to choose a menu action, Enter to run it, and Esc or a click outside to close the menu.

On Home, click **Organize** next to **Pinned** to edit all 18 pins in a small window. Drag cards to reorder them, or use the context menu or the **Move up**, **Move down**, and **Unpin** buttons at the bottom. Select a card with the arrow keys, move it with Shift + Arrow, and unpin it with Delete. Click **Done** or press Enter to save. Click **Cancel** or press Esc to discard your changes. If an older configuration contains more than 18 pins, RTools keeps all of them. You can page through and edit them in Organize. Home shows the first 18.

On Mac, RTools stays in the menu bar when you close the main window. Open the app again from Finder, or right-click the **R** in the menu bar and choose **Open main window**. Before installing a new version, right-click **R** and choose **Quit RTools**, or click **Quit RTools** in Settings.

Windows and Mac use the same icon grid. The upper **Search results** section shows apps, tools, plugins, and files. Hover over an item to see its path. The **Suggested actions** section below offers translation, plugin search, clipboard history, file search, and web search. Use the arrow keys to move between groups and Enter to open an item. Use the scroll wheel or Page Up / Page Down to change pages. RTools passes keywords to your browser only when you select web search.

### Search examples

| Input | What it does |
| --- | --- |
| `翻译 Good morning` or `translate 早上好` | Opens the Super Panel with a read-only preview of the source text. Translation waits for your confirmation. |
| `jsq` | Finds Calculator and other matches for those pinyin initials. |
| `微信`, `wx`, `weixin`, `WeChat` | Finds WeChat on a Mac set to Chinese. App names follow the system language. You can also search by the original filename. |
| `(2+3)*6` | Shows the result. Press Enter to copy it. |
| `ext:pdf`, `type:folder`, `size:>1mb` | Filters the local index of file names and attributes in Desktop, Documents, and Downloads. |
| Full local path | Opens the file or folder with the operating system. Select a local path and press Ctrl + O to reveal it. |
| `https://example.org` | Opens the default browser after you confirm. |
| `? Rust`, `bd Rust`, `g Rust`, `gh Rust` | Searches Bing, Baidu, Google, or GitHub, respectively. |

Web queries reach your system browser only when you choose to open them. RTools doesn’t request suggestions automatically or save web queries in Recent. If you pin a web address manually, it saves the full URL.

## Built-in tools

Press Esc or click Back in the upper left to dismiss a preview, confirmation dialog, or Save as field first, then clear the tool’s search and filters. In Notes, Tasks, Snippets, Emoji, Clipboard history, and Processes, press Ctrl / ⌘ + F to focus the search box. Press F5 to refresh System info or Processes.

When the title bar shows a copy shortcut, press Ctrl / ⌘ + Shift + C to copy the full result. Ctrl / ⌘ + C still copies selected text. In a Clipboard history preview, press Enter to copy the item you’re viewing. Unsaved Snippets and Tasks drafts stay available when you switch tools.

| Tools | Common tasks |
| --- | --- |
| Calculator, Timestamps | Continue from the last result, convert units and number bases, or write CNY amounts in words. Convert dates to and from timestamps in seconds or milliseconds, or open the world clock. |
| JSON tools, Compare text | Switch between formatting and minifying or between escaping and unescaping. Validate JSON, sort it, or generate data models. For comparisons, drop two text files, swap sides, or clear either side. |
| Color picker, System info | Copy individual color values or system details. Swap foreground and background colors to check contrast. Open Processes directly from System info. |
| Screenshot, Image to text, Convert images | Capture a region or the full screen, then extract text, convert the image, or scan a QR code. The recognition result stays available when you switch between OCR and conversion for the same image. |
| ZIP archives | Keep separate input and output paths for compression and extraction. Pass the result of one operation to the other. RTools asks for confirmation before writing a new file or directory. |
| Notes, Tasks, Calendar, Focus timer | Undo the last deletion in Notes or Tasks. Enter event times as `930`, `0930`, or `9:30`. Set separate durations for focus sessions and breaks. |
| Clipboard history, Snippets, Emoji | Filter by type or favorites. Preview text, images and files. Keep a separate image copy of a single PNG or JPEG. Save and copy snippets. Filter emoji by category and keyword together. |

See the [tool reference](crates/tools/README.md) for input examples and limits.

**Clipboard history** lets you filter by type or favorites. Click an item to preview it and press Enter to copy it. Missing files are marked and skipped when you copy a group. File entries store paths by default. To keep a separate copy of a single PNG or JPEG, open the preview and choose **Keep an image copy**. You can keep favorites when clearing history.

![Clipboard history with filters, previews and favorites](docs/clipboard-en.png)

**Encode/decode** defaults to Base64 and also supports URL, Hex, and Unicode. Switching between **Encode** and **Decode** keeps your format and input. Click **Reverse** to run the inverse operation on the result. Hash, HMAC, and UUID each have their own controls.

**Screenshot** lets you drag to select an area or click **Full screen**. On Windows you can select across displays. On Mac the capture uses the display under the pointer. After releasing the mouse, drag the selection to move it, resize it by its edges or corners, or draw a new one outside it. The toolbar along the selection lets you copy, save a PNG, extract text, scan a QR code, or convert the image. Press Enter or Ctrl / ⌘ + C to copy, Ctrl / ⌘ + S to save, and Esc or right-click to cancel. Canceling the save dialog returns you to the selection. Existing files stay intact. Only an explicit copy changes the clipboard. After extracting text or converting an image, press Esc to return to the crop. Clearing or replacing the file discards the original capture.

**QR codes** offers **Scan screen** in every mode. Draw a box around a QR code and release the mouse to scan it locally. You can also drop a PNG or JPEG file or paste its full path. RTools never opens recognized links automatically and hides Wi-Fi details by default. You can turn plain text back into a QR code directly. If you started from the screenshot toolbar, press Esc to return to the crop, even if recognition failed. You don’t need to take another screenshot.

To **share a Wi-Fi network**, select Wi-Fi mode in **QR codes**. If the network name is empty, RTools tries to fill in the current network. Click **Use current Wi-Fi** to try again. macOS may ask for location permission. RTools requests the current network’s password from the system only when you click **Get password**. You can enter it manually if access is denied or there’s no saved password. The field masks the password, but the QR code contains it. Share it only with people you trust.

**Processes** lets you right-click a process and choose **End process…**. Refresh pauses while the menu is open. Check the name and PID before confirming, or press Esc to cancel. You can end only processes your account has permission to stop. macOS sends a single quit request, which a process may ignore. Windows asks the system to terminate the process directly. Save your work first.

OCR uses language models installed on your computer. Image inputs are limited to 32 MiB and 32 megapixels. Image exports preserve existing files. ZIP operations support ordinary single-volume archives with up to 4,096 entries and 256 MiB of uncompressed data. Encrypted archives, split archives, ZIP64, and links are unsupported. Focus timer continues when the window is hidden and stops when you quit RTools.

## Plugin support and migration

- **Both editions** let you manage local WASM plugins in **My plugins**. The lightweight edition also lets you add the local uppercase sample directly. WASM modules use the [text ABI](crates/wasm/README.md) with no host imports. RTools limits memory, instruction count, and input and output sizes.
- **The standard edition** runs JavaScript in a separate child process using Boa. Declarative RTools plugins support lists, detail views, forms, actions, copy suggestions, and isolated storage. Run only plugins you trust. RTools has disconnected from the ZTools marketplace. It keeps the old marketplace plugin directories and data on your computer but no longer loads those plugins. See [Plugin Store installation rules](crates/market/README.md).
- All nine built-in plugins from the original project have native implementations. Store plugins and uTools imports don’t get the local extension permissions described above. uTools plugins that rely on system APIs or network access may not work. Passing the store’s preliminary checks doesn’t guarantee a plugin will run.
- This version covers everyday launcher tasks and the local tools described above. Features still to be ported from the original project include accounts and cloud sync, automatic installation of desktop app updates, browser profile access, voice input, screen recording, full Office/PDF workflows, Docker, SSH, system configuration management, and some advanced plugin permissions. Keep your original installation and data in case you need to roll back.

## Data and privacy

The default data directory is `%APPDATA%\RTools` on Windows and `~/Library/Application Support/RTools` on Mac. If a ZTools-Rust preview directory already exists and there’s no RTools directory yet, RTools continues using the preview directory. On the first migration from the Electron edition, RTools imports settings, pins, recent items, notes, and tasks it recognizes without modifying the source. Notes, calendar events, snippets, and similar data are stored locally in plain text. Don’t use them to store passwords.

Launch at login and Clipboard history are off by default. When Clipboard history is enabled, Windows protects saved history with the current user’s DPAPI keys. On Mac, history stays in memory only. Turning off monitoring leaves previous Windows history intact. Filters can’t catch all sensitive content. See [Data import and recovery](crates/store/README.md) and the [clipboard guide](crates/clipboard/README.md).

Auto-translate is off by default. Once you enable it and save your settings, opening the Super Panel sends text selected in another app to your chosen service. RTools stores API keys in macOS Keychain or Windows Credential Manager. The panel configuration contains neither the source text nor the translation. Don’t send private content to services or plugins you don’t trust.

## Build and verify

Before you start, see the [architecture and module index](docs/architecture.md) and [development guidelines](AGENTS.md). Local checks and CI enforce line limits for hand-written files, Rust function length limits, and the permitted direction of dependencies between crates.

Use a stable toolchain that supports Rust 2024. On Windows, install the MSVC build tools and Windows SDK. Building the installer also requires PowerShell 7 and NSIS 3. On macOS, install Xcode Command Line Tools. See [Automated builds, unified releases, and Mac packaging](packaging/README.md) and [Windows packaging instructions](packaging/windows/README.md).

```powershell
# Both editions share the same Cargo.lock.
cargo build --locked --release -p rtools
cargo build --locked --release -p rtools --no-default-features

# Test the workspace crates, then run the lightweight app tests separately.
python3 -B packaging/check_layout.py
python3 -B -m unittest discover -s packaging -p 'test_*.py'
cargo test --locked --workspace
cargo test --locked -p rtools --no-default-features
cargo fmt --all -- --check
cargo clippy --locked --workspace --all-targets -- -D warnings -D clippy::too_many_lines
cargo clippy --locked -p rtools --all-targets --no-default-features -- -D warnings -D clippy::too_many_lines
```

### Run isolated tests

From the repository root, run `cargo run --locked -p rtools -- --smoke-test`. By default, the smoke test renders in memory, so you can leave your regular instance running. It doesn’t open system windows, force a window to the front, take focus, register hotkeys, or capture your desktop. App search may still list software installed on your computer. Keep these screenshots out of public repositories.

By default, each run saves PNGs, an offline screenshot index (`index.html`), and a completion report (`smoke.txt`) in `target/rtools-smoke/<timestamp-process-id>/`. The terminal prints the path to the index. The index updates after each screenshot, so you can inspect completed pages even if a run fails midway. Open it to filter by page or filename, click to enlarge, and use the left and right arrow keys to move between images. The test won’t open a browser automatically. If you set `RTOOLS_DATA_DIR`, it must be an absolute path to an empty directory. An invalid directory stops the test.

Offscreen rendering uses 125% scaling. Each page is captured as soon as its icons, calculations, recognition, scrolling, and other relevant tasks are ready. There’s no fixed delay waiting for a window to appear. Debug builds optimize rendering and PNG encoding dependencies separately, so the first build may take a little longer. To check real windows, focus, system scaling, or taskbar behavior, add `--smoke-visible`. **This option opens windows and shifts focus.** The native interaction tests, manual examples, and standalone WebView test below also open windows.

Each smoke test uses a fresh data directory. The default run includes the following screenshots.

- `tools.png` and `tools-dark.png` compare built-in tool icons in light and dark modes.
- `codec-encode.png` and `codec-decode.png` show Base64 encoding and decoding of Chinese text. `qr-wifi.png` uses a fictional network and password without querying your network or keychain.
- `json-*.png`, `timestamp.png`, `time-ms.png`, `time-reverse.png`, `number-money.png`, `file-compare.png`, `color-*.png`, and `archive-unpack.png` show conversions, comparisons, and archive extraction.
- `screenshot.png`, `qr-read.png`, and `qr-back.png` check QR recognition from a synthetic screenshot and navigation back to the original. The test also checks that switching to Clipboard history releases the original image.
- `monitor.png`, `monitor-dark.png`, `monitor-middle.png`, and `monitor-filtered.png` use 1,457 mock processes to check column alignment in both modes, after scrolling to row 729, and after filtering by PID. `monitor-context.png` and `monitor-confirm.png` show the context menu and confirmation dialog. The test never ends real processes.
- `startup-*.png` shows Settings with launch at login enabled, disabled by the system, in conflict with an entry of the same name, and removed. Mock entries keep the test from reading or changing real login settings.
- `hotkey-*.png` uses synthetic keystrokes to check shortcut recording, conflicts, saving, and restoring defaults without registering system shortcuts.
- `update-*.png` uses mock releases to check background and manual behavior during rate limiting, light and dark modes, download progress, completion, failure, reminders, skipped versions, and manual checks. The test never contacts GitHub or opens an installer.

Append any of these options to `--smoke-test`.

- `--smoke-themes` cycles through all four themes in light and dark modes, checks saved preferences, and simulates system appearance changes. Synthetic images test backgrounds on all four surfaces, blur, reloading, failed replacements, and resets. Set `RTOOLS_SMOKE_LANGUAGE` to `zh-CN` or `en` to generate previews in that language. Offscreen screenshots show the window contents. They can’t show the opacity the operating system applies when compositing a window over the desktop.
- `--smoke-capture` uses a synthetic QR code in the capture window to check reverse-direction selection, moving, resizing, the toolbar, scanning the crop, image conversion, returning to the original image, and scanning the screen directly from QR codes. It leaves the clipboard untouched and never opens a save dialog.
- `--smoke-language` cycles through all eight interface languages in an isolated configuration, checks saved preferences and pinned tool names, captures Settings and the Workspace, then returns to System default.
- `--smoke-search` uses mock QQ and QQ影音 entries to check the light and dark grids, pagination, and context menus. In the standard edition, you can also run `cargo run --locked -p rtools -- --smoke-webview` separately to test the system WebView window and pin requests with a temporary page.
- `--smoke-market` loads the bundled catalog in the standard edition, installs 标签去重 (tag deduplication), and opens the uninstall confirmation. It runs entirely offline without executing the plugin.
- `--smoke-utools` simulates dropping the bundled 文本小助手 (Text Helper) into the standard edition and confirming the import. It opens and runs the plugin through Quick search and checks the result in light and dark modes.
- `--smoke-ocr` passes a synthetic 192 × 60 image of “专注计时” to the screenshot callback, checks the result with the local Chinese OCR model, then switches to Convert images. It produces `ocr-result.png` and `image-reuse.png`.
- `--smoke-panel` checks source text, the one-line translation preview, expanding and reusing a translation, image conversion, two-file comparison, JSON formatting, an empty selection, holding the middle mouse button, and translation settings. Offscreen runs also capture upward expansion, default tools, keyboard selection, and a grid with no configured tools. Set `RTOOLS_SMOKE_LANGUAGE` to select the interface language. On Windows, it checks a simulated outside-click notification. With `--smoke-visible`, it also verifies the floating window’s taskbar style. The test uses fixed samples. It doesn’t read your selection or API keys, and it never calls a translation service.

Windows also has two native interaction tests.

- Run `cargo test --locked -p rtools-desktop native_edit_selection -- --ignored` to briefly display a native text field. Another process checks selected text, a caret without a selection, and a password field. Keep the test window in the foreground during the run.
- Run `cargo test --locked -p rtools-desktop native_panel_outside_click -- --ignored` in a terminal with `RTOOLS_NO_HOTKEYS` unset. Click the box inside the test window, then the blank area to its right. The test checks that only the second click triggers a dismiss notification and that the original window still receives the click.

```powershell
# Manually test focus, outside clicks, typing, and dragging pinned items.
cargo build --locked -p rtools
cargo run --locked -p rtools --example isolated
# Open a blank window in a second terminal to test focus loss.
cargo run --locked -p rtools --example focus_target
```

```powershell
# Each run creates an isolated directory, keeps a new set of screenshots, and prints the offline index path.
# Set $env:RTOOLS_SMOKE_QUERY = 'we' before running to check localized app names in an extra app-search.png.
cargo run --locked -p rtools -- --smoke-test
cargo run --locked -p rtools -- --smoke-test --smoke-search
cargo run --locked -p rtools -- --smoke-test --smoke-capture
```

## Origins and license

RTools is a desktop launcher reimplemented in Rust and maintained independently on the `main` branch. It originated from [ZToolsTeam/ZTools](https://github.com/ZToolsTeam/ZTools) and uses its own name and app icon. The code is licensed under the [GNU GPL v3.0](LICENSE).

The built-in tool icons use Bold glyphs from [Phosphor Icons](https://github.com/phosphor-icons/core) (`@phosphor-icons/core` 2.1.1) on colored backgrounds designed for RTools. These icons ship with the app as SVGs under the [MIT license](assets/tools/PHOSPHOR-LICENSE.txt).
