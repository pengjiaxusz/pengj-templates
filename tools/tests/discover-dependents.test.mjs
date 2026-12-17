import test from "node:test";
import assert from "node:assert/strict";
import { spawnSync } from "node:child_process";
import { mkdtempSync, readFileSync, rmSync, symlinkSync, writeFileSync } from "node:fs";
import { tmpdir } from "node:os";
import { dirname, join, resolve } from "node:path";
import { fileURLToPath } from "node:url";

import {
  buildCascadeClearance,
  buildDependencyGraph,
  detectCyclesAndBreak,
  extractDependenciesFromFiles,
  extractRepoFromUrl,
  filterActiveRepos,
  formatClearanceMarkdown,
  GH_MAX_BUFFER,
  isCiWorkerRepo,
  parseCargoTomlGitDeps,
  parseAppliedMigrationIds,
  parseCliArgs,
  parseGhJsonOutput,
  parseGitmodules,
  parseMigrationsTomlRefs,
  parseReleasePinRefs,
  parseSubrepoToml,
  parseTemplateManifest,
  DEFAULT_CACHE_TTL_MS,
  TEMPLATES_UPSTREAM_REPO,
  computeCacheKey,
  mapWithConcurrency,
  parseDurationMs,
  readCachedDiscovery,
  writeCachedDiscovery,
} from "../../templates/agent/.agents/skills/autopilot/scripts/discover-dependents.mjs";

const __dirname = dirname(fileURLToPath(import.meta.url));
const REPO_ROOT = resolve(__dirname, "../..");
const SCRIPT_PATH = resolve(
  REPO_ROOT,
  "templates/agent/.agents/skills/autopilot/scripts/discover-dependents.mjs"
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

// ---------------------------------------------------------------------------
// Source hygiene
// ---------------------------------------------------------------------------

test("discover-dependents.mjs contains zero Han characters", () => {
  const src = readFileSync(SCRIPT_PATH, "utf8");
  assert.equal(/\p{Script=Han}/u.test(src), false, "Script source must be pure English");
});

// ---------------------------------------------------------------------------
// URL normalization & dependency file parsers
// ---------------------------------------------------------------------------

test("extractRepoFromUrl normalizes HTTPS, SSH, and direct slugs", () => {
  assert.equal(
    extractRepoFromUrl("https://github.com/unbound-ui/unbound-ui.git"),
    "unbound-ui/unbound-ui"
  );
  assert.equal(
    extractRepoFromUrl("git@github.com:ChahuProject/chahu-render-debugger.git"),
    "ChahuProject/chahu-render-debugger"
  );
  assert.equal(
    extractRepoFromUrl("https://github.com/unbound-ui/unbound-installer/releases/download/v0.2.0/app.exe"),
    "unbound-ui/unbound-installer"
  );
  assert.equal(extractRepoFromUrl("DuntingProject/dunting"), "DuntingProject/dunting");
});

test("parseGitmodules, parseSubrepoToml, parseMigrationsTomlRefs, parseCargoTomlGitDeps, and parseReleasePinRefs detect all dependency types", () => {
  const gitmodules = `
[submodule "deps/unbound-ui"]
  path = deps/unbound-ui
  url = https://github.com/unbound-ui/unbound-ui.git
[submodule "deps/unbound-3d"]
  path = deps/unbound-3d
  url = git@github.com:unbound-ui/unbound-3d.git
`;
  const gmDeps = parseGitmodules(gitmodules);
  assert.equal(gmDeps.length, 2);
  assert.equal(gmDeps[0].upstream, "unbound-ui/unbound-ui");
  assert.equal(gmDeps[1].upstream, "unbound-ui/unbound-3d");

  const subrepoToml = `
[[subrepo]]
name = "unbound-ui"
repo = "unbound-ui/unbound-ui"
path = "third_party/unbound-ui"
`;
  const srDeps = parseSubrepoToml(subrepoToml);
  assert.equal(srDeps.length, 1);
  assert.equal(srDeps[0].kind, "submodule");
  assert.equal(srDeps[0].upstream, "unbound-ui/unbound-ui");

  const migrationsToml = `
[[upstream]]
name = "unbound-updater"
repo = "unbound-ui/unbound-updater"
kind = "cargo-git"
last_migrated_ref = "abc1234"
`;
  const migDeps = parseMigrationsTomlRefs(migrationsToml);
  assert.equal(migDeps.length, 1);
  assert.equal(migDeps[0].kind, "cargo-git");
  assert.equal(migDeps[0].watermark, "abc1234");

  const cargoToml = `
[workspace.dependencies]
unbound-ui = { git = "https://github.com/unbound-ui/unbound-ui", rev = "97f406cb" }

[dependencies.unbound-3d]
git = "https://github.com/unbound-ui/unbound-3d.git"
rev = "77e19feb"
`;
  const cargoDeps = parseCargoTomlGitDeps(cargoToml);
  assert.equal(cargoDeps.length, 2);
  assert.deepEqual(
    cargoDeps.map((d) => d.upstream),
    ["unbound-ui/unbound-ui", "unbound-ui/unbound-3d"]
  );

  const releaseYml = `
env:
  INSTALLER_REPO: unbound-ui/unbound-installer
steps:
  - run: curl -fsSL https://github.com/unbound-ui/unbound-installer/releases/download/v0.2.0/installer.zip -o inst.zip
  - run: gh release download v0.1.0 -R unbound-ui/unbound-updater
`;
  const relDeps = parseReleasePinRefs(
    releaseYml,
    ".github/workflows/release.yml",
    "DuntingProject/dunting"
  );
  assert.ok(relDeps.some((d) => d.upstream === "unbound-ui/unbound-installer" && d.ref === "v0.2.0"));
  assert.ok(relDeps.some((d) => d.upstream === "unbound-ui/unbound-updater" && d.ref === "v0.1.0"));
});

// ---------------------------------------------------------------------------
// Active repo filtering & non-main default branch adaptation
// ---------------------------------------------------------------------------

test("filterActiveRepos excludes archived and fork repos while preserving non-main default_branch", () => {
  const active = filterActiveRepos([
    { full_name: "ChahuProject/chahu-render-debugger", default_branch: "dev", archived: false, fork: false },
    { full_name: "org/old-archived", default_branch: "main", archived: true, fork: false },
    { full_name: "org/community-fork", default_branch: "main", archived: false, fork: true },
    { full_name: "ChahuProject/chahu-render-debugger", default_branch: "dev", archived: false, fork: false },
  ]);

  assert.equal(active.length, 1);
  assert.equal(active[0].full_name, "ChahuProject/chahu-render-debugger");
  assert.equal(active[0].default_branch, "dev");
});

// ---------------------------------------------------------------------------
// Directed cycle detection, release-pin break order, and DAG topological sort
// ---------------------------------------------------------------------------

test("buildCascadeClearance detects source<->release-pin cycle, breaks on release-pin, and orders waves topologically", () => {
  const repos = filterActiveRepos([
    {
      full_name: "unbound-ui/unbound-ui",
      default_branch: "main",
      archived: false,
      fork: false,
      files: {
        ".github/workflows/release.yml":
          "curl -L https://github.com/unbound-ui/unbound-installer/releases/download/v0.2.0/setup.exe",
      },
    },
    {
      full_name: "unbound-ui/unbound-installer",
      default_branch: "main",
      archived: false,
      fork: false,
      files: {
        "Cargo.toml":
          'unbound-ui = { git = "https://github.com/unbound-ui/unbound-ui", rev = "97f406cb" }',
      },
    },
    {
      full_name: "unbound-ui/unbound-3d",
      default_branch: "main",
      archived: false,
      fork: false,
      files: {
        "Cargo.toml":
          'unbound-ui = { git = "https://github.com/unbound-ui/unbound-ui", rev = "97f406cb" }',
        "packaging/installer.ps1":
          "https://github.com/unbound-ui/unbound-installer/releases/download/v0.2.0/setup.exe",
      },
    },
    {
      full_name: "ChahuProject/chahu-render-debugger",
      default_branch: "dev",
      archived: false,
      fork: false,
      files: {
        ".gitmodules":
          '[submodule "deps/unbound-ui"]\n  path = deps/unbound-ui\n  url = https://github.com/unbound-ui/unbound-ui.git\n',
        "Cargo.toml":
          'unbound-3d = { git = "https://github.com/unbound-ui/unbound-3d", rev = "77e19feb" }',
        ".pengj-templates/migrations.toml":
          '[[upstream]]\nname = "unbound-ui"\nrepo = "unbound-ui/unbound-ui"\nkind = "submodule"\nlast_migrated_ref = "97f406cb"\n',
      },
    },
    {
      full_name: "pengjiaxusz/unrelated-tool",
      default_branch: "main",
      archived: false,
      fork: false,
      files: {},
    },
  ]);

  const result = buildCascadeClearance(repos, { upstreams: ["unbound-ui/unbound-ui"] });

  // Unrelated repo must be excluded from --upstream subgraph
  assert.equal(
    result.topo_order.includes("pengjiaxusz/unrelated-tool"),
    false,
    "Unrelated repo should not appear in filtered cascade"
  );

  // Directed cycle between unbound-ui and unbound-installer must be detected and broken on release-pin
  assert.equal(result.cycles.length, 1);
  assert.equal(result.cycles[0].broken_edge.upstream, "unbound-ui/unbound-installer");
  assert.equal(result.cycles[0].broken_edge.downstream, "unbound-ui/unbound-ui");
  assert.deepEqual(result.cycles[0].broken_edge.kinds, ["release-pin"]);
  assert.ok(result.cycles[0].break_hint.includes("[skip-migration:"));

  // Topological ordering: unbound-ui -> unbound-installer -> unbound-3d -> chahu-render-debugger
  const idxUi = result.topo_order.indexOf("unbound-ui/unbound-ui");
  const idxInst = result.topo_order.indexOf("unbound-ui/unbound-installer");
  const idx3d = result.topo_order.indexOf("unbound-ui/unbound-3d");
  const idxChahu = result.topo_order.indexOf("ChahuProject/chahu-render-debugger");
  assert.ok(idxUi < idxInst, "unbound-ui must precede unbound-installer");
  assert.ok(idxInst < idx3d, "unbound-installer must precede unbound-3d");
  assert.ok(idx3d < idxChahu, "unbound-3d must precede chahu-render-debugger");

  // Non-main default_branch preserved in clearance table
  const chahuRow = result.clearance_table.find(
    (r) => r.repo === "ChahuProject/chahu-render-debugger"
  );
  assert.equal(chahuRow.default_branch, "dev");
  assert.equal(chahuRow.has_migrations_toml, true);

  // Markdown output contains cycle section, dev branch, and table
  const md = formatClearanceMarkdown(result);
  assert.ok(md.includes("## Directed Cycles & Break Order"));
  assert.ok(md.includes("`dev`"));
  assert.ok(md.includes("| Wave "));
});

test("detectCyclesAndBreak handles multi-node cycle deterministically", () => {
  const { edges } = buildDependencyGraph(
    filterActiveRepos([
      { full_name: "org/a", default_branch: "main", files: { "Cargo.toml": 'c = { git = "https://github.com/org/c", rev = "1" }' } },
      { full_name: "org/b", default_branch: "main", files: { "Cargo.toml": 'a = { git = "https://github.com/org/a", rev = "1" }' } },
      { full_name: "org/c", default_branch: "main", files: { "Cargo.toml": 'b = { git = "https://github.com/org/b", rev = "1" }' } },
    ])
  );
  const { cycles, acyclicEdges } = detectCyclesAndBreak(edges);
  assert.equal(cycles.length, 1);
  assert.equal(acyclicEdges.length, 2);
});

// ---------------------------------------------------------------------------
// CLI end-to-end with --fixtures, --upstream, --json, --markdown, and symlink
// ---------------------------------------------------------------------------

test("CLI executes with --fixtures, --upstream, --json, and --markdown", () => {
  const tmp = mkdtempSync(join(tmpdir(), "discover-dependents-cli-"));
  try {
    const fixtureFile = join(tmp, "repos.json");
    writeFileSync(
      fixtureFile,
      JSON.stringify({
        repos: [
          {
            full_name: "unbound-ui/unbound-ui",
            default_branch: "main",
            archived: false,
            fork: false,
            files: {},
          },
          {
            full_name: "DuntingProject/dunting",
            default_branch: "main",
            archived: false,
            fork: false,
            files: {
              ".pengj-templates/subrepo.toml":
                '[[subrepo]]\nrepo = "unbound-ui/unbound-ui"\npath = "third_party/unbound-ui"\n',
            },
          },
          {
            full_name: "ChahuProject/chahu-render-debugger",
            default_branch: "dev",
            archived: false,
            fork: false,
            files: {
              ".gitmodules":
                '[submodule "third_party/unbound-ui"]\n  url = https://github.com/unbound-ui/unbound-ui.git\n',
            },
          },
          {
            full_name: "org/archived-consumer",
            default_branch: "main",
            archived: true,
            fork: false,
            files: {
              "Cargo.toml":
                'unbound-ui = { git = "https://github.com/unbound-ui/unbound-ui", rev = "123" }',
            },
          },
        ],
      }),
      "utf8"
    );

    const jsonRes = runNode(SCRIPT_PATH, [
      "--fixtures",
      fixtureFile,
      "--upstream",
      "unbound-ui/unbound-ui",
      "--json",
    ]);
    assert.equal(jsonRes.status, 0);
    const parsed = JSON.parse(jsonRes.stdout);
    assert.equal(parsed.scanned_repos, 3);
    assert.equal(parsed.clearance_table.length, 3);
    assert.equal(
      parsed.clearance_table.some((r) => r.repo === "org/archived-consumer"),
      false
    );

    const mdRes = runNode(SCRIPT_PATH, [
      "--fixtures",
      fixtureFile,
      "--upstream",
      "unbound-ui/unbound-ui",
      "--markdown",
    ]);
    assert.equal(mdRes.status, 0);
    assert.ok(mdRes.stdout.includes("ChahuProject/chahu-render-debugger"));
    assert.ok(mdRes.stdout.includes("`dev`"));

    // Symlink invocation --help
    const linkPath = join(tmp, "linked-discover.mjs");
    symlinkSync(SCRIPT_PATH, linkPath);
    const helpRes = runNode(linkPath, ["--help"]);
    assert.equal(helpRes.status, 0);
    assert.ok(helpRes.stdout.includes("--upstream"));
    assert.ok(helpRes.stdout.includes("--fixtures"));
  } finally {
    rmSync(tmp, { recursive: true, force: true });
  }
});

test("parseCliArgs parses repeatable --upstream and flags", () => {
  const args = parseCliArgs([
    "--upstream",
    "unbound-ui/unbound-ui,unbound-ui/unbound-3d",
    "--upstream",
    "unbound-ui/unbound-installer",
    "--json",
    "--fixtures",
    "sample.json",
  ]);
  assert.deepEqual(args.upstreams, [
    "unbound-ui/unbound-ui",
    "unbound-ui/unbound-3d",
    "unbound-ui/unbound-installer",
  ]);
  assert.equal(args.format, "json");
  assert.equal(args.fixtures, "sample.json");
});

// ---------------------------------------------------------------------------
// Regression tests: paginated --slurp parsing & maxBuffer (B2),
// template manifest.json detection & ci-worker* exclusion (B5)
// ---------------------------------------------------------------------------

test("parseGhJsonOutput flattens multi-page --slurp arrays and GH_MAX_BUFFER >= 32 MiB", () => {
  assert.ok(GH_MAX_BUFFER >= 32 * 1024 * 1024, "GH_MAX_BUFFER must be at least 32 MiB");
  const slurped = JSON.stringify([
    [{ full_name: "org/repo-1" }, { full_name: "org/repo-2" }],
    [{ full_name: "org/repo-3" }],
  ]);
  const flattened = parseGhJsonOutput(slurped, { flattenPages: true });
  assert.deepEqual(
    flattened.map((r) => r.full_name),
    ["org/repo-1", "org/repo-2", "org/repo-3"]
  );
  assert.deepEqual(parseGhJsonOutput("", { flattenPages: true }), []);
});

test("parseTemplateManifest detects .pengj-templates/manifest.json consumers and excludes self", () => {
  const manifest = JSON.stringify({
    tool: "pengj-templates",
    version: "0.97.0",
    layers: ["common", "agent"],
  });
  const parsed = parseTemplateManifest(manifest);
  assert.equal(parsed.length, 1);
  assert.equal(parsed[0].upstream, TEMPLATES_UPSTREAM_REPO);
  assert.equal(parsed[0].kind, "template");
  assert.equal(parsed[0].ref, "0.97.0");

  // Self-dependency on pengjiaxusz/pengj-templates must be filtered out
  const selfDeps = extractDependenciesFromFiles(TEMPLATES_UPSTREAM_REPO, {
    ".pengj-templates/manifest.json": manifest,
  });
  assert.equal(selfDeps.length, 0);

  // Downstream cascade for --upstream pengjiaxusz/pengj-templates finds template consumers
  const repos = filterActiveRepos([
    {
      full_name: TEMPLATES_UPSTREAM_REPO,
      default_branch: "main",
      files: { ".pengj-templates/manifest.json": manifest },
    },
    {
      full_name: "unbound-ui/unbound-ui",
      default_branch: "main",
      files: { ".pengj-templates/manifest.json": manifest },
    },
    {
      full_name: "pengjiaxusz/ci-worker",
      default_branch: "main",
      files: { ".pengj-templates/manifest.json": manifest },
    },
  ]);

  assert.equal(repos.some((r) => r.full_name === "pengjiaxusz/ci-worker"), false);
  const cascade = buildCascadeClearance(repos, { upstreams: [TEMPLATES_UPSTREAM_REPO] });
  assert.deepEqual(cascade.topo_order, [TEMPLATES_UPSTREAM_REPO, "unbound-ui/unbound-ui"]);
});

test("filterActiveRepos excludes ci-worker* proxy repos unless explicitly included", () => {
  assert.equal(isCiWorkerRepo("pengjiaxusz/ci-worker"), true);
  assert.equal(isCiWorkerRepo("unbound-ui/ci-worker-linux"), true);
  assert.equal(isCiWorkerRepo("pengjiaxusz/pengj-templates"), false);

  const input = [
    { full_name: "pengjiaxusz/ci-worker", default_branch: "main", archived: false, fork: false },
    { full_name: "unbound-ui/ci-worker-win", default_branch: "main", archived: false, fork: false },
    { full_name: "unbound-ui/unbound-ui", default_branch: "main", archived: false, fork: false },
  ];
  const defaultActive = filterActiveRepos(input);
  assert.deepEqual(
    defaultActive.map((r) => r.full_name),
    ["unbound-ui/unbound-ui"]
  );

  const explicitActive = filterActiveRepos(input, { includeCiWorkers: true });
  assert.equal(explicitActive.length, 3);
});

// ---------------------------------------------------------------------------
// N3 + O4: Concurrent batching, --cache-ttl local cache, and release-pin match boolean
// ---------------------------------------------------------------------------

test("discover-dependents.mjs template and managed copies are byte-identical", () => {
  const managedPath = resolve(
    REPO_ROOT,
    ".agents/skills/autopilot/scripts/discover-dependents.mjs"
  );
  assert.equal(Buffer.compare(readFileSync(SCRIPT_PATH), readFileSync(managedPath)), 0);
});

test("parseDurationMs and parseCliArgs support --cache-ttl and --no-cache", () => {
  assert.equal(DEFAULT_CACHE_TTL_MS, 30 * 60 * 1000);
  assert.equal(parseDurationMs("30m"), 30 * 60 * 1000);
  assert.equal(parseDurationMs("1h"), 60 * 60 * 1000);
  assert.equal(parseDurationMs("45s"), 45 * 1000);
  assert.equal(parseDurationMs("500ms"), 500);
  assert.equal(parseDurationMs("0"), 0);
  assert.throws(() => parseDurationMs("not-a-duration"), /Invalid duration/);

  const defArgs = parseCliArgs([]);
  assert.equal(defArgs.cacheTtlMs, 30 * 60 * 1000);

  const customArgs = parseCliArgs(["--cache-ttl", "10m"]);
  assert.equal(customArgs.cacheTtlMs, 10 * 60 * 1000);

  const noCacheArgs = parseCliArgs(["--no-cache"]);
  assert.equal(noCacheArgs.cacheTtlMs, 0);
});

test("mapWithConcurrency bounds parallel workers and preserves result order", async () => {
  let active = 0;
  let maxActive = 0;
  const out = await mapWithConcurrency([1, 2, 3, 4, 5, 6], 2, async (n) => {
    active += 1;
    maxActive = Math.max(maxActive, active);
    await new Promise((r) => setTimeout(r, 5));
    active -= 1;
    return n * 10;
  });
  assert.deepEqual(out, [10, 20, 30, 40, 50, 60]);
  assert.ok(maxActive <= 2, `Expected concurrency <= 2, got ${maxActive}`);
});

test("readCachedDiscovery and writeCachedDiscovery honor TTL and computeCacheKey is order-insensitive", () => {
  const k1 = computeCacheKey({ allowlist: ["org/b", "org/a"], includeArchived: false });
  const k2 = computeCacheKey({ allowlist: ["org/a", "org/b"], includeArchived: false });
  const k3 = computeCacheKey({ allowlist: ["org/a", "org/b"], includeArchived: true });
  assert.equal(k1, k2);
  assert.notEqual(k1, k3);

  const tmp = mkdtempSync(join(tmpdir(), "discover-dependents-cache-"));
  try {
    const cacheFile = join(tmp, `${k1}.json`);
    const t0 = 1_700_000_000_000;
    writeCachedDiscovery(
      cacheFile,
      {
        repos: [{ full_name: "org/a", default_branch: "main", files: {} }],
        latestReleases: { "org/a": "v1.2.3" },
      },
      t0
    );

    // Hit within TTL
    const hit = readCachedDiscovery(cacheFile, 30 * 60 * 1000, t0 + 10 * 60 * 1000);
    assert.ok(hit);
    assert.equal(hit.repos.length, 1);
    assert.equal(hit.latestReleases["org/a"], "v1.2.3");

    // Miss after TTL expires
    const expired = readCachedDiscovery(cacheFile, 30 * 60 * 1000, t0 + 31 * 60 * 1000);
    assert.equal(expired, null);

    // Disabled when ttlMs === 0
    assert.equal(readCachedDiscovery(cacheFile, 0, t0), null);
  } finally {
    rmSync(tmp, { recursive: true, force: true });
  }
});

test("buildCascadeClearance annotates release-pin edges with read-only release_pin_matches_latest boolean", () => {
  const repos = filterActiveRepos([
    {
      full_name: "unbound-ui/unbound-installer",
      default_branch: "main",
      latest_release_tag: "v0.3.0",
      files: {},
    },
    {
      full_name: "unbound-ui/unbound-updater",
      default_branch: "main",
      latest_release_tag: "v0.1.0",
      files: {},
    },
    {
      full_name: "DuntingProject/dunting",
      default_branch: "main",
      files: {
        ".github/workflows/release.yml": [
          "curl -fsSL https://github.com/unbound-ui/unbound-installer/releases/download/v0.2.0/inst.zip",
          "gh release download v0.1.0 -R unbound-ui/unbound-updater",
        ].join("\n"),
      },
    },
  ]);

  const result = buildCascadeClearance(repos);
  const instEdge = result.edges.find(
    (e) =>
      e.upstream === "unbound-ui/unbound-installer" &&
      e.downstream === "DuntingProject/dunting"
  );
  const updEdge = result.edges.find(
    (e) =>
      e.upstream === "unbound-ui/unbound-updater" &&
      e.downstream === "DuntingProject/dunting"
  );
  assert.equal(instEdge.release_pin_latest_tag, "v0.3.0");
  assert.equal(instEdge.release_pin_matches_latest, false);
  assert.equal(updEdge.release_pin_latest_tag, "v0.1.0");
  assert.equal(updEdge.release_pin_matches_latest, true);
});

// ---------------------------------------------------------------------------
// Retro P Item 1: --check-migration <id> (ALREADY_ABSORBED vs PENDING / NO_LEDGER)
// ---------------------------------------------------------------------------

test("parseAppliedMigrationIds parses inline and multi-line applied_ids arrays from migrations.toml", () => {
  const toml = `
[[upstream]]
name = "unbound-ui"
repo = "unbound-ui/unbound-ui"
applied_ids = ["2026-12-01-alpha", '2026-12-10-beta'] # inline comment

[[upstream]]
name = "unbound-3d"
repo = "unbound-ui/unbound-3d"
applied_ids = [
  "2026-12-15-gamma", # trailing comment
  "2026-12-10-beta",
]
`;
  assert.deepEqual(parseAppliedMigrationIds(toml), [
    "2026-12-01-alpha",
    "2026-12-10-beta",
    "2026-12-15-gamma",
  ]);
  assert.deepEqual(parseAppliedMigrationIds(""), []);
});

test("buildCascadeClearance and CLI --check-migration classify ALREADY_ABSORBED, PENDING, and NO_LEDGER in JSON & Markdown", () => {
  const parsedArgs = parseCliArgs(["--upstream", "unbound-ui/unbound-ui", "--check-migration", "2026-12-15-gamma"]);
  assert.equal(parsedArgs.checkMigration, "2026-12-15-gamma");

  const repos = filterActiveRepos([
    {
      full_name: "unbound-ui/unbound-ui",
      default_branch: "main",
      files: {},
    },
    {
      full_name: "DuntingProject/dunting",
      default_branch: "main",
      files: {
        ".gitmodules": '[submodule "deps/unbound-ui"]\n  url = https://github.com/unbound-ui/unbound-ui.git\n',
        ".pengj-templates/migrations.toml":
          '[[upstream]]\nrepo = "unbound-ui/unbound-ui"\napplied_ids = ["2026-12-15-gamma"]\n',
      },
    },
    {
      full_name: "ChahuProject/chahu-render-debugger",
      default_branch: "dev",
      files: {
        ".gitmodules": '[submodule "deps/unbound-ui"]\n  url = https://github.com/unbound-ui/unbound-ui.git\n',
        ".pengj-templates/migrations.toml":
          '[[upstream]]\nrepo = "unbound-ui/unbound-ui"\napplied_ids = ["2026-12-01-old"]\n',
      },
    },
    {
      full_name: "unbound-ui/no-ledger-app",
      default_branch: "main",
      files: {
        "Cargo.toml": 'unbound-ui = { git = "https://github.com/unbound-ui/unbound-ui", rev = "abc" }',
      },
    },
  ]);

  const res = buildCascadeClearance(repos, {
    upstreams: ["unbound-ui/unbound-ui"],
    checkMigration: "2026-12-15-gamma",
  });
  assert.equal(res.check_migration, "2026-12-15-gamma");

  const byRepo = new Map(res.clearance_table.map((r) => [r.repo, r]));
  assert.equal(byRepo.get("unbound-ui/unbound-ui").status, "UPSTREAM");
  assert.equal(byRepo.get("unbound-ui/unbound-ui").migration_status, "UPSTREAM");

  assert.equal(byRepo.get("DuntingProject/dunting").status, "ALREADY_ABSORBED");
  assert.equal(byRepo.get("DuntingProject/dunting").migration_status, "ALREADY_ABSORBED");

  assert.equal(byRepo.get("ChahuProject/chahu-render-debugger").status, "PENDING");
  assert.equal(byRepo.get("ChahuProject/chahu-render-debugger").migration_status, "PENDING");

  assert.equal(byRepo.get("unbound-ui/no-ledger-app").status, "PENDING");
  assert.equal(byRepo.get("unbound-ui/no-ledger-app").migration_status, "NO_LEDGER");

  const md = formatClearanceMarkdown(res);
  assert.ok(md.includes("- Migration check: `2026-12-15-gamma`"));
  assert.ok(md.includes("| Migration | Status |"));
  assert.ok(md.includes("| ALREADY_ABSORBED | ALREADY_ABSORBED |"));
  assert.ok(md.includes("| NO_LEDGER | PENDING |"));
});
