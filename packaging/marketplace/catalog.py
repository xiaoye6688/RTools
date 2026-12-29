"""插件审核与发布。候选项、审核记录和上一次在售的快照彼此独立。"""

from hashlib import sha256
from pathlib import Path
import re
import tempfile
import time

from .submission import (
    Candidate, MAX_CATALOG, MAX_PACKAGE, MAX_PLUGINS, check_id, directory, encode,
    label, parse, read_file, require, version,
)


def package_path(row):
    plugin_id = check_id(row["id"])
    version(row["version"])
    return Path("packages") / plugin_id / (row["version"] + ".zip")


def document(root, filename, kind):
    obj = parse(read_file(directory(root) / filename, MAX_CATALOG))
    require(type(obj.get("schema")) is int and obj["schema"] == 1
            and isinstance(obj.get("plugins"), kind), f"{filename} 格式错误")
    return obj["plugins"]


def old_site(previous):
    if previous is None:
        return {}, {}
    history = document(previous, "history.json", dict)
    for key, record in history.items():
        check_id(key)
        version(record["version"])
        require(record["runtime"] in ("wasm", "js") and type(record["time"]) is int
                and re.fullmatch("[0-9a-f]{64}", record["source"]), "历史记录格式错误")
    active = {}
    for row in document(previous, "catalog.json", list):
        key = check_id(row["id"])
        require(key not in active and key in history and all(
            row[field] == history[key][field] for field in ("version", "sha256", "runtime")
        ), f"{key} 在售记录和历史不一致")
        active[key] = row
    return history, active


def previous_package(previous, row):
    rel = package_path(row)
    directory(previous / "packages")
    data = read_file(directory(previous / rel.parent) / rel.name, MAX_PACKAGE)
    require(row["size"] == len(data) and sha256(data).hexdigest() == row["sha256"],
            f"{row['id']} 的旧包校验失败")
    return data


def check_upgrade(candidate, latest):
    if not latest:
        return
    row = candidate.row
    require(row["runtime"] == latest["runtime"], f"{row['id']} 不允许切换运行时")
    current, last = version(row["version"]), version(latest["version"])
    require(current >= last, f"{row['id']} 版本倒退")
    require(current > last or candidate.source == latest["source"],
            f"{row['id']} 同一版本不允许换包或修改元数据")


def read_decisions(root):
    approved = directory(root) / "approved"
    if not approved.exists():
        return {}
    result = {}
    for path in directory(approved).iterdir():
        key = check_id(path.stem)
        record = parse(read_file(path, 8192))
        require(path.suffix == ".json" and record["id"] == key
                and record["decision"] in ("approve", "reject", "withdraw")
                and type(record["time"]) is int and record["time"] > 0
                and type(record["featured"]) is bool
                and re.fullmatch("[0-9a-f]{64}", record["source"]),
                f"{key} 审核记录格式错误")
        version(record["version"])
        result[key] = record
    return result


def decide(root, plugin_id, decision, *, previous=None, reason="", featured=False):
    """审核仅更新单项记录。线上由可信工作流提供只含已核对源码的临时根。"""
    key = check_id(plugin_id)
    history, active = old_site(previous)
    records = read_decisions(root)
    require(decision in ("approve", "reject", "withdraw"), "审核操作无效")
    if decision != "approve":
        label(reason, 256, "原因")
        require(not featured, "只可推荐已批准插件")
    if decision == "withdraw":
        require(key in active, f"{key} 尚未上架，无法下架")
        source, release = history[key]["source"], active[key]["version"]
    else:
        candidate = Candidate.read(root, key)
        check_upgrade(candidate, history.get(key))
        source, release = candidate.source, candidate.row["version"]
        if decision == "reject":
            require(key not in active or history[key]["source"] != source,
                    "已上架的版本请使用 withdraw 下架")
    record = dict(id=key, decision=decision, source=source, version=release,
                  featured=featured, reason=reason, time=int(time.time()))
    if key in records and {**records[key], "time": record["time"]} == record:
        return records[key]
    approved = root / "approved"
    approved.mkdir(exist_ok=True)
    with tempfile.TemporaryDirectory(dir=directory(approved)) as tmp:
        stage = Path(tmp) / "review.json"
        stage.write_bytes(encode(record))
        stage.replace(approved / (key + ".json"))
    return record


def write_package(output, row, payload):
    if output is not None:
        dest = output / package_path(row)
        output.mkdir(parents=True, exist_ok=True)
        directory(output)
        for folder in (output / "packages", dest.parent):
            folder.mkdir(exist_ok=True)
            directory(folder)
        with dest.open("xb") as handle:
            handle.write(payload)


def submissions(root):
    folders = directory(directory(root) / "plugins")
    keys = []
    for folder in folders.iterdir():
        keys.append(check_id(directory(folder).name))
        require(len(keys) <= MAX_PLUGINS, "投稿数超过上限")
    return sorted(keys)


def assemble(root, previous, output):
    history, active = old_site(previous)
    records = read_decisions(root)
    fresh = set()
    for key, record in records.items():
        if record["decision"] == "withdraw" and key in active:
            require(record["source"] == history[key]["source"], f"{key} 下架目标不匹配")
            del active[key]
    for key in submissions(root):
        candidate = Candidate.read(root, key)
        row = candidate.row
        check_upgrade(candidate, history.get(key))
        decision = records.get(key)
        if decision and decision["decision"] == "approve":
            if decision["version"] == row["version"]:
                require(decision["source"] == candidate.source, f"{key} 审核摘要不匹配")
                row["featured"] = decision["featured"]
                history[key] = dict(version=row["version"], sha256=row["sha256"],
                                    runtime=row["runtime"], source=candidate.source,
                                    time=decision["time"])
                active[key] = row
                fresh.add(key)
                write_package(output, row, candidate.payload)
                print(f"{key} {row['version']} 已通过审核")
                continue
        status = "待审核"
        if decision and decision["source"] == candidate.source:
            status = {"withdraw": "已下架", "reject": "已拒绝"}[decision["decision"]]
        print(f"{key} {row['version']} {status}  source={candidate.source}")
    # 不依赖投稿目录是否还存在。未批准的更新和拒绝不会替换或移除在售版本。
    for key in sorted(active.keys() - fresh):
        row = active[key]
        write_package(output, row, previous_package(previous, row))

    require(len(active) <= MAX_PLUGINS, "在售插件数超过上限")
    keys = sorted(active, key=lambda k: (-history[k]["time"], k))
    for filename, items in [("catalog.json", [active[k] for k in keys]), ("history.json", history)]:
        data = encode({"schema": 1, "plugins": items})
        require(len(data) <= MAX_CATALOG, f"{filename} 超过目录大小上限")
        if output is not None:
            (output / filename).write_bytes(data)
    return len(active)


def publish(root, previous, output):
    """验证后以目录替换一次性交付，只允许新目录或空目录。"""
    output.parent.mkdir(parents=True, exist_ok=True)
    if output.exists():
        require(not any(directory(output).iterdir()), "输出目录必须为空")
    with tempfile.TemporaryDirectory(prefix=".rtools-store-", dir=output.parent) as tmp:
        stage = Path(tmp) / "site"
        stage.mkdir()
        count = assemble(root, previous, stage)
        if output.exists():
            output.rmdir()  # 仅删除空目录，Windows 不允许重命名到已有目录。
        stage.rename(output)
    return count
