"""验证单个插件的发布契约。仅处理固定的 JSON 元数据和 JS 或 WASM 文件。"""

from dataclasses import dataclass
from hashlib import sha256
import io
import json
from pathlib import Path
import re
import stat
from zipfile import ZipFile, ZipInfo


MAX_SCRIPT = 2 * 1024 * 1024
MAX_PACKAGE = 8 * 1024 * 1024
MAX_CATALOG = 8 * 1024 * 1024
MAX_PLUGINS = 4096
# Windows 保留设备名及其带扩展名的写法。
RESERVED = re.compile(r"(?:con|prn|aux|nul|(?:com|lpt)[0-9])(?:\..*)?", re.I)


def require(ok, message):
    if not ok:
        raise ValueError(message)


def check_id(value):
    require(isinstance(value, str) and re.fullmatch(r"[a-z0-9_-]{1,64}", value)
            and not RESERVED.fullmatch(value), "插件 ID 无效或属于保留设备名")
    return value


def version(value):
    require(isinstance(value, str) and len(value) <= 32, "版本号无效")
    parts = value.split(".")
    require(len(parts) == 3 and all(re.fullmatch(r"0|[1-9][0-9]{0,9}", p)
                                    and int(p) <= 4294967295 for p in parts),
            "版本号必须为无前导零的 X.Y.Z")
    return tuple(map(int, parts))


def check_type(path, kind):
    info = path.lstat()
    reparse = getattr(info, "st_file_attributes", 0) & stat.FILE_ATTRIBUTE_REPARSE_POINT
    require(not reparse and kind(info.st_mode), f"{path.name} 类型不正确或为链接")
    return info


def directory(path):
    check_type(path, stat.S_ISDIR)
    return path


def read_file(path, limit):
    meta = check_type(path, stat.S_ISREG)
    require(0 < meta.st_size <= limit, f"{path.name} 为空或超出大小限制")
    with path.open("rb") as handle:
        data = handle.read(limit + 1)
    require(len(data) == meta.st_size, f"{path.name} 在读取过程中已变化")
    return data


def unique_object(pairs):
    result = dict(pairs)
    require(len(pairs) == len(result), "JSON 字段重复")
    return result


def parse(data):
    obj = json.loads(data.decode("utf-8"), object_pairs_hook=unique_object)
    require(isinstance(obj, dict), "必须提供 JSON 对象")
    return obj


def encode(obj):
    return (json.dumps(obj, ensure_ascii=False, indent=2, sort_keys=True,
                       allow_nan=False) + "\n").encode("utf-8")


def label(value, limit, field):
    require(isinstance(value, str) and 0 < len(value) <= limit
            and value.strip() == value and value.isprintable(),
            f"{field} 要求 1～{limit} 个可打印字符，首尾不能带空格")
    return value


def metadata(plugin_id, plugin, listing):
    require(set(listing) == {"author", "version", "category", "changelog"},
            "listing.json 需要且只允许 author、version、category 和 changelog")
    version(listing["version"])
    for field, limit in [("author", 64), ("category", 24), ("changelog", 512)]:
        label(listing[field], limit, field)
    require(plugin.get("id") == plugin_id, "plugin.json 的 id 与目录名不一致")
    row = dict(listing, id=plugin_id)
    for field, limit in [("name", 64), ("description", 256)]:
        row[field] = label(plugin.get(field), limit, field)
    common = {"id", "name", "description"}
    if "abi" in plugin:
        require(set(plugin) == common | {"abi"} and type(plugin["abi"]) is int
                and plugin["abi"] == 1, "WASM 清单需要严格遵循 ABI 1")
        return dict(row, runtime="wasm", entry="plugin.wasm", permissions=[])
    require(set(plugin) == common | {"entry", "permissions", "version"},
            "JS 清单需要且只允许 id、name、description、entry、permissions 和 version")
    require(plugin["version"] == listing["version"], "清单和市场版本号不一致")
    require(plugin["permissions"] in ([], ["clipboard"]), "仅允许无权限或 clipboard")
    entry = plugin["entry"]
    require(isinstance(entry, str) and entry.endswith(".js"), "需要相对 JS 入口")
    return dict(row, runtime="js", entry=entry, permissions=plugin["permissions"])


def paths(folder):
    # 不使用不检查中间目录的递归 glob。每层均检查重解析点与大小写冲突。
    stack = [folder]
    count = 0
    while stack:
        path = directory(stack.pop())
        names = set()
        for child in path.iterdir():
            count += 1
            name = child.name
            rel = child.relative_to(folder).as_posix()
            require(count <= 512 and len(rel) <= 512 and rel.count("/") <= 5,
                    "插件条目超过 512 项、路径超过 512 字节或深度超过 5 层")
            require(re.fullmatch(r"[a-zA-Z0-9_-][a-zA-Z0-9_.-]{0,127}", name)
                    and ".." not in name and not name.endswith(".")
                    and not RESERVED.fullmatch(name), "不安全的插件路径")
            require(name.lower() not in names, "路径大小写冲突")
            names.add(name.lower())
            if stat.S_ISDIR(child.lstat().st_mode):
                stack.append(child)
            else:
                yield rel, child


def contents(folder):
    manifest = read_file(folder / "plugin.json", 128 * 1024)
    listing = read_file(folder / "listing.json", 8192)
    row = metadata(folder.name, parse(manifest), parse(listing))
    wasm = row["runtime"] == "wasm"
    require(not wasm or len(manifest) <= 8192, "WASM 清单超过 8 KiB")
    scripts = {}
    budget = MAX_SCRIPT
    for name, path in paths(folder):
        if name in ("listing.json", "plugin.json"):
            continue
        if wasm:
            require(name == "plugin.wasm", "WASM 投稿仅允许一个 plugin.wasm")
            data = read_file(path, MAX_SCRIPT)
            require(data.startswith(b"\x00asm\x01\0\0\0") and len(data) > 8, "WASM 头无效")
        else:
            require(name.endswith(".js") and len(scripts) < 64
                    and Path(name).is_relative_to(Path(row["entry"]).parent),
                    "仅允许入口目录内最多 64 个 JS 文件")
            data = read_file(path, budget)
            require("\x00" not in data.decode("utf-8"), "JS 包含空字符")
            budget -= len(data)
        scripts[name] = data
    require(row["entry"] in scripts, "缺少入口文件")
    return row, {"plugin.json": manifest, **scripts}, listing


def pack(files):
    # 固定顺序、时间、平台和模式，使用不依赖压缩库版本的存储模式。
    output = io.BytesIO()
    with ZipFile(output, mode="w") as archive:
        for name in sorted(files):
            info = ZipInfo(name, (1980, 1, 1, 0, 0, 0))
            info.create_system = 3
            info.external_attr = 0o100644 << 16
            archive.writestr(info, files[name])
    return output.getvalue()


@dataclass(frozen=True)
class Candidate:
    row: dict
    payload: bytes
    source: str

    @classmethod
    def read(cls, root: Path, plugin_id: str):
        folder = directory(directory(directory(root) / "plugins") / check_id(plugin_id))
        row, files, listing = contents(folder)
        payload = pack(files)
        require(len(payload) <= MAX_PACKAGE, "插件包超过 8 MiB")
        digest = sha256(payload)
        row.update(size=len(payload), sha256=digest.hexdigest())
        # 固定长度的 ZIP 摘要加原始 listing 字节，描述、作者和更新说明也必须经过审核。
        source = sha256(digest.digest() + listing).hexdigest()
        return cls(row, payload, source)
