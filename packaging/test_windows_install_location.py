"""使用无窗口 NSIS 夹具验证浏览目录时的路径补全。"""

import os
from pathlib import Path
import shutil
import subprocess
import tempfile
import unittest


WINDOWS_PACKAGING = Path(__file__).resolve().parent / "windows"

NSIS_FIXTURE = r'''
Unicode true
RequestExecutionLevel user
SilentInstall silent
OutFile "location-test.exe"

!include "LogicLib.nsh"
!include "nsDialogs.nsh"
!include "FileFunc.nsh"
!define PRODUCT "RTools"
!define EXAMPLE "examples\ascii-uppercase"
!define LINK "$DESKTOP\RTools.lnk"
!define UNINSTALL_KEY "Software\RToolsLocationTest"
!define RUN_KEY "Software\RToolsLocationTest"
Var PathEdit
Var PreviousInstall
Var AddShortcut
LoadLanguageFile "${NSISDIR}\Contrib\Language files\English.nlf"
!include "${ENGLISH}"
!include "${FOLDER_PICKER}"
!include "${INSTALL_LOCATION}"

!macro AssertInstallFolder CHOSEN PREVIOUS EXPECTED CASE_NUMBER
    StrCpy $4 "${CASE_NUMBER}"
    StrCpy $0 "${CHOSEN}"
    StrCpy $PreviousInstall "${PREVIOUS}"
    Call AddInstallFolder
    StrCmpS $0 "${EXPECTED}" 0 failed
!macroend

Section
@CHECKS@
    SetErrorLevel 0
    Quit
failed:
    SetErrorLevel $4
    Quit
SectionEnd
'''


def find_makensis():
    compiler = shutil.which(os.environ.get("MAKENSIS") or "makensis.exe")
    if compiler:
        return compiler
    for env_name in ("ProgramFiles(x86)", "ProgramFiles", "ProgramW6432"):
        install_base = os.environ.get(env_name)
        if install_base:
            default_compiler = Path(install_base) / "NSIS" / "makensis.exe"
            if default_compiler.is_file():
                return str(default_compiler)
    return None


@unittest.skipUnless(os.name == "nt", "需要 Windows")
class WindowsInstallLocationTests(unittest.TestCase):
    def test_browsing_uses_one_product_subfolder(self):
        compiler = find_makensis()
        if compiler is None:
            self.skipTest("需要 NSIS，可通过 MAKENSIS 指定编译器路径")

        cases = (
            ("驱动器根目录", "D:\\", "", r"D:\RTools"),
            ("普通文件夹", r"D:\Apps 目录", "", r"D:\Apps 目录\RTools"),
            ("产品目录带末尾分隔符", "D:\\Apps\\RTools\\", "", r"D:\Apps\RTools"),
            ("产品目录小写", r"D:\Apps\rtools", "", r"D:\Apps\rtools"),
            ("已经登记的自定义目录", "D:\\自定义\\", r"D:\自定义", r"D:\自定义"),
            ("UNC 共享根目录", r"\\host\share", "", r"\\host\share\RTools"),
            ("UNC 根目录带末尾分隔符", "\\\\host\\share\\", "", r"\\host\share\RTools"),
            ("命名为 RTools 的 UNC 共享根", r"\\host\RTools", "", r"\\host\RTools\RTools"),
            ("普通 UNC 子目录", r"\\host\share\Apps", "", r"\\host\share\Apps\RTools"),
        )
        checks = "\n".join(
            f'    !insertmacro AssertInstallFolder "{chosen}" "{previous}" "{expected}" {index}'
            for index, (_, chosen, previous, expected) in enumerate(cases, start=1)
        )
        run_options = {
            "capture_output": True,
            "encoding": "utf-8",
            "errors": "replace",
            "timeout": 30,
            "creationflags": subprocess.CREATE_NO_WINDOW,
        }
        with tempfile.TemporaryDirectory() as directory:
            sandbox = Path(directory)
            script = sandbox / "location-test.nsi"
            script.write_text(NSIS_FIXTURE.replace("@CHECKS@", checks), encoding="utf-8")
            compile_result = subprocess.run(
                [
                    compiler, "/V1", "/INPUTCHARSET", "UTF8",
                    f"/DENGLISH={WINDOWS_PACKAGING / 'languages' / 'en.nsh'}",
                    f"/DFOLDER_PICKER={WINDOWS_PACKAGING / 'folder_picker.nsh'}",
                    f"/DINSTALL_LOCATION={WINDOWS_PACKAGING / 'location.nsh'}",
                    str(script),
                ],
                cwd=sandbox,
                **run_options,
            )
            self.assertEqual(
                compile_result.returncode,
                0,
                compile_result.stdout + compile_result.stderr,
            )
            result = subprocess.run(
                [str(sandbox / "location-test.exe")],
                cwd=sandbox,
                **run_options,
            )

        failed_index = result.returncode - 1
        case = cases[failed_index][0] if 0 <= failed_index < len(cases) else "NSIS 夹具"
        self.assertEqual(result.returncode, 0, case)
