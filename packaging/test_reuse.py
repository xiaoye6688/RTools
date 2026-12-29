"""用模拟的 GitHub API 响应验证构建复用条件，不访问网络。"""

from contextlib import redirect_stdout
from io import StringIO
import os
import subprocess
import unittest
from unittest.mock import patch
from urllib.parse import parse_qs, urlsplit

import reuse


class ReuseTests(unittest.TestCase):
    repo = "example/RTools"
    sha = "a" * 40

    def setUp(self):
        platforms = ["windows-x64", "windows-arm64", "macos-x64", "macos-arm64"]
        self.run_info = dict(id=123, event="push", head_branch="main", head_sha=self.sha,
                             head_repository={"full_name": self.repo}, status="completed",
                             path=".github/workflows/rust-desktop.yml", conclusion="success")
        names = ["Test / windows-2025", "Test / macos-26-intel"] + [f"Build / {p}" for p in platforms]
        self.jobs = [dict(name=n, conclusion="success") for n in names]
        self.files = [dict(name=f"rtools-1.2.3-{p}", expired=False, size_in_bytes=42)
                      for p in platforms]

    def select(self):
        with patch("reuse.api", side_effect=[{"workflow_runs": [self.run_info]},
                                              {"jobs": self.jobs}, {"artifacts": self.files}]) as api:
            result = reuse.find_run(self.repo, self.sha, "1.2.3")
            query = parse_qs(urlsplit(api.call_args_list[0].args[0]).query)
            self.assertEqual(query.get("branch"), ["main"])
            return result

    def test_complete_branch_build(self):
        self.assertEqual(self.select(), 123)

    def test_wrong_source_or_unsuccessful_run(self):
        for change in [dict(event="pull_request"), dict(head_branch="feature"), dict(head_sha="b" * 40),
                       dict(head_repository={"full_name": "fork/RTools"}), dict(status="in_progress"),
                       dict(path=".github/workflows/other.yml"), dict(conclusion="failure")]:
            with self.subTest(change=change), patch.dict(self.run_info, change):
                self.assertIsNone(self.select())

    def test_submission_only_run_cannot_supply_a_release(self):
        self.jobs = [{"name": "Check version and release rules", "conclusion": "success"}]
        self.files = []
        self.assertIsNone(self.select())

    def test_skipped_test_or_build(self):
        for job in self.jobs:
            with self.subTest(job=job["name"]), patch.dict(job, conclusion="skipped"):
                self.assertIsNone(self.select())

    def test_expired_empty_wrong_version_or_missing_artifacts(self):
        for change in [dict(expired=True), dict(size_in_bytes=0), dict(name="rtools-1.2.2-windows-x64")]:
            with self.subTest(change=change), patch.dict(self.files[0], change):
                self.assertIsNone(self.select())
        self.files.pop()
        self.assertIsNone(self.select())

    def test_lookup_failure_leaves_run_id_unset(self):
        env = dict(GITHUB_REPOSITORY=self.repo, GITHUB_SHA=self.sha, VERSION="1.2.3")
        for response in [{"workflow_runs": []}, subprocess.TimeoutExpired("gh", 20)]:
            with patch.dict(os.environ, env), patch("reuse.api", side_effect=[response]), \
                    redirect_stdout(StringIO()) as output:
                reuse.main()
                self.assertEqual(output.getvalue(), "")
