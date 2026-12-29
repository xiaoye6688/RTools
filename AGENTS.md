# RTools 开发约定

适用于整个工作区，包括所有 crate、测试、示例、打包脚本和工作流。先阅读目标模块和相邻测试，再决定改动落点。模块索引、调用路径和设计依据见[架构说明](docs/architecture.md)。

## 文件和函数的上限

| 对象 | 常规目标 | 硬上限 |
| --- | --- | --- |
| 单个手写源码、配置、脚本或文档 | 150～300 行，简单模块可以更短 | **450 个物理行** |
| Rust 函数、方法、测试函数 | 单一职责，通常 10～40 行 | **120 行，按 Clippy 的 `too_many_lines` 口径** |

- 第 451 行即超限。文件计入空行、注释、属性、内联测试和没有换行符的末行。Windows 的 CRLF 算一次换行。`build.rs`、示例、集成测试和平台专用源码同样受限。
- `packaging/check_layout.py` 检查 Git 已跟踪文件和未被忽略的新文件。范围见脚本的 `SUFFIXES`。引入新源码类型时同步扩充清单。自动生成的锁文件、许可证正文、图标、编译产物和二进制样例不计入。
- 函数上限由根目录 `clippy.toml` 和 CI 的 `-D clippy::too_many_lines` 执行。函数计数与文件物理行计数不同。超过 60 行先检查是否混合了准备数据、决策、执行和结果处理。
- 文件超过 300 行时，新增独立职责优先放到子模块。达到 400 行先确定拆分边界，再继续扩展。预计超过 450 行时本次改动必须完成拆分。
- 禁止为了过检查压缩排版、删除必要注释或测试、用 `include!` 拼接源码、加 lint 豁免或提高阈值。不要创建 `part1.rs`、`part2.rs` 等按行号切片的文件。

## 新代码放在哪里

| 改动类型 | 首选位置 |
| --- | --- |
| 进程入口、选择插件实现、工作进程入口 | `src/main.rs`，保持薄入口 |
| 启动和订阅、窗口、页面导航 | `src/launcher/startup.rs`、`hub.rs`、`navigation.rs` |
| 跨面板消息、搜索、固定项、工具协调 | `src/launcher/actions.rs` 分发，具体处理在 `actions/{search,pins,panels}.rs` |
| 超级面板、划词和翻译 | 会话与配置放 `src/launcher/super_panel/`，平台选区放 `crates/desktop/src/selection/`，翻译协议放 `crates/translate/`，密钥仅通过 `rtools_utilities::credentials` 读写 |
| 搜索结果组合、网格、菜单、固定项编辑 | `src/launcher/library.rs`、`views/`、`context_menu.rs`、`pin_editor.rs` |
| 新工具的名称、稳定 ID、别名和图标 | `crates/builtin/`，沿用 `tool:<id>`，保留已有 ID 的兼容性 |
| 可复用的计算、转换、格式化 | `crates/tools/src/<功能>.rs`，在 `lib.rs` 接入 `run`、`modes`、`hint` |
| 共用工具输入输出界面 | `src/toolkit.rs` 和 `src/toolkit/`，专有状态和交互放到对应面板 |
| 独立面板 | `src/<功能>.rs`，子模块放 `src/<功能>/`，参考 `organizer`、`productivity` |
| 主题与共享控件、共享阻塞任务 | `src/style.rs`、`src/task.rs`，单个面板专用代码留在面板内 |
| 插件管理界面、仅 WASM 的精简界面 | `src/plugins/`、`src/native_plugins/`，运行时和市场协议各归对应 crate |
| 插件运行与市场发布 | uTools 本地适配放 `crates/plugins/src/utools*`，市场客户端放 `crates/market/`，投稿放 `marketplace/plugins/<id>/`，审核和打包放 `packaging/marketplace/` |
| 平台调用、持久化、搜索引擎等能力 | 优先复用 `crates/<能力>/src/`，见[功能库索引](docs/architecture.md#功能库) |
| 安装包、版本与发布校验 | `packaging/<平台>/`、`packaging/`。CI 编排在 `.github/workflows/` |

## 模块和依赖

1. 从最近的功能模块开始。父文件 `foo.rs` 声明 `mod view;` 等子模块，实现在 `foo/view.rs`。新增模块使用蛇形命名，沿用同名文件与目录的结构。只创建有实际职责的文件。
2. 先按业务拆，再按变化原因拆。面板入口保留 `Panel`、`Msg` 和生命周期。输入处理放 `update.rs`，绘制放 `view.rs`，文件读写或耗时工作放 `files.rs`、`job.rs` 或语义更具体的模块。大视图按工具栏、列表、详情、编辑区拆成方法，再按需移入子模块。
3. 根包 `rtools` 负责 Iced 与功能库的适配。功能 crate 不得反向依赖根包，也不得直接依赖 `iced` 或 `iced_*`。跨库传递领域数据和错误，保持单向依赖。只有需要独立复用、隔离平台依赖或单独构建测试的能力才考虑新 crate。
4. 业务规则只保留一份。点击、快捷键、菜单和拖放复用同一个操作入口。面板只处理自己的消息，跨窗口跳转、权限和结果转发交给启动器。
5. 默认私有，子模块按需用 `pub(super)`、`pub(in crate::模块)` 或 `pub(crate)`。公共 API 说明用途、失败条件和副作用。生产代码优先显式导入，测试可用 `use super::*;`。
6. 平台差异收敛在所属 crate 的平台模块，用 `#[cfg]` 隔离导入和实现。遵守主线程约束。新 `unsafe` 块就近写明 `SAFETY`、对象生命周期和释放条件。

## 方法和消息

- 名称说明动作和对象，例如 `apply_catalog`、`save_image`。查询用 `&self`，修改状态用 `&mut self`，无状态计算用普通函数。优先借用 `&str`、`&Path`、切片。异步任务确需所有权时再移动或克隆。
- 一次只做一个可描述的操作。参数超过 5 个或有多个含义不清的布尔值时，优先用有名称的参数结构体或枚举。先用守卫或提前返回处理无效状态，再写正常路径。
- `view` 只根据状态构建控件并产生消息。`update` 匹配消息、改变状态、返回 `Task<Msg>`。把较大的 match 分支提取成有类型参数的处理方法。交互事件不得在绘制过程中触发写盘或联网。
- 大文件、插件运行、解压和其他阻塞操作离开 UI 线程。普通同步任务复用 `crate::task::blocking`。需要超时、取消、进度或回滚时在对应功能模块单独处理。请求可能重叠时携带版本号或任务标识，拒绝旧结果覆盖新输入。
- 用 `Option` 表达正常缺失，用 `Result` 表达失败。优先用 `?` 传播，在能说明上下文的位置处理错误。用户输入、网络和文件错误不得直接 `unwrap()`。不可恢复的不变量需写明原因。
- 新增读写操作明确大小、路径和覆盖策略。保留用户已有文件与损坏数据。插件发现和预览不得自动执行第三方代码。日志、测试夹具和截图不得泄露用户内容、凭据或本机路径。

## 测试与交付

- 小型单元测试可置于文件末尾的 `#[cfg(test)]` 模块。测试较多时用 `#[cfg(test)] mod tests;` 和 `foo/tests.rs`，按场景继续拆分。跨公共 API 或工作进程的测试放在对应包的 `tests/`。修复缺陷时补上能复现问题的用例。
- 结构调整保留行为、测试场景和已有数据格式。涉及功能开关时验证标准版与 `--no-default-features`。窗口与交互变化执行 [README 的隔离自检](README.md#运行隔离测试)。本机没有运行的平台需写明验证范围。
- 在仓库根目录运行以下检查。使用稳定版 Rust、Clippy、rustfmt、Git 和 Python 3.11+。Windows 可用 `py -3` 替代 `python3`。

```sh
# 文件上限、依赖方向和发布规则
python3 -B packaging/check_layout.py
python3 -B -m unittest discover -s packaging -p 'test_*.py'

# 格式、函数上限和两种构建配置
cargo fmt --all -- --check
cargo clippy --locked --workspace --all-targets -- -D warnings -D clippy::too_many_lines
cargo clippy --locked -p rtools --all-targets --no-default-features -- -D warnings -D clippy::too_many_lines
cargo test --locked --workspace
cargo test --locked -p rtools --no-default-features
```

- 新增目录、功能库、构建步骤或规则时同步更新相应说明和检查脚本。区分本地测试、交叉编译、远端 CI、安装验证与正式发布。
- 未获用户明确指示时，Git 只读。不要暂存、提交、切换或删除分支、回滚、推送、打标签或发布。保留用户和其他任务的未提交修改。
