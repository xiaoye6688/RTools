# RTools 插件市场与 ZTools V2 目录兼容性

`rtools-market` 按需读取[官方公开目录](https://cdn.ztools.cn/plugins-v2/catalog.json)，供 Rust 桌面端浏览和安装声明式 JavaScript 插件。它不依赖 Electron、Node.js 或外部解压程序。此模块不会解释或执行插件代码。

## 使用流程

1. 用户打开市场时，桌面端在工作线程调用 `list()`。该调用只请求目录，不单独拉取图标、截图或插件包。
2. 界面展示名称、作者、版本、权限和 `Listing::compatibility()` 返回的预检结果。对通过预检的条目，可以调用 `download_url()` 和 `download_size()` 展示来源与 ZIP 字节数。
3. 用户确认后，桌面端在工作线程调用 `install(&listing, &plugins_root)`。它重新查询目录，核对所选条目，下载并验证对应的包，成功时返回插件目录。若条目已变更或下架，需要用户刷新后重新确认。

这两个网络接口都是阻塞调用。每次请求超时 25 秒，仅使用系统证书验证的 HTTPS，不跟随重定向。请求使用 GET，服务器可获知请求的插件路径，不上传本地插件、文件或使用记录。目录和 ZIP 均来自 `cdn.ztools.cn/plugins-v2/`。校验依赖官方目录的 SHA-256 摘要，不提供独立的作者签名验证。

## 兼容范围

- 支持直接数组及 `plugins` 或 `list` 数组。草稿、撤回记录、同 ID 冲突记录不会进入可选列表。目录上限为 8 MiB、4096 条。
- 只接受无权限或仅声明 `clipboard` 的插件。声明权限不会直接赋予系统权限。安装器拒绝要求管理员权限、原生组件或额外宿主能力的包。
- 清单中的 `targets` 可省略。声明时需匹配当前操作系统、处理器和原 V2 格式的 `electron` 目标。兼容模式沿用原清单版本上限 `minAppVersion <= 1.3.3.4` 和 `minZToolsVersion <= 2.0.0`。实际功能取决于 Rust 运行时已实现的 SDK 接口。通过目录预检不保证包内校验通过或功能完整。
- ZIP 限 8 MiB、512 个条目，声明的解压总量限 16 MiB。拒绝加密、链接、重叠条目、重复文件名、绝对路径、路径穿越、Windows 设备名及备用数据流。路径各段只允许 ASCII 字母、数字、点、下划线及连字符，单段最多 128 字节，总长最多 512 字节。
- ZIP 根目录必须有不超过 128 KiB 的 `plugin.json`。其 ID、名称、版本、入口及权限必须与已确认的目录信息一致。只写入清单和入口目录下的 UTF-8 `.js` 文件，脚本最多 64 个、合计 2 MiB，子目录最深 5 层。图片、说明文档、src 目录内的 .ts 和 .tsx 源码、tests 目录内的 .mjs 测试和 tests/fixtures 中的 .swift 样例均计入限制，不写盘。原生库及其他不支持的文件类型会导致安装失败。
- 使用独立插件目录，在其父目录内暂存，写入完成后整体重命名。父目录需可写且与插件目录位于同一文件系统。已存在同 ID 时拒绝覆盖，不自动更新或删除现有插件。

## 验证

默认测试使用内存构造的目录和 ZIP，不联网、不运行插件。

```sh
cargo test -p rtools-market -j2
cargo clippy -p rtools-market --all-targets -j2 -- -D warnings
```

如需验证在线目录，以下单独的测试只读取公开目录，不下载插件包。

```sh
cargo test -p rtools-market -j2 live_catalog_only -- --ignored --nocapture
```
