"""RTools 市场的离线预检、打包和审核入口。无需外部依赖或 Git 权限。"""

import argparse
from pathlib import Path
import sys

# 从仓库根目录或临时检出目录直接运行 python3 -B packaging/marketplace。
HERE = Path(__file__).resolve().parent
sys.path.insert(0, str(HERE.parent))
from marketplace.catalog import assemble, decide, publish, write_package
from marketplace.submission import Candidate, encode


def command():
    parser = argparse.ArgumentParser(description=__doc__)
    parser.add_argument("--root", type=Path, default=HERE.parents[1] / "marketplace")
    actions = parser.add_subparsers(dest="command", required=True)
    prepare = actions.add_parser("prepare", help="检查单个投稿并导出候选包和预览信息")
    prepare.add_argument("id")
    prepare.add_argument("--output", type=Path, required=True)
    check = actions.add_parser("check", help="静态检查，不写文件")
    build = actions.add_parser("build", help="生成已审核的市场目录")
    build.add_argument("--output", type=Path, required=True)
    for action in [check, build]:
        action.add_argument("--previous", type=Path)
    for op in ["approve", "reject", "withdraw"]:
        action = actions.add_parser(op)
        action.add_argument("id")
        action.add_argument("--previous", type=Path, required=op == "withdraw")
        if op == "approve":
            action.add_argument("--featured", action="store_true")
        else:
            action.add_argument("--reason", required=True)
    return parser.parse_args()


def main():
    args = command()
    if args.command == "prepare":
        candidate = Candidate.read(args.root, args.id)
        write_package(args.output, candidate.row, candidate.payload)
        print(encode(dict(candidate.row, source=candidate.source)).decode("utf-8"))
    elif args.command == "check":
        count = assemble(args.root, args.previous, None)
        print(f"检查通过，当前可发布 {count} 个插件")
    elif args.command == "build":
        count = publish(args.root, args.previous, args.output)
        print(f"已生成目录，共 {count} 个插件")
    else:
        result = decide(args.root, args.id, args.command, previous=args.previous,
                        featured=getattr(args, "featured", False), reason=getattr(args, "reason", ""))
        print(encode(result).decode("utf-8"))


if __name__ == "__main__":
    try:
        main()
    except (OSError, ValueError, TypeError, KeyError, RecursionError) as error:
        raise SystemExit(f"市场操作失败，{error}") from None
