#!/usr/bin/env python3
"""Scan and parse repository .agents/skills/*/SKILL.md YAML frontmatter for cloud agents.

Cloud agent hosts generally do not auto-discover repository-local `.agents/skills/`
definitions. Running this script upon entering a repository parses every skill's
YAML frontmatter (name, description, disable-model-invocation, user-invocable,
argument-hint) and prints a compact, high-signal trigger index into the agent's
context so auto-triggerable skills (such as `handoff`) and manual `/skill` commands
work reliably without duplicating skill catalogs into AGENTS.md.

Zero external dependencies (Python 3 stdlib only).
"""

from __future__ import annotations

import argparse
import json
import os
import re
import sys
from pathlib import Path
from typing import Any


def _strip_quotes(value: str) -> str:
    value = value.strip()
    if len(value) >= 2 and value[0] == value[-1] and value[0] in ("'", '"'):
        return value[1:-1]
    return value


def _parse_bool(value: Any, default: bool) -> bool:
    if isinstance(value, bool):
        return value
    if value is None:
        return default
    s = str(value).strip().lower()
    if s in ("true", "yes", "1", "on"):
        return True
    if s in ("false", "no", "0", "off"):
        return False
    return default


def parse_frontmatter(text: str) -> dict[str, Any]:
    """Minimal stdlib YAML frontmatter parser supporting scalars and folded/literal blocks."""
    normalized = text.replace("\r\n", "\n").replace("\r", "\n")
    if normalized.startswith("\ufeff"):
        normalized = normalized[1:]
    if not normalized.startswith("---\n"):
        return {}

    end_idx = normalized.find("\n---", 4)
    if end_idx == -1:
        return {}
    # Ensure closing delimiter is on its own line (optionally trailing spaces or EOF)
    after_delim = normalized[end_idx + 4 :]
    if after_delim and not after_delim.startswith(("\n", " ", "\t")):
        return {}

    fm_lines = normalized[4:end_idx].split("\n")
    result: dict[str, Any] = {}
    idx = 0
    total = len(fm_lines)

    while idx < total:
        raw_line = fm_lines[idx]
        stripped = raw_line.strip()
        if not stripped or stripped.startswith("#"):
            idx += 1
            continue

        # Only parse top-level keys (column 0)
        if raw_line[0] in (" ", "\t"):
            idx += 1
            continue

        if ":" not in raw_line:
            idx += 1
            continue

        key, rest = raw_line.split(":", 1)
        key = key.strip()
        rest = rest.strip()

        if rest in (">", ">-", ">+", "|", "|-", "|+"):
            is_folded = rest.startswith(">")
            block_lines: list[str] = []
            idx += 1
            base_indent: int | None = None
            while idx < total:
                bline = fm_lines[idx]
                if not bline.strip():
                    block_lines.append("")
                    idx += 1
                    continue
                if bline[0] not in (" ", "\t"):
                    break
                indent = len(bline) - len(bline.lstrip(" "))
                if base_indent is None:
                    base_indent = indent
                cut = min(indent, base_indent)
                block_lines.append(bline[cut:])
                idx += 1

            if is_folded:
                # Fold non-empty consecutive lines with spaces; preserve paragraph breaks as single space
                parts = [ln.strip() for ln in block_lines if ln.strip()]
                result[key] = " ".join(parts)
            else:
                result[key] = "\n".join(block_lines).strip()
            continue

        if rest == "":
            # Nested mapping or list; skip indented children
            idx += 1
            while idx < total and (not fm_lines[idx].strip() or fm_lines[idx][0] in (" ", "\t")):
                idx += 1
            continue

        result[key] = _strip_quotes(rest)
        idx += 1

    return result


def classify_trigger_mode(fm: dict[str, Any]) -> str:
    """Classify skill invocation mode according to Agent Skills frontmatter spec."""
    disable_model = _parse_bool(fm.get("disable-model-invocation"), default=False)
    user_invocable = _parse_bool(fm.get("user-invocable"), default=True)
    if disable_model:
        return "manual"
    if not user_invocable:
        return "auto-only"
    return "auto"


def _normalize_whitespace(text: str) -> str:
    return re.sub(r"\s+", " ", text).strip()


def discover_repo_skills(repo_dir: Path) -> list[dict[str, Any]]:
    """Scan `.agents/skills/*/SKILL.md` (and fallback `.claude/skills/*/SKILL.md`) in repo_dir."""
    repo_root = repo_dir.resolve()
    search_roots = [
        repo_root / ".agents" / "skills",
        repo_root / ".claude" / "skills",
    ]
    seen_names: set[str] = set()
    skills: list[dict[str, Any]] = []

    for skills_root in search_roots:
        if not skills_root.is_dir():
            continue
        try:
            entries = sorted(skills_root.iterdir(), key=lambda p: p.name.lower())
        except OSError:
            continue

        for entry in entries:
            if entry.name.startswith("."):
                continue
            skill_md = entry / "SKILL.md"
            if not skill_md.is_file():
                continue
            try:
                content = skill_md.read_text(encoding="utf-8", errors="replace")
            except OSError:
                continue

            fm = parse_frontmatter(content)
            name = str(fm.get("name") or entry.name).strip() or entry.name
            key = name.lower()
            if key in seen_names:
                continue
            seen_names.add(key)

            description = _normalize_whitespace(str(fm.get("description") or ""))
            mode = classify_trigger_mode(fm)
            argument_hint = _normalize_whitespace(str(fm.get("argument-hint") or ""))
            try:
                rel_path = skill_md.relative_to(repo_root).as_posix()
            except ValueError:
                rel_path = str(skill_md)

            skills.append(
                {
                    "name": name,
                    "mode": mode,
                    "disable_model_invocation": mode == "manual",
                    "user_invocable": mode != "auto-only",
                    "description": description,
                    "argument_hint": argument_hint or None,
                    "path": rel_path,
                }
            )

    skills.sort(key=lambda s: s["name"].lower())
    return skills


def format_text_report(
    repo_dir: Path,
    skills: list[dict[str, Any]],
    *,
    auto_only: bool = False,
    manual_only: bool = False,
    brief: bool = False,
) -> str:
    repo_label = repo_dir.resolve().name
    auto_skills = [s for s in skills if s["mode"] in ("auto", "auto-only")]
    manual_skills = [s for s in skills if s["mode"] == "manual"]

    if not skills:
        return f"=== Repo Skills Index: {repo_label} (0 skills found in .agents/skills/) ==="

    lines: list[str] = [
        f"=== Repo Skills Index: {repo_label} ({len(auto_skills)} auto, {len(manual_skills)} manual) ===",
        (
            "RULE: Cloud hosts do not auto-parse .agents/skills/. Whenever user intent matches an "
            "[auto] skill below (or user explicitly invokes /<name> for a [manual] skill), read its "
            "SKILL.md in full FIRST and follow it strictly."
        ),
    ]

    def _fmt_item(s: dict[str, Any]) -> str:
        desc = s["description"] or "(no description)"
        if brief and len(desc) > 160:
            desc = desc[:157].rstrip() + "..."
        hint = f" [arg: {s['argument_hint']}]" if s.get("argument_hint") else ""
        tag = " [auto-only]" if s["mode"] == "auto-only" else ""
        return f"- {s['name']}{tag}: {desc}{hint} -> {s['path']}"

    if not manual_only:
        lines.append("")
        lines.append("[AUTO] Auto-triggerable skills (activate on matching user intent or /<name>):")
        if auto_skills:
            lines.extend(_fmt_item(s) for s in auto_skills)
        else:
            lines.append("- (none)")

    if not auto_only:
        lines.append("")
        lines.append("[MANUAL] Manual-only skills (disable-model-invocation: true — invoke ONLY on explicit /<name>):")
        if manual_skills:
            lines.extend(_fmt_item(s) for s in manual_skills)
        else:
            lines.append("- (none)")

    return "\n".join(lines)


def build_parser() -> argparse.ArgumentParser:
    p = argparse.ArgumentParser(
        prog="repo-skills",
        description="Scan and parse repository .agents/skills/*/SKILL.md frontmatter into an agent-ready trigger index.",
    )
    p.add_argument(
        "path",
        nargs="?",
        default=".",
        help="Target repository directory (default: current working directory)",
    )
    p.add_argument("--json", action="store_true", help="Output structured JSON")
    p.add_argument("--auto-only", action="store_true", help="Show only auto-triggerable skills")
    p.add_argument("--manual-only", action="store_true", help="Show only manual-only skills")
    p.add_argument("--brief", action="store_true", help="Truncate long descriptions to 160 chars")
    return p


def main(argv: list[str] | None = None) -> int:
    parser = build_parser()
    args = parser.parse_args(argv)
    repo_dir = Path(os.path.expanduser(args.path))
    if not repo_dir.is_dir():
        print(f"error: directory not found: {repo_dir}", file=sys.stderr)
        return 1

    skills = discover_repo_skills(repo_dir)
    if args.json:
        filtered = skills
        if args.auto_only:
            filtered = [s for s in skills if s["mode"] in ("auto", "auto-only")]
        elif args.manual_only:
            filtered = [s for s in skills if s["mode"] == "manual"]
        payload = {
            "repo": repo_dir.resolve().name,
            "path": str(repo_dir.resolve()),
            "counts": {
                "total": len(skills),
                "auto": sum(1 for s in skills if s["mode"] in ("auto", "auto-only")),
                "manual": sum(1 for s in skills if s["mode"] == "manual"),
            },
            "skills": filtered,
        }
        print(json.dumps(payload, ensure_ascii=False, indent=2))
        return 0

    print(
        format_text_report(
            repo_dir,
            skills,
            auto_only=args.auto_only,
            manual_only=args.manual_only,
            brief=args.brief,
        )
    )
    return 0


if __name__ == "__main__":
    sys.exit(main())
