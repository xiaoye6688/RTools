"""查找本仓库同一提交已通过测试的四组构建产物。没有可用产物时走完整构建。"""

import json
import os
import subprocess
import sys

from release import DEVICES

BUILD_BRANCH = "main"


def api(endpoint):
    return json.loads(subprocess.check_output(["gh", "api", endpoint], timeout=20))


def find_run(repo, sha, version):
    actions = f"repos/{repo}/actions"
    runs = api(f"{actions}/workflows/rust-desktop.yml/runs"
               f"?branch={BUILD_BRANCH}&event=push&status=success&head_sha={sha}")["workflow_runs"]
    # 不使用 PR、其他仓库、其他分支或只碰巧版本号相同的构建。
    run = next((r for r in runs if r["event"] == "push" and r["head_branch"] == BUILD_BRANCH
                and r["head_sha"] == sha and r["head_repository"]["full_name"] == repo
                and r["path"] == ".github/workflows/rust-desktop.yml"
                and r["status"] == "completed" and r["conclusion"] == "success"), None)
    if run is None:
        return None

    run_id = int(run["id"])
    root = f"{actions}/runs/{run_id}"
    platforms = {platform for platform, _ in DEVICES.values()}
    succeeded = {j["name"] for j in api(f"{root}/jobs")["jobs"] if j["conclusion"] == "success"}
    if not all(f"Build / {p}" in succeeded for p in platforms):
        return None
    if not all(any(name.startswith(f"Test / {os_name}-") for name in succeeded)
               for os_name in ("windows", "macos")):
        return None

    expected = {f"rtools-{version}-{p}" for p in platforms}
    artifacts = api(f"{root}/artifacts")["artifacts"]
    available = {a["name"] for a in artifacts if not a["expired"] and a["size_in_bytes"] > 0}
    if len(artifacts) == len(expected) and available == expected:
        return run_id
    return None


def main():
    try:
        run_id = find_run(os.environ["GITHUB_REPOSITORY"], os.environ["GITHUB_SHA"],
                          os.environ["VERSION"])
    except (subprocess.SubprocessError, OSError, ValueError, KeyError, TypeError) as error:
        print(f"查询历史构建失败，回退到完整构建。{error}", file=sys.stderr)
        return
    if run_id:
        print(f"复用已验证的构建 {run_id}，发布前重新校验文件。", file=sys.stderr)
        print(f"run_id={run_id}")
    else:
        print("未找到匹配的完整产物，执行测试和构建。", file=sys.stderr)


if __name__ == "__main__":
    main()
