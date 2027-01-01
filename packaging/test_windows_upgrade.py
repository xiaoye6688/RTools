"""隔离验证升级时的退出、文件替换和重新启动，不接触实际安装、托盘或注册表。"""

import os
from pathlib import Path
import shutil
import subprocess
import tempfile
import time
import unittest
import uuid

from test_windows_install_location import WINDOWS_PACKAGING, find_makensis


BROKER_CLASS = "RTools.Desktop.Broker"

HARNESS = r'''
Unicode true
RequestExecutionLevel user
@COMPRESSOR@
SilentInstall silent
OutFile "fixture.exe"
!include "LogicLib.nsh"
!define BINARY "broker.exe"
!define BST_CHECKED 1
Var PreviousInstall
Var StagedApp
Var LaunchAfter
LoadLanguageFile "${NSISDIR}\Contrib\Language files\English.nlf"
LangString AppRunning ${LANG_ENGLISH} "Busy"
LangString CreateFolderFailed ${LANG_ENGLISH} "Directory error"
LangString ReplaceFailed ${LANG_ENGLISH} "Replacement error"
LangString LaunchFailed ${LANG_ENGLISH} "Cannot start"
@CLOSE@
@CALLBACKS@
Section
    StrCpy $INSTDIR "$EXEDIR\新 目录"
    StrCpy $PreviousInstall "$EXEDIR\prior"
    StrCpy $LaunchAfter ${BST_CHECKED}
    IfFileExists "$EXEDIR\skip" 0 +2
        StrCpy $LaunchAfter 0
@UPGRADE@
SectionEnd
'''


def fixture_script(class_name):
    installer = (WINDOWS_PACKAGING / "installer.nsi").read_text(encoding="utf-8")
    close = (WINDOWS_PACKAGING / "upgrade.nsh").read_text(encoding="utf-8")
    # Never compile a fixture able to address a real broker. All instances of
    # the class must be swapped for this run's random, test-only window class.
    real = BROKER_CLASS
    lookups = [line.strip() for line in close.splitlines() if line.strip().startswith("FindWindow")]
    if lookups != [f'FindWindow $0 "{real}"'] * 2 or not class_name.startswith(
        "RTools.Test.Upgrade."
    ):
        raise ValueError("测试窗口类名无效")
    close = close.replace(real, class_name).replace("i 12000)", "i 2000)")
    # Exercise the production compression, callbacks and executable staging block.
    # No installer pages, normal file payload, shortcuts, or registry sections.
    compressor, = (line for line in installer.splitlines() if line.startswith("SetCompressor "))
    start = installer.index("Function .onInstFailed")
    section = installer.index('Section "${PRODUCT}"', start)
    callbacks = installer[start:section].replace('"$(LaunchFailed)"', '"$(LaunchFailed)" /SD IDOK')
    begin = installer.index('    SetOutPath "$INSTDIR"', section)
    end = installer.index('    File "${ROOT}\\LICENSE"', begin)
    upgrade = installer[begin:end].replace(
        '"$(ReplaceFailed)" IDRETRY', '"$(ReplaceFailed)" /SD IDCANCEL IDRETRY'
    ).replace('"$(CreateFolderFailed)"', '"$(CreateFolderFailed)" /SD IDOK')
    script = HARNESS.replace("@COMPRESSOR@", compressor)
    script = script.replace("@CLOSE@", close).replace("@CALLBACKS@", callbacks)
    script = script.replace("@UPGRADE@", upgrade)
    if any(word in script for word in (real, "WriteReg", "DeleteReg", "CreateShortcut", "$DESKTOP")):
        raise ValueError("升级夹具不得访问实际安装环境")
    return script


class UpgradeContractTests(unittest.TestCase):
    def test_installer_targets_the_desktop_broker(self):
        desktop = WINDOWS_PACKAGING.parents[1] / "crates/desktop/src/windows.rs"
        expected = f'const CLASS: *const u16 = w!("{BROKER_CLASS}");'
        self.assertIn(expected, desktop.read_text(encoding="utf-8"))
        name = "RTools.Test.Upgrade.Contract"
        script = fixture_script(name)
        self.assertEqual(script.count(f'FindWindow $0 "{name}"'), 2)
        self.assertNotIn(BROKER_CLASS, script)

    def test_quit_is_deferred_until_staging_and_restart_defaults_to_checked(self):
        installer = (WINDOWS_PACKAGING / "installer.nsi").read_text(encoding="utf-8")
        self.assertIn("${NSD_Check} $LaunchOption", installer)
        self.assertIn("${NSD_GetState} $LaunchOption $LaunchAfter", installer)
        self.assertEqual(installer.count("Call CloseRunningRTools"), 1)
        script = fixture_script("RTools.Test.Upgrade.Contract")
        close = script.index("Call CloseRunningRTools")
        self.assertLess(script.index("File /oname=$StagedApp"), close)
        self.assertGreater(script.index("MoveFileExW"), close)
        self.assertNotIn("TerminateProcess", script)


@unittest.skipUnless(os.name == "nt", "需要 Windows")
class WindowsUpgradeTests(unittest.TestCase):
    @classmethod
    def setUpClass(cls):
        compiler = find_makensis()
        if compiler is None or not shutil.which("rustc"):
            raise unittest.SkipTest("需要 rustc 和 NSIS，可通过 MAKENSIS 指定编译器路径")
        cls.root = Path(cls.enterClassContext(tempfile.TemporaryDirectory()))
        cls.window_class = "RTools.Test.Upgrade." + uuid.uuid4().hex
        script = cls.root / "fixture.nsi"
        script.write_text(fixture_script(cls.window_class), encoding="utf-8")
        for command in (
            ["rustc", "--edition=2024", str(WINDOWS_PACKAGING / "tests" / "upgrade_broker.rs"),
             "-o", "broker.exe"],
            [compiler, "/V1", "/INPUTCHARSET", "UTF8", str(script)],
        ):
            result = subprocess.run(
                command, cwd=cls.root, capture_output=True, encoding="utf-8",
                errors="replace", timeout=60, creationflags=subprocess.CREATE_NO_WINDOW,
            )
            if result.returncode:
                raise AssertionError(result.stdout + result.stderr)

    def setUp(self):
        self.work = Path(self.enterContext(tempfile.TemporaryDirectory(dir=self.root)))
        self.destination = self.work / "新 目录"
        self.destination.mkdir()
        self.runner = Path(shutil.copyfile(self.root / "fixture.exe", self.work / "fixture.exe"))

    def wait_for(self, file):
        deadline = time.monotonic() + 5
        while time.monotonic() < deadline and not file.exists():
            time.sleep(0.02)
        self.assertTrue(file.exists(), file.name)

    def wait_for_restart(self):
        self.wait_for(self.destination / "restarted")
        # The broker writes the marker just before exit. Windows may still lock
        # the temporary executable when TemporaryDirectory starts cleaning up.
        exe = self.destination / "rtools.exe"
        deadline = time.monotonic() + 5
        while True:
            try:
                exe.unlink()
                return
            except PermissionError:
                if time.monotonic() >= deadline:
                    raise
                time.sleep(0.02)

    def start_old(self, folder, refuse=False):
        folder.mkdir(exist_ok=True)
        exe = folder / "rtools.exe"
        shutil.copyfile(self.root / "broker.exe", exe)
        # A trailing marker distinguishes the old PE without another compilation.
        with exe.open("ab") as output:
            output.write(b"old-version")
        if refuse:
            (folder / "refuse").touch()
        process = subprocess.Popen(
            [str(exe), self.window_class], cwd=folder, creationflags=subprocess.CREATE_NO_WINDOW,
        )

        def cleanup():
            if process.poll() is None:
                (folder / "stop").touch()
            process.wait(timeout=5)

        self.addCleanup(cleanup)
        self.wait_for(folder / "ready")
        return process

    def upgrade(self, expected_code=0):
        run = subprocess.run(
            [str(self.runner)], cwd=self.work, timeout=16, creationflags=subprocess.CREATE_NO_WINDOW,
        )
        self.assertEqual(run.returncode, expected_code)
        self.assertFalse(list(self.destination.glob("*.tmp")), "失败时必须清理暂存程序")

    def test_wait_for_process_then_replace_and_relaunch(self):
        previous = self.start_old(self.destination)
        self.upgrade()
        self.assertEqual(previous.poll(), 0)
        self.assertTrue((self.destination / "saved").exists())
        self.assertEqual((self.destination / "rtools.exe").read_bytes(),
                         (self.root / "broker.exe").read_bytes())
        self.wait_for_restart()

    def test_first_install_without_a_running_broker(self):
        self.upgrade()
        self.wait_for_restart()

    def test_relocated_install_can_opt_out_of_relaunch(self):
        previous = self.start_old(self.work / "prior")
        (self.work / "skip").touch()
        self.upgrade()
        self.assertEqual(previous.poll(), 0)
        self.assertTrue((self.work / "prior" / "saved").exists())
        self.assertTrue((self.destination / "rtools.exe").exists())
        self.assertFalse((self.destination / "restarted").exists())

    def test_unrelated_install_is_never_closed(self):
        unrelated = self.work / "other"
        process = self.start_old(unrelated)
        self.upgrade(expected_code=1)
        self.assertIsNone(process.poll())
        self.assertFalse((unrelated / "requested").exists())
        self.assertFalse((self.destination / "rtools.exe").exists())

    def test_refused_quit_retains_old_executable(self):
        process = self.start_old(self.destination, refuse=True)
        self.upgrade(expected_code=1)
        self.assertIsNone(process.poll())
        self.assertTrue((self.destination / "requested").exists())
        self.assertTrue((self.destination / "rtools.exe").read_bytes().endswith(b"old-version"))
        self.assertFalse((self.destination / "restarted").exists())
