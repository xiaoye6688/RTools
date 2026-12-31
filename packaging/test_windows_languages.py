"""校验安装和卸载文案，并用无窗口 NSIS 夹具运行显示语言匹配。"""

import os
from pathlib import Path
import re
import subprocess
import tempfile
import unittest

from test_windows_install_location import WINDOWS_PACKAGING, find_makensis


PACKS = {
    "en": "English",
    "zh-CN": "SimpChinese",
    "zh-TW": "TradChinese",
    "ja": "Japanese",
    "ko": "Korean",
    "fr": "French",
    "de": "German",
    "es": "Spanish",
}

LANGUAGE_FIXTURE = r'''
Unicode true
RequestExecutionLevel user
SilentInstall silent
OutFile "language-test.exe"
Name "LanguageTest"
!include "MUI2.nsh"
!include "FileFunc.nsh"
!insertmacro MUI_PAGE_INSTFILES
!include "${ROOT}\packaging\windows\languages.nsh"

Function .onInit
    ${GetParameters} $1
    !insertmacro SelectSetupLanguage $1
FunctionEnd

Section
    ; 在 .onInit 返回后核对 NSIS 最终使用的语言表。
    SetErrorLevel $LANGUAGE
SectionEnd
'''


class WindowsLanguageTests(unittest.TestCase):
    def test_language_packs_cover_all_custom_text(self):
        installer = (WINDOWS_PACKAGING / "installer.nsi").read_text(encoding="utf-8")
        sources = installer + "".join(
            (WINDOWS_PACKAGING / file).read_text(encoding="utf-8")
            for file in ("folder_picker.nsh", "location.nsh", "upgrade.nsh")
        )
        keys = set(re.findall(r"\$\((\w+)\)", sources))
        languages = (WINDOWS_PACKAGING / "languages.nsh").read_text(encoding="utf-8")
        self.assertEqual(
            re.findall(r'!insertmacro MUI_LANGUAGE "(\w+)"', languages), list(PACKS.values())
        )
        for name in (".onInit", "un.onInit"):
            callback = installer.split(f"Function {name}\n")[1].split("FunctionEnd")[0]
            self.assertIn("!insertmacro UseWindowsDisplayLanguage", callback)
        self.assertNotIn("MUI_LANGDLL_DISPLAY", installer + languages)
        for code, language in PACKS.items():
            with self.subTest(code=code):
                path = WINDOWS_PACKAGING / "languages" / f"{code}.nsh"
                self.assertIn(f"languages\\{code}.nsh", languages)
                entries = {}
                for line in path.read_text(encoding="utf-8").splitlines():
                    match = re.fullmatch(r'LangString (\w+) \$\{LANG_(\w+)\} "([^"]+)"', line)
                    self.assertIsNotNone(match, line)
                    key, lang, value = match.groups()
                    self.assertEqual(lang, language.upper())
                    self.assertNotIn(key, entries)
                    entries[key] = value
                self.assertEqual(set(entries), keys)
                self.assertEqual(entries["ConfirmMove"].count("$INSTDIR"), 1)
                for action in ("Install", "Reinstall", "Update", "Downgrade"):
                    controls = ("Browse", "DesktopLink", "LaunchRTools", f"{action}Button")
                    shortcuts = [re.findall(r"&(\w)", entries[key].lower()) for key in controls]
                    self.assertTrue(all(len(group) == 1 for group in shortcuts))
                    self.assertEqual(len({group[0] for group in shortcuts}), len(controls))

    @unittest.skipUnless(os.name == "nt", "需要 Windows")
    def test_current_windows_display_language(self):
        compiler = find_makensis()
        if compiler is None:
            self.skipTest("需要 NSIS，可通过 MAKENSIS 指定编译器路径")
        cases = {
            0x0804: 0x0804,  # zh-CN
            0x1004: 0x0804,  # zh-SG
            0x0004: 0x0804,  # zh-Hans
            0x0404: 0x0404,  # zh-TW
            0x0C04: 0x0404,  # zh-HK
            0x1404: 0x0404,  # zh-MO
            0x7C04: 0x0404,  # zh-Hant
            0x0411: 0x0411,  # ja-JP
            0x0412: 0x0412,  # ko-KR
            0x0C0C: 0x040C,  # fr-CA
            0x0807: 0x0407,  # de-CH
            0x080A: 0x040A,  # es-MX
            0x0809: 0x0409,  # en-GB
            0x0410: 0x0409,  # it-IT
            0x0000: 0x0409,  # 无法识别
        }
        with tempfile.TemporaryDirectory() as directory:
            sandbox = Path(directory)
            script = sandbox / "language-test.nsi"
            script.write_text(LANGUAGE_FIXTURE, encoding="utf-8")
            run_options = {
                "cwd": sandbox,
                "capture_output": True,
                "timeout": 60,
                "creationflags": subprocess.CREATE_NO_WINDOW,
            }
            result = subprocess.run(
                [
                    compiler, "/V1", "/INPUTCHARSET", "UTF8",
                    f"/DROOT={WINDOWS_PACKAGING.parents[1]}", str(script),
                ],
                **run_options,
            )
            self.assertEqual(result.returncode, 0, result.stdout + result.stderr)
            for lang_id, expected in cases.items():
                with self.subTest(lang_id=hex(lang_id)):
                    result = subprocess.run(
                        [str(sandbox / "language-test.exe"), str(lang_id)],
                        **run_options,
                    )
                    self.assertEqual(result.returncode, expected)
