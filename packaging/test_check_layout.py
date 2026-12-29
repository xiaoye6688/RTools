"""避免在文件行数边界和平台依赖上漏检。"""

from pathlib import Path
import tempfile
import unittest
from unittest.mock import patch

from check_layout import check_dependencies, check_lengths, line_count, source_files


class LayoutTests(unittest.TestCase):
    def setUp(self):
        tmp = tempfile.TemporaryDirectory()
        self.addCleanup(tmp.cleanup)
        self.root = Path(tmp.name)

    def test_450_lines_allowed_and_451_rejected(self):
        path = self.root / "tests.rs"
        for ending in (b"\n", b"\r\n"):
            with self.subTest(ending=ending):
                path.write_bytes((b"// comment" + ending + ending) * 225)
                self.assertEqual(line_count(path), 450)
                self.assertEqual(list(check_lengths([path], self.root)), [])
                with path.open("ab") as f:
                    f.write(b"fn last_line() {}")
                issues = list(check_lengths([path], self.root))
                self.assertEqual(len(issues), 1)
                self.assertIn("tests.rs", issues[0])
                self.assertIn("451", issues[0])

    def test_files_include_examples_build_scripts_and_workflows(self):
        included = ["examples/demo.rs", "build.rs", "tools/run checks.py", ".github/workflows/a.yml"]
        names = included + ["Cargo.lock", "logo.png", "deleted.rs"]
        for name in names[:-1]:
            path = self.root / name
            path.parent.mkdir(parents=True, exist_ok=True)
            path.touch()
        with patch("check_layout.subprocess.check_output", return_value="\0".join(names).encode()):
            self.assertEqual(list(source_files(self.root)), [self.root / name for name in included])

    def test_only_desktop_package_can_depend_on_iced(self):
        packages = [
            {"name": "rtools", "dependencies": [{"name": "iced"}]},
            {"name": "rtools-store", "dependencies": [{"name": "rtools-catalog"}]},
        ]
        self.assertEqual(list(check_dependencies(packages)), [])
        for name in ("rtools", "iced", "iced_widget"):
            with self.subTest(name=name):
                dep = {"name": name, "rename": "alias", "target": "cfg(windows)"}
                packages[1]["dependencies"] = [dep]
                self.assertEqual(len(list(check_dependencies(packages))), 1)
