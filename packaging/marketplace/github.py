"""GitHub Actions 专用。PR 仅校验，线上审批记录只从独立市场分支读取。"""

from dataclasses import dataclass
import json
import os
from pathlib import Path
import re
import shutil
import subprocess
import sys
from tempfile import TemporaryDirectory


# 即使在只读 PR 运行器中也仅导入基线分支的规则，候选目录不会加入 Python 路径。
if __name__ == "__main__":
    sys.path.insert(0, str(Path(__file__).resolve().parents[1]))
from marketplace import catalog
from marketplace.submission import check_id, directory, require


REPO = "xiaoye6688/RTools"
REMOTE = f"https://github.com/{REPO}.git"
EXAMPLES = ("ascii-uppercase", "tag-dedupe", "text-stats")


@dataclass(frozen=True)
class Review:
    action: str
    targets: tuple = ()
    featured: bool = False
    reason: str = ""


def authorize(env):
    """仅明确的人工 dispatch 能更改审核状态。每次审批重新核对 SHA 并拒绝重跑。"""
    require(env.get("GITHUB_REPOSITORY") == REPO and env.get("GITHUB_REF") == "refs/heads/main",
            "仅接受主仓库 main 分支")
    if env.get("GITHUB_EVENT_NAME") == "push":
        return Review("rebuild")
    owner = REPO.split("/")[0]
    require(env.get("GITHUB_EVENT_NAME") == "workflow_dispatch"
            and env.get("GITHUB_ACTOR") == owner and env.get("GITHUB_TRIGGERING_ACTOR") == owner
            and env.get("GITHUB_RUN_ATTEMPT") == "1", "需要仓库所有者重新发起审核")
    commit = env.get("REVIEW_COMMIT", "")
    require(re.fullmatch("[0-9a-f]{40}", commit) and commit == env.get("GITHUB_SHA"),
            "审核提交与工作流提交不符，请重新核对 main")
    action = env.get("REVIEW_ACTION")
    plugin = env.get("REVIEW_PLUGIN", "")
    reason = env.get("REVIEW_REASON", "").strip()
    featured = env.get("REVIEW_FEATURED") == "true"
    require(action in {"rebuild", "approve", "reject", "withdraw", "bootstrap"}, "未知审核操作")
    require(not featured or action == "approve", "仅批准插件时可勾选推荐")
    if action in {"rebuild", "bootstrap"}:
        require(not plugin and not reason, "初始化或重建时需留空插件 ID 和原因")
        return Review(action, EXAMPLES if action == "bootstrap" else ())
    check_id(plugin)
    if action in {"reject", "withdraw"}:
        require(0 < len(reason) <= 200 and reason.isprintable(), "必须填写 1～200 字的公开原因")
    else:
        require(not reason, "批准时请留空原因")
    return Review(action, (plugin,), featured, reason)


def clone_market(site):
    """分支不存在和网络失败须区分，历史缺失时禁止覆盖旧站点。"""
    branch = "refs/heads/marketplace"
    ref = subprocess.check_output(["git", "ls-remote", REMOTE, branch], text=True).strip()
    if not ref:
        subprocess.run(["git", "init", "-q", "--initial-branch=marketplace", str(site)], check=True)
        subprocess.run(["git", "-C", str(site), "remote", "add", "origin", REMOTE], check=True)
        return False
    subprocess.run(["git", "clone", "-q", "--single-branch", "--no-tags", "--depth=1",
                    "--branch=marketplace", REMOTE, str(site)], check=True)
    current = subprocess.check_output(["git", "-C", str(site), "rev-parse", "HEAD"], text=True)
    require(ref == f"{current.strip()}\t{branch}", "市场分支已变化，请稍后重试")
    return True


def load_reviews(site, work):
    directory(site)
    for name in ("catalog.json", "history.json"):
        path = site / name
        require(path.is_file() and not path.is_symlink(), f"已发布站点缺少正常的 {name}")
    for name in ("approved", "reviews", "packages"):
        base = site / name
        require(not base.is_symlink(), "已发布站点包含链接")
        if base.exists():
            require(all(not path.is_symlink() for path in directory(base).rglob("*")),
                    "已发布站点包含链接")
    shutil.copytree(directory(site / "approved"), work / "approved")


def candidates(source, work, targets):
    """不复制主仓库内任何审批文件。只处理本轮选中的候选目录。"""
    folder = work / "plugins"
    folder.mkdir()
    if targets == ():
        return
    plugins = directory(directory(source) / "plugins")
    paths = plugins.iterdir() if targets is None else (plugins / key for key in targets)
    for path in paths:
        # 不跟随插件包中的链接，由校验器统一拒绝。
        shutil.copytree(directory(path), folder / path.name, symlinks=True)


def apply_review(work, previous, review):
    require(review.action != "bootstrap" or not previous, "已有市场无法再次初始化")
    for key in review.targets:
        if review.action == "withdraw":
            require(previous, "市场尚未建立")
        catalog.decide(
            work, key, "approve" if review.action == "bootstrap" else review.action,
            previous=previous, reason=review.reason,
            featured=review.featured or review.action == "bootstrap",
        )


def add_audit(site, review, env):
    """保留每一次人工决定及完整内容摘要。审计记录不从候选仓库读取。"""
    run = env.get("GITHUB_RUN_ID", "")
    require(re.fullmatch("[0-9]+", run), "缺少审核任务编号")
    records = {key: json.loads((site / "approved" / f"{key}.json").read_bytes())
               for key in review.targets}
    payload = {"actor": env["GITHUB_ACTOR"], "commit": env["GITHUB_SHA"], "action": review.action,
               "records": records, "workflow": f"https://github.com/{REPO}/actions/runs/{run}"}
    audit = site / "reviews"
    audit.mkdir(exist_ok=True)
    with (audit / f"{run}.json").open("x", encoding="utf-8", newline="\n") as fp:
        json.dump(payload, fp, indent=2, ensure_ascii=False, sort_keys=True)
        fp.write("\n")


def overlay(site, output, reviews):
    """仅覆盖生成的索引和审批记录。保留历史包，绝不替换同路径的其他字节。"""
    for package in (output / "packages").glob("*/*.zip"):
        target = site / package.relative_to(output)
        if target.exists():
            require(target.read_bytes() == package.read_bytes(), "禁止覆盖历史版本的插件包")
        else:
            target.parent.mkdir(parents=True, exist_ok=True)
            shutil.copyfile(package, target)
    for name in ("catalog.json", "history.json"):
        shutil.copyfile(output / name, site / name)
    shutil.copytree(reviews, site / "approved", dirs_exist_ok=True)


def process(source, site, exists, mode, env):
    """生成一次性工作区。函数没有 Git 写入操作，出现错误由 Actions 丢弃整个工作区。"""
    require(mode in {"check", "stage"}, "未知运行模式")
    review = authorize(env) if mode == "stage" else None
    previous = site if exists else None
    with TemporaryDirectory() as tmp:
        work = Path(tmp)
        if exists:
            load_reviews(site, work)
        if review is None:
            candidates(source, work, None)
            catalog.assemble(work, previous, None)
            return
        if not exists and review.action == "rebuild":
            require(env.get("GITHUB_EVENT_NAME") == "push", "请先执行 bootstrap 或 approve")
            print("尚未建立市场，等待维护者首次批准插件。")
            return
        # 下架时不读取候选源码。其他未审核、被拒绝或已删除的投稿均沿用线上记录。
        candidates(source, work, () if review.action == "withdraw" else review.targets)
        apply_review(work, previous, review)
        output = work / "site"
        catalog.publish(work, previous, output)
        overlay(site, output, work / "approved")
        if review.targets:
            add_audit(site, review, env)


def main():
    mode, = sys.argv[1:]
    if mode == "stage":
        authorize(os.environ)
        head = subprocess.check_output(["git", "-C", "source", "rev-parse", "HEAD"], text=True)
        require(head.strip() == os.environ["GITHUB_SHA"], "待审核源目录与指定提交不符")
    site = Path("site").absolute()
    process(Path("source/marketplace").absolute(), site, clone_market(site), mode, os.environ)


if __name__ == "__main__":
    try:
        main()
    except (ValueError, OSError, TypeError, KeyError, RecursionError, subprocess.CalledProcessError) as error:
        raise SystemExit(f"插件市场校验或发布已停止，{error}") from error
