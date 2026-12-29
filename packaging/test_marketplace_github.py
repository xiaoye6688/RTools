"""模拟 GitHub 环境与临时站点，验证提交、审核、发布和下架。测试禁止网络和 Git 写入。"""

from contextlib import redirect_stdout
import io
import json
import os
from pathlib import Path
import subprocess
import sys
import tempfile
import unittest
from unittest.mock import patch

from marketplace import github


SHA = "a" * 40
OWNER = github.REPO.split("/")[0]


def dispatch(action, plugin="", run=100, **env):
    base = dict(
        GITHUB_EVENT_NAME="workflow_dispatch", GITHUB_REPOSITORY=github.REPO,
        GITHUB_SHA=SHA, GITHUB_REF="refs/heads/main", GITHUB_ACTOR=OWNER,
        GITHUB_TRIGGERING_ACTOR=OWNER, GITHUB_RUN_ATTEMPT="1", GITHUB_RUN_ID=str(run),
        REVIEW_ACTION=action, REVIEW_COMMIT=SHA, REVIEW_PLUGIN=plugin,
    )
    return base | env


def write_fixture(root, key, *, wasm=False):
    """只在本次临时目录中生成独立的测试投稿，绝不读取仓库中的真实插件。"""
    folder = root / "plugins" / key
    folder.mkdir(parents=True)
    listing = dict(author="Fixture", version="1.0.0", category="测试", changelog="初次发布")
    manifest = dict(id=key, name=key, description="只供静态审核测试使用")
    if wasm:
        manifest["abi"] = 1
        # 空的模块和名为 x 的自定义段，不调用 WASM 运行器。
        (folder / "plugin.wasm").write_bytes(b"\x00asm\x01\0\0\0\0\x02\x01x")
    else:
        manifest.update(version=listing["version"], entry="index.js", permissions=[])
        (folder / "index.js").write_text(f'export default () => "{key}";', encoding="utf-8")
    for name, obj in (("listing.json", listing), ("plugin.json", manifest)):
        (folder / name).write_text(json.dumps(obj), encoding="utf-8")


class AuthorizationTests(unittest.TestCase):
    def test_only_fresh_owner_review_from_exact_commit(self):
        self.assertEqual(github.authorize(dispatch("bootstrap")).targets, github.EXAMPLES)
        for invalid in [
            {"GITHUB_REPOSITORY": "fork/RTools"}, {"GITHUB_REF": "refs/heads/other"},
            {"GITHUB_EVENT_NAME": "pull_request"}, {"GITHUB_ACTOR": "stranger"},
            {"GITHUB_TRIGGERING_ACTOR": "stranger"}, {"GITHUB_RUN_ATTEMPT": "2"},
            {"REVIEW_COMMIT": SHA[:8]}, {"REVIEW_COMMIT": "b" * 40},
            {"REVIEW_ACTION": "unknown"}, {"REVIEW_PLUGIN": "../abc"}, {"REVIEW_PLUGIN": ""},
            {"REVIEW_ACTION": "withdraw"}, {"REVIEW_ACTION": "reject", "REVIEW_REASON": "  "},
            {"REVIEW_ACTION": "reject", "REVIEW_REASON": "OK\nfile=1"},
        ]:
            with self.subTest(invalid=invalid), self.assertRaises(ValueError):
                github.authorize(dispatch("approve", "text-stats", **invalid))

    def test_push_and_pr_cannot_reach_any_publish_step(self):
        for event in ("push", "pull_request"):
            for action in ("approve", "rebuild", "bootstrap"):
                env = dispatch(action, "demo" if action == "approve" else "", GITHUB_EVENT_NAME=event)
                with self.subTest(event=event, action=action), patch.dict(os.environ, env), \
                        patch.object(sys, "argv", ["github.py", "stage"]), \
                        patch.object(subprocess, "check_output") as read, \
                        patch.object(subprocess, "run") as write:
                    with self.assertRaisesRegex(ValueError, "需要仓库所有者"):
                        github.main()
                    read.assert_not_called()
                    write.assert_not_called()

    def test_check_does_not_initialize_absent_market(self):
        with patch.object(sys, "argv", ["github.py", "check"]), \
                patch.object(subprocess, "check_output", return_value="") as read, \
                patch.object(subprocess, "run") as write, patch.object(github, "process") as process:
            github.main()
            self.assertEqual(read.call_args.args[0][:2], ["git", "ls-remote"])
            self.assertEqual(process.call_args.args[2:4], (False, "check"))
            write.assert_not_called()

    def test_branch_race_and_network_errors_cannot_reset_history(self):
        with patch.object(subprocess, "run") as run, patch.object(
            subprocess, "check_output", side_effect=[f"{SHA}\trefs/heads/marketplace", "b" * 40]
        ), self.assertRaises(ValueError):
            github.clone_market(Path("test-site"))
        self.assertEqual(run.call_args.args[0][:2], ["git", "clone"])
        with patch.object(subprocess, "run") as run, patch.object(
            subprocess, "check_output", side_effect=subprocess.CalledProcessError(1, "ls-remote")
        ), self.assertRaises(subprocess.CalledProcessError):
            github.clone_market(Path("test-site"))
        run.assert_not_called()


class MarketplaceWorkflow(unittest.TestCase):
    def setUp(self):
        scratch = tempfile.TemporaryDirectory()
        self.addCleanup(scratch.cleanup)
        parent = Path(scratch.name)
        self.site = parent / "marketplace"
        self.site.mkdir()
        self.source = parent / "submissions"
        write_fixture(self.source, "ascii-uppercase", wasm=True)
        write_fixture(self.source, "tag-dedupe")
        write_fixture(self.source, "text-stats")
        self.key = "tag-dedupe"
        self.current = self.source / "plugins" / self.key
        self.manifest = self.current / "plugin.json"
        self.old_version = self.read(self.manifest)["version"]

    @staticmethod
    def read(path):
        return json.loads(path.read_bytes())

    def listings(self):
        return {item["id"]: item for item in self.read(self.site / "catalog.json")["plugins"]}

    def run_job(self, action, key="", *, mode="stage", **env):
        existing = (self.site / "catalog.json").is_file()
        with redirect_stdout(io.StringIO()):
            github.process(self.source, self.site, existing, mode, dispatch(action, key, **env))

    def update_version(self, new):
        for path in (self.manifest, self.current / "listing.json"):
            item = self.read(path)
            item["version"] = new
            path.write_text(json.dumps(item), encoding="utf-8")

    def test_untrusted_records_ignored_and_first_boot_is_explicit(self):
        (self.source / "approved").mkdir()
        # 无论投稿人把审批记录伪造成什么状态，线上只接受现场人工批准。
        (self.source / "approved" / "fake.json").write_text("{}", encoding="utf-8")
        self.run_job("bootstrap", mode="check", GITHUB_EVENT_NAME="pull_request")
        self.run_job("bootstrap", mode="check", GITHUB_EVENT_NAME="push")
        self.assertFalse(list(self.site.iterdir()))
        self.run_job("bootstrap")
        self.assertEqual(set(self.listings()), set(github.EXAMPLES))
        self.assertFalse((self.site / "approved" / "fake.json").exists())
        audit = self.read(self.site / "reviews/100.json")
        self.assertEqual(audit["actor"], OWNER)
        self.assertEqual(audit["commit"], SHA)
        self.assertEqual(set(audit["records"]), set(github.EXAMPLES))
        with self.assertRaises(ValueError):
            self.run_job("bootstrap", run=101)

    def test_empty_site_rejects_non_publishing_actions_then_allows_bootstrap(self):
        for action in ("reject", "withdraw", "rebuild"):
            key = self.key if action != "rebuild" else ""
            with self.subTest(action=action):
                with self.assertRaisesRegex(ValueError, "请先执行 bootstrap 或 approve"):
                    self.run_job(action, key, REVIEW_REASON="暂缓" if key else "")
                self.assertFalse(list(self.site.iterdir()))
        self.run_job("bootstrap")
        self.assertEqual({key: row["runtime"] for key, row in self.listings().items()},
                         {"tag-dedupe": "js", "text-stats": "js", "ascii-uppercase": "wasm"})

    def test_symlink_submission_does_not_touch_its_target(self):
        outside = self.source / "outside.js"
        outside.write_bytes(b"untouched")
        try:
            (self.current / "link.js").symlink_to(outside)
        except OSError as error:
            self.skipTest(f"当前环境不允许创建链接，{error}")
        for mode in ("check", "stage"):
            with self.subTest(mode=mode), self.assertRaisesRegex(ValueError, "链接"):
                self.run_job("approve", self.key, mode=mode)
        self.assertEqual(outside.read_bytes(), b"untouched")
        self.assertFalse(list(self.site.iterdir()))

    def test_review_is_scoped_and_preserves_old_packages(self):
        self.run_job("approve", self.key)
        before = self.listings()
        self.assertEqual(set(before), {self.key})
        old_zip = self.site / f"packages/{self.key}/{self.old_version}.zip"
        old_bytes = old_zip.read_bytes()
        self.update_version("9999.1.0")
        self.run_job("rebuild", mode="check", GITHUB_EVENT_NAME="push")
        self.run_job("rebuild")
        self.assertEqual(before, self.listings())
        self.run_job("reject", self.key, run=101, REVIEW_REASON="请补充测试")
        self.assertEqual(before, self.listings())
        self.run_job("approve", self.key, run=102, REVIEW_FEATURED="true")
        self.assertEqual(self.listings()[self.key]["version"], "9999.1.0")
        self.assertTrue(self.listings()[self.key]["featured"])
        self.assertEqual(old_zip.read_bytes(), old_bytes)
        self.assertTrue((self.site / f"packages/{self.key}/9999.1.0.zip").exists())

    def test_withdraw_unavailable_source_and_block_downgrades(self):
        self.update_version("9999.2.0")
        self.run_job("approve", self.key)
        saved = self.current.rename(self.source / "not-in-plugins")
        self.run_job("withdraw", self.key, run=101, REVIEW_REASON="暂停发布")
        self.assertFalse(self.listings())
        self.assertIn(self.key, self.read(self.site / "history.json")["plugins"])
        saved.rename(self.current)
        self.update_version(self.old_version)
        with self.assertRaisesRegex(ValueError, "倒退"):
            self.run_job("approve", self.key, run=102)
        self.assertFalse(self.listings())

    def test_replacement_rejected_and_unrelated_approval_unblocked(self):
        self.run_job("approve", self.key)
        script = next(self.current.rglob("*.js"))
        script.write_text("throw new Error('not executed');", encoding="utf-8")
        with self.assertRaisesRegex(ValueError, "同一版本"):
            self.run_job("approve", self.key, run=101)
        with self.assertRaisesRegex(ValueError, "同一版本"):
            self.run_job("rebuild", mode="check")
        self.run_job("approve", "text-stats", run=102)
        self.assertEqual(set(self.listings()), {self.key, "text-stats"})

    def test_unexpected_zip_cannot_be_overwritten(self):
        self.run_job("approve", self.key)
        self.update_version("9999.2.0")
        conflict = self.site / f"packages/{self.key}/9999.2.0.zip"
        conflict.write_bytes(b"unrelated")
        with self.assertRaisesRegex(ValueError, "历史版本"):
            self.run_job("approve", self.key, run=102)
        self.assertEqual(conflict.read_bytes(), b"unrelated")
        self.assertEqual(self.listings()[self.key]["version"], self.old_version)


if __name__ == "__main__":
    unittest.main()
