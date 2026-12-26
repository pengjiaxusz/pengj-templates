from __future__ import annotations

import sys
import unittest
from pathlib import Path

TOOLS_DIR = Path(__file__).resolve().parent.parent
if str(TOOLS_DIR) not in sys.path:
    sys.path.insert(0, str(TOOLS_DIR))

import scheduled_cadence as sc  # noqa: E402


class TestScheduledCadence(unittest.TestCase):
    def test_clamp_delay_seconds(self) -> None:
        self.assertEqual(sc.clamp_delay_seconds(None), 0)
        self.assertEqual(sc.clamp_delay_seconds("abc"), 0)
        self.assertEqual(sc.clamp_delay_seconds("-10"), 0)
        self.assertEqual(sc.clamp_delay_seconds("1800"), 1800)
        self.assertEqual(sc.clamp_delay_seconds("99999"), sc.MAX_DELAY_SECONDS)

    def test_sleep_with_heartbeat(self) -> None:
        slept: list[float] = []
        logs: list[str] = []
        total = sc.sleep_with_heartbeat(
            650,
            chunk_seconds=300,
            sleep_fn=slept.append,
            log_fn=logs.append,
        )
        self.assertEqual(total, 650)
        self.assertEqual(slept, [300, 300, 50])
        self.assertTrue(any("sleeping 650s" in line for line in logs))
        self.assertTrue(any("wait complete" in line for line in logs))

    def test_select_runs_to_delete_keeps_recent_and_failures(self) -> None:
        runs = [
            {"id": 100, "status": "in_progress", "conclusion": None},
            {"id": 99, "status": "completed", "conclusion": "success"},  # current
        ]
        # 12 older successes + 4 older failures
        for i in range(12):
            runs.append(
                {"id": 90 - i, "status": "completed", "conclusion": "success"}
            )
        for i in range(4):
            runs.append(
                {"id": 50 - i, "status": "completed", "conclusion": "failure"}
            )

        deletable = sc.select_runs_to_delete(
            runs, current_run_id=99, keep_recent=10, keep_failures=3
        )
        # Keep 90..81 (10 recent), delete 80, 79 (2 extra successes),
        # keep 50, 49, 48 (3 recent failures), delete 47 (4th failure).
        self.assertEqual(deletable, [80, 79, 47])

    def test_cleanup_old_runs_stops_on_403(self) -> None:
        calls: list[tuple[str, str]] = []

        def fake_req(method: str, path: str, token: str, payload=None):
            calls.append((method, path))
            if method == "GET":
                return 200, {
                    "workflow_runs": [
                        {"id": i, "status": "completed", "conclusion": "success"}
                        for i in range(15, 0, -1)
                    ]
                }
            return 403, "forbidden"

        logs: list[str] = []
        deleted = sc.cleanup_old_runs(
            proxy_repo="org/app",
            workflow="scheduled-auto-release.yml",
            token="tok",
            keep_recent=10,
            keep_failures=3,
            request_fn=fake_req,
            log_fn=logs.append,
        )
        self.assertEqual(deleted, 0)
        delete_calls = [c for c in calls if c[0] == "DELETE"]
        self.assertEqual(len(delete_calls), 1)
        self.assertTrue(any("HTTP 403" in line for line in logs))

    def test_dispatch_next_run_skips_when_queued(self) -> None:
        def fake_req(method: str, path: str, token: str, payload=None):
            if "status=queued" in path:
                return 200, {"total_count": 1}
            return 200, {"total_count": 0}

        logs: list[str] = []
        ok = sc.dispatch_next_run(
            proxy_repo="org/app",
            workflow="scheduled-auto-release.yml",
            token="tok",
            target_repo="org/app",
            interval_seconds=1800,
            request_fn=fake_req,
            log_fn=logs.append,
        )
        self.assertFalse(ok)
        self.assertTrue(any("already has a queued run" in line for line in logs))

    def test_dispatch_next_run_ignores_stale_zombie_queued_run(self) -> None:
        captured: list[tuple[str, str, dict | None]] = []

        def fake_req(method: str, path: str, token: str, payload=None):
            captured.append((method, path, payload))
            if method == "GET" and "status=queued" in path:
                return 200, {
                    "total_count": 1,
                    "workflow_runs": [
                        {
                            "id": 999,
                            "status": "queued",
                            "created_at": "2020-01-01T00:00:00Z",
                            "updated_at": "2020-01-01T00:00:00Z",
                        }
                    ],
                }
            if method == "GET":
                return 200, {"total_count": 0, "workflow_runs": []}
            return 204, None

        logs: list[str] = []
        ok = sc.dispatch_next_run(
            proxy_repo="org/app",
            workflow="scheduled-auto-release.yml",
            token="tok",
            target_repo="org/app",
            interval_seconds=1800,
            request_fn=fake_req,
            log_fn=logs.append,
        )
        self.assertTrue(ok)
        self.assertTrue(any("ignoring stale queued run" in line for line in logs))

    def test_dispatch_next_run_success(self) -> None:
        captured: list[tuple[str, str, dict | None]] = []

        def fake_req(method: str, path: str, token: str, payload=None):
            captured.append((method, path, payload))
            if method == "GET":
                return 200, {"total_count": 0}
            return 204, None

        ok = sc.dispatch_next_run(
            proxy_repo="org/app",
            workflow="scheduled-auto-release.yml",
            token="tok",
            target_repo="org/app",
            interval_seconds=1800,
            ref="main",
            request_fn=fake_req,
            log_fn=lambda _: None,
        )
        self.assertTrue(ok)
        post = [c for c in captured if c[0] == "POST"]
        self.assertEqual(len(post), 1)
        self.assertEqual(
            post[0][2],
            {"ref": "main", "inputs": {"delay_seconds": "1800", "chain": "true"}},
        )

    def test_dispatch_next_run_skips_when_chain_disabled_or_paused(self) -> None:
        calls: list[tuple[str, str]] = []

        def fake_req(method: str, path: str, token: str, payload=None):
            calls.append((method, path))
            return 204, None

        self.assertFalse(
            sc.dispatch_next_run(
                proxy_repo="org/app",
                workflow="scheduled-auto-release.yml",
                token="tok",
                target_repo="org/app",
                interval_seconds=1800,
                chain_enabled=False,
                request_fn=fake_req,
                log_fn=lambda _: None,
            )
        )
        self.assertFalse(
            sc.dispatch_next_run(
                proxy_repo="org/app",
                workflow="scheduled-auto-release.yml",
                token="tok",
                target_repo="org/app",
                interval_seconds=1800,
                paused=True,
                request_fn=fake_req,
                log_fn=lambda _: None,
            )
        )
        self.assertEqual(calls, [])

    def test_main_chain_respects_chain_enabled_false_and_missing_vars(self) -> None:
        import os
        from unittest import mock

        captured: list[dict] = []

        def fake_dispatch(**kwargs):
            captured.append(kwargs)
            return False

        env = {
            "PROXY_REPO": "org/app",
            "PROXY_TOKEN": "tok",
            "TARGET_REPO": "org/app",
            "CHAIN_ENABLED": "false",
        }
        with (
            mock.patch.dict(os.environ, env, clear=True),
            mock.patch.object(sc, "dispatch_next_run", side_effect=fake_dispatch),
        ):
            rc = sc.main(["chain", "--workflow", "scheduled-auto-release.yml"])
        self.assertEqual(rc, 0)
        self.assertEqual(len(captured), 1)
        self.assertFalse(captured[0]["chain_enabled"])
        self.assertFalse(captured[0]["paused"])

        env_default = {
            "PROXY_REPO": "org/app",
            "PROXY_TOKEN": "tok",
            "TARGET_REPO": "org/app",
        }
        with (
            mock.patch.dict(os.environ, env_default, clear=True),
            mock.patch.object(sc, "dispatch_next_run", side_effect=fake_dispatch),
        ):
            rc = sc.main(["chain", "--workflow", "scheduled-auto-release.yml"])
        self.assertEqual(rc, 0)
        self.assertEqual(len(captured), 2)
        self.assertFalse(captured[1]["chain_enabled"])
        self.assertFalse(captured[1]["paused"])

        for val in ("true", "1", "yes"):
            env_true = {
                "PROXY_REPO": "org/app",
                "PROXY_TOKEN": "tok",
                "TARGET_REPO": "org/app",
                "CHAIN_ENABLED": val,
            }
            with (
                mock.patch.dict(os.environ, env_true, clear=True),
                mock.patch.object(sc, "dispatch_next_run", side_effect=fake_dispatch),
            ):
                rc = sc.main(["chain", "--workflow", "scheduled-auto-release.yml"])
            self.assertEqual(rc, 0)
            self.assertTrue(captured[-1]["chain_enabled"])
            self.assertFalse(captured[-1]["paused"])

    def test_dispatch_next_run_logs_fallback_on_error(self) -> None:
        def fake_req(method: str, path: str, token: str, payload=None):
            if method == "GET":
                return 200, {"total_count": 0}
            return 403, "Resource not accessible by integration"

        logs: list[str] = []
        ok = sc.dispatch_next_run(
            proxy_repo="org/app",
            workflow="scheduled-auto-release.yml",
            token="tok",
            target_repo="org/app",
            interval_seconds=1800,
            request_fn=fake_req,
            log_fn=logs.append,
        )
        self.assertFalse(ok)
        self.assertTrue(any("Falling back to on.schedule / on.push" in line for line in logs))


if __name__ == "__main__":
    unittest.main()
