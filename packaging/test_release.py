"""用固定样例验证发布条件，测试不连接 GitHub。"""

import hashlib
from pathlib import Path
import tempfile
import unittest

from release import check_version, prepare_assets


class ReleaseTests(unittest.TestCase):
    version = "1.2.3"
    url = "https://github.com/example/ZTools/releases/download/rust-v1.2.3"

    def test_single_tag_for_both_platforms(self):
        check_version(self.version, None)
        check_version(self.version, "rust-v1.2.3")
        for tag in ("rust-v1.2.4", "rust-v1.2.3-windows", "rust-v1.2.3-macos"):
            with self.subTest(tag=tag), self.assertRaises(ValueError):
                check_version(self.version, tag)
        with self.assertRaises(ValueError):
            check_version("1.2.3.4", "rust-v1.2.3.4")

    def packages(self):
        temp = tempfile.TemporaryDirectory()
        self.addCleanup(temp.cleanup)
        root = Path(temp.name)
        for target in ("windows-x64-setup.exe", "windows-x64.zip",
                       "windows-arm64-setup.exe", "windows-arm64.zip",
                       "macos-arm64.dmg", "macos-x64.dmg"):
            name = f"ZTools-Rust-{self.version}-{target}"
            data = name.encode("ascii")
            (root / name).write_bytes(data)
            newline = "\r\n" if "windows" in name else "\n"
            line = f"{hashlib.sha256(data).hexdigest()}  {name}{newline}"
            (root / (name + ".sha256")).write_bytes(line.encode("ascii"))
        return root

    def test_notes_and_checksums_cover_the_same_six_files(self):
        root = self.packages()
        notes = prepare_assets(root, self.version, self.url)
        lines = (root / "SHA256SUMS").read_text().splitlines()
        self.assertEqual(len(lines), 6)
        for line in lines:
            digest, name = line.split("  ")
            self.assertEqual(digest, hashlib.sha256((root / name).read_bytes()).hexdigest())
            self.assertIn(f"]({self.url}/{name})", notes)
        self.assertIn(f"]({self.url}/SHA256SUMS)", notes)

    def test_incomplete_or_mixed_release_is_blocked(self):
        for problem in ("missing", "no hash", "empty", "changed", "wrong name", "extra"):
            with self.subTest(problem=problem):
                root = self.packages()
                dmg = root / "ZTools-Rust-1.2.3-macos-x64.dmg"
                checksum = dmg.with_suffix(".dmg.sha256")
                if problem == "missing":
                    dmg.unlink()
                elif problem == "no hash":
                    checksum.unlink()
                elif problem == "empty":
                    dmg.write_bytes(b"")
                elif problem == "changed":
                    dmg.write_bytes(b"changed")
                elif problem == "wrong name":
                    checksum.write_text(checksum.read_text().replace("x64", "arm64"))
                else:
                    (root / "ZTools-Rust-1.1.0-macos-x64.dmg").touch()
                with self.assertRaises(ValueError):
                    prepare_assets(root, self.version, self.url)
                self.assertFalse((root / "SHA256SUMS").exists())
