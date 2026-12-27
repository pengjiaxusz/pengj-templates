import importlib.util
import json
import subprocess
import sys
import tempfile
import unittest
from pathlib import Path

REPO_ROOT = Path(__file__).resolve().parents[2]
SCRIPT_PATH = (
    REPO_ROOT / "templates" / "agent" / ".agents" / "skills" / "repo-create" / "scripts" / "create-repo.py"
)


def load_module():
    spec = importlib.util.spec_from_file_location("create_repo_module", SCRIPT_PATH)
    assert spec is not None and spec.loader is not None
    mod = importlib.util.module_from_spec(spec)
    spec.loader.exec_module(mod)
    return mod


def run_dry_run(*extra_args: str) -> dict:
    cmd = [
        sys.executable,
        str(SCRIPT_PATH),
        "--owner",
        "example-org",
        "--name",
        "sample-app",
        "--dry-run",
        *extra_args,
    ]
    res = subprocess.run(cmd, capture_output=True, text=True, check=True)
    return json.loads(res.stdout)


class CreateRepoArchetypeTests(unittest.TestCase):
    def test_defaults_to_rust_cli_public_archetype(self) -> None:
        plan = run_dry_run()
        self.assertEqual(plan["mode"], "archetype")
        self.assertEqual(plan["archetype"], "rust-cli")
        self.assertEqual(plan["visibility"], "public")
        self.assertEqual(plan["repo_lang"], "zh")
        self.assertIn("worktree", plan["layers"])
        self.assertIn("bque", plan["layers"])
        self.assertIn("release", plan["layers"])
        self.assertIn("auto-release", plan["layers"])
        self.assertIn("--archetype", plan["cli_cmd"])
        self.assertIn("rust-cli", plan["cli_cmd"])
        self.assertIn("--visibility", plan["cli_cmd"])
        self.assertIn("public", plan["cli_cmd"])
        self.assertIn("--repo-lang", plan["cli_cmd"])

    def test_all_archetype_visibility_combinations(self) -> None:
        cases = [
            ("rust-cli", "public", ["rust", "rust-ci", "release", "auto-release"], ["ci-worker", "unbound-ui"]),
            ("rust-cli", "private", ["rust", "ci-worker", "auto-release"], ["rust-ci", "release", "unbound-ui"]),
            ("rust-lib-workspace", "public", ["rust-workspace", "rust-ci", "release", "auto-release"], ["ci-worker", "unbound-ui"]),
            ("rust-lib-workspace", "private", ["rust-workspace", "ci-worker", "auto-release"], ["rust-ci", "release", "unbound-ui"]),
            ("rust-desktop-app", "public", ["rust-workspace", "visual-delivery", "delta-release", "rust-ci", "release", "auto-release"], ["ci-worker", "unbound-ui"]),
            ("rust-desktop-app", "private", ["rust-workspace", "visual-delivery", "delta-release", "ci-worker", "auto-release"], ["rust-ci", "release", "unbound-ui"]),
        ]
        for archetype, visibility, must_have, must_not_have in cases:
            with self.subTest(archetype=archetype, visibility=visibility):
                plan = run_dry_run("--archetype", archetype, "--visibility", visibility)
                self.assertEqual(plan["mode"], "archetype")
                self.assertEqual(plan["archetype"], archetype)
                self.assertEqual(plan["visibility"], visibility)
                self.assertIn("worktree", plan["layers"])
                self.assertIn("bque", plan["layers"])
                for layer in must_have:
                    self.assertIn(layer, plan["layers"])
                for layer in must_not_have:
                    self.assertNotIn(layer, plan["layers"])
                self.assertEqual(plan["ci_worker_enabled"], visibility == "private")
                self.assertEqual(plan["remove_local_workflows"], visibility == "private")

    def test_archetype_supports_extra_overlay_layers(self) -> None:
        plan = run_dry_run(
            "--archetype",
            "rust-desktop-app",
            "--visibility",
            "public",
            "--extra-layers",
            "unbound-ui,subrepo",
        )
        self.assertEqual(plan["mode"], "archetype")
        self.assertEqual(plan["extra_layers"], ["unbound-ui", "subrepo"])
        self.assertIn("unbound-ui", plan["layers"])
        self.assertIn("subrepo", plan["layers"])
        self.assertIn("--layers", plan["cli_cmd"])
        layers_idx = plan["cli_cmd"].index("--layers")
        self.assertEqual(plan["cli_cmd"][layers_idx + 1], "unbound-ui,subrepo")

    def test_explicit_layers_override_without_archetype(self) -> None:
        plan = run_dry_run("--layers", "common,just,gate,ci,agent,vscode", "--visibility", "public")
        self.assertEqual(plan["mode"], "explicit-layers")
        self.assertIsNone(plan["archetype"])
        self.assertEqual(plan["layers"], ["common", "just", "gate", "ci", "agent", "vscode"])
        self.assertNotIn("--archetype", plan["cli_cmd"])
        self.assertNotIn("--visibility", plan["cli_cmd"])

    def test_legacy_workspace_and_lang_flags_remain_compatible(self) -> None:
        plan = run_dry_run("--workspace", "--skill-lang", "en")
        self.assertEqual(plan["mode"], "archetype")
        self.assertEqual(plan["archetype"], "rust-lib-workspace")
        self.assertEqual(plan["repo_lang"], "en")

        plan_no_zh = run_dry_run("--no-commit-zh")
        self.assertEqual(plan_no_zh["repo_lang"], "en")

    def test_blank_hello_main_has_no_rust_comments(self) -> None:
        mod = load_module()
        with tempfile.TemporaryDirectory() as tmp:
            repo_dir = Path(tmp)
            (repo_dir / "src").mkdir()
            mod.write_blank_hello_main(repo_dir)
            src = (repo_dir / "src" / "main.rs").read_text(encoding="utf-8")
            self.assertIn("hello pengj-templates", src)
            self.assertNotIn("//", src)
            self.assertNotIn("/*", src)


if __name__ == "__main__":
    unittest.main()
