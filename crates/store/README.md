# RTools 本地数据

首次启动时，启动器在独立目录中保存设置、固定顺序、最近使用的 100 项、便签和待办。默认路径如下。

| 系统 | 目录 |
| --- | --- |
| Windows | `%APPDATA%\RTools` |
| macOS | `~/Library/Application Support/RTools` |
| Linux | `$XDG_DATA_HOME/RTools`，未设置时使用 `~/.local/share/RTools` |

设置非空环境变量 `RTOOLS_DATA_DIR` 可指定其他数据目录，适合在空目录中测试。RTools 只读取当前目录的配置和恢复快照，首次使用时采用默认设置。

## 查看文件和用量

从「设置 → 存储空间」打开当前生效的数据目录。选择「文件位置」可在资源管理器或访达中选中对应类别的首个可用文件。「打开目录」进入相应子目录。页面不提供删除操作，手动清理前请退出 RTools 并备份重要数据。

| 类别 | 数据目录下的位置 |
| --- | --- |
| 配置与个人数据 | `state.json`、`state.previous.json`、`calendar.json`、`snippets.json`、`webdav-account.json`、`webdav-previous.json` |
| 插件文件 | `plugins/`、`wasm-plugins/` |
| 插件数据 | `plugin-data/`，可能包含插件保存的个人数据 |
| 媒体工具 | `media-tools/`，包含工具版本记录以及由 RTools 在此安装的程序 |
| 剪贴板历史 | `clipboard/`，可能包含图片和私密内容 |
| 索引与缓存 | `files-v1.cache`、`github-release.json` |

其他文件可能是损坏配置的备份或临时文件。用量按文件长度累加，可能与系统显示的磁盘占用不同。清理后点「刷新」重新统计。

「其他位置」提供程序目录、系统下载目录和媒体工具入口。应用更新包和在线视频通常保存在系统下载目录。点 FFmpeg 或 yt-dlp 可定位当前解析出的程序，系统安装的工具可能由其他应用共用。数据目录外的文件不参与统计。

## 恢复与备份

`state.json` 是本地明文文件，包含文件路径、便签等个人数据。保存时先写入同目录临时文件，同步到磁盘后原子替换。每次更改前，上一份可读数据会保存为 `state.previous.json`。

主文件损坏时，启动器会尝试读取上一份可用数据，下次保存前将损坏内容单独保存在 `state.corrupt.*.json`。如果主文件超过 32 MiB 或无法读取，保存会返回错误并保留原文件。手动恢复前请先退出启动器，备份整个数据目录。

## 验证

运行 `cargo test -p rtools-store -j 2`。测试只使用临时目录和模拟数据，不访问个人配置。
