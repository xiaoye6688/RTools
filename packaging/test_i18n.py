"""检查交付语言、内置工具名和直接引用的语言包词条是否同步。"""

import json
from pathlib import Path
import re
import unittest


ROOT = Path(__file__).resolve().parents[1]
I18N = ROOT / "crates" / "i18n"
LANGUAGES = ["zh-CN", "zh-TW", "en", "ja", "ko", "fr", "de", "es"]
# 只核对以普通字符串或原始字符串为首个参数的调用。动态参数由模块测试覆盖。
LITERAL = re.compile(r'\b(?:trf!|tr)\(\s*(?:"((?:\\.|[^"\\])*)"|r(#*)"(.*?)"\2)\s*[,)]', re.S)


def source_keys():
    for file in sorted((I18N / "locales").glob("*.tsv")):
        for line in file.read_text(encoding="utf-8").splitlines():
            yield line.split("\t", 1)[0].replace("\\n", "\n")


class LanguageTests(unittest.TestCase):
    def test_desktop_and_installer_languages(self):
        source = (I18N / "src/lib.rs").read_text(encoding="utf-8")
        table = source.split("const BUILTINS:", 1)[1].split("];", 1)[0]
        self.assertEqual(re.findall(r'\("([^"]+)",', table), LANGUAGES)
        installer = ROOT / "packaging/windows/languages"
        self.assertEqual({path.stem for path in installer.glob("*.nsh")}, set(LANGUAGES))

    def test_builtin_names(self):
        names = (ROOT / "crates/builtin/src/lib.rs").read_text(encoding="utf-8")
        keys = set(re.findall(r'=> \("([^"]+)",', names))
        self.assertTrue(keys)
        self.assertFalse(keys.difference(source_keys()))

    def test_literal_references(self):
        known = set(source_keys())
        missing = []
        for folder in [ROOT / "src", *(ROOT / "crates").glob("*/src")]:
            if folder == I18N / "src":
                continue
            for path in sorted(folder.rglob("*.rs")):
                text = path.read_text(encoding="utf-8")
                for match in LITERAL.finditer(text):
                    literal, _, raw = match.groups()
                    key = raw if literal is None else json.loads(f'"{literal}"')
                    if key not in known:
                        missing.append((str(path.relative_to(ROOT)), key))
        self.assertFalse(missing, missing)
