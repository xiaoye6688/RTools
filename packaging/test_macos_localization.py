"""在任意平台验证 DMG 使用的应用资源，无需 Xcode 或安装应用。"""

from pathlib import Path
import plistlib
import runpy
import subprocess
import sys
import tempfile
import unittest


MACOS = Path(__file__).resolve().parent / "macos"


class MacOSDiskImageTests(unittest.TestCase):
    def test_compressed_image_supports_the_minimum_os_and_drag_install(self):
        app = "build directory/RTools.app"
        settings = runpy.run_path(
            str(MACOS / "dmg-settings.py"),
            init_globals={"defines": {"app": app, "background": "background.png"}},
        )
        info = plistlib.loads((MACOS / "Info.plist").read_bytes())
        minimum = tuple(map(int, info["LSMinimumSystemVersion"].split(".")))
        self.assertEqual(settings["format"], "ULMO")
        self.assertGreaterEqual(minimum, (10, 15))
        self.assertEqual(settings["files"], [app])
        self.assertEqual(settings["symlinks"]["Applications"], "/Applications")


class MacOSLocalizationTests(unittest.TestCase):
    def test_permission_prompts_include_all_languages_and_english_fallback(self):
        with tempfile.TemporaryDirectory() as directory:
            contents = Path(directory) / "RTools.app" / "Contents"
            resources = contents / "Resources"
            resources.mkdir(parents=True)
            source = (MACOS / "Info.plist").read_bytes()
            (contents / "Info.plist").write_bytes(source)
            subprocess.run([sys.executable, MACOS / "localize.py", contents], check=True)

            info = plistlib.loads(source)
            self.assertEqual(info["CFBundleDevelopmentRegion"], "en")
            self.assertTrue(info["CFBundleAllowMixedLocalizations"])
            bundles = {path.stem: path for path in resources.glob("*.lproj")}
            locales = {"en", "zh-Hans", "zh-Hant", "ja", "ko", "de", "fr", "es"}
            self.assertEqual(set(bundles), locales)
            descriptions = set()
            for locale, bundle in bundles.items():
                with self.subTest(locale=locale):
                    strings = plistlib.loads((bundle / "InfoPlist.strings").read_bytes())
                    message = strings["NSLocationUsageDescription"]
                    self.assertIn("RTools", message)
                    self.assertEqual(message, strings["NSLocationWhenInUseUsageDescription"])
                    if locale == "en":
                        for key, value in strings.items():
                            self.assertEqual(info[key], value)
                    descriptions.add(message)
            self.assertEqual(len(descriptions), len(locales))

    def test_finder_background_does_not_bake_in_a_language(self):
        swift = (MACOS / "background.swift").read_text(encoding="utf-8")
        labels = [line for line in swift.splitlines() if line.strip().startswith("label(")]
        self.assertEqual(len(labels), 1)
        self.assertIn('label("RTools",', labels[0])
