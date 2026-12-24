from __future__ import annotations

import base64
import datetime as dt
import os
import sys
import tempfile
import unittest
from pathlib import Path
from unittest import mock

TOOLS_DIR = Path(__file__).resolve().parent.parent
if str(TOOLS_DIR) not in sys.path:
    sys.path.insert(0, str(TOOLS_DIR))

import check_auto_release as car  # noqa: E402


def _b64(text: str) -> str:
    return base64.b64encode(text.encode("utf-8")).decode("ascii")


def _make_commit(sha: str, ts: str) -> dict:
    return {"sha": sha, "commit": {"committer": {"date": ts}}}


class FakeGitHubApi:
    def __init__(self, routes: dict[str, object]) -> None:
        self.routes = routes
        self.calls: list[str] = []

    def __call__(self, path: str, token: str):
        self.calls.append(path)
        return self.routes.get(path)


class TestAutoReleaseConfig(unittest.TestCase):
    def test_parse_release_auto_block(self) -> None:
        cfg = car.parse_auto_release_config(
            {
                "release": {
                    "tag_prefix": "app-v",
                    "auto": {
                        "enabled": True,
                        "gate": "full_sweep",
                        "min_commits": 5,
                        "max_wait_minutes": 120,
                        "quiet_minutes": 20,
                        "cooldown_minutes": 45,
                        "prerelease": True,
                        "ignore_paths": ["docs/**", "*.md"],
                        "targets": ["windows-x64", "linux-x64"],
                    },
                }
            }
        )
        self.assertTrue(cfg.enabled)
        self.assertEqual(cfg.gate, "full_sweep")
        self.assertEqual(cfg.min_commits, 5)
        self.assertEqual(cfg.max_wait_minutes, 120)
        self.assertEqual(cfg.quiet_minutes, 20)
        self.assertEqual(cfg.cooldown_minutes, 45)
        self.assertTrue(cfg.prerelease)
        self.assertEqual(cfg.ignore_paths, ("docs/**", "*.md"))
        self.assertEqual(cfg.targets, ("windows-x64", "linux-x64"))
        self.assertEqual(cfg.tag_prefix, "app-v")

    def test_parse_top_level_auto_block(self) -> None:
        cfg = car.parse_auto_release_config(
            {
                "auto": {
                    "enabled": True,
                    "gate": "head",
                    "min_commits": 2,
                    "targets": "win,linux",
                    "tag_prefix": "r",
                }
            }
        )
        self.assertTrue(cfg.enabled)
        self.assertEqual(cfg.gate, "head")
        self.assertEqual(cfg.min_commits, 2)
        self.assertEqual(cfg.targets, ("win", "linux"))
        self.assertEqual(cfg.tag_prefix, "r")

    def test_resolve_release_workflow_defaults(self) -> None:
        self.assertEqual(
            car.resolve_release_workflow("org/app", "org/app"), "release.yml"
        )
        self.assertEqual(
            car.resolve_release_workflow("org/private", "org/ci-worker"),
            "release-run.yml",
        )
        self.assertEqual(
            car.resolve_release_workflow("org/app", "org/app", "custom.yml"),
            "custom.yml",
        )

    def test_path_matches_any(self) -> None:
        patterns = ("docs/**", "*.md", ".agents/**", ".github/**")
        self.assertTrue(car.path_matches_any("docs/guide/intro.md", patterns))
        self.assertTrue(car.path_matches_any("README.md", patterns))
        self.assertTrue(car.path_matches_any(".github/workflows/ci.yml", patterns))
        self.assertFalse(car.path_matches_any("src/main.rs", patterns))


class TestEvaluateAutoRelease(unittest.TestCase):
    def setUp(self) -> None:
        self.now = dt.datetime(2026, 12, 22, 8, 0, 0, tzinfo=dt.timezone.utc)
        self.default_toml = """
[release]
tag_prefix = "v"

[release.auto]
enabled = true
gate = "head"
min_commits = 3
max_wait_minutes = 90
quiet_minutes = 15
cooldown_minutes = 60
prerelease = false
ignore_paths = ["docs/**", "*.md"]
"""

    def test_public_repo_uses_auto_release_toml_and_release_yml(self) -> None:
        api = FakeGitHubApi(
            {
                "/repos/org/pub": {"default_branch": "main"},
                "/repos/org/pub/commits/main": _make_commit(
                    "head1234567890", "2026-12-22T07:30:00Z"
                ),
                "/repos/org/pub/contents/.pengj-templates/auto-release.toml?ref=head1234567890": {
                    "content": _b64(self.default_toml)
                },
                "/repos/org/pub/actions/workflows/release.yml/runs?status=in_progress&per_page=10": {
                    "total_count": 0
                },
                "/repos/org/pub/actions/workflows/release.yml/runs?status=queued&per_page=10": {
                    "total_count": 0
                },
                "/repos/org/pub/actions/workflows/release.yml/runs?status=waiting&per_page=10": {
                    "total_count": 0
                },
                "/repos/org/pub/releases?per_page=30": [
                    {
                        "tag_name": "v1.0.0",
                        "draft": False,
                        "published_at": "2026-12-22T06:00:00Z",
                    }
                ],
                "/repos/org/pub/commits/v1.0.0": _make_commit(
                    "base0000000000", "2026-12-22T05:50:00Z"
                ),
                "/repos/org/pub/compare/base0000000000...head1234567890": {
                    "ahead_by": 3,
                    "status": "ahead",
                    "files": [{"filename": "src/lib.rs"}],
                    "commits": [
                        _make_commit("c1", "2026-12-22T06:30:00Z"),
                        _make_commit("c2", "2026-12-22T07:00:00Z"),
                        _make_commit("c3", "2026-12-22T07:30:00Z"),
                    ],
                },
            }
        )
        decision = car.evaluate_auto_release(
            target_repo="org/pub",
            target_token="tok",
            proxy_repo="org/pub",
            proxy_token="tok",
            now=self.now,
            gh_api=api,
        )
        self.assertTrue(decision.should_release)
        self.assertEqual(decision.candidate_sha, "head1234567890")
        self.assertEqual(decision.last_release_tag, "v1.0.0")
        self.assertEqual(decision.commit_count, 3)
        self.assertIn(
            "/repos/org/pub/actions/workflows/release.yml/runs?status=in_progress&per_page=10",
            api.calls,
        )

    def test_proxy_repo_falls_back_to_ci_worker_toml_and_release_run_yml(self) -> None:
        top_level_toml = """
[auto]
enabled = true
gate = "head"
min_commits = 2
quiet_minutes = 0
cooldown_minutes = 0
targets = ["windows-x64"]
"""
        api = FakeGitHubApi(
            {
                "/repos/org/priv": {"default_branch": "main"},
                "/repos/org/priv/commits/main": _make_commit(
                    "head9999999999", "2026-12-22T07:55:00Z"
                ),
                "/repos/org/priv/contents/.pengj-templates/auto-release.toml?ref=head9999999999": None,
                "/repos/org/priv/contents/.pengj-templates/ci-worker.toml?ref=head9999999999": {
                    "content": _b64(top_level_toml)
                },
                "/repos/org/ci-worker/actions/workflows/release-run.yml/runs?status=in_progress&per_page=10": {
                    "total_count": 1
                },
            }
        )
        decision = car.evaluate_auto_release(
            target_repo="org/priv",
            target_token="tok",
            proxy_repo="org/ci-worker",
            proxy_token="tok",
            now=self.now,
            gh_api=api,
        )
        self.assertFalse(decision.should_release)
        self.assertIn("release-run.yml already has a in_progress run", decision.reason)

    def test_ignores_docs_only_changes(self) -> None:
        api = FakeGitHubApi(
            {
                "/repos/org/pub": {"default_branch": "main"},
                "/repos/org/pub/commits/main": _make_commit(
                    "head1234567890", "2026-12-22T07:30:00Z"
                ),
                "/repos/org/pub/contents/.pengj-templates/auto-release.toml?ref=head1234567890": {
                    "content": _b64(self.default_toml)
                },
                "/repos/org/pub/actions/workflows/release.yml/runs?status=in_progress&per_page=10": {
                    "total_count": 0
                },
                "/repos/org/pub/actions/workflows/release.yml/runs?status=queued&per_page=10": {
                    "total_count": 0
                },
                "/repos/org/pub/actions/workflows/release.yml/runs?status=waiting&per_page=10": {
                    "total_count": 0
                },
                "/repos/org/pub/releases?per_page=30": [
                    {
                        "tag_name": "v1.0.0",
                        "draft": False,
                        "published_at": "2026-12-22T06:00:00Z",
                    }
                ],
                "/repos/org/pub/commits/v1.0.0": _make_commit(
                    "base0000000000", "2026-12-22T05:50:00Z"
                ),
                "/repos/org/pub/compare/base0000000000...head1234567890": {
                    "ahead_by": 5,
                    "status": "ahead",
                    "files": [
                        {"filename": "docs/notes.md"},
                        {"filename": "README.md"},
                    ],
                    "commits": [_make_commit("c1", "2026-12-22T06:30:00Z")],
                },
            }
        )
        decision = car.evaluate_auto_release(
            target_repo="org/pub",
            target_token="tok",
            proxy_repo="org/pub",
            proxy_token="tok",
            now=self.now,
            gh_api=api,
        )
        self.assertFalse(decision.should_release)
        self.assertIn("ignore_paths", decision.reason)

    def test_ignores_stale_zombie_queued_run(self) -> None:
        api = FakeGitHubApi(
            {
                "/repos/org/pub": {"default_branch": "main"},
                "/repos/org/pub/commits/main": _make_commit(
                    "head1234567890", "2026-12-22T07:30:00Z"
                ),
                "/repos/org/pub/contents/.pengj-templates/auto-release.toml?ref=head1234567890": {
                    "content": _b64(self.default_toml)
                },
                "/repos/org/pub/actions/workflows/release.yml/runs?status=in_progress&per_page=10": {
                    "total_count": 0,
                    "workflow_runs": [],
                },
                "/repos/org/pub/actions/workflows/release.yml/runs?status=queued&per_page=10": {
                    "total_count": 1,
                    "workflow_runs": [
                        {
                            "id": 47058000608,
                            "status": "queued",
                            "created_at": "2026-12-03T07:26:56Z",
                            "updated_at": "2026-12-03T07:26:56Z",
                        }
                    ],
                },
                "/repos/org/pub/actions/workflows/release.yml/runs?status=waiting&per_page=10": {
                    "total_count": 0,
                    "workflow_runs": [],
                },
                "/repos/org/pub/releases?per_page=30": [
                    {
                        "tag_name": "v1.0.0",
                        "draft": False,
                        "published_at": "2026-12-22T06:00:00Z",
                    }
                ],
                "/repos/org/pub/commits/v1.0.0": _make_commit(
                    "base0000000000", "2026-12-22T05:50:00Z"
                ),
                "/repos/org/pub/compare/base0000000000...head1234567890": {
                    "ahead_by": 3,
                    "status": "ahead",
                    "files": [{"filename": "src/lib.rs"}],
                    "commits": [
                        _make_commit("c1", "2026-12-22T06:30:00Z"),
                        _make_commit("c2", "2026-12-22T07:00:00Z"),
                        _make_commit("c3", "2026-12-22T07:30:00Z"),
                    ],
                },
            }
        )
        decision = car.evaluate_auto_release(
            target_repo="org/pub",
            target_token="tok",
            proxy_repo="org/pub",
            proxy_token="tok",
            now=self.now,
            gh_api=api,
        )
        self.assertTrue(decision.should_release)

    def test_templates_do_not_use_cross_org_secrets_inherit(self) -> None:
        root = Path(__file__).resolve().parents[2]
        auto_wf = (
            root
            / "templates"
            / "auto-release"
            / ".github"
            / "workflows"
            / "scheduled-auto-release.yml"
        ).read_text(encoding="utf-8")
        self.assertNotIn("secrets: inherit", auto_wf)
        self.assertIn("TARGET_REPO:", auto_wf)
        self.assertIn("TARGET_APP_ID:", auto_wf)
        self.assertIn("TARGET_APP_PRIVATE_KEY:", auto_wf)
        self.assertIn("TARGET_TOKEN:", auto_wf)
        self.assertNotIn("delay_seconds", auto_wf)
        self.assertNotIn("chain:", auto_wf)
        self.assertNotIn("\n  push:", auto_wf)

        reusable_wf = (
            root / ".github" / "workflows" / "scheduled-auto-release-reusable.yml"
        ).read_text(encoding="utf-8")
        self.assertNotIn("scheduled_cadence.py sleep", reusable_wf)
        self.assertNotIn("scheduled_cadence.py chain", reusable_wf)
        self.assertIn("scheduled_cadence.py cleanup", reusable_wf)

        sweep_wf = (
            root
            / "templates"
            / "rust-ci"
            / ".github"
            / "workflows"
            / "scheduled-full-sweep.yml"
        ).read_text(encoding="utf-8")
        self.assertNotIn("secrets: inherit", sweep_wf)
        self.assertIn("SCCACHE_BUCKET:", sweep_wf)

    def test_cooldown_and_quiet_compute_next_eligible_at(self) -> None:
        # Cooldown active: v1.0.0 published 30m ago, cooldown=60m -> 30.0m remaining
        api_cooldown = FakeGitHubApi(
            {
                "/repos/org/pub": {"default_branch": "main"},
                "/repos/org/pub/commits/main": _make_commit(
                    "head1234567890", "2026-12-22T07:50:00Z"
                ),
                "/repos/org/pub/contents/.pengj-templates/auto-release.toml?ref=head1234567890": {
                    "content": _b64(self.default_toml)
                },
                "/repos/org/pub/actions/workflows/release.yml/runs?status=in_progress&per_page=10": {
                    "total_count": 0
                },
                "/repos/org/pub/actions/workflows/release.yml/runs?status=queued&per_page=10": {
                    "total_count": 0
                },
                "/repos/org/pub/actions/workflows/release.yml/runs?status=waiting&per_page=10": {
                    "total_count": 0
                },
                "/repos/org/pub/releases?per_page=30": [
                    {
                        "tag_name": "v1.0.0",
                        "draft": False,
                        "published_at": "2026-12-22T07:30:00Z",
                    }
                ],
                "/repos/org/pub/commits/v1.0.0": _make_commit(
                    "base0000000000", "2026-12-22T07:25:00Z"
                ),
            }
        )
        dec_cd = car.evaluate_auto_release(
            target_repo="org/pub",
            target_token="tok",
            proxy_repo="org/pub",
            proxy_token="tok",
            now=self.now,
            gh_api=api_cooldown,
        )
        self.assertFalse(dec_cd.should_release)
        self.assertEqual(dec_cd.next_eligible_at, "2026-12-22T08:30:00Z")
        self.assertEqual(dec_cd.wait_remaining_minutes, "30.0")

        # Quiet window active: latest commit 5m ago, quiet=15m -> 10.0m remaining
        api_quiet = FakeGitHubApi(
            {
                "/repos/org/pub": {"default_branch": "main"},
                "/repos/org/pub/commits/main": _make_commit(
                    "head1234567890", "2026-12-22T07:55:00Z"
                ),
                "/repos/org/pub/contents/.pengj-templates/auto-release.toml?ref=head1234567890": {
                    "content": _b64(self.default_toml)
                },
                "/repos/org/pub/actions/workflows/release.yml/runs?status=in_progress&per_page=10": {
                    "total_count": 0
                },
                "/repos/org/pub/actions/workflows/release.yml/runs?status=queued&per_page=10": {
                    "total_count": 0
                },
                "/repos/org/pub/actions/workflows/release.yml/runs?status=waiting&per_page=10": {
                    "total_count": 0
                },
                "/repos/org/pub/releases?per_page=30": [
                    {
                        "tag_name": "v1.0.0",
                        "draft": False,
                        "published_at": "2026-12-22T06:00:00Z",
                    }
                ],
                "/repos/org/pub/commits/v1.0.0": _make_commit(
                    "base0000000000", "2026-12-22T05:50:00Z"
                ),
                "/repos/org/pub/compare/base0000000000...head1234567890": {
                    "ahead_by": 3,
                    "status": "ahead",
                    "files": [{"filename": "src/lib.rs"}],
                    "commits": [
                        _make_commit("c1", "2026-12-22T07:00:00Z"),
                        _make_commit("c2", "2026-12-22T07:30:00Z"),
                        _make_commit("c3", "2026-12-22T07:55:00Z"),
                    ],
                },
            }
        )
        dec_q = car.evaluate_auto_release(
            target_repo="org/pub",
            target_token="tok",
            proxy_repo="org/pub",
            proxy_token="tok",
            now=self.now,
            gh_api=api_quiet,
        )
        self.assertFalse(dec_q.should_release)
        self.assertEqual(dec_q.next_eligible_at, "2026-12-22T08:10:00Z")
        self.assertEqual(dec_q.wait_remaining_minutes, "10.0")

    def test_main_falls_back_to_github_repository_and_writes_output(self) -> None:
        with tempfile.TemporaryDirectory() as tmpdir:
            out_file = os.path.join(tmpdir, "gh_out")
            summary_file = os.path.join(tmpdir, "gh_summary")
            fake_decision = car.AutoReleaseDecision(
                should_release=False,
                reason="Cooldown active (30.0m < 60m since v0.1.0)",
                candidate_sha="abc123",
                last_release_tag="v0.1.0",
                commit_count=2,
                prerelease=False,
                targets="",
                next_eligible_at="2026-12-22T08:30:00Z",
                wait_remaining_minutes="30.0",
            )
            with (
                mock.patch.dict(
                    os.environ,
                    {
                        "GITHUB_REPOSITORY": "org/public-app",
                        "GITHUB_TOKEN": "gh-tok",
                        "GITHUB_OUTPUT": out_file,
                        "GITHUB_STEP_SUMMARY": summary_file,
                    },
                    clear=True,
                ),
                mock.patch.object(
                    car, "evaluate_auto_release", return_value=fake_decision
                ) as mocked,
            ):
                rc = car.main()
            self.assertEqual(rc, 0)
            kwargs = mocked.call_args.kwargs
            self.assertEqual(kwargs["target_repo"], "org/public-app")
            self.assertEqual(kwargs["proxy_repo"], "org/public-app")
            self.assertEqual(kwargs["target_token"], "gh-tok")
            self.assertEqual(kwargs["proxy_token"], "gh-tok")
            content = Path(out_file).read_text(encoding="utf-8")
            self.assertIn("should_release=false\n", content)
            self.assertIn("candidate_sha=abc123\n", content)
            self.assertIn("next_eligible_at=2026-12-22T08:30:00Z\n", content)
            self.assertIn("wait_remaining_minutes=30.0\n", content)
            summary = Path(summary_file).read_text(encoding="utf-8")
            self.assertIn("### Auto-Release Check", summary)
            self.assertIn("2026-12-22T08:30:00Z", summary)
            self.assertIn("~30.0m remaining", summary)


if __name__ == "__main__":
    unittest.main()
