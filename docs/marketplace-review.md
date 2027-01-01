# RTools 插件市场审核与发布

[插件投稿与本地预演](../marketplace/README.md) · [工作流](../.github/workflows/marketplace.yml) · [运行记录](https://github.com/xiaoye6688/RTools/actions/workflows/marketplace.yml)

插件投稿的 PR 和向 `main` 的普通推送只运行只读预检。合并投稿后，仓库所有者手动发起审核，批准的版本才会出现在市场目录中。插件上架不需要给桌面应用打 Tag。

## 首次启用

1. 将审核工作流、打包工具和示例纳入 `main`，确认仓库公开可读且允许 GitHub Actions 在发布作业中写入 `marketplace` 分支。保持其他作业只读。
2. 人工核对示例的代码、元数据和权限。三个示例为 `ascii-uppercase`、`tag-dedupe`、`text-stats`，WASM 源码见[英文转大写示例](../crates/wasm/examples/ascii-uppercase/plugin.wat)。记录对应 `main` 提交的完整 40 位小写 SHA。
3. 仓库所有者 `xiaoye6688` 进入 **Actions → RTools Plugin Marketplace → Run workflow**。分支选 `main`，操作选 `bootstrap`，`commit` 填刚才核对的 SHA，其他输入保持默认。
4. 流程成功后检查 [marketplace 分支](https://github.com/xiaoye6688/RTools/tree/marketplace)、[公开目录](https://raw.githubusercontent.com/xiaoye6688/RTools/marketplace/catalog.json) 和客户端插件市场。首次运行会创建独立分支，且只批准上述三个示例并设为推荐。已经存在的市场无法再次初始化。

也可以跳过示例，首次直接执行 `approve` 批准单个投稿。建站前无法执行拒绝、下架或重建。首次将工作流引入仓库时，基线分支还没有审核器。应先由维护者审核并部署基础设施，再接收第三方投稿。

## 审核一个版本

1. 作者使用[插件投稿模板](../.github/PULL_REQUEST_TEMPLATE/plugin.md)发起 PR，仅提交 `marketplace/plugins/<id>/` 下的候选文件。审核者查看 **Validate plugin submissions** 输出的待审核版本与内容摘要。PR 使用基线分支的审核程序，静态读取候选清单、JS 和 WASM，不执行投稿程序。
2. 对照作者提供的源码和许可证，核实原作者对同 ID 更新的授权，检查外部依赖、权限变更、数据处理和更新日志。对二进制投稿比对源码构建结果，使用隔离测试环境验证需要的功能。看不清行为、来源存疑或包含敏感信息时请在 PR 阶段要求修改或关闭投稿。
3. 合并投稿后核对 `main` 上最终文件并复制完整 SHA。提交者自带的 `marketplace/approved/` 文件只供本地预演，所有线上流程都忽略这些文件。待审更新不会替换已上架版本。
4. 仓库所有者在上述工作流选择 `main`、填入已核对的 `commit`，按下表操作。操作与该次提交绑定，发布前会复查远端 `main`。如果分支前进，请重新核对后发起新工作流。
5. 点击 **Apply reviewed marketplace changes** 查看发布结果，并用客户端刷新核对版本。公开目录和包受网络缓存影响，可能有短暂延迟。

| 操作 | 输入 | 效果 |
| --- | --- | --- |
| `approve` | 插件 ID，可勾选 `featured` | 批准该版本并上架。更新时保留历史 ZIP，权限变化需复核 |
| `reject` | 插件 ID 和公开原因 | 记录拒绝该候选版本的原因，保持已上架版本不变 |
| `withdraw` | 插件 ID 和公开原因 | 从目录撤下当前上架版本，源码已删除时仍可下架 |
| `rebuild` | 插件 ID、原因留空 | 校验并重建上一份已发布目录，不引入未批准投稿 |
| `bootstrap` | 插件 ID、原因留空 | 仅首次启用时可用，见上文 |

拒绝和下架原因会公开保存，限 1～200 个可打印字符，避免写入密钥、个人信息和敏感细节。只有 `approve` 可以手动勾选推荐。相同版本不得替换包或修改元数据。已发布的 ID 不允许改用其他运行时或回退版本。修复线上问题时请提交更高版本。

## 核对审计记录与恢复

市场分支根目录下各项内容的用途如下。

| 路径 | 用途 |
| --- | --- |
| `catalog.json` | 客户端读取的已上架插件目录 |
| `packages/<id>/<version>.zip` | 确定性生成，文件长度和 SHA-256 见目录 |
| `approved/<id>.json` | 最近一次人工决定及内容摘要，含当前被拒绝的候选版或下架记录 |
| `reviews/<run_id>.json` | 每次审核决定的审核者、提交、决定和对应工作流链接，重建不增加审核记录 |
| `history.json` | 含已下架 ID 的历史版本及摘要，防止同版换包或降级 |

下架只影响市场目录。旧 ZIP 的已知地址仍可访问，已安装的插件也不会被远程删除。请勿通过普通下架处理泄密事件。

工作流串行部署，校验成功后只对 `marketplace` 做单次快进推送。发现并发变更、同版不同内容、旧包损坏或分支历史缺失时中止。检查分支状态与日志，先恢复可信历史再重新发起审批。被取消或失败的人工审批请重新使用 **Run workflow**，不得重放旧审批。手动重建时若目录和包未改变，将跳过推送。

## 信任边界

- 本流程信任主仓库受维护者审核的 `main`、市场分支历史和 GitHub Actions。仓库管理员需限制直接写入两条分支的权限，禁止强推和删除，尤其要审核工作流与 `packaging/` 下的改动。不能把可任意修改工作流或市场分支的写权限交给不受信任的投稿人。
- 市场工作流默认只授予 `contents: read`。只有仓库所有者在 `main` 上新发起的 `workflow_dispatch` 才能运行具有 `contents: write` 权限的发布作业，包括手动重建。审核脚本再次校验事件、仓库、分支、初始发起者、当前发起者、运行次数和提交。GitHub 的[重新运行身份说明](https://docs.github.com/en/actions/how-tos/manage-workflow-runs/re-run-workflows-and-jobs)解释了两种发起者的区别。
- 审核记录用于追溯，包摘要用于检查内容一致性。它们不提供独立的作者代码签名，也无法替代人工代码和运行行为审查。
