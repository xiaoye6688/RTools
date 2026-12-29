# RTools 本地工具

`rtools-tools` 在本机处理文本、生成和识别二维码。库本身不读写文件、剪贴板或历史记录，也不发起网络请求。时间工具读取系统时钟和时区，UUID 生成使用系统随机源。

## 调用约定

`modes(id)` 返回该工具的模式列表，下标从 0 起。`run(id, input, extra, mode)` 返回可复制的文本或中文错误说明。`hint(id)` 提供默认输入提示。普通输入和补充输入各自最多 1 MiB。

| 工具 ID | 示例与模式 | 补充输入 extra |
| --- | --- | --- |
| `calculator` | `(2 + 3) × sqrt(16)`、`5斤转公斤`、`255 to hex`、`2024-01-31 + 1个月`，另有角度制、人民币大写和中文数字互转 | 留空 |
| `json-format` | 格式化、压缩、校验、转义、反转义、按键排序、路径列表和 TypeScript、Rust、Go 数据模型 | 留空 |
| `timestamp` | 秒、毫秒、日期互转，或查看世界时钟。留空取当前时间 | 自动识别和世界时钟可填 IANA 时区名，如 `Asia/Shanghai` |
| `crypto-tool` | SHA-256、SHA-512、SHA-1、MD5，Base64、URL、Hex、Unicode 编解码，HMAC、UUID v4 和 v7 | 仅模式 12、13 需要 HMAC 密钥 |
| `qr-code` | 模式 0 输入文字或网址，模式 1 和 2 输入 Wi-Fi 名称 | 仅模式 1 需要 Wi-Fi 密码，模式 2 为开放网络 |
| `file-compare` | 逐行比较两段文本，可忽略行内空白。统一处理 CRLF 和 LF | 修改后的文本 |
| `color-picker` | HEX、RGB、HSL、CMYK、OKLCH 互转，计算文本对比度 | 对比度模式可填背景色，默认白色 |

- 启动器用 `calculate(input)` 做实时计算。纯数字、空输入、不完整或无效的表达式返回 `None`。计算器页面通过 `run` 获取具体错误。算式上限 2048 字节，最多嵌套 48 层。常规运算使用双精度浮点数，进制转换支持无符号 128 位整数，中文金额按十进制原文精确到分，超出精度会报错。
- `KB`、`MB`、`GB` 按 1024 换算。十进制使用 `kilobyte`、`megabyte`、`gigabyte`。CSS 换算基准为 1 rem 对应 16 px。
- JSON 格式化与压缩保留数字原文、转义、字段顺序和重复键。排序、路径和数据模型需要唯一字段名。格式化输出最多 2 MiB，路径列表最多 150 条。模型样本最多 128 KiB、24 层、2048 个字段。模型由输入样本推断，需核对实际数据中的可选字段和取值范围。
- 自动时间戳模式将绝对值小于 100 亿的整数按秒解释，其余按毫秒。较早的毫秒时间戳请使用明确的毫秒模式。无时区日期按本地时间解释，时区有歧义时请加上偏移量。
- `timestamp_summary(input, target, world)` 返回同一时刻的完整文本和可单独复制的各项。桌面端反向转换保留所选的秒或毫秒单位。JSON 模式 0 和 1 对应格式化与压缩，3 和 4 对应转义与反转义。
- `qr_png(text)` 生成普通二维码，`qr_png_for(input, extra, mode)` 支持所有模式。`run` 在此工具返回摘要。Wi-Fi 二维码采用 [ZXing 网络配置格式](https://github.com/zxing/zxing/wiki/Barcode-Contents#wi-fi-network-config-android-ios-11)，二维码内包含原始网络凭据。宿主应隐藏密码和 HMAC 密钥输入并避免写入历史。
- `read_qr_png_or_jpeg(bytes)` 在内存中识别单个 UTF-8 文本二维码，支持透明底和反色。请在工作线程调用。图片上限为 32 MiB、3200 万像素、单边 16384 像素。超过 800 万像素时先缩小再扫描。多个可识别的码会返回错误，请裁剪后重试。
- 桌面端「编码与解码」默认选择 Base64 编码。模式 4/5、6/7、8/9、10/11 分别对应 Base64、URL、Hex、Unicode 的编码和解码。反向转换使用完整结果，解码输出须为有效的 UTF-8 文本。摘要和 HMAC 不支持反向转换。
- UUID 模式的输入为数量，留空生成 1 个，最多生成 1000 个。SHA-1 和 MD5 仅用于兼容旧校验值。
- 文本比较每段最多 20,000 行。对耗时较长的输入，比较算法在达到时间预算后可能合并较大的变更块。
- `color_rgba(input)` 返回可供色块显示的 8 位 RGBA 值。透明背景先与白色合成，再按 [WCAG 2.2](https://www.w3.org/WAI/WCAG22/Understanding/contrast-minimum.html) 计算实际显示颜色的对比度。

## 验证

在工作区根目录运行以下命令。

```powershell
cargo test -p rtools-tools -j 2
cargo clippy -p rtools-tools -j 2 --all-targets -- -D warnings
cargo fmt -p rtools-tools -- --check
```
