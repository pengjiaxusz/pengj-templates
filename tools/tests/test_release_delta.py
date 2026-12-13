#!/usr/bin/env python3
"""Unit tests for tools/release_delta.py."""
import json
import os
import struct
import sys
import tempfile
import unittest

TOOLS_DIR = os.path.abspath(os.path.join(os.path.dirname(__file__), ".."))
if TOOLS_DIR not in sys.path:
    sys.path.insert(0, TOOLS_DIR)

import release_delta as rd  # noqa: E402


def encode_pjlz1_literal(raw: bytes) -> bytes:
    """Encode raw bytes into a valid PJLZ1 stream using literal runs."""
    out = bytearray(rd.LZ_MAGIC)
    out.extend(struct.pack("<Q", len(raw)))
    idx = 0
    while idx < len(raw):
        chunk = raw[idx : idx + 128]
        out.append(len(chunk) - 1)
        out.extend(chunk)
        idx += len(chunk)
    return bytes(out)


class TestReleaseDelta(unittest.TestCase):
    def test_resolve_delta_config_defaults_and_validation(self):
        cfg = rd.resolve_delta_config()
        self.assertEqual(cfg["window"], 3)
        self.assertAlmostEqual(cfg["patch_threshold"], 0.70)
        self.assertEqual(cfg["compression"], "lz")
        self.assertEqual(cfg["manifest_prefix"], "update-manifest")
        self.assertEqual(cfg["immutable_components"], [])
        self.assertEqual(cfg["delta_targets"], [])

        custom = rd.resolve_delta_config(
            window="5",
            patch_threshold="0.65",
            compression="none",
            manifest_prefix="custom-manifest",
            channel="beta",
            immutable_components="assets, data, assets",
            delta_targets="app.exe, app.exe",
        )
        self.assertEqual(custom["window"], 5)
        self.assertAlmostEqual(custom["patch_threshold"], 0.65)
        self.assertEqual(custom["compression"], "none")
        self.assertEqual(custom["manifest_prefix"], "custom-manifest")
        self.assertEqual(custom["channel"], "beta")
        self.assertEqual(custom["immutable_components"], ["assets", "data"])
        self.assertEqual(custom["delta_targets"], ["app.exe"])

        with self.assertRaises(ValueError):
            rd.resolve_delta_config(window=-1)
        with self.assertRaises(ValueError):
            rd.resolve_delta_config(patch_threshold="1.5")
        with self.assertRaises(ValueError):
            rd.resolve_delta_config(compression="zstd")
        with self.assertRaises(ValueError):
            rd.resolve_delta_config(manifest_prefix="../bad")

    def test_decompress_pjlz1_literal_rle_and_lz(self):
        # Literal "ABCD" + RLE 5x 'X' + backreference dist=4 len=4 ("XXXX")
        payload = bytearray(rd.LZ_MAGIC)
        payload.extend(struct.pack("<Q", 13))
        payload.append(3)  # 4 literals
        payload.extend(b"ABCD")
        payload.append(0x80 + (5 - 4))  # RLE 5
        payload.append(ord("X"))
        payload.append(0xC0 + (4 - 4))  # LZ len 4
        payload.extend(struct.pack("<H", 3))  # dist = 4
        self.assertEqual(rd.decompress_pjlz1(bytes(payload)), b"ABCDXXXXXXXXX")

        with self.assertRaises(ValueError):
            rd.decompress_pjlz1(b"BADHEADER")

    def test_normalize_safe_relpath_rejects_traversal(self):
        self.assertEqual(rd.normalize_safe_relpath("bin\\app.exe"), "bin/app.exe")
        for bad in ("", "/etc/passwd", "C:\\Windows\\cmd.exe", "../escape", "a/../../b"):
            with self.assertRaises(ValueError):
                rd.normalize_safe_relpath(bad)

    def test_select_historical_releases_window_k3(self):
        manifest_name = "update-manifest-windows-x64.json"
        releases = [
            {"tag_name": "v0.5.0", "draft": False, "assets": [{"name": manifest_name}]},
            {"tag_name": "v0.4.9", "draft": True, "assets": [{"name": manifest_name}]},
            {"tag_name": "v0.4.8", "draft": False, "assets": [{"name": "other.json"}]},
            {"tag_name": "v0.4.7", "draft": False, "assets": [{"name": manifest_name}]},
            {"tag_name": "v0.4.6", "draft": False, "assets": [{"name": manifest_name}]},
            {"tag_name": "v0.4.5", "draft": False, "assets": [{"name": manifest_name}]},
            {"tag_name": "v0.4.4", "draft": False, "assets": [{"name": manifest_name}]},
        ]
        selected = rd.select_historical_releases(
            releases,
            manifest_filename=manifest_name,
            current_tag="v0.5.0",
            window=3,
        )
        self.assertEqual([r["tag_name"] for r, _ in selected], ["v0.4.7", "v0.4.6", "v0.4.5"])

    def test_detect_full_package_prefers_portable_or_explicit(self):
        with tempfile.TemporaryDirectory() as td:
            with open(os.path.join(td, "demo-windows-x64.zip"), "wb") as f:
                f.write(b"alias")
            with open(os.path.join(td, "demo_0.5.0_windows-x64_portable.zip"), "wb") as f:
                f.write(b"portable-zip")
            with open(os.path.join(td, "demo_0.5.0_windows-x64_setup.exe"), "wb") as f:
                f.write(b"setup-exe")

            auto = rd.detect_full_package(td, "https://github.com/org/repo/releases/download/v0.5.0")
            self.assertIsNotNone(auto)
            self.assertTrue(auto["url"].endswith("/demo_0.5.0_windows-x64_portable.zip"))
            self.assertEqual(auto["compression"], "zip")

            explicit = rd.detect_full_package(
                td,
                "https://github.com/org/repo/releases/download/v0.5.0",
                explicit_name="demo-windows-x64.zip",
            )
            self.assertIsNotNone(explicit)
            self.assertTrue(explicit["url"].endswith("/demo-windows-x64.zip"))

    def test_run_delta_pack_restores_baseline_and_verifies_manifest(self):
        with tempfile.TemporaryDirectory() as td:
            delta_root = os.path.join(td, "stage")
            out_dir = os.path.join(td, "out")
            os.makedirs(delta_root, exist_ok=True)
            os.makedirs(out_dir, exist_ok=True)

            with open(os.path.join(delta_root, "app.exe"), "wb") as f:
                f.write(b"new-binary-v2")
            with open(os.path.join(out_dir, "demo_0.2.0_windows-x64_portable.zip"), "wb") as f:
                f.write(b"zip-bytes")

            old_raw = b"old-binary-v1"
            old_pjlz = encode_pjlz1_literal(old_raw)
            old_manifest = {
                "schema_version": 1,
                "files": [
                    {
                        "path": "app.exe",
                        "sha256": rd.compute_sha256_bytes(old_raw),
                        "archive_url": "https://github.com/org/demo/releases/download/v0.1.0/app-v1.pjlz",
                        "archive_sha256": rd.compute_sha256_bytes(old_pjlz),
                        "compression": "lz",
                    }
                ],
            }
            old_manifest_bytes = json.dumps(old_manifest).encode("utf-8")

            def fake_fetcher(repo, token):
                return [
                    {
                        "tag_name": "v0.1.0",
                        "draft": False,
                        "assets": [
                            {
                                "name": "update-manifest-windows-x64.json",
                                "browser_download_url": "https://example.invalid/manifest.json",
                            },
                            {
                                "name": "app-v1.pjlz",
                                "browser_download_url": "https://example.invalid/app-v1.pjlz",
                            },
                        ],
                    }
                ]

            def fake_downloader(rel_obj, asset_name, fallback_url, token):
                if asset_name == "update-manifest-windows-x64.json":
                    return old_manifest_bytes
                if asset_name == "app-v1.pjlz":
                    return old_pjlz
                raise AssertionError(f"Unexpected asset download: {asset_name}")

            commands = []

            def fake_runner(cmd):
                commands.append(cmd)
                if cmd[1] == "pack-manifest":
                    out_idx = cmd.index("--out-dir") + 1
                    manifest_idx = cmd.index("--out-manifest") + 1
                    staged_out = cmd[out_idx]
                    with open(cmd[manifest_idx], "w", encoding="utf-8") as f:
                        json.dump({"schema_version": 1, "version": "0.2.0"}, f)
                    with open(os.path.join(staged_out, "app.pjdelta"), "wb") as f:
                        f.write(b"delta")
                    with open(os.path.join(staged_out, "app.pjlz"), "wb") as f:
                        f.write(b"pjlz")

            result = rd.run_delta_pack(
                target_id="windows-x64",
                delta_root=delta_root,
                delta_platform="windows-x64",
                version="0.2.0",
                tag="v0.2.0",
                is_prerelease=False,
                delta_cfg=rd.resolve_delta_config(),
                out_dir=out_dir,
                release_repo="org/demo",
                updater_bin="pengj-updater",
                releases_fetcher=fake_fetcher,
                asset_downloader=fake_downloader,
                command_runner=fake_runner,
            )

            self.assertEqual(len(commands), 2)
            self.assertEqual(commands[0][1], "pack-manifest")
            self.assertIn("--prev-manifest", commands[0])
            self.assertIn("--prev-dir", commands[0])
            self.assertIn("--full-package-url", commands[0])
            self.assertEqual(commands[1][1], "verify-manifest")
            self.assertEqual(result["manifest_filename"], "update-manifest-windows-x64.json")
            self.assertEqual(result["prev_manifests_count"], 1)
            self.assertEqual(result["prev_baselines_count"], 1)
            self.assertEqual(
                result["emitted_files"],
                ["app.pjdelta", "app.pjlz", "update-manifest-windows-x64.json"],
            )
            for fname in result["emitted_files"]:
                self.assertTrue(os.path.isfile(os.path.join(out_dir, fname)))




class TestReleaseDeltaEd25519Signing(unittest.TestCase):
    def test_ed25519_signing_and_derive_public_key_env(self):
        import subprocess
        import release_delta
        # RFC 8032 Section 7.1 TEST 2
        seed2 = "4ccd089b28ff96da9db6c346ec114e0f5b8a319f35aba624da8cf6ed4fb8a6fb"
        pub2 = "3d4017c3e843895a92b70aa74d1b7ebc9c982ccf2ec4968cc0cd55f12af4660c"
        sig2 = "92a009a9f0d4cab8720e820b5f642540a2b27b5416503f8fb3762223ebdb69da085ac1e43e15996e458f3613d0f11d8c387b2eaeb4302aeeb00d291612bb0c00"
        self.assertEqual(release_delta.derive_ed25519_public_key_hex(seed2), pub2)
        self.assertEqual(release_delta.ed25519_sign(bytes.fromhex(seed2), b"\x72").hex(), sig2)
        self.assertTrue(release_delta.ed25519_verify(bytes.fromhex(pub2), b"\x72", bytes.fromhex(sig2)))
        self.assertFalse(release_delta.ed25519_verify(bytes.fromhex(pub2), b"\x73", bytes.fromhex(sig2)))

        # Reject RFC 8032 all-zero test seed
        with self.assertRaises(ValueError):
            release_delta.derive_ed25519_public_key_hex("00" * 32)

        script = os.path.join(os.path.dirname(os.path.dirname(__file__)), "release_delta.py")
        with tempfile.TemporaryDirectory() as tmp:
            gh_env = os.path.join(tmp, "github.env")
            env_unset = os.environ.copy()
            env_unset.pop("RELEASE_ED25519_PRIVATE_KEY_HEX", None)
            env_unset["GITHUB_ENV"] = gh_env
            subprocess.run([sys.executable, script, "--derive-public-key-env"], env=env_unset, capture_output=True, text=True, check=True)
            self.assertFalse(os.path.exists(gh_env))

            env_set = os.environ.copy()
            env_set["RELEASE_ED25519_PRIVATE_KEY_HEX"] = seed2
            env_set["GITHUB_ENV"] = gh_env
            res = subprocess.run([sys.executable, script, "--derive-public-key-env"], env=env_set, capture_output=True, text=True, check=True)
            self.assertNotIn(seed2, res.stdout)
            with open(gh_env, "r", encoding="utf-8") as f:
                self.assertIn(f"UNBOUND_RELEASE_ED25519_PUBLIC_KEY_HEX={pub2}", f.read())


if __name__ == "__main__":
    unittest.main()
