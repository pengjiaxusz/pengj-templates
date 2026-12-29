#!/usr/bin/env python3
"""Reusable release pipeline helper: manifest resolution, notes audit, symbol isolation, and parallel packaging."""

from __future__ import annotations

import argparse
import concurrent.futures
import glob
import json
import os
import re
import shutil
import subprocess
import sys
import tarfile
import tempfile
import tomllib
import zipfile
from pathlib import Path
from typing import Any


VALID_MODES = ("cli", "desktop", "library")

DEBUG_SYMBOL_EXTS = (".pdb", ".dwp", ".dbg", ".debug", ".sym")
DEBUG_SYMBOL_DIR_EXTS = (".dsym",)

DEFAULT_MATRIX_JSON = (
    '{"include":['
    '{"id":"windows-x64","runner":"windows-latest","os":"windows","arch":"x86_64","rust_target":"x86_64-pc-windows-msvc"},'
    '{"id":"windows-arm64","runner":"windows-11-arm","os":"windows","arch":"arm64","rust_target":"aarch64-pc-windows-msvc"},'
    '{"id":"linux-x64","runner":"ubuntu-latest","os":"linux","arch":"x86_64","rust_target":"x86_64-unknown-linux-musl"},'
    '{"id":"linux-arm64","runner":"ubuntu-24.04-arm","os":"linux","arch":"arm64","rust_target":"aarch64-unknown-linux-musl"}'
    ']}'
)

BUILTIN_LEAK_RULES: list[tuple[str, re.Pattern[str]]] = [
    ("github_token", re.compile(r"\b(?:gh[pousr]_[A-Za-z0-9]{20,}|github_pat_[A-Za-z0-9_]{20,})\b")),
    ("aws_access_key", re.compile(r"\bAKIA[0-9A-Z]{16}\b")),
    (
        "private_key_block",
        re.compile(r"-----BEGIN (?:RSA |EC |OPENSSH |DSA |PGP )?PRIVATE KEY-----"),
    ),
    (
        "secret_assignment",
        re.compile(
            r"(?i)\b(?:api[_-]?key|secret[_-]?key|access[_-]?token|private[_-]?key|auth[_-]?token|password)\s*[:=]\s*['\"]?[A-Za-z0-9_\-/+=]{12,}"
        ),
    ),
    (
        "local_user_path",
        re.compile(r"(?i)(?:[A-Z]:\\Users\\[^\\\s\"']+|/Users/[A-Za-z0-9._-]+/|/home/[A-Za-z0-9._-]+/)"),
    ),
    (
        "private_ipv4",
        re.compile(
            r"\b(?:10\.\d{1,3}\.\d{1,3}\.\d{1,3}|192\.168\.\d{1,3}\.\d{1,3}|172\.(?:1[6-9]|2\d|3[0-1])\.\d{1,3}\.\d{1,3})\b"
        ),
    ),
    (
        "internal_domain",
        re.compile(r"(?i)\b[a-z0-9][a-z0-9-]*\.(?:internal|corp|local|lan)\b"),
    ),
]


def _parse_bool(raw: Any, default: bool = False) -> bool:
    if isinstance(raw, bool):
        return raw
    if raw is None:
        return default
    text = str(raw).strip().lower()
    if text in ("1", "true", "yes", "on"):
        return True
    if text in ("0", "false", "no", "off", ""):
        return False
    return default


def _as_str(raw: Any, default: str = "") -> str:
    if raw is None:
        return default
    if isinstance(raw, list):
        return " ".join(str(item).strip() for item in raw if str(item).strip())
    return str(raw).strip()


def _as_csv_str(raw: Any, default: str = "") -> str:
    if raw is None:
        return default
    if isinstance(raw, list):
        return ",".join(str(item).strip() for item in raw if str(item).strip())
    return str(raw).strip()


def _as_list(raw: Any) -> list[Any]:
    if raw is None:
        return []
    if isinstance(raw, list):
        return raw
    text = str(raw).strip()
    if not text:
        return []
    try:
        parsed = json.loads(text)
        if isinstance(parsed, list):
            return parsed
    except json.JSONDecodeError:
        pass
    return [item for item in text.splitlines() if item.strip()]


def _write_github_outputs(path: str | None, outputs: dict[str, Any]) -> None:
    if not path:
        return
    with open(path, "a", encoding="utf-8", newline="\n") as fh:
        for key, value in outputs.items():
            text = str(value)
            if "\n" in text:
                delim = f"EOF_{key.upper()}_RELEASE_PIPELINE"
                fh.write(f"{key}<<{delim}\n{text}\n{delim}\n")
            else:
                fh.write(f"{key}={text}\n")


def load_manifest(manifest_path: str | Path | None) -> dict[str, Any]:
    if not manifest_path:
        return {}
    path = Path(manifest_path)
    if not path.is_file():
        return {}
    with path.open("rb") as fh:
        data = tomllib.load(fh)
    if not isinstance(data, dict):
        raise ValueError(f"Release manifest must be a TOML table: {path}")
    return data


def _profile_target_subdir(profile: str) -> str:
    normalized = profile.strip() or "release"
    if normalized == "dev":
        return "debug"
    return normalized


def _normalize_matrix_json(raw: str) -> str:
    parsed = json.loads(raw)
    if not isinstance(parsed, dict) or not isinstance(parsed.get("include"), list):
        raise ValueError("matrix_json must be a JSON object with an 'include' array")
    return json.dumps(parsed, ensure_ascii=False, separators=(",", ":"))


def resolve_config(manifest: dict[str, Any], inputs: dict[str, Any]) -> dict[str, Any]:
    root = manifest.get("release") if isinstance(manifest.get("release"), dict) else manifest

    def _subtable(*names: str) -> dict[str, Any]:
        for container in (root, manifest):
            for name in names:
                val = container.get(name)
                if isinstance(val, dict):
                    return val
        return {}

    packaging = _subtable("packaging", "package")
    symbols = _subtable("symbols")
    notes = _subtable("notes", "release_notes")
    delta = _subtable("delta")
    library = _subtable("library")
    installer = _subtable("installer")

    def pick_str(input_key: str, *manifest_candidates: Any, default: str = "") -> str:
        in_val = _as_str(inputs.get(input_key))
        if in_val:
            return in_val
        for cand in manifest_candidates:
            m_val = _as_str(cand)
            if m_val:
                return m_val
        return default

    def pick_csv(input_key: str, *manifest_candidates: Any, default: str = "") -> str:
        in_val = _as_csv_str(inputs.get(input_key))
        if in_val:
            return in_val
        for cand in manifest_candidates:
            m_val = _as_csv_str(cand)
            if m_val:
                return m_val
        return default

    def pick_opt_in_bool(input_key: str, *manifest_candidates: Any) -> bool:
        if _parse_bool(inputs.get(input_key), False):
            return True
        for cand in manifest_candidates:
            if cand is not None:
                return _parse_bool(cand, False)
        return False

    mode = pick_str("mode", root.get("mode"), manifest.get("mode"), default="cli").lower()
    if mode not in VALID_MODES:
        raise ValueError(
            f"Unsupported release mode '{mode}'. Expected one of: {', '.join(VALID_MODES)}"
        )

    package_name = pick_str(
        "package_name",
        root.get("package_name"),
        root.get("package"),
        manifest.get("package_name"),
        manifest.get("package"),
    )
    binary_name = pick_str(
        "binary_name",
        root.get("binary_name"),
        root.get("binary"),
        manifest.get("binary_name"),
        manifest.get("binary"),
    )

    if mode in ("cli", "desktop"):
        if not package_name:
            raise ValueError(
                f"release mode '{mode}' requires 'package_name' via workflow input or release manifest"
            )
        if not binary_name:
            raise ValueError(
                f"release mode '{mode}' requires 'binary_name' via workflow input or release manifest"
            )

    archive_prefix = pick_str(
        "archive_prefix",
        root.get("archive_prefix"),
        manifest.get("archive_prefix"),
        default=binary_name or package_name or "release",
    )
    stage_dir_name = pick_str(
        "stage_dir_name",
        root.get("stage_dir_name"),
        manifest.get("stage_dir_name"),
        default=archive_prefix,
    )
    profile = pick_str("profile", root.get("profile"), manifest.get("profile"), default="release")
    target_subdir = _profile_target_subdir(profile)

    extra_build_cmd = pick_str(
        "extra_build_cmd",
        root.get("extra_build_cmd"),
        manifest.get("extra_build_cmd"),
    )
    extra_binaries = pick_str(
        "extra_binaries",
        root.get("extra_binaries"),
        manifest.get("extra_binaries"),
    )
    extra_copy_dirs = pick_str(
        "extra_copy_dirs",
        root.get("extra_copy_dirs"),
        manifest.get("extra_copy_dirs"),
    )
    smoke_cmd = pick_str(
        "smoke_cmd",
        packaging.get("smoke_cmd"),
        root.get("smoke_cmd"),
        manifest.get("smoke_cmd"),
    )
    package_cmd = pick_str(
        "package_cmd",
        packaging.get("package_cmd"),
        root.get("package_cmd"),
        manifest.get("package_cmd"),
    )
    skip_default_archive = pick_opt_in_bool(
        "skip_default_archive",
        packaging.get("skip_default_archive"),
        root.get("skip_default_archive"),
        manifest.get("skip_default_archive"),
    )
    extra_asset_globs = pick_str(
        "extra_asset_globs",
        packaging.get("extra_asset_globs"),
        root.get("extra_asset_globs"),
        manifest.get("extra_asset_globs"),
    )

    raw_parallel = inputs.get("parallel_package_cmds_json")
    parallel_list = _as_list(raw_parallel)
    if not parallel_list:
        parallel_list = _as_list(
            packaging.get("parallel_commands")
            or root.get("parallel_commands")
            or manifest.get("parallel_commands")
        )
    parallel_commands_json = json.dumps(parallel_list, ensure_ascii=False, separators=(",", ":"))

    symbols_enabled = pick_opt_in_bool(
        "symbols_enabled",
        symbols.get("enabled"),
        symbols.get("separate_archive"),
        root.get("symbols_enabled"),
        manifest.get("symbols_enabled"),
    )
    symbols_globs = pick_str(
        "symbols_globs",
        symbols.get("globs"),
        symbols.get("patterns"),
        root.get("symbols_globs"),
        manifest.get("symbols_globs"),
    )

    notes_curated_dir = pick_str(
        "notes_curated_dir",
        notes.get("curated_dir"),
        root.get("notes_curated_dir"),
        manifest.get("notes_curated_dir"),
    )
    notes_filename_template = pick_str(
        "notes_filename_template",
        notes.get("filename_template"),
        root.get("notes_filename_template"),
        manifest.get("notes_filename_template"),
        default="{tag}.md",
    )
    notes_require_curated = pick_opt_in_bool(
        "notes_require_curated",
        notes.get("require_curated"),
        root.get("notes_require_curated"),
        manifest.get("notes_require_curated"),
    )
    notes_leak_check = True
    if "leak_check" in notes:
        notes_leak_check = _parse_bool(notes.get("leak_check"), True)
    elif "sanitize" in notes:
        notes_leak_check = _parse_bool(notes.get("sanitize"), True)

    raw_forbidden = inputs.get("notes_forbidden_patterns_json")
    forbidden_patterns = [str(p) for p in _as_list(raw_forbidden) if str(p).strip()]
    if not forbidden_patterns:
        forbidden_patterns = [
            str(p)
            for p in _as_list(
                notes.get("forbidden_patterns")
                or root.get("notes_forbidden_patterns")
                or manifest.get("notes_forbidden_patterns")
            )
            if str(p).strip()
        ]
    notes_forbidden_patterns_json = json.dumps(
        forbidden_patterns, ensure_ascii=False, separators=(",", ":")
    )

    delta_enabled = pick_opt_in_bool(
        "delta_enabled",
        delta.get("enabled"),
        root.get("delta_enabled"),
        manifest.get("delta_enabled"),
    )
    delta_window = str(
        inputs.get("delta_window")
        if str(inputs.get("delta_window") or "").strip() not in ("", "3")
        else (delta.get("window") if delta.get("window") is not None else (inputs.get("delta_window") or 3))
    )
    delta_patch_threshold = pick_str(
        "delta_patch_threshold",
        delta.get("patch_threshold"),
        default="0.70",
    )
    delta_compression = pick_str(
        "delta_compression",
        delta.get("compression"),
        default="lz",
    )
    delta_manifest_prefix = pick_str(
        "delta_manifest_prefix",
        delta.get("manifest_prefix"),
        default="update-manifest",
    )
    delta_channel = pick_str("delta_channel", delta.get("channel"))
    delta_immutable_components = pick_csv(
        "delta_immutable_components", delta.get("immutable_components")
    )
    delta_targets = pick_csv(
        "delta_targets", delta.get("targets"), delta.get("delta_targets")
    )
    delta_root = pick_str("delta_root", delta.get("root"), delta.get("delta_root"))

    library_publish_crates = pick_opt_in_bool(
        "library_publish_crates",
        library.get("publish_crates"),
        library.get("publish_crates_io"),
        root.get("library_publish_crates"),
        manifest.get("library_publish_crates"),
    )
    library_publish_cmd = pick_str(
        "library_publish_cmd",
        library.get("publish_cmd"),
        root.get("library_publish_cmd"),
        manifest.get("library_publish_cmd"),
    )
    library_crates = pick_str(
        "library_crates",
        library.get("crates"),
        root.get("library_crates"),
        manifest.get("library_crates"),
    )

    manifest_targets = (
        manifest.get("targets")
        or manifest.get("target")
        or root.get("targets")
        or root.get("target")
    )
    manifest_matrix_raw = root.get("matrix_json") or manifest.get("matrix_json")
    input_matrix_raw = _as_str(inputs.get("matrix_json"))
    default_matrix_norm = _normalize_matrix_json(DEFAULT_MATRIX_JSON)

    chosen_matrix_json = default_matrix_norm
    if input_matrix_raw:
        input_matrix_norm = _normalize_matrix_json(input_matrix_raw)
        if input_matrix_norm != default_matrix_norm:
            chosen_matrix_json = input_matrix_norm
        elif isinstance(manifest_targets, list) and manifest_targets:
            chosen_matrix_json = _normalize_matrix_json(
                json.dumps({"include": manifest_targets}, ensure_ascii=False)
            )
        elif manifest_matrix_raw:
            chosen_matrix_json = _normalize_matrix_json(str(manifest_matrix_raw))
        else:
            chosen_matrix_json = input_matrix_norm
    elif isinstance(manifest_targets, list) and manifest_targets:
        chosen_matrix_json = _normalize_matrix_json(
            json.dumps({"include": manifest_targets}, ensure_ascii=False)
        )
    elif manifest_matrix_raw:
        chosen_matrix_json = _normalize_matrix_json(str(manifest_matrix_raw))

    parsed_matrix = json.loads(chosen_matrix_json)
    matrix_entries = parsed_matrix.get("include") or []
    if mode != "library" and not matrix_entries:
        raise ValueError(f"release mode '{mode}' requires a non-empty build matrix")

    has_matrix_package_cmd = any(
        isinstance(entry, dict) and _as_str(entry.get("package_cmd"))
        for entry in matrix_entries
    )

    default_installer_enabled = (
        mode == "desktop"
        and not skip_default_archive
        and not package_cmd
        and not parallel_list
        and not has_matrix_package_cmd
    )
    in_installer_enabled = _as_str(inputs.get("installer_enabled"))
    if in_installer_enabled:
        installer_enabled = _parse_bool(in_installer_enabled, default_installer_enabled)
    elif "enabled" in installer:
        installer_enabled = _parse_bool(installer.get("enabled"), default_installer_enabled)
    else:
        installer_enabled = default_installer_enabled

    default_app_name = (
        " ".join(part.capitalize() for part in re.split(r"[-_\s]+", archive_prefix) if part)
        or "App"
    )
    safe_id_suffix = re.sub(r"[^a-z0-9.-]+", "-", archive_prefix.lower()).strip("-") or "app"
    default_app_id = f"dev.unbound.{safe_id_suffix}"

    installer_app_id = pick_str(
        "installer_app_id",
        installer.get("app_id"),
        default=default_app_id,
    )
    installer_app_name = pick_str(
        "installer_app_name",
        installer.get("app_name"),
        default=default_app_name,
    )
    installer_publisher = pick_str(
        "installer_publisher",
        installer.get("publisher"),
        default="Unbound UI",
    )
    installer_description = pick_str(
        "installer_description",
        installer.get("description"),
        default=f"{installer_app_name} desktop application",
    )
    installer_homepage = pick_str(
        "installer_homepage",
        installer.get("homepage"),
        default="",
    )
    installer_windows_enabled = (
        _parse_bool(installer.get("windows_enabled"), installer_enabled)
        if "windows_enabled" in installer
        else installer_enabled
    )
    installer_windows_manifest = pick_str(
        "installer_windows_manifest",
        installer.get("windows_manifest"),
        installer.get("manifest"),
    )
    installer_windows_icon = pick_str(
        "installer_windows_icon",
        installer.get("windows_icon"),
        installer.get("icon"),
    )
    installer_windows_tag = pick_str(
        "installer_windows_tag",
        installer.get("windows_tag"),
        installer.get("unbound_installer_tag"),
        default="v0.6.4",
    )
    installer_windows_silent_e2e = (
        _parse_bool(installer.get("windows_silent_e2e"), True)
        if "windows_silent_e2e" in installer
        else True
    )
    installer_linux_deb_enabled = (
        _parse_bool(installer.get("linux_deb_enabled"), installer_enabled)
        if "linux_deb_enabled" in installer
        else installer_enabled
    )
    installer_linux_deb_depends = pick_str(
        "installer_linux_deb_depends",
        installer.get("linux_deb_depends"),
        default="libc6, libvulkan1",
    )
    installer_linux_deb_section = pick_str(
        "installer_linux_deb_section",
        installer.get("linux_deb_section"),
        default="utils",
    )
    installer_linux_deb_categories = pick_str(
        "installer_linux_deb_categories",
        installer.get("linux_deb_categories"),
        default="Utility;",
    )
    installer_linux_deb_icon = pick_str(
        "installer_linux_deb_icon",
        installer.get("linux_deb_icon"),
    )

    return {
        "release_mode": mode,
        "package_name": package_name,
        "binary_name": binary_name,
        "archive_prefix": archive_prefix,
        "stage_dir_name": stage_dir_name,
        "profile": profile,
        "target_subdir": target_subdir,
        "extra_build_cmd": extra_build_cmd,
        "extra_binaries": extra_binaries,
        "extra_copy_dirs": extra_copy_dirs,
        "smoke_cmd": smoke_cmd,
        "package_cmd": package_cmd,
        "skip_default_archive": "true" if skip_default_archive else "false",
        "extra_asset_globs": extra_asset_globs,
        "parallel_commands_json": parallel_commands_json,
        "symbols_enabled": "true" if symbols_enabled else "false",
        "symbols_globs": symbols_globs,
        "notes_curated_dir": notes_curated_dir,
        "notes_filename_template": notes_filename_template,
        "notes_require_curated": "true" if notes_require_curated else "false",
        "notes_leak_check": "true" if notes_leak_check else "false",
        "notes_forbidden_patterns_json": notes_forbidden_patterns_json,
        "delta_enabled": "true" if delta_enabled else "false",
        "delta_window": delta_window,
        "delta_patch_threshold": delta_patch_threshold,
        "delta_compression": delta_compression,
        "delta_manifest_prefix": delta_manifest_prefix,
        "delta_channel": delta_channel,
        "delta_immutable_components": delta_immutable_components,
        "delta_targets": delta_targets,
        "delta_root": delta_root,
        "library_publish_crates": "true" if library_publish_crates else "false",
        "library_publish_cmd": library_publish_cmd,
        "library_crates": library_crates,
        "installer_enabled": "true" if installer_enabled else "false",
        "installer_app_id": installer_app_id,
        "installer_app_name": installer_app_name,
        "installer_publisher": installer_publisher,
        "installer_description": installer_description,
        "installer_homepage": installer_homepage,
        "installer_windows_enabled": "true" if installer_windows_enabled else "false",
        "installer_windows_manifest": installer_windows_manifest,
        "installer_windows_icon": installer_windows_icon,
        "installer_windows_tag": installer_windows_tag,
        "installer_windows_silent_e2e": "true" if installer_windows_silent_e2e else "false",
        "installer_linux_deb_enabled": "true" if installer_linux_deb_enabled else "false",
        "installer_linux_deb_depends": installer_linux_deb_depends,
        "installer_linux_deb_section": installer_linux_deb_section,
        "installer_linux_deb_categories": installer_linux_deb_categories,
        "installer_linux_deb_icon": installer_linux_deb_icon,
        "matrix_json": chosen_matrix_json,
    }


def _redact_match(text: str) -> str:
    if len(text) <= 6:
        return "***"
    return f"{text[:3]}***{text[-2:]}"


def audit_release_notes(
    text: str, forbidden_patterns: list[str] | None = None
) -> list[dict[str, Any]]:
    rules: list[tuple[str, re.Pattern[str]]] = list(BUILTIN_LEAK_RULES)
    for idx, pat in enumerate(forbidden_patterns or []):
        pat_str = str(pat).strip()
        if not pat_str:
            continue
        try:
            rules.append((f"forbidden_pattern_{idx + 1}", re.compile(pat_str, re.IGNORECASE)))
        except re.error as exc:
            raise ValueError(f"Invalid forbidden_patterns regex '{pat_str}': {exc}") from exc

    violations: list[dict[str, Any]] = []
    for line_no, line in enumerate(text.splitlines(), start=1):
        for rule_name, pattern in rules:
            for match in pattern.finditer(line):
                violations.append(
                    {
                        "line": line_no,
                        "rule": rule_name,
                        "redacted": _redact_match(match.group(0)),
                    }
                )
    return violations


def _safe_resolve_under(base_dir: Path, rel_path: str) -> Path:
    base = base_dir.resolve()
    candidate = (base / rel_path).resolve()
    try:
        candidate.relative_to(base)
    except ValueError as exc:
        raise ValueError(f"Path escapes workspace root: {rel_path}") from exc
    return candidate


def resolve_notes(
    *,
    workspace: Path,
    tag: str,
    version: str,
    curated_dir: str,
    filename_template: str,
    require_curated: bool,
    leak_check: bool,
    forbidden_patterns: list[str],
    out_file: Path | None,
) -> dict[str, Any]:
    found_path: Path | None = None
    if curated_dir.strip():
        curated_base = _safe_resolve_under(workspace, curated_dir.strip())
        tpl = filename_template.strip() or "{tag}.md"
        candidates = [tpl.format(tag=tag, version=version)]
        if tpl == "{tag}.md":
            alt = f"{version}.md"
            if alt not in candidates:
                candidates.append(alt)
        for rel_name in candidates:
            cand = _safe_resolve_under(curated_base, rel_name)
            if cand.is_file():
                found_path = cand
                break

    if found_path is None:
        if require_curated:
            raise FileNotFoundError(
                f"Curated release notes required but not found for tag '{tag}' in '{curated_dir}'"
            )
        return {"has_curated_notes": "false", "notes_file": ""}

    content = found_path.read_text(encoding="utf-8")
    if not content.strip():
        raise ValueError(f"Curated release notes file is empty: {found_path}")

    if leak_check:
        violations = audit_release_notes(content, forbidden_patterns)
        if violations:
            details = "; ".join(
                f"line {v['line']} [{v['rule']}] ({v['redacted']})" for v in violations[:10]
            )
            raise ValueError(
                f"Release notes leak/sensitive-word check failed ({len(violations)} match(es)): {details}"
            )

    target_out = out_file if out_file is not None else found_path
    if out_file is not None:
        out_file.parent.mkdir(parents=True, exist_ok=True)
        out_file.write_text(content, encoding="utf-8")

    return {"has_curated_notes": "true", "notes_file": str(target_out)}


def is_debug_symbol_path(path_str: str) -> bool:
    normalized = path_str.replace("\\", "/").strip("/")
    if not normalized:
        return False
    parts = [part.lower() for part in normalized.split("/") if part]
    for part in parts:
        if any(part.endswith(ext) for ext in DEBUG_SYMBOL_DIR_EXTS):
            return True
    last = parts[-1]
    return any(last.endswith(ext) for ext in DEBUG_SYMBOL_EXTS)


def is_dedicated_symbol_archive(filename: str) -> bool:
    lower = filename.lower()
    return lower.endswith("_symbols.zip") or lower.endswith("_symbols.tar.gz") or lower.endswith("_symbols.tgz")


def collect_debug_symbols(
    target_dirs: list[Path], extra_globs: list[str] | None = None
) -> list[Path]:
    collected: list[Path] = []
    seen: set[Path] = set()

    for tdir in target_dirs:
        if not tdir.is_dir():
            continue
        for entry in sorted(tdir.iterdir(), key=lambda p: p.name):
            name_lower = entry.name.lower()
            if entry.is_file() and any(name_lower.endswith(ext) for ext in DEBUG_SYMBOL_EXTS):
                resolved = entry.resolve()
                if resolved not in seen:
                    seen.add(resolved)
                    collected.append(resolved)
            elif entry.is_dir() and any(name_lower.endswith(ext) for ext in DEBUG_SYMBOL_DIR_EXTS):
                resolved = entry.resolve()
                if resolved not in seen:
                    seen.add(resolved)
                    collected.append(resolved)

    for pattern in extra_globs or []:
        pat = pattern.strip()
        if not pat:
            continue
        candidates: list[Path] = [Path(m) for m in sorted(glob.glob(pat, recursive=True))]
        if "/" not in pat and "\\" not in pat:
            for tdir in target_dirs:
                if tdir.is_dir():
                    candidates.extend(sorted(tdir.glob(pat)))
        for p_raw in candidates:
            p = p_raw.resolve()
            if (p.is_file() or p.is_dir()) and p not in seen:
                seen.add(p)
                collected.append(p)

    return collected


def archive_symbols(
    *,
    target_dirs: list[Path],
    extra_globs: list[str],
    out_dir: Path,
    archive_name: str,
    require_symbols: bool = False,
) -> Path | None:
    items = collect_debug_symbols(target_dirs, extra_globs)
    if not items:
        if require_symbols:
            raise FileNotFoundError(
                f"No debug symbols found in {[str(d) for d in target_dirs]}"
            )
        return None

    out_dir.mkdir(parents=True, exist_ok=True)
    archive_path = out_dir / archive_name

    if archive_name.lower().endswith(".zip"):
        with zipfile.ZipFile(archive_path, "w", compression=zipfile.ZIP_DEFLATED) as zf:
            for item in items:
                if item.is_file():
                    zf.write(item, arcname=item.name)
                elif item.is_dir():
                    for sub in sorted(item.rglob("*")):
                        if sub.is_file():
                            rel = Path(item.name) / sub.relative_to(item)
                            zf.write(sub, arcname=rel.as_posix())
    elif archive_name.lower().endswith((".tar.gz", ".tgz")):
        with tarfile.open(archive_path, "w:gz") as tf:
            for item in items:
                tf.add(item, arcname=item.name)
    else:
        raise ValueError(f"Unsupported symbol archive format: {archive_name}")

    return archive_path


def verify_no_symbol_leak(
    *,
    out_dir: Path,
    stage_dir: Path | None = None,
    allow_symbol_archives: set[str] | None = None,
) -> list[str]:
    allowed = {name.lower() for name in (allow_symbol_archives or set())}
    leaks: list[str] = []

    if stage_dir is not None and stage_dir.exists():
        for path in sorted(stage_dir.rglob("*")):
            rel = path.relative_to(stage_dir).as_posix()
            if is_debug_symbol_path(rel):
                leaks.append(f"stage:{rel}")

    if out_dir.exists():
        for path in sorted(out_dir.rglob("*")):
            if not path.is_file():
                continue
            rel = path.relative_to(out_dir).as_posix()
            base_lower = path.name.lower()
            if is_dedicated_symbol_archive(path.name) or base_lower in allowed:
                continue
            if is_debug_symbol_path(rel):
                leaks.append(f"out:{rel}")
                continue
            if base_lower.endswith(".zip"):
                with zipfile.ZipFile(path, "r") as zf:
                    for member in zf.namelist():
                        if is_debug_symbol_path(member):
                            leaks.append(f"zip:{path.name}!{member}")
            elif base_lower.endswith((".tar.gz", ".tgz", ".tar")):
                with tarfile.open(path, "r:*") as tf:
                    for member in tf.getnames():
                        if is_debug_symbol_path(member):
                            leaks.append(f"tar:{path.name}!{member}")

    return leaks


def run_parallel_commands(
    commands: list[Any],
    *,
    current_os: str = "",
    max_workers: int = 4,
    cwd: Path | None = None,
    env: dict[str, str] | None = None,
) -> list[dict[str, Any]]:
    normalized: list[tuple[str, str]] = []
    os_norm = current_os.strip().lower()

    for idx, entry in enumerate(commands):
        if isinstance(entry, str):
            cmd = entry.strip()
            if cmd:
                normalized.append((f"task-{idx + 1}", cmd))
        elif isinstance(entry, dict):
            entry_os = str(entry.get("os") or "").strip().lower()
            if entry_os and os_norm and entry_os != os_norm:
                continue
            cmd = str(entry.get("cmd") or entry.get("command") or "").strip()
            name = str(entry.get("name") or f"task-{idx + 1}").strip()
            if cmd:
                normalized.append((name, cmd))
        else:
            raise ValueError(f"Unsupported parallel command item at index {idx}: {entry!r}")

    if not normalized:
        return []

    bash_bin = shutil.which("bash")
    run_env = os.environ.copy()
    if env:
        run_env.update(env)

    def _exec_one(name: str, cmd: str) -> dict[str, Any]:
        if bash_bin:
            proc = subprocess.run(
                [bash_bin, "-e", "-o", "pipefail", "-c", cmd],
                cwd=str(cwd) if cwd else None,
                env=run_env,
                capture_output=True,
                text=True,
            )
        else:
            proc = subprocess.run(
                cmd,
                shell=True,
                cwd=str(cwd) if cwd else None,
                env=run_env,
                capture_output=True,
                text=True,
            )
        return {
            "name": name,
            "cmd": cmd,
            "returncode": proc.returncode,
            "stdout": proc.stdout,
            "stderr": proc.stderr,
        }

    worker_count = max(1, min(max_workers, len(normalized)))
    results: list[dict[str, Any]] = [{}] * len(normalized)
    with concurrent.futures.ThreadPoolExecutor(max_workers=worker_count) as pool:
        future_map = {
            pool.submit(_exec_one, name, cmd): idx
            for idx, (name, cmd) in enumerate(normalized)
        }
        for future in concurrent.futures.as_completed(future_map):
            idx = future_map[future]
            results[idx] = future.result()

    return results


def _toml_str(val: str) -> str:
    return json.dumps(val, ensure_ascii=False)


def render_windows_installer_manifest(
    *,
    app_id: str,
    app_name: str,
    version: str,
    publisher: str,
    description: str,
    homepage: str,
    binary_name: str,
    extra_binaries: list[str] | None = None,
    icon_path: str = "",
) -> str:
    exe_name = binary_name if binary_name.lower().endswith(".exe") else f"{binary_name}.exe"
    procs = [exe_name]
    for extra in extra_binaries or []:
        name = extra.strip()
        if not name:
            continue
        extra_exe = name if name.lower().endswith(".exe") else f"{name}.exe"
        if extra_exe not in procs:
            procs.append(extra_exe)
    procs_toml = "[" + ", ".join(_toml_str(p) for p in procs) + "]"
    safe_dir_name = re.sub(r'[<>:"/\\|?*]+', "", app_name).strip() or binary_name
    shortcut_icon = icon_path.strip() if icon_path.strip() else exe_name

    lines = [
        "schema_version = 2",
        "",
        "[app]",
        f"id = {_toml_str(app_id)}",
        f"name = {_toml_str(app_name)}",
        f"version = {_toml_str(version)}",
        f"publisher = {_toml_str(publisher)}",
        f"description = {_toml_str(description)}",
    ]
    if homepage.strip():
        lines.append(f"homepage = {_toml_str(homepage.strip())}")
    lines.append(f"executable = {_toml_str(exe_name)}")
    if icon_path.strip():
        lines.append(f"icon = {_toml_str(icon_path.strip())}")

    lines.extend(
        [
            "",
            "[install]",
            'scope = "user_choice"',
            'default_scope = "per_user"',
            f"default_dir_user = {_toml_str(f'%LOCALAPPDATA%\\\\Programs\\\\{safe_dir_name}')}",
            f"default_dir_machine = {_toml_str(f'%PROGRAMFILES%\\\\{safe_dir_name}')}",
            "allow_dir_change = true",
            "allow_scope_change = true",
            "register_uninstaller = true",
            f"running_processes = {procs_toml}",
            'install_dir_cleanup_globs = ["*.old", "*.bak", "*.new", "*.tmp"]',
            "",
            "[[components]]",
            'id = "core"',
            f"name = {_toml_str(app_name)}",
            f"description = {_toml_str(f'{app_name} application executable and runtime assets')}",
            "required = true",
            "default_selected = true",
            'payload_prefix = ""',
            "",
            "[[shortcuts]]",
            f"name = {_toml_str(app_name)}",
            f"target = {_toml_str(exe_name)}",
            f"description = {_toml_str(f'Launch {app_name}')}",
            f"icon = {_toml_str(shortcut_icon)}",
            'working_dir = "{install_dir}"',
            'location = "start_menu_program_folder"',
            'component = "core"',
            "default_enabled = true",
            "optional = true",
            "",
            "[[shortcuts]]",
            f"name = {_toml_str(app_name)}",
            f"target = {_toml_str(exe_name)}",
            f"description = {_toml_str(f'Launch {app_name}')}",
            f"icon = {_toml_str(shortcut_icon)}",
            'working_dir = "{install_dir}"',
            'location = "desktop"',
            'component = "core"',
            "default_enabled = true",
            "optional = true",
            "",
            "[theme]",
            'mode = "system"',
            "use_mica = true",
            f"welcome_title = {_toml_str(app_name)}",
            f"welcome_subtitle = {_toml_str(description)}",
            "",
        ]
    )
    return "\n".join(lines)


def build_windows_installer(
    *,
    cli_path: Path,
    stub_path: Path,
    stage_dir: Path,
    out_file: Path,
    version: str,
    app_id: str,
    app_name: str,
    publisher: str,
    description: str,
    homepage: str,
    binary_name: str,
    extra_binaries: list[str] | None = None,
    manifest_template: Path | None = None,
    icon_path: str = "",
) -> Path:
    if not stage_dir.is_dir():
        raise FileNotFoundError(f"Stage directory not found: {stage_dir}")
    if not cli_path.is_file():
        raise FileNotFoundError(f"unbound-installer CLI not found: {cli_path}")
    if not stub_path.is_file():
        raise FileNotFoundError(f"unbound-installer stub not found: {stub_path}")

    clean_version = version.lstrip("v").strip()
    if not clean_version:
        raise ValueError("Installer version must not be empty")

    if manifest_template is not None and manifest_template.is_file():
        raw = manifest_template.read_text(encoding="utf-8")
        manifest_text = re.sub(
            r'^version\s*=\s*"[^"]*"',
            f"version = {_toml_str(clean_version)}",
            raw,
            count=1,
            flags=re.MULTILINE,
        )
    else:
        manifest_text = render_windows_installer_manifest(
            app_id=app_id,
            app_name=app_name,
            version=clean_version,
            publisher=publisher,
            description=description,
            homepage=homepage,
            binary_name=binary_name,
            extra_binaries=extra_binaries,
            icon_path=icon_path,
        )

    if re.search(r'default_dir_(?:user|machine)\s*=\s*"[^"]*\{[a-z_]+\}', manifest_text):
        raise ValueError(
            "Windows installer manifest default_dir_* must use %LOCALAPPDATA% / %PROGRAMFILES%, not {placeholder}"
        )

    out_file.parent.mkdir(parents=True, exist_ok=True)
    with tempfile.TemporaryDirectory(prefix="unbound-installer-") as tmp_dir:
        tmp_manifest = Path(tmp_dir) / "installer.release.toml"
        tmp_manifest.write_text(manifest_text, encoding="utf-8")

        subprocess.run([str(cli_path), "validate", str(tmp_manifest)], check=True)
        subprocess.run(
            [
                str(cli_path),
                "pack",
                "--manifest",
                str(tmp_manifest),
                "--source",
                str(stage_dir),
                "--stub",
                str(stub_path),
                "--output",
                str(out_file),
            ],
            check=True,
        )
    return out_file


def _deb_arch(arch: str) -> str:
    norm = arch.strip().lower()
    if norm in ("x86_64", "amd64", "x64"):
        return "amd64"
    if norm in ("aarch64", "arm64"):
        return "arm64"
    return norm or "amd64"


def build_linux_deb(
    *,
    stage_dir: Path,
    out_file: Path,
    package_name: str,
    binary_name: str,
    version: str,
    arch: str,
    app_name: str,
    publisher: str,
    description: str,
    homepage: str,
    depends: str = "libc6, libvulkan1",
    section: str = "utils",
    categories: str = "Utility;",
    extra_binaries: list[str] | None = None,
    icon_path: Path | None = None,
    workspace_dir: Path | None = None,
) -> Path:
    if not stage_dir.is_dir():
        raise FileNotFoundError(f"Stage directory not found: {stage_dir}")
    if not shutil.which("dpkg-deb"):
        raise RuntimeError("dpkg-deb is required to build Linux .deb packages")

    clean_version = version.lstrip("v").strip()
    if not clean_version:
        raise ValueError("Package version must not be empty")
    deb_version = clean_version.replace("-", "~")
    deb_pkg = re.sub(r"[^a-z0-9+.-]+", "-", package_name.lower()).strip("-")
    if not deb_pkg or not deb_pkg[0].isalnum():
        deb_pkg = f"app-{deb_pkg or 'pkg'}"
    deb_arch = _deb_arch(arch)

    main_bin_src = stage_dir / binary_name
    if not main_bin_src.is_file():
        raise FileNotFoundError(f"Primary binary not found in stage dir: {main_bin_src}")

    out_file.parent.mkdir(parents=True, exist_ok=True)
    with tempfile.TemporaryDirectory(prefix="pengj-deb-") as tmp_dir:
        pkg_root = Path(tmp_dir) / f"{deb_pkg}_{clean_version}_{deb_arch}"
        debian_dir = pkg_root / "DEBIAN"
        lib_dir = pkg_root / "usr" / "lib" / deb_pkg
        bin_dir = pkg_root / "usr" / "bin"
        apps_dir = pkg_root / "usr" / "share" / "applications"
        doc_dir = pkg_root / "usr" / "share" / "doc" / deb_pkg

        for d in (debian_dir, lib_dir, bin_dir, apps_dir, doc_dir):
            d.mkdir(parents=True, exist_ok=True)

        for entry in sorted(stage_dir.iterdir(), key=lambda p: p.name):
            dst = lib_dir / entry.name
            if entry.is_dir():
                shutil.copytree(entry, dst, dirs_exist_ok=True)
            else:
                shutil.copy2(entry, dst)

        installed_main = lib_dir / binary_name
        installed_main.chmod(0o755)
        os.symlink(f"/usr/lib/{deb_pkg}/{binary_name}", bin_dir / binary_name)

        for extra in extra_binaries or []:
            ename = extra.strip()
            if ename and (lib_dir / ename).is_file():
                (lib_dir / ename).chmod(0o755)
                link_path = bin_dir / ename
                if not link_path.exists() and not link_path.is_symlink():
                    os.symlink(f"/usr/lib/{deb_pkg}/{ename}", link_path)

        icon_entry = "application-x-executable"
        if icon_path is not None and icon_path.is_file():
            ext = icon_path.suffix.lower()
            if ext == ".svg":
                icon_dir = pkg_root / "usr" / "share" / "icons" / "hicolor" / "scalable" / "apps"
                icon_dir.mkdir(parents=True, exist_ok=True)
                shutil.copy2(icon_path, icon_dir / f"{deb_pkg}.svg")
                icon_entry = deb_pkg
            elif ext == ".png":
                icon_dir = pkg_root / "usr" / "share" / "icons" / "hicolor" / "256x256" / "apps"
                icon_dir.mkdir(parents=True, exist_ok=True)
                shutil.copy2(icon_path, icon_dir / f"{deb_pkg}.png")
                icon_entry = deb_pkg

        if workspace_dir is not None:
            notices = workspace_dir / "THIRD_PARTY_NOTICES.md"
            if notices.is_file():
                shutil.copy2(notices, doc_dir / "THIRD_PARTY_NOTICES.md")

        cats = categories.strip() or "Utility;"
        if not cats.endswith(";"):
            cats += ";"
        desktop_content = "\n".join(
            [
                "[Desktop Entry]",
                "Type=Application",
                f"Name={app_name}",
                f"Comment={description}",
                f"Exec=/usr/bin/{binary_name}",
                f"Icon={icon_entry}",
                "Terminal=false",
                f"Categories={cats}",
                "",
            ]
        )
        desktop_file = apps_dir / f"{deb_pkg}.desktop"
        desktop_file.write_text(desktop_content, encoding="utf-8")
        desktop_file.chmod(0o644)

        total_bytes = sum(
            p.stat().st_size for p in (pkg_root / "usr").rglob("*") if p.is_file() and not p.is_symlink()
        )
        installed_size_kb = max(1, (total_bytes + 1023) // 1024)
        short_desc = " ".join(description.splitlines()).strip() or f"{app_name} desktop application"
        maintainer = f"{publisher} <maintainers@unbound-ui.dev>"
        control_lines = [
            f"Package: {deb_pkg}",
            f"Version: {deb_version}",
            f"Section: {section.strip() or 'utils'}",
            "Priority: optional",
            f"Architecture: {deb_arch}",
            f"Installed-Size: {installed_size_kb}",
            f"Depends: {depends.strip() or 'libc6'}",
            f"Maintainer: {maintainer}",
        ]
        if homepage.strip():
            control_lines.append(f"Homepage: {homepage.strip()}")
        control_lines.append(f"Description: {short_desc}")
        control_lines.append(f" {short_desc}")
        control_lines.append("")
        control_file = debian_dir / "control"
        control_file.write_text("\n".join(control_lines), encoding="utf-8")
        control_file.chmod(0o644)

        subprocess.run(
            ["dpkg-deb", "--build", "--root-owner-group", str(pkg_root), str(out_file)],
            check=True,
        )
    return out_file


def _cmd_build_windows_installer(args: argparse.Namespace) -> int:
    extra_bins = [b for b in (args.extra_binaries or "").split() if b.strip()]
    manifest_tpl = Path(args.manifest) if args.manifest else None
    out = build_windows_installer(
        cli_path=Path(args.cli),
        stub_path=Path(args.stub),
        stage_dir=Path(args.stage_dir),
        out_file=Path(args.out_file),
        version=args.version,
        app_id=args.app_id,
        app_name=args.app_name,
        publisher=args.publisher,
        description=args.description,
        homepage=args.homepage,
        binary_name=args.binary_name,
        extra_binaries=extra_bins,
        manifest_template=manifest_tpl,
        icon_path=args.icon,
    )
    print(f"Built Windows installer: {out}")
    return 0


def _cmd_build_linux_deb(args: argparse.Namespace) -> int:
    extra_bins = [b for b in (args.extra_binaries or "").split() if b.strip()]
    icon_p = Path(args.icon) if args.icon else None
    ws_p = Path(args.workspace) if args.workspace else None
    out = build_linux_deb(
        stage_dir=Path(args.stage_dir),
        out_file=Path(args.out_file),
        package_name=args.package_name,
        binary_name=args.binary_name,
        version=args.version,
        arch=args.arch,
        app_name=args.app_name,
        publisher=args.publisher,
        description=args.description,
        homepage=args.homepage,
        depends=args.depends,
        section=args.section,
        categories=args.categories,
        extra_binaries=extra_bins,
        icon_path=icon_p,
        workspace_dir=ws_p,
    )
    print(f"Built Linux .deb package: {out}")
    return 0


def _cmd_resolve_config(args: argparse.Namespace) -> int:
    manifest = load_manifest(args.manifest)
    inputs = {
        "mode": os.environ.get("INPUT_MODE", ""),
        "package_name": os.environ.get("INPUT_PACKAGE_NAME", ""),
        "binary_name": os.environ.get("INPUT_BINARY_NAME", ""),
        "archive_prefix": os.environ.get("INPUT_ARCHIVE_PREFIX", ""),
        "stage_dir_name": os.environ.get("INPUT_STAGE_DIR_NAME", ""),
        "profile": os.environ.get("INPUT_PROFILE", ""),
        "extra_build_cmd": os.environ.get("INPUT_EXTRA_BUILD_CMD", ""),
        "extra_binaries": os.environ.get("INPUT_EXTRA_BINARIES", ""),
        "extra_copy_dirs": os.environ.get("INPUT_EXTRA_COPY_DIRS", ""),
        "smoke_cmd": os.environ.get("INPUT_SMOKE_CMD", ""),
        "package_cmd": os.environ.get("INPUT_PACKAGE_CMD", ""),
        "skip_default_archive": os.environ.get("INPUT_SKIP_DEFAULT_ARCHIVE", ""),
        "extra_asset_globs": os.environ.get("INPUT_EXTRA_ASSET_GLOBS", ""),
        "parallel_package_cmds_json": os.environ.get("INPUT_PARALLEL_PACKAGE_CMDS_JSON", ""),
        "symbols_enabled": os.environ.get("INPUT_SYMBOLS_ENABLED", ""),
        "symbols_globs": os.environ.get("INPUT_SYMBOLS_GLOBS", ""),
        "notes_curated_dir": os.environ.get("INPUT_NOTES_CURATED_DIR", ""),
        "notes_filename_template": os.environ.get("INPUT_NOTES_FILENAME_TEMPLATE", ""),
        "notes_require_curated": os.environ.get("INPUT_NOTES_REQUIRE_CURATED", ""),
        "notes_forbidden_patterns_json": os.environ.get("INPUT_NOTES_FORBIDDEN_PATTERNS_JSON", ""),
        "delta_enabled": os.environ.get("INPUT_DELTA_ENABLED", ""),
        "delta_window": os.environ.get("INPUT_DELTA_WINDOW", ""),
        "delta_patch_threshold": os.environ.get("INPUT_DELTA_PATCH_THRESHOLD", ""),
        "delta_compression": os.environ.get("INPUT_DELTA_COMPRESSION", ""),
        "delta_manifest_prefix": os.environ.get("INPUT_DELTA_MANIFEST_PREFIX", ""),
        "delta_channel": os.environ.get("INPUT_DELTA_CHANNEL", ""),
        "delta_immutable_components": os.environ.get("INPUT_DELTA_IMMUTABLE_COMPONENTS", ""),
        "delta_targets": os.environ.get("INPUT_DELTA_TARGETS", ""),
        "delta_root": os.environ.get("INPUT_DELTA_ROOT", ""),
        "library_publish_crates": os.environ.get("INPUT_LIBRARY_PUBLISH_CRATES", ""),
        "library_publish_cmd": os.environ.get("INPUT_LIBRARY_PUBLISH_CMD", ""),
        "library_crates": os.environ.get("INPUT_LIBRARY_CRATES", ""),
        "installer_enabled": os.environ.get("INPUT_INSTALLER_ENABLED", ""),
        "matrix_json": os.environ.get("INPUT_MATRIX_JSON", ""),
    }
    resolved = resolve_config(manifest, inputs)
    _write_github_outputs(args.github_output, resolved)
    print(json.dumps(resolved, ensure_ascii=False, indent=2))
    return 0


def _cmd_resolve_notes(args: argparse.Namespace) -> int:
    patterns = [str(p) for p in _as_list(args.forbidden_patterns_json) if str(p).strip()]
    result = resolve_notes(
        workspace=Path(args.workspace),
        tag=args.tag,
        version=args.version,
        curated_dir=args.curated_dir,
        filename_template=args.filename_template,
        require_curated=_parse_bool(args.require_curated, False),
        leak_check=_parse_bool(args.leak_check, True),
        forbidden_patterns=patterns,
        out_file=Path(args.out_file) if args.out_file else None,
    )
    _write_github_outputs(args.github_output, result)
    print(json.dumps(result, ensure_ascii=False))
    return 0


def _cmd_audit_notes(args: argparse.Namespace) -> int:
    patterns = [str(p) for p in _as_list(args.forbidden_patterns_json) if str(p).strip()]
    text = Path(args.file).read_text(encoding="utf-8")
    violations = audit_release_notes(text, patterns)
    if violations:
        for item in violations:
            print(
                f"::error::Release notes leak detected at line {item['line']} [{item['rule']}]: {item['redacted']}",
                file=sys.stderr,
            )
        return 1
    print(f"Release notes audit passed: {args.file}")
    return 0


def _cmd_archive_symbols(args: argparse.Namespace) -> int:
    target_dirs = [Path(p) for p in args.target_dir if p]
    extra_globs = [g for g in (args.globs or "").split() if g.strip()]
    archive_path = archive_symbols(
        target_dirs=target_dirs,
        extra_globs=extra_globs,
        out_dir=Path(args.out_dir),
        archive_name=args.archive_name,
        require_symbols=_parse_bool(args.require_symbols, False),
    )
    outputs = {"symbols_archive": str(archive_path) if archive_path else ""}
    _write_github_outputs(args.github_output, outputs)
    if archive_path:
        print(f"Archived debug symbols: {archive_path}")
    else:
        print("::warning::symbols_enabled=true but no debug symbol files were found in target directories.")
    return 0


def _cmd_verify_no_symbol_leak(args: argparse.Namespace) -> int:
    leaks = verify_no_symbol_leak(
        out_dir=Path(args.out_dir),
        stage_dir=Path(args.stage_dir) if args.stage_dir else None,
        allow_symbol_archives=set(args.allow_symbol_archive or []),
    )
    if leaks:
        for leak in leaks:
            print(f"::error::Debug symbol leaked into user-facing release artifact: {leak}", file=sys.stderr)
        return 1
    print(f"Symbol isolation check passed for {args.out_dir}")
    return 0


def _cmd_run_parallel(args: argparse.Namespace) -> int:
    commands = _as_list(args.commands_json)
    results = run_parallel_commands(
        commands,
        current_os=args.os or "",
        max_workers=args.max_workers,
    )
    failed = 0
    for item in results:
        print(f"=== [{item['name']}] exit={item['returncode']} ===")
        if item["stdout"]:
            print(item["stdout"].rstrip())
        if item["stderr"]:
            print(item["stderr"].rstrip(), file=sys.stderr)
        if item["returncode"] != 0:
            failed += 1
    if failed:
        print(f"::error::{failed} parallel packaging command(s) failed.", file=sys.stderr)
        return 1
    return 0


def build_parser() -> argparse.ArgumentParser:
    parser = argparse.ArgumentParser(description="Reusable release pipeline helper")
    sub = parser.add_subparsers(dest="command", required=True)

    p_cfg = sub.add_parser("resolve-config", help="Resolve release manifest + workflow inputs")
    p_cfg.add_argument("--manifest", default=".pengj-templates/release.toml")
    p_cfg.add_argument("--github-output", default=os.environ.get("GITHUB_OUTPUT", ""))
    p_cfg.set_defaults(func=_cmd_resolve_config)

    p_notes = sub.add_parser("resolve-notes", help="Locate and audit optional curated release notes")
    p_notes.add_argument("--workspace", default=".")
    p_notes.add_argument("--tag", required=True)
    p_notes.add_argument("--version", required=True)
    p_notes.add_argument("--curated-dir", default="")
    p_notes.add_argument("--filename-template", default="{tag}.md")
    p_notes.add_argument("--require-curated", default="false")
    p_notes.add_argument("--leak-check", default="true")
    p_notes.add_argument("--forbidden-patterns-json", default="[]")
    p_notes.add_argument("--out-file", default="")
    p_notes.add_argument("--github-output", default=os.environ.get("GITHUB_OUTPUT", ""))
    p_notes.set_defaults(func=_cmd_resolve_notes)

    p_audit = sub.add_parser("audit-notes", help="Audit a release notes file for leaks/forbidden words")
    p_audit.add_argument("--file", required=True)
    p_audit.add_argument("--forbidden-patterns-json", default="[]")
    p_audit.set_defaults(func=_cmd_audit_notes)

    p_sym = sub.add_parser("archive-symbols", help="Archive debug symbols into a dedicated archive")
    p_sym.add_argument("--target-dir", action="append", required=True)
    p_sym.add_argument("--globs", default="")
    p_sym.add_argument("--out-dir", required=True)
    p_sym.add_argument("--archive-name", required=True)
    p_sym.add_argument("--require-symbols", default="false")
    p_sym.add_argument("--github-output", default=os.environ.get("GITHUB_OUTPUT", ""))
    p_sym.set_defaults(func=_cmd_archive_symbols)

    p_verify = sub.add_parser(
        "verify-no-symbol-leak",
        help="Verify no debug symbols leaked into stage dir or user-facing packages",
    )
    p_verify.add_argument("--out-dir", required=True)
    p_verify.add_argument("--stage-dir", default="")
    p_verify.add_argument("--allow-symbol-archive", action="append", default=[])
    p_verify.set_defaults(func=_cmd_verify_no_symbol_leak)

    p_par = sub.add_parser("run-parallel", help="Run multiple packaging commands concurrently")
    p_par.add_argument("--commands-json", required=True)
    p_par.add_argument("--os", default="")
    p_par.add_argument("--max-workers", type=int, default=4)
    p_par.set_defaults(func=_cmd_run_parallel)

    p_win = sub.add_parser("build-windows-installer", help="Build Windows Setup .exe via unbound-installer")
    p_win.add_argument("--cli", required=True)
    p_win.add_argument("--stub", required=True)
    p_win.add_argument("--stage-dir", required=True)
    p_win.add_argument("--out-file", required=True)
    p_win.add_argument("--version", required=True)
    p_win.add_argument("--app-id", required=True)
    p_win.add_argument("--app-name", required=True)
    p_win.add_argument("--publisher", default="Unbound UI")
    p_win.add_argument("--description", default="")
    p_win.add_argument("--homepage", default="")
    p_win.add_argument("--binary-name", required=True)
    p_win.add_argument("--extra-binaries", default="")
    p_win.add_argument("--manifest", default="")
    p_win.add_argument("--icon", default="")
    p_win.set_defaults(func=_cmd_build_windows_installer)

    p_deb = sub.add_parser("build-linux-deb", help="Build FHS-compliant Linux .deb package")
    p_deb.add_argument("--stage-dir", required=True)
    p_deb.add_argument("--out-file", required=True)
    p_deb.add_argument("--package-name", required=True)
    p_deb.add_argument("--binary-name", required=True)
    p_deb.add_argument("--version", required=True)
    p_deb.add_argument("--arch", default="x86_64")
    p_deb.add_argument("--app-name", required=True)
    p_deb.add_argument("--publisher", default="Unbound UI")
    p_deb.add_argument("--description", default="")
    p_deb.add_argument("--homepage", default="")
    p_deb.add_argument("--depends", default="libc6, libvulkan1")
    p_deb.add_argument("--section", default="utils")
    p_deb.add_argument("--categories", default="Utility;")
    p_deb.add_argument("--extra-binaries", default="")
    p_deb.add_argument("--icon", default="")
    p_deb.add_argument("--workspace", default="")
    p_deb.set_defaults(func=_cmd_build_linux_deb)

    return parser


def main(argv: list[str] | None = None) -> int:
    parser = build_parser()
    args = parser.parse_args(argv)
    try:
        return int(args.func(args))
    except Exception as exc:
        print(f"::error::{exc}", file=sys.stderr)
        return 1


if __name__ == "__main__":
    raise SystemExit(main())
