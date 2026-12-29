# 向 RTools 插件市场投稿

独立市场接受 RTools 声明式 JavaScript 插件和 ABI 1 文本 WASM 插件。工具仅使用 Python 3.11+ 标准库。投稿和预检时不会执行插件，不需要提供账号令牌。

## 先试用现有项目

在 RTools 标准版的「我的插件」中打开 JS 目录或 WASM 目录，将示例文件夹复制进去，去掉只用于投稿的 `listing.json`，刷新后手动运行。避免覆盖同名的手动安装或市场版本。

| 示例 | 输入 | 预期 |
| --- | --- | --- |
| [标签去重](plugins/tag-dedupe/) | 苹果，香蕉，苹果 | 保留两项，选择「准备复制」后由用户确认复制 |
| [字数统计](plugins/text-stats/) | Hello 世界 | 全部字符 8，非空白字符 7，汉字 2，英文单词 1 |
| [英文转大写](plugins/ascii-uppercase/) | Hello 世界 | HELLO 世界 |

可参考 [RTools 声明式 JS 指南](../crates/plugins/README.md)和 [WASM 文本接口及示例源文件](../crates/wasm/README.md)。uTools 文本插件目前仅支持本地导入。想向市场投稿，请先按 RTools 清单和 `@rtools/declarative-ui` 接口改写，或使用 WASM 文本接口。本市场不支持 Electron 网页插件、Node.js 模块或原生组件。

## 投稿步骤

1. 在自己的仓库副本中复制一个示例，在 `marketplace/plugins/<id>/` 下创建一个独立目录。更新时继续使用原 ID 和运行时，修改版本号并写清变化。
2. 完成下面两份 JSON 和入口文件。检查所有依赖的授权，移除个人信息、账号和密钥。WASM 投稿请在 PR 提供源码链接和可复现的构建步骤。
3. 在本机 RTools 上验证实际使用场景，再运行下方命令。静态校验仅验证文件格式、路径、元数据、权限与版本等条件。
4. [新建投稿 PR](https://github.com/xiaoye6688/RTools/compare?expand=1&template=plugin.md)，将自己的分支与上游 main 比较。只提交 `marketplace/plugins/<id>/` 中的文件，填写用途、权限、作者和测试结果。不要提交生成的 ZIP 或修改审核记录。
5. PR 通过并合并后，维护者还会独立审核对应的提交。审核结果、拒绝原因和下架流程见[线上审核说明](../docs/marketplace-review.md)。审核通过的版本会出现在 RTools 插件市场。

### 目录契约

- ID 必须与目录名一致，使用 1～64 个小写英文字母、数字、短横线或下划线，排除 Windows 保留设备名。
- 文件、目录名使用 ASCII 字母、数字、下划线、连字符或点。禁止首尾点号、连续点、大小写冲突、符号链接和重解析点。路径单段最多 128 字节，总长最多 512 字节，最多 5 层子目录和 512 个条目。
- 文本文件统一使用 UTF-8 和 LF，JSON 必须是对象，不允许额外或重复字段。版本号为 `X.Y.Z`，三段为不带多余前导零的 32 位无符号整数。发布后同版的脚本、清单和市场元数据保持不变，修改请升版。
- `plugin.json` 必须提供 `id`、`name`（1～64 字符）和 `description`（1～256 字符），其余字段取决于运行时。
  - JS 还需要 `version`、`entry`、`permissions`。清单最多 128 KiB，入口形如 `index.js` 或 `dist/index.js`，不带 `./`。仅允许同一入口目录及其子目录内最多 64 个非空 `.js` 文件，合计最多 2 MiB。权限列表填 `[]` 或 `["clipboard"]`，复制须由用户确认。版本号与市场信息一致。
  - WASM 只再添加整数 `abi` 并设为 1，清单最多 8 KiB。仅允许一个不超过 2 MiB 的 `plugin.wasm`。版本写在 `listing.json`。打包器检查模块文件头，接口和功能由运行时及审核者验证。
- `listing.json` 最多 8 KiB，不会放进 ZIP。必填 `author`（1～64 字符）、`category`（1～24 字符）、`version` 和 `changelog`（1～512 字符）。名称和说明等文本必须可打印且首尾无空白。

### 本地预检与打包

从项目根目录执行。Windows 可把 `python3` 换成 `py -3`。

```sh
# 用实际插件 ID 替换 tag-dedupe。导出 ZIP 并打印包摘要和审核摘要。
python3 -B packaging/marketplace prepare tag-dedupe --output target/candidate

# 校验当前工作区所有投稿。待审核内容不会上架。
python3 -B packaging/marketplace check

# 运行发布工具的离线测试。
python3 -B -m unittest discover -s packaging -p 'test_marketplace*.py'
```

候选包位于 `target/candidate/packages/<id>/<version>.zip`。若同名文件已存在，请选择新目录。ZIP 条目固定排序、时间、权限和存储方式。相同输入生成相同字节。包摘要只覆盖 ZIP，审核摘要还绑定原始 `listing.json`，改动任一项都需重新审核。

## 维护者本地预演

以下命令只操作本机文件，无法让插件在线上架。主仓库 `marketplace/approved/` 是三款示例的离线审核样例。正式审核记录由线上工作流从独立的市场分支读取，投稿 PR 无权修改。

```sh
# 生成示例站点，输出必须为新目录或空目录。
python3 -B packaging/marketplace build --output target/market-v1

# 将练习用副本放在 target 下，避免改动仓库内的审核样例。
python3 -B -c "import shutil; shutil.copytree('marketplace', 'target/review')"

# 新增插件或给已有的插件升版后，验证候选包并明确批准。
python3 -B packaging/marketplace --root target/review check --previous target/market-v1
python3 -B packaging/marketplace --root target/review approve tag-dedupe --featured --previous target/market-v1
python3 -B packaging/marketplace --root target/review build --previous target/market-v1 --output target/market-v2
```

- 拒绝新投稿或更新时，使用 `reject <id> --reason "公开原因" --previous <旧站点>`。拒绝更新时上一版继续上架。要移除已上架版本，使用 `withdraw <id> --reason "公开原因" --previous <旧站点>`。下架不删除用户安装的副本。ID 以短横线开头时请把选项写在 ID 前，并用 `--` 分隔 ID。
- 首次发布后必须把上一版完整站点作为 `--previous` 输入。新站点的 `catalog.json` 仅包含在售插件，按审批时间倒序排列。`history.json` 保存每个 ID 最新的已发布版本和摘要，包括已下架记录，用于阻止降级、同版换包和运行时替换。单独保留练习副本中的 `approved/` 即可继续维护本地审核状态。
- 如果更新仍在审核、被拒绝或候选目录被移除，生成器校验并沿用原先在售的包。缺少旧包、旧包损坏或摘要不一致时停止发布，保留原站点。
