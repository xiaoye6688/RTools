"""用模拟的 Git 结果验证投稿范围。测试中不读取或修改工作区历史。"""

import subprocess
import unittest
from unittest.mock import patch

from desktop_changes import submissions_only


class DesktopChangesTests(unittest.TestCase):
    env = dict(GITHUB_EVENT_NAME="push", GITHUB_REF_TYPE="branch",
               BASE_SHA="a" * 40, GITHUB_SHA="b" * 40)
    plugin = b"marketplace/plugins/demo/index.js\0"

    def test_push_and_pr_compare_event_base_without_rename_detection(self):
        files = self.plugin + b"marketplace/plugins/stats/plugin.wasm\0"
        for event in ("push", "pull_request"):
            with self.subTest(event=event), patch("desktop_changes.subprocess.check_output",
                                                  return_value=files) as run:
                self.assertTrue(submissions_only(dict(self.env, GITHUB_EVENT_NAME=event)))
                command = run.call_args.args[0]
                self.assertIn("--no-renames", command)
                self.assertIn("-z", command)
                self.assertEqual(command[-3:], [self.env["BASE_SHA"], self.env["GITHUB_SHA"], "--"])

    def test_mixed_other_empty_or_incomplete_diffs_keep_both_matrices(self):
        for paths in (self.plugin + b"src/main.rs\0", b"marketplace/plugins2/demo.js\0",
                      b"marketplace/approved/demo.json\0", b"crates/market/seed/catalog.json\0",
                      b"packaging/marketplace/github.py\0", b"", self.plugin[:-1],
                      b"README\nmarketplace/plugins/demo/index.js\0"):
            with self.subTest(paths=paths), patch("desktop_changes.subprocess.check_output",
                                                  return_value=paths):
                self.assertFalse(submissions_only(self.env))

    def test_tag_and_unknown_events_or_revisions_never_skip(self):
        with patch("desktop_changes.subprocess.check_output") as run:
            for change in (dict(GITHUB_REF_TYPE="tag"), dict(GITHUB_EVENT_NAME="workflow_dispatch"),
                           dict(BASE_SHA="0" * 40), dict(BASE_SHA=""), dict(GITHUB_SHA="HEAD")):
                self.assertFalse(submissions_only({**self.env, **change}))
            run.assert_not_called()

    def test_shallow_history_or_git_failure_falls_back(self):
        for error in (subprocess.CalledProcessError(128, "git"), subprocess.TimeoutExpired("git", 15),
                      OSError("git unavailable")):
            with self.subTest(error=error), patch("desktop_changes.subprocess.check_output",
                                                  side_effect=error):
                self.assertFalse(submissions_only(self.env))
