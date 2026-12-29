"""只为能够确认的纯插件投稿跳过桌面任务。比较失败时保留完整构建。"""

import os
import re
import subprocess
import sys


def submissions_only(env):
    if env.get("GITHUB_EVENT_NAME") not in ("push", "pull_request") or env.get("GITHUB_REF_TYPE") != "branch":
        return False
    base, head = env.get("BASE_SHA", ""), env.get("GITHUB_SHA", "")
    if not all(re.fullmatch("[a-f0-9]{40}", sha) and sha != "0" * 40 for sha in (base, head)):
        return False
    # 比较整个事件范围，不只检查最后一次提交。重命名按删除和新增分别判定。
    # 浅检出缺少 before 时直接回退，绝不以 HEAD^ 替代未知起点。
    try:
        changed = subprocess.check_output(
            ["git", "diff", "--name-only", "--no-renames", "--ignore-submodules=none",
             "-z", base, head, "--"], stderr=subprocess.PIPE, timeout=15,
        )
    except (OSError, subprocess.SubprocessError):
        print("无法确认全部改动路径，执行完整桌面构建。", file=sys.stderr)
        return False
    return changed.endswith(b"\0") and all(
        path.startswith(b"marketplace/plugins/") for path in changed[:-1].split(b"\0")
    )


if __name__ == "__main__":
    if submissions_only(os.environ):
        print("本次仅变更插件投稿，保留发布规则、项目结构及 Python 测试。", file=sys.stderr)
        print("submissions_only=true")
    else:
        print("submissions_only=false")
