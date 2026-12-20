import test from "node:test";
import assert from "node:assert/strict";
import { spawnSync } from "node:child_process";
import {
  mkdirSync,
  mkdtempSync,
  readFileSync,
  rmSync,
  symlinkSync,
  writeFileSync,
} from "node:fs";
import { tmpdir } from "node:os";
import { dirname, join, resolve } from "node:path";
import { fileURLToPath } from "node:url";

import {
  computePendingMigrations,
  extractRemoteCompareDiff,
  findOverlappingIds,
  formatPendingMarkdown,
  gitUrlMatchesRepo,
  lintMigrationEntries,
  parseCliArgs,
  parseFrontmatter,
  parseMigrationsToml,
  refsMatch,
  resolveCargoGitRef,
  resolveCargoLockGitRef,
  resolveCurrentRef,
  resolveReleasePinRef,
  updateMigrationsToml,
  validateMigrationEntry,
} from "../../templates/agent/.agents/skills/dependency-migrate/scripts/migration-ledger.mjs";

const __dirname = dirname(fileURLToPath(import.meta.url));
const REPO_ROOT = resolve(__dirname, "../..");
const SCRIPT_PATH = resolve(
  REPO_ROOT,
  "templates/agent/.agents/skills/dependency-migrate/scripts/migration-ledger.mjs"
);
const SKILL_PATH = resolve(
  REPO_ROOT,
  "templates/agent/.agents/skills/dependency-migrate/SKILL.md"
);

function runNode(scriptPath, args, cwd = REPO_ROOT) {
  const res = spawnSync(process.execPath, [scriptPath, ...args], {
    cwd,
    encoding: "utf8",
  });
  return {
    status: res.status,
    stdout: res.stdout || "",
    stderr: res.stderr || "",
  };
}

function runGit(args, cwd) {
  const res = spawnSync("git", args, {
    cwd,
    encoding: "utf8",
    env: {
      ...process.env,
      GIT_AUTHOR_NAME: "Test Bot",
      GIT_AUTHOR_EMAIL: "test@example.com",
      GIT_COMMITTER_NAME: "Test Bot",
      GIT_COMMITTER_EMAIL: "test@example.com",
      GIT_EDITOR: "true",
    },
  });
  if (res.status !== 0) {
    throw new Error(`git ${args.join(" ")} failed: ${res.stderr}`);
  }
  return (res.stdout || "").trim();
}

function renderSkillLang(template, lang) {
  return template.replace(
    /\{%-?\s*if options\["repo_lang"\] == "en"\s*-?%\}([\s\S]*?)\{%-?\s*else\s*-?%\}([\s\S]*?)\{%-?\s*endif\s*-?%\}/g,
    (_, enBlock, zhBlock) => (lang === "en" ? enBlock : zhBlock)
  );
}

// ---------------------------------------------------------------------------
// Source hygiene & bilingual template audit
// ---------------------------------------------------------------------------

test("migration-ledger.mjs contains zero Han characters", () => {
  const src = readFileSync(SCRIPT_PATH, "utf8");
  assert.equal(/\p{Script=Han}/u.test(src), false, "Script source must be pure English");
});

test("dependency-migrate SKILL.md renders zero Han in en and contains Han in zh", () => {
  const raw = readFileSync(SKILL_PATH, "utf8");
  const enRendered = renderSkillLang(raw, "en");
  const zhRendered = renderSkillLang(raw, "zh");
  assert.equal(/\p{Script=Han}/u.test(enRendered), false, "en branch must contain zero Han chars");
  assert.equal(/\p{Script=Han}/u.test(zhRendered), true, "zh branch must contain Han chars");
  assert.ok(enRendered.includes("breaking"), "en branch must document breaking kind");
  assert.ok(enRendered.includes("new-system"), "en branch must document new-system kind");
  assert.ok(enRendered.includes("deprecation"), "en branch must document deprecation kind");
  assert.ok(zhRendered.includes("migrations.toml"), "zh branch must document migrations.toml");
  assert.ok(enRendered.includes("(`path` + `pattern`"), "en branch must document release-pin path field");
  assert.ok(zhRendered.includes("（通过 `path` + `pattern`"), "zh branch must document release-pin path field");
});

// ---------------------------------------------------------------------------
// TOML parsing & watermark update preservation
// ---------------------------------------------------------------------------

test("parseMigrationsToml and updateMigrationsToml preserve managed header and deduplicate IDs", () => {
  const toml = [
    "# PENGJ_TEMPLATE_START",
    "# Managed migration watermark header",
    "# PENGJ_TEMPLATE_END",
    "",
    "[[upstream]]",
    'name = "unbound-ui"',
    'repo = "unbound-ui/unbound-ui"',
    'kind = "submodule"',
    'path = "third_party/unbound-ui"',
    'last_migrated_ref = "1111111"',
    'applied_ids = ["2026-12-01-initial"]',
    "dismissed_ids = []",
    "",
    "[[upstream]]",
    'name = "unbound-installer"',
    'repo = "unbound-ui/unbound-installer"',
    'kind = "release-pin"',
    'file = ".github/workflows/release.yml"',
    'pattern = "INSTALLER_VERSION:\\s*(v[0-9.]+)"',
    'last_migrated_ref = "v0.2.0"',
    "applied_ids = []",
    "dismissed_ids = []",
    "",
  ].join("\n");

  const parsed = parseMigrationsToml(toml);
  assert.equal(parsed.upstreams.length, 2);
  assert.equal(parsed.upstreams[0].name, "unbound-ui");
  assert.equal(parsed.upstreams[0].kind, "submodule");
  assert.deepEqual(parsed.upstreams[0].applied_ids, ["2026-12-01-initial"]);
  assert.equal(parsed.upstreams[1].kind, "release-pin");

  const updated = updateMigrationsToml(toml, "unbound-ui", {
    lastMigratedRef: "2222222",
    applyIds: ["2026-12-01-initial", "2026-12-16-motion-policy"],
    dismissIds: ["2026-12-16-optional-theme"],
  });

  assert.ok(updated.includes("# PENGJ_TEMPLATE_START"));
  assert.ok(updated.includes("# PENGJ_TEMPLATE_END"));
  const reparsed = parseMigrationsToml(updated);
  assert.equal(reparsed.upstreams[0].last_migrated_ref, "2222222");
  assert.deepEqual(reparsed.upstreams[0].applied_ids, [
    "2026-12-01-initial",
    "2026-12-16-motion-policy",
  ]);
  assert.deepEqual(reparsed.upstreams[0].dismissed_ids, ["2026-12-16-optional-theme"]);
  // Second upstream remains untouched
  assert.equal(reparsed.upstreams[1].last_migrated_ref, "v0.2.0");
});

// ---------------------------------------------------------------------------
// YAML Frontmatter parsing & lint validation
// ---------------------------------------------------------------------------

test("parseFrontmatter parses inline lists, multi-line lists, and block scalars", () => {
  const md = [
    "---",
    "id: 2026-12-16-focus-layer",
    "kind: new-system",
    "crates:",
    "  - unbound-core",
    "  - unbound-widgets",
    "adrs: [ADR-0130, ADR-0131]",
    "summary: >",
    "  Introduce unified keyboard focus",
    "  and routing primitives.",
    "verification:",
    "  - cargo check --workspace",
    "---",
    "",
    "## Summary",
    "Adopt the new focus manager.",
    "",
  ].join("\n");

  const parsed = parseFrontmatter(md);
  assert.equal(parsed.hasFrontmatter, true);
  assert.equal(parsed.data.id, "2026-12-16-focus-layer");
  assert.equal(parsed.data.kind, "new-system");
  assert.deepEqual(parsed.data.crates, ["unbound-core", "unbound-widgets"]);
  assert.deepEqual(parsed.data.adrs, ["ADR-0130", "ADR-0131"]);
  assert.equal(parsed.data.summary, "Introduce unified keyboard focus and routing primitives.");
  assert.deepEqual(parsed.data.verification, ["cargo check --workspace"]);
});

test("lintMigrationEntries validates contract and catches invalid kind, filename, and duplicate id", () => {
  const validDoc = [
    "---",
    "id: 2026-12-16-valid-entry",
    "kind: breaking",
    "scope: [core]",
    "adrs: []",
    "summary: Rename widget builder method.",
    "verification: Run cargo check --workspace",
    "---",
    "",
    "Replace `old()` with `new()`.",
  ].join("\n");

  const badDoc = [
    "---",
    "id: 2026-12-16-valid-entry",
    "kind: unknown-kind",
    "summary: Missing scope and verification.",
    "---",
    "",
    "Body text.",
  ].join("\n");

  const single = validateMigrationEntry("docs/migrations/2026-12-16-valid-entry.md", validDoc);
  assert.equal(single.valid, true);

  const report = lintMigrationEntries([
    { file: "docs/migrations/2026-12-16-valid-entry.md", content: validDoc },
    { file: "docs/migrations/BadName.md", content: badDoc },
  ]);
  assert.equal(report.ok, false);
  assert.equal(report.results[0].valid, true);
  assert.equal(report.results[1].valid, false);
  assert.ok(report.results[1].errors.some((e) => e.includes("Filename")));
  assert.ok(report.results[1].errors.some((e) => e.includes("kind")));
  assert.ok(report.results[1].errors.some((e) => e.includes("Duplicate migration id")));
});

// ---------------------------------------------------------------------------
// cargo-git & release-pin ref resolvers + remote Compare API extraction
// ---------------------------------------------------------------------------

test("resolveCargoGitRef extracts rev/tag from inline and table Cargo.toml entries", () => {
  const cargoInline = `
[workspace.dependencies]
unbound-ui = { git = "https://github.com/unbound-ui/unbound-ui.git", rev = "abcdef123456" }
other = "1.0"
`;
  assert.equal(resolveCargoGitRef(cargoInline, "unbound-ui/unbound-ui"), "abcdef123456");

  const cargoTable = `
[dependencies.unbound-3d]
git = "https://github.com/unbound-ui/unbound-3d"
tag = "v0.4.0"
`;
  assert.equal(resolveCargoGitRef(cargoTable, "unbound-ui/unbound-3d"), "v0.4.0");
});

test("resolveReleasePinRef extracts release tag via regex capture group", () => {
  const workflow = `
env:
  INSTALLER_TAG: v0.2.1
steps:
  - run: curl -L https://github.com/unbound-ui/unbound-installer/releases/download/v0.2.1/installer.exe
`;
  assert.equal(
    resolveReleasePinRef(workflow, "INSTALLER_TAG:\\s*(v[0-9.]+)"),
    "v0.2.1"
  );
  assert.equal(
    resolveReleasePinRef(workflow, "releases/download/(v[0-9.]+)/"),
    "v0.2.1"
  );
});

test("extractRemoteCompareDiff filters added/modified docs/migrations/*.md and decodes base64", () => {
  const docContent = [
    "---",
    "id: 2026-12-16-installer-flag",
    "kind: deprecation",
    "scope: [cli]",
    "summary: Deprecate legacy --silent flag.",
    "verification: Check installer CLI flags.",
    "---",
    "",
    "Use --quiet instead of --silent.",
  ].join("\n");

  const calls = [];
  const fakeGh = (args) => {
    calls.push(args);
    if (args[1].includes("/compare/")) {
      return JSON.stringify({
        files: [
          { filename: "src/main.rs", status: "modified" },
          { filename: "docs/migrations/README.md", status: "modified" },
          { filename: "docs/migrations/2026-12-16-removed.md", status: "removed" },
          { filename: "docs/migrations/2026-12-16-installer-flag.md", status: "added" },
        ],
      });
    }
    return JSON.stringify({
      encoding: "base64",
      content: Buffer.from(docContent, "utf8").toString("base64"),
    });
  };

  const entries = extractRemoteCompareDiff({
    repo: "unbound-ui/unbound-installer",
    oldRef: "v0.2.0",
    newRef: "v0.3.0",
    ghRunner: fakeGh,
  });

  assert.equal(entries.length, 1);
  assert.equal(entries[0].frontmatter.id, "2026-12-16-installer-flag");
  assert.equal(entries[0].frontmatter.kind, "deprecation");
  assert.equal(calls.length, 2);
});

// ---------------------------------------------------------------------------
// End-to-end submodule git diff, pending, mark-applied, and idempotency
// ---------------------------------------------------------------------------

test("CLI pending, diff, and mark-applied work end-to-end on a real git submodule repo", () => {
  const tmp = mkdtempSync(join(tmpdir(), "migration-ledger-e2e-"));
  try {
    const upstreamDir = join(tmp, "upstream-ui");
    const downstreamDir = join(tmp, "downstream-app");
    const subDir = join(downstreamDir, "deps", "ui");
    mkdirSync(join(upstreamDir, "docs", "migrations"), { recursive: true });
    mkdirSync(join(downstreamDir, ".pengj-templates"), { recursive: true });
    mkdirSync(join(downstreamDir, "deps"), { recursive: true });

    // Initialize upstream git repo with commit 1 (old baseline)
    runGit(["init", "-b", "main"], upstreamDir);
    writeFileSync(
      join(upstreamDir, "docs", "migrations", "2026-12-01-old.md"),
      [
        "---",
        "id: 2026-12-01-old",
        "kind: breaking",
        "crates: [ui-core]",
        "summary: Baseline migration.",
        "verification: cargo check",
        "---",
        "",
        "Old change.",
      ].join("\n"),
      "utf8"
    );
    runGit(["add", "."], upstreamDir);
    runGit(["commit", "-m", "initial baseline"], upstreamDir);
    const oldSha = runGit(["rev-parse", "HEAD"], upstreamDir);

    // Commit 2 adds two new migration docs
    writeFileSync(
      join(upstreamDir, "docs", "migrations", "2026-12-15-api-rename.md"),
      [
        "---",
        "id: 2026-12-15-api-rename",
        "kind: breaking",
        "crates: [ui-core]",
        "summary: Rename Panel::open to Panel::show.",
        "verification: cargo check --workspace",
        "---",
        "",
        "Update call sites.",
      ].join("\n"),
      "utf8"
    );
    writeFileSync(
      join(upstreamDir, "docs", "migrations", "2026-12-16-theme-engine.md"),
      [
        "---",
        "id: 2026-12-16-theme-engine",
        "kind: new-system",
        "crates: [ui-theme]",
        "summary: Introduce token-based theme engine.",
        "verification: Verify theme tokens load.",
        "---",
        "",
        "Adopt new theme tokens.",
      ].join("\n"),
      "utf8"
    );
    runGit(["add", "."], upstreamDir);
    runGit(["commit", "-m", "add migration docs"], upstreamDir);
    const newSha = runGit(["rev-parse", "HEAD"], upstreamDir);

    // Clone upstream into downstream/deps/ui to act as checked-out submodule
    runGit(["clone", upstreamDir, subDir], tmp);

    // Write downstream migrations.toml pointing watermark at oldSha
    const configFile = join(downstreamDir, ".pengj-templates", "migrations.toml");
    writeFileSync(
      configFile,
      [
        "# PENGJ_TEMPLATE_START",
        "# Managed header",
        "# PENGJ_TEMPLATE_END",
        "",
        "[[upstream]]",
        'name = "ui"',
        'repo = "org/ui"',
        'kind = "submodule"',
        'path = "deps/ui"',
        `last_migrated_ref = "${oldSha}"`,
        "applied_ids = []",
        "dismissed_ids = []",
        "",
      ].join("\n"),
      "utf8"
    );

    // 1. Run `pending --json --fail-on-pending` -> exits 2 with 2 pending entries
    const pendingRes = runNode(
      SCRIPT_PATH,
      ["pending", "--repo-root", downstreamDir, "--json", "--fail-on-pending"],
      downstreamDir
    );
    assert.equal(pendingRes.status, 2);
    const pendingJson = JSON.parse(pendingRes.stdout);
    assert.equal(pendingJson.drifted_upstreams, 1);
    assert.equal(pendingJson.total_pending, 2);
    assert.deepEqual(
      pendingJson.upstreams[0].pending.map((p) => p.id),
      ["2026-12-15-api-rename", "2026-12-16-theme-engine"]
    );

    // 2. Run `mark-applied` (apply one, dismiss one)
    const markRes = runNode(
      SCRIPT_PATH,
      [
        "mark-applied",
        "--repo-root",
        downstreamDir,
        "--upstream",
        "ui",
        "--apply",
        "2026-12-15-api-rename",
        "--dismiss",
        "2026-12-16-theme-engine",
        "--json",
      ],
      downstreamDir
    );
    assert.equal(markRes.status, 0);
    const markJson = JSON.parse(markRes.stdout);
    assert.equal(markJson.last_migrated_ref, newSha);

    // 3. Re-run `pending --fail-on-pending` -> exits 0 with 0 pending & 0 drifted
    const afterRes = runNode(
      SCRIPT_PATH,
      ["pending", "--repo-root", downstreamDir, "--json", "--fail-on-pending"],
      downstreamDir
    );
    assert.equal(afterRes.status, 0);
    const afterJson = JSON.parse(afterRes.stdout);
    assert.equal(afterJson.drifted_upstreams, 0);
    assert.equal(afterJson.total_pending, 0);

    // 4. Run `lint` on upstream docs/migrations -> passes
    const lintRes = runNode(
      SCRIPT_PATH,
      ["lint", "--repo-root", upstreamDir, "--dir", "docs/migrations", "--json"],
      upstreamDir
    );
    assert.equal(lintRes.status, 0);
    const lintJson = JSON.parse(lintRes.stdout);
    assert.equal(lintJson.ok, true);
    assert.equal(lintJson.checked, 3);
  } finally {
    rmSync(tmp, { recursive: true, force: true });
  }
});

// ---------------------------------------------------------------------------
// Fixture-backed multi-kind pending & CLI symlink entrypoint
// ---------------------------------------------------------------------------

test("computePendingMigrations handles cargo-git and release-pin with idempotent dedup via fixtures", () => {
  const config = {
    upstreams: [
      {
        name: "unbound-3d",
        repo: "unbound-ui/unbound-3d",
        kind: "cargo-git",
        manifest_path: "Cargo.toml",
        doc_dir: "docs/migrations",
        last_migrated_ref: "aaa1111",
        applied_ids: ["2026-12-10-already-done"],
        dismissed_ids: ["2026-12-11-skipped"],
      },
      {
        name: "unbound-installer",
        repo: "unbound-ui/unbound-installer",
        kind: "release-pin",
        file: ".github/workflows/release.yml",
        pattern: "v[0-9.]+",
        doc_dir: "docs/migrations",
        last_migrated_ref: "v0.2.0",
        applied_ids: [],
        dismissed_ids: [],
      },
    ],
  };

  const fixtures = {
    current_refs: {
      "unbound-3d": "bbb2222",
      "unbound-installer": "v0.3.0",
    },
    diffs: {
      "unbound-ui/unbound-3d:aaa1111..bbb2222": [
        {
          path: "docs/migrations/2026-12-10-already-done.md",
          raw: "---\nid: 2026-12-10-already-done\nkind: breaking\nscope: [render]\nsummary: Done.\nverification: ok\n---\nbody",
        },
        {
          path: "docs/migrations/2026-12-11-skipped.md",
          raw: "---\nid: 2026-12-11-skipped\nkind: new-system\nscope: [render]\nsummary: Skipped.\nverification: ok\n---\nbody",
        },
        {
          path: "docs/migrations/2026-12-16-new-camera.md",
          raw: "---\nid: 2026-12-16-new-camera\nkind: new-system\nscope: [camera]\nsummary: New orbit camera.\nverification: test camera\n---\nbody",
        },
      ],
      "unbound-ui/unbound-installer:v0.2.0..v0.3.0": [
        {
          path: "docs/migrations/2026-12-16-shortcut-hardening.md",
          raw: "---\nid: 2026-12-16-shortcut-hardening\nkind: breaking\nscope: [packaging]\nsummary: Updated shortcut schema.\nverification: run installer\n---\nbody",
        },
      ],
    },
  };

  const report = computePendingMigrations({ config, repoRoot: REPO_ROOT, fixtures });
  assert.equal(report.total_upstreams, 2);
  assert.equal(report.drifted_upstreams, 2);
  assert.equal(report.total_pending, 2);
  assert.equal(report.upstreams[0].pending[0].id, "2026-12-16-new-camera");
  assert.equal(report.upstreams[0].skipped.length, 2);
  assert.equal(report.upstreams[1].pending[0].id, "2026-12-16-shortcut-hardening");
});

test("CLI --help works directly and via symlink", () => {
  const args = parseCliArgs(["pending", "--upstream", "ui", "--json", "--fail-on-pending"]);
  assert.equal(args.command, "pending");
  assert.equal(args.upstream, "ui");
  assert.equal(args.format, "json");
  assert.equal(args.failOnPending, true);

  const tmp = mkdtempSync(join(tmpdir(), "migration-ledger-link-"));
  try {
    const linkPath = join(tmp, "linked-ledger.mjs");
    symlinkSync(SCRIPT_PATH, linkPath);
    const res = runNode(linkPath, ["--help"]);
    assert.equal(res.status, 0);
    assert.ok(res.stdout.includes("mark-applied"));
    assert.ok(res.stdout.includes("lint"));
  } finally {
    rmSync(tmp, { recursive: true, force: true });
  }
});

// ---------------------------------------------------------------------------
// Regression tests: short/full SHA matching (B1), uninitialized watermark (B1),
// strict Cargo git URL matching & Cargo.lock fallback (S1)
// ---------------------------------------------------------------------------

test("refsMatch supports short/full hex SHA prefix matching and rejects mismatches", () => {
  const full = "97f406cb1234567890abcdef1234567890abcdef";
  assert.equal(refsMatch("97f406cb", full), true);
  assert.equal(refsMatch(full, "97F406CB"), true);
  assert.equal(refsMatch("v0.2.0", "v0.2.0"), true);
  assert.equal(refsMatch("97f406", full), false, "prefix shorter than 7 chars must not match");
  assert.equal(refsMatch("97f406cb", "77e19feb1234567890abcdef1234567890abcdef"), false);
  assert.equal(refsMatch("", full), false);
});

test("computePendingMigrations treats short-SHA match as SYNCED and empty watermark as UNINITIALIZED/DRIFTED", () => {
  const fullSha = "97f406cb1234567890abcdef1234567890abcdef";
  const config = {
    upstreams: [
      {
        name: "synced-short-sha",
        repo: "unbound-ui/unbound-ui",
        kind: "submodule",
        path: "deps/ui",
        last_migrated_ref: "97f406cb",
        applied_ids: [],
        dismissed_ids: [],
      },
      {
        name: "unset-watermark",
        repo: "unbound-ui/unbound-3d",
        kind: "cargo-git",
        manifest_path: "Cargo.toml",
        last_migrated_ref: "",
        applied_ids: [],
        dismissed_ids: [],
      },
    ],
  };

  const report = computePendingMigrations({
    config,
    repoRoot: REPO_ROOT,
    fixtures: {
      current_refs: {
        "synced-short-sha": fullSha,
        "unset-watermark": "77e19feb",
      },
    },
  });

  assert.equal(report.upstreams[0].watermark_drifted, false);
  assert.equal(report.upstreams[0].uninitialized, false);
  assert.equal(report.upstreams[1].watermark_drifted, true);
  assert.equal(report.upstreams[1].uninitialized, true);
  assert.equal(report.drifted_upstreams, 1);

  const md = formatPendingMarkdown(report);
  assert.ok(md.includes("| synced-short-sha |") && md.includes("| SYNCED |"));
  assert.ok(md.includes("| unset-watermark |") && md.includes("| UNINITIALIZED |"));
});

test("gitUrlMatchesRepo avoids prefix collisions and resolveCurrentRef falls back to Cargo.lock", () => {
  assert.equal(
    gitUrlMatchesRepo("https://github.com/unbound-ui/unbound-ui-extra.git", "unbound-ui/unbound-ui"),
    false
  );
  assert.equal(
    gitUrlMatchesRepo("https://github.com/unbound-ui/unbound-ui.git", "unbound-ui/unbound-ui"),
    true
  );
  assert.equal(
    gitUrlMatchesRepo("git@github.com:unbound-ui/unbound-ui.git", "unbound-ui/unbound-ui"),
    true
  );

  const cargoToml = `
[dependencies]
extra = { git = "https://github.com/unbound-ui/unbound-ui-extra", rev = "deadbeef" }
core = { git = "https://github.com/unbound-ui/unbound-ui", branch = "main" }
`;
  assert.equal(resolveCargoGitRef(cargoToml, "unbound-ui/unbound-ui"), "main");

  const cargoLock = `
[[package]]
name = "unbound-ui"
version = "0.1.0"
source = "git+https://github.com/unbound-ui/unbound-ui?branch=main#11223344556677889900aabbccddeeff00112233"
`;
  assert.equal(
    resolveCargoLockGitRef(cargoLock, "unbound-ui/unbound-ui"),
    "11223344556677889900aabbccddeeff00112233"
  );

  const tmp = mkdtempSync(join(tmpdir(), "migration-ledger-lock-"));
  try {
    writeFileSync(join(tmp, "Cargo.toml"), cargoToml, "utf8");
    writeFileSync(join(tmp, "Cargo.lock"), cargoLock, "utf8");
    const resolved = resolveCurrentRef(
      {
        name: "unbound-ui",
        repo: "unbound-ui/unbound-ui",
        kind: "cargo-git",
        manifest_path: "Cargo.toml",
      },
      tmp
    );
    assert.equal(resolved, "11223344556677889900aabbccddeeff00112233");
  } finally {
    rmSync(tmp, { recursive: true, force: true });
  }
});

// ---------------------------------------------------------------------------
// Mutual exclusivity & overlap conflict detection
// ---------------------------------------------------------------------------

test("updateMigrationsToml enforces mutual exclusivity between applied_ids and dismissed_ids", () => {
  const toml = [
    "[[upstream]]",
    'name = "ui"',
    'repo = "org/ui"',
    'kind = "submodule"',
    'path = "deps/ui"',
    'last_migrated_ref = "1111111"',
    'applied_ids = ["2026-12-01-a", "2026-12-02-b"]',
    'dismissed_ids = ["2026-12-03-c", "2026-12-04-d"]',
    "",
  ].join("\n");

  // Applying an existing dismissed ID removes it from dismissed_ids;
  // dismissing an existing applied ID removes it from applied_ids.
  const movedBoth = updateMigrationsToml(toml, "ui", {
    lastMigratedRef: "2222222",
    applyIds: ["2026-12-03-c"],
    dismissIds: ["2026-12-02-b"],
  });
  const parsed = parseMigrationsToml(movedBoth);
  assert.deepEqual(parsed.upstreams[0].applied_ids, ["2026-12-01-a", "2026-12-03-c"]);
  assert.deepEqual(parsed.upstreams[0].dismissed_ids, ["2026-12-04-d", "2026-12-02-b"]);

  // Passing the same ID to both applyIds and dismissIds throws.
  assert.throws(
    () =>
      updateMigrationsToml(toml, "ui", {
        applyIds: ["2026-12-05-dup"],
        dismissIds: ["2026-12-05-dup"],
      }),
    /Conflicting IDs/
  );

  // Applying only an ID that was previously dismissed still updates dismissed_ids.
  const promoteOnly = updateMigrationsToml(toml, "ui", {
    applyIds: ["2026-12-03-c"],
  });
  const promoted = parseMigrationsToml(promoteOnly);
  assert.deepEqual(promoted.upstreams[0].applied_ids, [
    "2026-12-01-a",
    "2026-12-02-b",
    "2026-12-03-c",
  ]);
  assert.deepEqual(promoted.upstreams[0].dismissed_ids, ["2026-12-04-d"]);
});

test("pending reports CONFLICT and exits 1 when applied_ids and dismissed_ids overlap", () => {
  assert.deepEqual(
    findOverlappingIds(["a", "b", "c"], ["c", "d", "b", "b"]),
    ["b", "c"]
  );

  const tmp = mkdtempSync(join(tmpdir(), "migration-ledger-conflict-"));
  try {
    mkdirSync(join(tmp, ".pengj-templates"), { recursive: true });
    writeFileSync(
      join(tmp, ".pengj-templates", "migrations.toml"),
      [
        "[[upstream]]",
        'name = "ui"',
        'repo = "org/ui"',
        'kind = "submodule"',
        'path = "deps/ui"',
        'last_migrated_ref = "1111111"',
        'applied_ids = ["2026-12-01-a", "2026-12-02-dup"]',
        'dismissed_ids = ["2026-12-02-dup", "2026-12-03-c"]',
        "",
      ].join("\n"),
      "utf8"
    );

    const res = runNode(SCRIPT_PATH, ["pending", "--repo-root", tmp], tmp);
    assert.equal(res.status, 1);
    assert.ok(res.stdout.includes("CONFLICT: 2026-12-02-dup"));
    assert.ok(res.stderr.includes("2026-12-02-dup"));
  } finally {
    rmSync(tmp, { recursive: true, force: true });
  }
});

test("dependency-migrate SKILL.md documents mutual exclusivity red line in both languages", () => {
  const raw = readFileSync(SKILL_PATH, "utf8");
  const enRendered = renderSkillLang(raw, "en");
  const zhRendered = renderSkillLang(raw, "zh");
  assert.ok(enRendered.includes("Mutually Exclusive"));
  assert.ok(enRendered.includes("dismissed_ids"));
  assert.ok(zhRendered.includes("严格互斥"));
  assert.ok(zhRendered.includes("dismissed_ids"));
});
