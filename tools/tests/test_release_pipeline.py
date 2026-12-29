import json
import sys
import tarfile
import tempfile
import unittest
import zipfile
from pathlib import Path

TOOLS_DIR = Path(__file__).resolve().parents[1]
if str(TOOLS_DIR) not in sys.path:
    sys.path.insert(0, str(TOOLS_DIR))

import release_pipeline as rp


class TestResolveConfig(unittest.TestCase):
    def test_cli_mode_from_inputs_without_manifest(self) -> None:
        resolved = rp.resolve_config(
            {},
            {
                "package_name": "demo-cli",
                "binary_name": "demo",
            },
        )
        self.assertEqual(resolved["release_mode"], "cli")
        self.assertEqual(resolved["package_name"], "demo-cli")
        self.assertEqual(resolved["binary_name"], "demo")
        self.assertEqual(resolved["archive_prefix"], "demo")
        self.assertEqual(resolved["stage_dir_name"], "demo")
        self.assertEqual(resolved["profile"], "release")
        self.assertEqual(resolved["target_subdir"], "release")
        self.assertEqual(resolved["symbols_enabled"], "false")

    def test_desktop_manifest_with_structured_tables(self) -> None:
        manifest = {
            "mode": "desktop",
            "package_name": "sample-desktop",
            "binary_name": "sample-app",
            "profile": "dist",
            "packaging": {
                "smoke_cmd": "echo smoke-ok",
                "parallel_commands": [
                    {"name": "portable", "cmd": "echo portable", "os": "windows"},
                    {"name": "installer", "cmd": "echo installer", "os": "windows"},
                ],
                "extra_asset_globs": ["dist/*.exe", "dist/*.msi"],
            },
            "symbols": {
                "enabled": True,
                "globs": ["target/extra/*.pdb"],
            },
            "notes": {
                "curated_dir": "docs/release-notes",
                "require_curated": True,
                "forbidden_patterns": ["INTERNAL_CODENAME"],
            },
            "targets": [
                {
                    "id": "windows-x64",
                    "runner": "windows-latest",
                    "os": "windows",
                    "arch": "x86_64",
                    "rust_target": "x86_64-pc-windows-msvc",
                }
            ],
        }
        resolved = rp.resolve_config(manifest, {"matrix_json": rp.DEFAULT_MATRIX_JSON})
        self.assertEqual(resolved["release_mode"], "desktop")
        self.assertEqual(resolved["profile"], "dist")
        self.assertEqual(resolved["target_subdir"], "dist")
        self.assertEqual(resolved["smoke_cmd"], "echo smoke-ok")
        self.assertEqual(resolved["symbols_enabled"], "true")
        self.assertEqual(resolved["symbols_globs"], "target/extra/*.pdb")
        self.assertEqual(resolved["extra_asset_globs"], "dist/*.exe dist/*.msi")
        self.assertEqual(resolved["notes_curated_dir"], "docs/release-notes")
        self.assertEqual(resolved["notes_require_curated"], "true")
        self.assertEqual(
            json.loads(resolved["notes_forbidden_patterns_json"]), ["INTERNAL_CODENAME"]
        )
        self.assertEqual(len(json.loads(resolved["parallel_commands_json"])), 2)
        matrix = json.loads(resolved["matrix_json"])
        self.assertEqual(len(matrix["include"]), 1)
        self.assertEqual(matrix["include"][0]["id"], "windows-x64")

    def test_library_mode_allows_empty_binary_and_sets_publish_hook(self) -> None:
        manifest = {
            "mode": "library",
            "library": {
                "publish_crates": True,
                "crates": ["core-lib", "extra-lib"],
                "publish_cmd": "cargo publish --workspace",
            },
        }
        resolved = rp.resolve_config(manifest, {})
        self.assertEqual(resolved["release_mode"], "library")
        self.assertEqual(resolved["package_name"], "")
        self.assertEqual(resolved["binary_name"], "")
        self.assertEqual(resolved["library_publish_crates"], "true")
        self.assertEqual(resolved["library_crates"], "core-lib extra-lib")
        self.assertEqual(resolved["library_publish_cmd"], "cargo publish --workspace")

    def test_input_overrides_manifest_values(self) -> None:
        manifest = {
            "mode": "desktop",
            "package_name": "from-manifest",
            "binary_name": "manifest-bin",
            "profile": "dist",
        }
        resolved = rp.resolve_config(
            manifest,
            {
                "mode": "cli",
                "package_name": "from-input",
                "profile": "release",
            },
        )
        self.assertEqual(resolved["release_mode"], "cli")
        self.assertEqual(resolved["package_name"], "from-input")
        self.assertEqual(resolved["binary_name"], "manifest-bin")
        self.assertEqual(resolved["profile"], "release")

    def test_invalid_mode_and_missing_required_fields_fail_fast(self) -> None:
        with self.assertRaises(ValueError):
            rp.resolve_config({"mode": "mobile"}, {})
        with self.assertRaises(ValueError):
            rp.resolve_config({"mode": "desktop"}, {"binary_name": "app"})
        with self.assertRaises(ValueError):
            rp.resolve_config({"mode": "cli"}, {"package_name": "pkg"})

    def test_canonical_nested_release_toml_schema(self) -> None:
        manifest = {
            "version": 1,
            "mode": "desktop",
            "release": {
                "tag_prefix": "v",
                "package_name": "sample-gui",
                "binary_name": "sample-gui",
                "profile": "dist",
                "smoke_cmd": "echo desktop-smoke",
                "symbols": {
                    "separate_archive": True,
                    "patterns": ["*.pdb", "*.dwp", "*.dSYM"],
                    "forbid_in_user_packages": True,
                },
                "notes": {
                    "curated_dir": "docs/release-notes",
                    "filename_template": "{tag}.md",
                    "sanitize": True,
                    "forbidden_patterns": ["INTERNAL_ONLY"],
                },
                "delta": {
                    "enabled": True,
                    "window": 4,
                    "patch_threshold": 0.65,
                    "compression": "lz",
                    "manifest_prefix": "update-manifest",
                    "delta_targets": ["sample-gui.exe"],
                    "delta_root": "dist/app",
                },
                "library": {
                    "publish_crates_io": False,
                    "publish_cmd": "",
                },
                "targets": [
                    {
                        "id": "windows-x64",
                        "runner": "windows-latest",
                        "os": "windows",
                        "arch": "x86_64",
                        "rust_target": "x86_64-pc-windows-msvc",
                    },
                    {
                        "id": "linux-x64",
                        "runner": "ubuntu-24.04",
                        "os": "linux",
                        "arch": "x86_64",
                        "rust_target": "x86_64-unknown-linux-gnu",
                    },
                ],
            },
        }
        resolved = rp.resolve_config(manifest, {"matrix_json": rp.DEFAULT_MATRIX_JSON})
        self.assertEqual(resolved["release_mode"], "desktop")
        self.assertEqual(resolved["profile"], "dist")
        self.assertEqual(resolved["target_subdir"], "dist")
        self.assertEqual(resolved["symbols_enabled"], "true")
        self.assertEqual(resolved["symbols_globs"], "*.pdb *.dwp *.dSYM")
        self.assertEqual(resolved["notes_curated_dir"], "docs/release-notes")
        self.assertEqual(resolved["notes_leak_check"], "true")
        self.assertEqual(resolved["delta_enabled"], "true")
        self.assertEqual(resolved["delta_window"], "4")
        self.assertEqual(resolved["delta_targets"], "sample-gui.exe")
        self.assertEqual(resolved["delta_root"], "dist/app")
        matrix = json.loads(resolved["matrix_json"])
        self.assertEqual([t["id"] for t in matrix["include"]], ["windows-x64", "linux-x64"])


class TestSymbolsIsolation(unittest.TestCase):
    def test_archive_symbols_zip_and_clean_user_package_pass(self) -> None:
        with tempfile.TemporaryDirectory() as tmp:
            root = Path(tmp)
            target_dir = root / "target" / "x86_64-pc-windows-msvc" / "dist"
            target_dir.mkdir(parents=True)
            (target_dir / "demo.exe").write_bytes(b"MZ-binary")
            (target_dir / "demo.pdb").write_bytes(b"PDB-symbols")
            (target_dir / "deps").mkdir()
            (target_dir / "deps" / "dep.pdb").write_bytes(b"nested-should-ignore")

            sym_dir = root / "symbols-out"
            sym_archive = rp.archive_symbols(
                target_dirs=[target_dir],
                extra_globs=[],
                out_dir=sym_dir,
                archive_name="demo_1.0.0_windows-x86_64_symbols.zip",
            )
            self.assertIsNotNone(sym_archive)
            assert sym_archive is not None
            with zipfile.ZipFile(sym_archive, "r") as zf:
                self.assertEqual(zf.namelist(), ["demo.pdb"])

            stage_dir = root / "stage" / "demo"
            stage_dir.mkdir(parents=True)
            (stage_dir / "demo.exe").write_bytes(b"MZ-binary")

            out_dir = root / "out"
            out_dir.mkdir(parents=True)
            user_zip = out_dir / "demo_1.0.0_windows-x86_64_portable.zip"
            with zipfile.ZipFile(user_zip, "w") as zf:
                zf.write(stage_dir / "demo.exe", arcname="demo/demo.exe")

            leaks = rp.verify_no_symbol_leak(out_dir=out_dir, stage_dir=stage_dir)
            self.assertEqual(leaks, [])

    def test_archive_symbols_tar_gz_includes_dsym_bundle(self) -> None:
        with tempfile.TemporaryDirectory() as tmp:
            root = Path(tmp)
            target_dir = root / "target" / "aarch64-apple-darwin" / "release"
            dsym_dwarf = target_dir / "demo.dSYM" / "Contents" / "Resources" / "DWARF"
            dsym_dwarf.mkdir(parents=True)
            (dsym_dwarf / "demo").write_bytes(b"dwarf-data")
            (target_dir / "demo.debug").write_bytes(b"debug-data")

            sym_archive = rp.archive_symbols(
                target_dirs=[target_dir],
                extra_globs=[],
                out_dir=root / "sym",
                archive_name="demo_1.0.0_macos-arm64_symbols.tar.gz",
            )
            self.assertIsNotNone(sym_archive)
            assert sym_archive is not None
            with tarfile.open(sym_archive, "r:gz") as tf:
                names = tf.getnames()
            self.assertTrue(any(n.endswith("demo.debug") for n in names))
            self.assertTrue(any("demo.dSYM" in n for n in names))

    def test_verify_no_symbol_leak_blocks_stage_raw_zip_and_tar_leaks(self) -> None:
        with tempfile.TemporaryDirectory() as tmp:
            root = Path(tmp)
            stage_dir = root / "stage"
            stage_dir.mkdir()
            (stage_dir / "app.pdb").write_bytes(b"leak")

            out_dir = root / "out"
            out_dir.mkdir()
            (out_dir / "raw.debug").write_bytes(b"leak")

            bad_zip = out_dir / "app_1.0.0_windows-x86_64_portable.zip"
            with zipfile.ZipFile(bad_zip, "w") as zf:
                zf.writestr("app/app.exe", b"bin")
                zf.writestr("app/app.pdb", b"leaked-pdb")

            bad_tar = out_dir / "app_1.0.0_macos-arm64_portable.tar.gz"
            leaked_file = root / "dwarf_bin"
            leaked_file.write_bytes(b"dwarf")
            with tarfile.open(bad_tar, "w:gz") as tf:
                tf.add(leaked_file, arcname="app/app.dSYM/Contents/Resources/DWARF/app")

            leaks = rp.verify_no_symbol_leak(out_dir=out_dir, stage_dir=stage_dir)
            self.assertTrue(any(item.startswith("stage:") for item in leaks))
            self.assertTrue(any(item.startswith("out:") for item in leaks))
            self.assertTrue(any("zip:" in item and "app.pdb" in item for item in leaks))
            self.assertTrue(any("tar:" in item and "app.dSYM" in item for item in leaks))


class TestNotesAndLeakInterception(unittest.TestCase):
    def test_resolve_curated_notes_clean_pass(self) -> None:
        with tempfile.TemporaryDirectory() as tmp:
            root = Path(tmp)
            notes_dir = root / "docs" / "release-notes"
            notes_dir.mkdir(parents=True)
            (notes_dir / "v1.2.3.md").write_text(
                "# Release v1.2.3\n\n- Improved packaging throughput.\n",
                encoding="utf-8",
            )
            out_file = root / "out" / "notes.md"
            res = rp.resolve_notes(
                workspace=root,
                tag="v1.2.3",
                version="1.2.3",
                curated_dir="docs/release-notes",
                filename_template="{tag}.md",
                require_curated=True,
                leak_check=True,
                forbidden_patterns=["CONFIDENTIAL_CODENAME"],
                out_file=out_file,
            )
            self.assertEqual(res["has_curated_notes"], "true")
            self.assertTrue(out_file.is_file())

    def test_require_curated_missing_fails(self) -> None:
        with tempfile.TemporaryDirectory() as tmp:
            with self.assertRaises(FileNotFoundError):
                rp.resolve_notes(
                    workspace=Path(tmp),
                    tag="v1.2.3",
                    version="1.2.3",
                    curated_dir="docs/release-notes",
                    filename_template="{tag}.md",
                    require_curated=True,
                    leak_check=True,
                    forbidden_patterns=[],
                    out_file=None,
                )

    def test_path_traversal_blocked(self) -> None:
        with tempfile.TemporaryDirectory() as tmp:
            with self.assertRaises(ValueError):
                rp.resolve_notes(
                    workspace=Path(tmp),
                    tag="v1.2.3",
                    version="1.2.3",
                    curated_dir="../../etc",
                    filename_template="{tag}.md",
                    require_curated=False,
                    leak_check=True,
                    forbidden_patterns=[],
                    out_file=None,
                )

    def test_audit_intercepts_secrets_paths_private_net_and_custom_words(self) -> None:
        fake_token = "ghp_" + "A1b2C3d4E5f6G7h8I9j0K1l2M3"
        sample = "\n".join(
            [
                f"token = {fake_token}",
                r"Built from C:\Users\developer\work\repo",
                "Staging host: 192.168.10.24 and build.internal",
                "Contains SECRET_PROJECT_ALPHA reference",
            ]
        )
        violations = rp.audit_release_notes(sample, forbidden_patterns=["SECRET_PROJECT_ALPHA"])
        rules = {v["rule"] for v in violations}
        self.assertIn("github_token", rules)
        self.assertIn("local_user_path", rules)
        self.assertIn("private_ipv4", rules)
        self.assertIn("internal_domain", rules)
        self.assertIn("forbidden_pattern_1", rules)
        for v in violations:
            self.assertNotIn(fake_token, v["redacted"])


class TestParallelPackaging(unittest.TestCase):
    def test_run_parallel_executes_matching_os_commands(self) -> None:
        with tempfile.TemporaryDirectory() as tmp:
            out_dir = Path(tmp)
            commands = [
                {
                    "name": "portable",
                    "cmd": f'echo portable-done > "{out_dir / "portable.txt"}"',
                    "os": "linux",
                },
                {
                    "name": "installer",
                    "cmd": f'echo installer-done > "{out_dir / "installer.txt"}"',
                    "os": "linux",
                },
                {
                    "name": "win-only",
                    "cmd": f'echo win-only > "{out_dir / "win.txt"}"',
                    "os": "windows",
                },
            ]
            results = rp.run_parallel_commands(commands, current_os="linux", max_workers=2)
            self.assertEqual(len(results), 2)
            self.assertTrue(all(r["returncode"] == 0 for r in results))
            self.assertTrue((out_dir / "portable.txt").is_file())
            self.assertTrue((out_dir / "installer.txt").is_file())
            self.assertFalse((out_dir / "win.txt").exists())

    def test_run_parallel_reports_failure(self) -> None:
        results = rp.run_parallel_commands(
            [
                {"name": "ok", "cmd": "echo ok"},
                {"name": "fail", "cmd": "echo boom >&2; exit 2"},
            ],
            max_workers=2,
        )
        codes = {r["name"]: r["returncode"] for r in results}
        self.assertEqual(codes["ok"], 0)
        self.assertEqual(codes["fail"], 2)


class TestInstallerPackaging(unittest.TestCase):
    def test_desktop_mode_enables_installer_by_default(self) -> None:
        manifest = {
            "version": 1,
            "mode": "desktop",
            "release": {
                "package_name": "unbound-daw",
                "binary_name": "unbound-daw",
                "archive_prefix": "unbound-daw",
            },
        }
        resolved = rp.resolve_config(manifest, {})
        self.assertEqual(resolved["installer_enabled"], "true")
        self.assertEqual(resolved["installer_windows_enabled"], "true")
        self.assertEqual(resolved["installer_linux_deb_enabled"], "true")
        self.assertEqual(resolved["installer_app_id"], "dev.unbound.unbound-daw")
        self.assertEqual(resolved["installer_app_name"], "Unbound Daw")

    def test_desktop_mode_skips_builtin_installer_when_package_cmd_set(self) -> None:
        manifest = {
            "version": 1,
            "mode": "desktop",
            "release": {
                "package_name": "custom-app",
                "binary_name": "custom-app",
                "package_cmd": "bash packaging/build.sh",
            },
        }
        resolved = rp.resolve_config(manifest, {})
        self.assertEqual(resolved["installer_enabled"], "false")

    def test_desktop_mode_skips_builtin_installer_when_skip_default_archive(self) -> None:
        manifest = {
            "version": 1,
            "mode": "desktop",
            "release": {
                "package_name": "custom-app",
                "binary_name": "custom-app",
                "skip_default_archive": True,
            },
        }
        resolved = rp.resolve_config(manifest, {})
        self.assertEqual(resolved["installer_enabled"], "false")
        self.assertEqual(resolved["installer_windows_enabled"], "false")
        self.assertEqual(resolved["installer_linux_deb_enabled"], "false")

    def test_desktop_mode_skips_builtin_installer_when_matrix_has_package_cmd(self) -> None:
        manifest = {
            "version": 1,
            "mode": "desktop",
            "release": {
                "package_name": "showcase",
                "binary_name": "showcase",
            },
        }
        matrix_json = json.dumps(
            {
                "include": [
                    {
                        "id": "windows-x64",
                        "runner": "windows-latest",
                        "os": "windows",
                        "arch": "x86_64",
                        "rust_target": "x86_64-pc-windows-msvc",
                        "package_cmd": "pwsh -NoProfile -File packaging/build-windows-installer.ps1",
                    },
                    {
                        "id": "linux-x64",
                        "runner": "ubuntu-latest",
                        "os": "linux",
                        "arch": "x86_64",
                        "rust_target": "x86_64-unknown-linux-gnu",
                        "package_cmd": "bash packaging/build-linux-deb.sh",
                    },
                ]
            }
        )
        resolved = rp.resolve_config(manifest, {"matrix_json": matrix_json})
        self.assertEqual(resolved["installer_enabled"], "false")

    def test_desktop_mode_explicit_installer_enabled_overrides_default(self) -> None:
        manifest = {
            "version": 1,
            "mode": "desktop",
            "release": {
                "package_name": "custom-app",
                "binary_name": "custom-app",
                "skip_default_archive": True,
            },
        }
        resolved = rp.resolve_config(manifest, {"installer_enabled": "true"})
        self.assertEqual(resolved["installer_enabled"], "true")

    def test_cli_mode_disables_installer_by_default(self) -> None:
        manifest = {
            "version": 1,
            "mode": "cli",
            "release": {
                "package_name": "my-cli",
                "binary_name": "my-cli",
            },
        }
        resolved = rp.resolve_config(manifest, {})
        self.assertEqual(resolved["installer_enabled"], "false")

    def test_render_windows_installer_manifest_valid_toml(self) -> None:
        import tomllib

        text = rp.render_windows_installer_manifest(
            app_id="dev.unbound.daw",
            app_name="Unbound DAW",
            version="0.1.4",
            publisher="Unbound UI",
            description="Digital audio workstation built with Unbound UI",
            homepage="https://github.com/unbound-ui/unbound-daw",
            binary_name="unbound-daw",
            extra_binaries=["unbound-daw-helper"],
        )
        parsed = tomllib.loads(text)
        self.assertEqual(parsed["schema_version"], 2)
        self.assertEqual(parsed["app"]["id"], "dev.unbound.daw")
        self.assertEqual(parsed["app"]["version"], "0.1.4")
        self.assertEqual(parsed["app"]["executable"], "unbound-daw.exe")
        self.assertEqual(
            parsed["install"]["running_processes"],
            ["unbound-daw.exe", "unbound-daw-helper.exe"],
        )
        self.assertIn("%LOCALAPPDATA%", parsed["install"]["default_dir_user"])
        self.assertEqual(parsed["components"][0]["payload_prefix"], "")

    def test_build_linux_deb_produces_valid_package(self) -> None:
        import shutil
        import subprocess

        if not shutil.which("dpkg-deb"):
            self.skipTest("dpkg-deb not available")
        with tempfile.TemporaryDirectory() as tmp:
            root = Path(tmp)
            stage = root / "stage"
            stage.mkdir()
            bin_path = stage / "unbound-daw"
            bin_path.write_text("#!/bin/sh\necho ok\n", encoding="utf-8")
            bin_path.chmod(0o755)
            out_deb = root / "out" / "unbound-daw_0.1.4_amd64.deb"
            built = rp.build_linux_deb(
                stage_dir=stage,
                out_file=out_deb,
                package_name="unbound-daw",
                binary_name="unbound-daw",
                version="v0.1.4",
                arch="x86_64",
                app_name="Unbound DAW",
                publisher="Unbound UI",
                description="Unbound DAW desktop app",
                homepage="https://github.com/unbound-ui/unbound-daw",
                categories="AudioVideo;Audio;",
            )
            self.assertTrue(built.is_file())
            contents = subprocess.check_output(["dpkg-deb", "--contents", str(built)], text=True)
            self.assertIn("./usr/lib/unbound-daw/unbound-daw", contents)
            self.assertIn("./usr/bin/unbound-daw -> /usr/lib/unbound-daw/unbound-daw", contents)
            self.assertIn("./usr/share/applications/unbound-daw.desktop", contents)


if __name__ == "__main__":
    unittest.main()
