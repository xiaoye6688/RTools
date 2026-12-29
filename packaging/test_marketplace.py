"""仅用临时目录测试投稿、审核与发布。测试不会执行投稿代码或请求 GitHub。"""

from contextlib import redirect_stdout
from hashlib import sha256
from io import BytesIO, StringIO
import json
from pathlib import Path
import shutil
import subprocess
import sys
import tempfile
import unittest
from unittest.mock import patch
from zipfile import ZipFile

from marketplace.catalog import assemble, decide, publish
from marketplace.submission import Candidate, MAX_SCRIPT, check_id, encode, version


TOOL = Path(__file__).resolve().parent / "marketplace"


def read(path):
    return json.loads(path.read_bytes())


def rows(site):
    return read(site / "catalog.json")["plugins"]


def update(path, **fields):
    path.write_bytes(encode({**read(path), **fields}))


class MarketTests(unittest.TestCase):
    def setUp(self):
        temp = tempfile.TemporaryDirectory()
        self.addCleanup(temp.cleanup)
        self.base = Path(temp.name)
        self.root = self.base / "marketplace"
        self.plugin = self.root / "plugins" / "demo"
        self.plugin.mkdir(parents=True)
        self.manifest = self.plugin / "plugin.json"
        self.listing = self.plugin / "listing.json"
        self.script = self.plugin / "index.js"
        self.manifest.write_bytes(encode(dict(id="demo", name="测试", description="工具",
                                              version="1.0.0", entry="index.js", permissions=[])))
        self.listing.write_bytes(encode(dict(author="开发者", category="写作", version="1.0.0",
                                             changelog="首次发布")))
        self.script.write_text("export default function Main() {}", encoding="utf-8")
        self.enterContext(redirect_stdout(StringIO()))

    def cli(self, *args):
        return subprocess.run([sys.executable, "-IB", "-X", "utf8", TOOL, "--root", self.root, *args],
                              capture_output=True, encoding="utf-8", check=True, cwd=self.base).stdout

    def approved(self):
        dest = self.base / "first"
        decide(self.root, "demo", "approve", featured=True)
        publish(self.root, None, dest)
        return dest

    def new_version(self, number):
        update(self.manifest, version=number)
        update(self.listing, version=number)

    def test_cli_reproducible_prepare_check_approve_build(self):
        preview = self.base / "preview"
        site = self.base / "site"
        metadata = json.loads(self.cli("prepare", "demo", "--output", preview))
        self.assertIn("待审核", self.cli("check"))
        self.cli("build", "--output", site)
        self.assertEqual(rows(site), [])
        self.cli("approve", "demo", "--featured")
        dest = self.base / "approved"
        self.cli("build", "--output", dest, "--previous", site)
        relative = Path("packages/demo/1.0.0.zip")
        package = (dest / relative).read_bytes()
        self.assertEqual(package, (preview / relative).read_bytes())
        self.assertEqual(sha256(package).hexdigest(), metadata["sha256"])
        self.assertEqual(rows(dest), [dict(
            {k: v for k, v in metadata.items() if k != "source"}, featured=True
        )])
        with ZipFile(BytesIO(package)) as contents:
            self.assertEqual(set(contents.namelist()), {"index.js", "plugin.json"})
            self.assertEqual(contents.read("index.js"), self.script.read_bytes())

    def test_changed_code_or_listing_invalidates_approval(self):
        decide(self.root, "demo", "approve")
        for path in (self.script, self.listing, self.manifest):
            original = path.read_bytes()
            path.write_bytes(original + b"\n")
            with self.subTest(path=path.name), self.assertRaisesRegex(ValueError, "审核摘要"):
                assemble(self.root, None, None)
            path.write_bytes(original)

    def test_pending_and_rejected_updates_retain_published_package(self):
        first = self.approved()
        self.new_version("1.10.0")
        pending = self.base / "pending"
        publish(self.root, first, pending)
        self.assertEqual(rows(pending), rows(first))
        self.cli("reject", "demo", "--previous", first, "--reason", "未提供许可证")
        self.assertIn("已拒绝", self.cli("check", "--previous", first))
        second = self.base / "second"
        publish(self.root, first, second)
        self.assertEqual(rows(second), rows(first))
        self.assertTrue((second / "packages/demo/1.0.0.zip").is_file())
        self.assertFalse((second / "packages/demo/1.10.0.zip").exists())
        decide(self.root, "demo", "approve", previous=first)
        third = self.base / "third"
        publish(self.root, second, third)
        self.assertEqual(rows(third)[0]["version"], "1.10.0")
        self.new_version("1.2.0")
        with self.assertRaisesRegex(ValueError, "版本倒退"):
            decide(self.root, "demo", "approve", previous=third)

    def test_partial_source_checkout_and_withdrawal(self):
        first = self.approved()
        self.plugin.rename(self.base / "backup")
        refreshed = self.base / "refreshed"
        publish(self.root, first, refreshed)
        self.assertEqual(rows(refreshed), rows(first))
        self.cli("withdraw", "demo", "--previous", refreshed, "--reason", "已停用")
        down = self.base / "down"
        publish(self.root, refreshed, down)
        self.assertEqual(rows(down), [])
        self.assertFalse((down / "packages").exists())
        (self.base / "backup").rename(self.plugin)
        self.script.write_text("modified", encoding="utf-8")
        with self.assertRaisesRegex(ValueError, "同一版本"):
            decide(self.root, "demo", "approve", previous=down)
        self.new_version("0.9.9")
        with self.assertRaisesRegex(ValueError, "版本倒退"):
            assemble(self.root, down, None)

    def test_corrupt_previous_copy_blocks_publication(self):
        first = self.approved()
        self.new_version("2.0.0")
        (first / "packages/demo/1.0.0.zip").write_bytes(b"bad zip")
        dest = self.base / "dest"
        with self.assertRaisesRegex(ValueError, "校验失败"):
            publish(self.root, first, dest)
        self.assertFalse(dest.exists())

    def test_duplicate_json_keys_and_invalid_approval(self):
        original = self.manifest.read_bytes()
        self.manifest.write_bytes(b'{"id": "other",' + original[1:])
        with self.assertRaisesRegex(ValueError, "重复"):
            Candidate.read(self.root, "demo")
        self.manifest.write_bytes(original)
        decide(self.root, "demo", "approve")
        update(self.root / "approved/demo.json", id="someone-else")
        with self.assertRaisesRegex(ValueError, "审核记录"):
            publish(self.root, None, self.base / "dest")

    def test_js_restrictions(self):
        original = self.manifest.read_bytes()
        for changes in ({"permissions": ["network"]}, {"permissions": ["clipboard"] * 2},
                        {"id": "other"}, {"entry": "../test.js"}, {"entry": "./index.js"},
                        {"entry": "missing.js"}, {"entry": "index.ts"}, {"name": "换\n行"},
                        {"preload": "script.js"}, {"version": "1.0.1"}):
            self.manifest.write_bytes(original)
            update(self.manifest, **changes)
            with self.subTest(changes=changes), self.assertRaises(ValueError):
                Candidate.read(self.root, "demo")
        self.manifest.write_bytes(original)
        for data in (b"\xff", b"\0", b"", b" " * (MAX_SCRIPT + 1)):
            self.script.write_bytes(data)
            with self.assertRaises(ValueError):
                Candidate.read(self.root, "demo")

    def test_nested_entry_whitelists_only_its_own_directory(self):
        (self.plugin / "dist").mkdir()
        self.script.rename(self.plugin / "dist/index.js")
        update(self.manifest, entry="dist/index.js")
        Candidate.read(self.root, "demo")
        for name in ("other.js", "dist/secret.txt", ".env", "x.exe"):
            path = self.plugin / name
            path.write_bytes(b"not included")
            with self.subTest(name=name), self.assertRaises(ValueError):
                Candidate.read(self.root, "demo")
            path.unlink()

    def test_links_are_refused(self):
        try:
            (self.plugin / "extra.js").symlink_to(self.script)
        except OSError:
            self.skipTest("宿主不支持符号链接")
        with self.assertRaises(ValueError):
            Candidate.read(self.root, "demo")

    def test_wasm_requires_strict_abi_and_cannot_replace_js(self):
        first = self.approved()
        self.script.unlink()
        self.manifest.write_bytes(encode(dict(id="demo", name="WASM", description="文本", abi=1)))
        (self.plugin / "plugin.wasm").write_bytes(
            (TOOL.parents[1] / "crates/wasm/examples/ascii-uppercase/plugin.wasm").read_bytes()
        )
        row = Candidate.read(self.root, "demo").row
        self.assertEqual((row["runtime"], row["permissions"]), ("wasm", []))
        update(self.listing, version="2.0.0")
        with self.assertRaisesRegex(ValueError, "运行时"):
            assemble(self.root, first, None)
        for changes in ({"abi": True}, {"abi": 2}, {"abi": 1, "permissions": []}):
            update(self.manifest, **changes)
            with self.assertRaises(ValueError):
                Candidate.read(self.root, "demo")

    def test_version_and_identifier_contract(self):
        self.assertGreater(version("1.10.0"), version("1.9.9"))
        for number in ("1.2", "1.2.3-beta", "01.0.0", "0.0.4294967296", "1.0.0\n"):
            with self.assertRaises(ValueError):
                version(number)
        for key in ("../evil", "aux", "con", "com1", "A", "d\n", "", "a" * 65):
            with self.assertRaises(ValueError):
                check_id(key)

    def test_newest_approvals_first_and_no_overwrite(self):
        another = self.plugin.parent / "next"
        shutil.copytree(self.plugin, another)
        update(another / "plugin.json", id="next")
        with patch("marketplace.catalog.time.time", side_effect=[1, 2]):
            decide(self.root, "demo", "approve")
            decide(self.root, "next", "approve")
        site = self.base / "site"
        publish(self.root, None, site)
        self.assertEqual([r["id"] for r in rows(site)], ["next", "demo"])
        with self.assertRaisesRegex(ValueError, "目录必须为空"):
            publish(self.root, None, site)
        self.assertEqual(len(rows(site)), 2)

    def test_prepare_refuses_symlinks_under_output(self):
        output = self.base / "archive"
        output.mkdir()
        outside = self.base / "outside"
        outside.mkdir()
        try:
            (output / "packages").symlink_to(outside, target_is_directory=True)
        except OSError:
            self.skipTest("宿主不支持符号链接")
        with self.assertRaises(subprocess.CalledProcessError):
            self.cli("prepare", "demo", "--output", output)
        self.assertEqual(list(outside.iterdir()), [])

    def test_prepare_never_replaces_existing_file(self):
        output = self.base / "candidate"
        self.cli("prepare", "demo", "--output", output)
        archive = output / "packages/demo/1.0.0.zip"
        archive.write_bytes(b"local edits")
        with self.assertRaises(subprocess.CalledProcessError):
            self.cli("prepare", "demo", "--output", output)
        self.assertEqual(archive.read_bytes(), b"local edits")

    def test_manifest_and_listing_labels_must_be_printable(self):
        for author in ("", " 作者", "作者\x00", "x" * 65):
            update(self.listing, author=author)
            with self.assertRaises(ValueError):
                Candidate.read(self.root, "demo")
