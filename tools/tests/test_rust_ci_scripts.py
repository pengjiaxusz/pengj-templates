#!/usr/bin/env python3
"""Unit tests for templates/rust-ci/scripts/ acceleration scripts."""

from __future__ import annotations

import json
import os
from pathlib import Path
import re
import subprocess
import sys
import tempfile
import time
import unittest

REPO_ROOT = Path(__file__).resolve().parents[2]
SCRIPTS_DIR = REPO_ROOT / "templates" / "rust-ci" / "scripts"
AFFECTED_CLOSURE = SCRIPTS_DIR / "affected_closure.py"
RESTORE_MTIME = SCRIPTS_DIR / "restore-git-mtime.py"

_HAN_RE = re.compile(r"[\u4e00-\u9fff]")
_BILINGUAL_RE = re.compile(
    r'\{%\s*if\s+options\["repo_lang"\]\s*\|\s*default\("zh"\)\s*==\s*"en"\s*%\}'
    r"(?P<en>.*?)"
    r"\{%\s*else\s*%\}"
    r"(?P<zh>.*?)"
    r"\{%\s*endif\s*%\}",
    re.DOTALL,
)


def _render_bilingual(raw: str, lang: str) -> str:
    return _BILINGUAL_RE.sub(
        lambda m: m.group("en") if lang == "en" else m.group("zh"), raw
    )


class TestRustCiScripts(unittest.TestCase):
    def test_scripts_exist_and_avoid_project_hardcoding(self) -> None:
        forbidden = (
            "dunting",
            "unbound-ui",
            "unbound-gpu",
            "unbound-widgets",
            "unbound-workspace-hack",
            "app-guest",
            "showcase",
        )
        for script in (AFFECTED_CLOSURE, RESTORE_MTIME):
            self.assertTrue(script.is_file(), f"missing {script}")
            text = script.read_text(encoding="utf-8")
            lower = text.lower()
            for token in forbidden:
                self.assertNotIn(
                    token,
                    lower,
                    f"{script.name} must not hardcode project-specific token '{token}'",
                )

    def test_bilingual_rendering_and_python_syntax(self) -> None:
        for script in (AFFECTED_CLOSURE, RESTORE_MTIME):
            raw = script.read_text(encoding="utf-8")
            # Raw template must already be valid Python syntax.
            compile(raw, str(script), "exec")

            en_text = _render_bilingual(raw, "en")
            self.assertIsNone(
                _HAN_RE.search(en_text),
                f"{script.name} rendered for en must contain zero Han characters",
            )
            self.assertNotIn("{%", en_text)
            self.assertNotIn("{{", en_text)
            compile(en_text, f"{script.name}:en", "exec")

            zh_text = _render_bilingual(raw, "zh")
            self.assertIsNotNone(
                _HAN_RE.search(zh_text),
                f"{script.name} rendered for zh must contain Han characters",
            )
            self.assertNotIn("{%", zh_text)
            self.assertNotIn("{{", zh_text)
            compile(zh_text, f"{script.name}:zh", "exec")

    def test_self_tests_pass(self) -> None:
        for script in (AFFECTED_CLOSURE, RESTORE_MTIME):
            proc = subprocess.run(
                [sys.executable, str(script), "--self-test"],
                capture_output=True,
                text=True,
                check=False,
            )
            self.assertEqual(
                proc.returncode,
                0,
                f"{script.name} --self-test failed:\n{proc.stdout}\n{proc.stderr}",
            )

    def test_affected_closure_cli_git_diff_and_json(self) -> None:
        with tempfile.TemporaryDirectory(prefix="test-affected-cli-") as tmp:
            root = Path(tmp)
            env = os.environ.copy()
            env.update(
                {
                    "GIT_AUTHOR_NAME": "Test",
                    "GIT_AUTHOR_EMAIL": "test@example.com",
                    "GIT_COMMITTER_NAME": "Test",
                    "GIT_COMMITTER_EMAIL": "test@example.com",
                }
            )
            subprocess.run(["git", "-C", str(root), "init", "-q"], check=True, env=env)
            (root / "Cargo.toml").write_text(
                '[workspace]\nmembers = ["crates/*"]\n', encoding="utf-8"
            )
            for rel, body in [
                ("crates/base/Cargo.toml", '[package]\nname = "base"\nversion = "0.1.0"\n'),
                ("crates/base/src/lib.rs", "pub fn a() {}\n"),
                (
                    "crates/top/Cargo.toml",
                    '[package]\nname = "top"\nversion = "0.1.0"\n'
                    '[dependencies]\nbase = { path = "../base" }\n',
                ),
                ("crates/top/src/lib.rs", "pub fn b() { base::a(); }\n"),
                ("crates/iso/Cargo.toml", '[package]\nname = "iso"\nversion = "0.1.0"\n'),
                ("crates/iso/src/lib.rs", "pub fn c() {}\n"),
            ]:
                p = root / rel
                p.parent.mkdir(parents=True, exist_ok=True)
                p.write_text(body, encoding="utf-8")

            subprocess.run(["git", "-C", str(root), "add", "."], check=True, env=env)
            subprocess.run(
                ["git", "-C", str(root), "commit", "-q", "-m", "init"],
                check=True,
                env=env,
            )

            # Modify a non-ASCII source file in `base`; closure must be [base, top], excluding `iso`.
            (root / "crates/base/src/模块.rs").write_text("pub fn x() {}\n", encoding="utf-8")

            proc = subprocess.run(
                [
                    sys.executable,
                    str(AFFECTED_CLOSURE),
                    "--root",
                    str(root),
                    "--base",
                    "HEAD",
                    "--dry-run",
                    "--json",
                    "--check-bin",
                    "top",
                ],
                capture_output=True,
                text=True,
                check=False,
            )
            self.assertEqual(proc.returncode, 0, proc.stderr)
            payload = json.loads(proc.stdout)
            self.assertEqual(payload["direct_crates"], ["base"])
            self.assertEqual(payload["affected_closure"], ["base", "top"])
            self.assertFalse(payload["full_run_triggered"])
            self.assertEqual(
                payload["commands"],
                [
                    ["cargo", "nextest", "run", "--no-tests=fail", "--lib", "--tests", "-p", "base"],
                    ["cargo", "check", "-p", "top", "--bin", "top"],
                ],
            )

    def test_restore_mtime_cli_restores_tracked_file(self) -> None:
        with tempfile.TemporaryDirectory(prefix="test-mtime-cli-") as tmp:
            root = Path(tmp)
            env = os.environ.copy()
            env.update(
                {
                    "GIT_AUTHOR_NAME": "Test",
                    "GIT_AUTHOR_EMAIL": "test@example.com",
                    "GIT_COMMITTER_NAME": "Test",
                    "GIT_COMMITTER_EMAIL": "test@example.com",
                    "GIT_AUTHOR_DATE": "1710000000 +0000",
                    "GIT_COMMITTER_DATE": "1710000000 +0000",
                }
            )
            subprocess.run(["git", "-C", str(root), "init", "-q"], check=True, env=env)
            tracked = root / "lib.rs"
            tracked.write_text("pub fn ok() {}\n", encoding="utf-8")
            subprocess.run(["git", "-C", str(root), "add", "lib.rs"], check=True, env=env)
            subprocess.run(
                ["git", "-C", str(root), "commit", "-q", "-m", "init"],
                check=True,
                env=env,
            )
            now = time.time()
            os.utime(tracked, (now, now))
            self.assertNotEqual(int(tracked.stat().st_mtime), 1710000000)

            proc = subprocess.run(
                [sys.executable, str(RESTORE_MTIME), "--root", str(root)],
                capture_output=True,
                text=True,
                check=False,
            )
            self.assertEqual(proc.returncode, 0, proc.stderr)
            self.assertEqual(int(tracked.stat().st_mtime), 1710000000)

    def test_reusable_workflows_wire_restore_git_mtime(self) -> None:
        for wf_name in (
            "rust-ci-reusable.yml",
            "scheduled-full-sweep-reusable.yml",
            "cache-warmer-reusable.yml",
            "live-desktop-reusable.yml",
        ):
            wf = (REPO_ROOT / ".github" / "workflows" / wf_name).read_text(encoding="utf-8")
            self.assertIn(
                "restore-git-mtime.py",
                wf,
                f"{wf_name} should invoke restore-git-mtime.py when present",
            )


if __name__ == "__main__":
    unittest.main()
