import test from "node:test";
import assert from "node:assert/strict";
import { spawnSync } from "node:child_process";
import { mkdtempSync, readFileSync, rmSync, symlinkSync } from "node:fs";
import { tmpdir } from "node:os";
import { dirname, join, resolve } from "node:path";
import { fileURLToPath, pathToFileURL } from "node:url";

import {
  CI_RED_LABEL,
  DEFAULT_EXCLUDE_BRANCH_NAMES,
  DEFAULT_EXCLUDE_BRANCH_PREFIXES,
  DEFAULT_IGNORE_ISSUE_LABELS,
  DEFAULT_IGNORE_ISSUE_TITLE_PREFIXES,
  DEFAULT_STALE_HOURS,
  buildBatchIssuesQuery,
  classifyBranch,
  extractIssueNumberFromBranchName,
  classifyIssue,
  classifyMilestone,
  classifyPr,
  computeAgeHours,
  formatMarkdownReport,
  hasManagedLabel,
  isBranchExcluded,
  mergeHygieneConfig,
  parseCliArgs,
  parseHygieneToml,
  scanRepoData,
} from "../../templates/agent/.agents/skills/repo-hygiene/scripts/repo-hygiene-scan.mjs";

const __dirname = dirname(fileURLToPath(import.meta.url));
const REPO_ROOT = resolve(__dirname, "../..");
const TEMPLATE_SCRIPT = resolve(
  REPO_ROOT,
  "templates/agent/.agents/skills/repo-hygiene/scripts/repo-hygiene-scan.mjs"
);
const MANAGED_SCRIPT = resolve(
  REPO_ROOT,
  ".agents/skills/repo-hygiene/scripts/repo-hygiene-scan.mjs"
);

// Every shipped copy of the scanner, so a partial fix cannot pass the suite.
const SCRIPT_COPIES = [TEMPLATE_SCRIPT, MANAGED_SCRIPT];

const FIXED_NOW_MS = Date.parse("2026-12-15T12:00:00.000Z");

function hoursAgoIso(hours, nowMs = FIXED_NOW_MS) {
  return new Date(nowMs - hours * 3_600_000).toISOString();
}

function createLinkedScriptPath(scriptPath, tempDir) {
  if (process.platform === "win32") {
    const linkDir = join(tempDir, "junction-link");
    symlinkSync(dirname(scriptPath), linkDir, "junction");
    return join(linkDir, "repo-hygiene-scan.mjs");
  }
  const linkPath = join(tempDir, "symlink-repo-hygiene-scan.mjs");
  symlinkSync(scriptPath, linkPath);
  return linkPath;
}

function runHelp(scriptPath) {
  const result = spawnSync(process.execPath, [scriptPath, "--help"], {
    encoding: "utf8",
  });
  return {
    status: result.status,
    stdout: result.stdout || "",
    stderr: result.stderr || "",
  };
}

// ---------------------------------------------------------------------------
// Source hygiene & template/managed parity
// ---------------------------------------------------------------------------

test("repo-hygiene-scan.mjs template and managed copies are byte-identical", () => {
  const templateBytes = readFileSync(TEMPLATE_SCRIPT);
  const managedBytes = readFileSync(MANAGED_SCRIPT);
  assert.equal(
    Buffer.compare(templateBytes, managedBytes),
    0,
    "Template copy and managed copy of repo-hygiene-scan.mjs must be byte-identical"
  );
});

test("repo-hygiene-scan.mjs source contains zero literal Han characters", () => {
  const src = readFileSync(TEMPLATE_SCRIPT, "utf8");
  assert.equal(
    /\p{Script=Han}/u.test(src),
    false,
    "Script source must not contain literal Han characters"
  );
});

// ---------------------------------------------------------------------------
// parseHygieneToml & mergeHygieneConfig
// ---------------------------------------------------------------------------

test("parseHygieneToml handles empty/non-string inputs, comments, scalars, inline arrays, and multi-line arrays", () => {
  assert.deepEqual(parseHygieneToml(""), {});
  assert.deepEqual(parseHygieneToml(null), {});
  assert.deepEqual(parseHygieneToml(undefined), {});
  assert.deepEqual(parseHygieneToml(123), {});

  const toml = `
# Top-level comment
[hygiene]
stale_hours = 24.5 # inline comment
label = "custom-tag"
single_quoted = 'single-val'
exclude_branch_prefixes = ["vendor/", 'spikes/'] # inline array
exclude_branch_names = [
  "staging", # comment inside multi-line array
  'release-next',
]
ignore_issue_title_prefixes = [
  "[Status Board]",
  "[Tracking]"
]
empty_list = []
`;

  const parsed = parseHygieneToml(toml);
  assert.equal(parsed.stale_hours, 24.5);
  assert.equal(parsed.label, "custom-tag");
  assert.equal(parsed.single_quoted, "single-val");
  assert.deepEqual(parsed.exclude_branch_prefixes, ["vendor/", "spikes/"]);
  assert.deepEqual(parsed.exclude_branch_names, ["staging", "release-next"]);
  assert.deepEqual(parsed.ignore_issue_title_prefixes, [
    "[Status Board]",
    "[Tracking]",
  ]);
  assert.deepEqual(parsed.empty_list, []);
});

test("mergeHygieneConfig applies defaults, deduplicates arrays, honors CLI over TOML, and falls back on invalid/negative staleHours", () => {
  const defaults = mergeHygieneConfig();
  assert.equal(defaults.staleHours, DEFAULT_STALE_HOURS);
  assert.equal(defaults.staleHours, 12);
  assert.deepEqual(defaults.excludeBranchPrefixes, [
    "prototype/",
    "research/",
    "archive/",
    "assets/",
  ]);
  assert.deepEqual(defaults.excludeBranchNames, ["prototype", "research"]);
  assert.deepEqual(defaults.ignoreIssueTitlePrefixes, ["[Visual Status]", "[Visual Board]"]);

  // TOML overrides defaults; CLI overrides TOML; arrays merge and deduplicate.
  const merged = mergeHygieneConfig(
    {
      staleHours: 6,
      excludeBranchPrefixes: ["vendor/", "prototype/"],
      excludeBranchNames: ["staging", "prototype"],
      ignoreIssueTitlePrefixes: ["[Board]", "[Visual Status]"],
    },
    {
      stale_hours: 48,
      exclude_branch_prefixes: ["spikes/", "archive/"],
      exclude_branch_names: ["canary"],
      ignore_issue_title_prefixes: ["[Status]"],
    }
  );
  assert.equal(merged.staleHours, 6);
  assert.deepEqual(merged.excludeBranchPrefixes, [
    ...DEFAULT_EXCLUDE_BRANCH_PREFIXES,
    "spikes/",
    "vendor/",
  ]);
  assert.deepEqual(merged.excludeBranchNames, [
    ...DEFAULT_EXCLUDE_BRANCH_NAMES,
    "canary",
    "staging",
  ]);
  assert.deepEqual(merged.ignoreIssueTitlePrefixes, [
    ...DEFAULT_IGNORE_ISSUE_TITLE_PREFIXES,
    "[Status]",
    "[Board]",
  ]);

  // TOML stale_hours applies when CLI omits staleHours.
  const fromToml = mergeHygieneConfig({}, { stale_hours: 36 });
  assert.equal(fromToml.staleHours, 36);

  // Zero staleHours is valid and must not fall back to default.
  assert.equal(mergeHygieneConfig({ staleHours: 0 }, {}).staleHours, 0);
  assert.equal(mergeHygieneConfig({}, { stale_hours: 0 }).staleHours, 0);

  // Negative, NaN, Infinity, or non-numeric staleHours fall back to DEFAULT_STALE_HOURS (12).
  for (const invalid of [-1, -0.01, Number.NaN, Number.POSITIVE_INFINITY, Number.NEGATIVE_INFINITY, "abc"]) {
    assert.equal(
      mergeHygieneConfig({ staleHours: invalid }, { stale_hours: 24 }).staleHours,
      DEFAULT_STALE_HOURS,
      `CLI staleHours=${String(invalid)} should fall back to ${DEFAULT_STALE_HOURS}`
    );
    assert.equal(
      mergeHygieneConfig({}, { stale_hours: invalid }).staleHours,
      DEFAULT_STALE_HOURS,
      `TOML stale_hours=${String(invalid)} should fall back to ${DEFAULT_STALE_HOURS}`
    );
  }
});

// ---------------------------------------------------------------------------
// computeAgeHours & hasManagedLabel
// ---------------------------------------------------------------------------

test("computeAgeHours handles valid, future, empty, and malformed timestamps", () => {
  assert.equal(computeAgeHours(hoursAgoIso(12), FIXED_NOW_MS), 12);
  assert.equal(computeAgeHours(hoursAgoIso(0.5), FIXED_NOW_MS), 0.5);
  assert.equal(computeAgeHours(hoursAgoIso(-5), FIXED_NOW_MS), 0);
  assert.equal(computeAgeHours("", FIXED_NOW_MS), 0);
  assert.equal(computeAgeHours(null, FIXED_NOW_MS), 0);
  assert.equal(computeAgeHours("not-a-date", FIXED_NOW_MS), 0);
});

test("hasManagedLabel recognizes managed exact labels and ticket:* prefixes across string and object shapes", () => {
  for (const label of [
    "spec",
    "SPEC",
    "bug",
    "ready-for-agent",
    "ready-for-human",
    "needs-triage",
    "needs-info",
    "ticket:feat",
    "ticket:fix",
    "TICKET:DOCS",
  ]) {
    assert.equal(hasManagedLabel([label]), true, `Expected ${label} to be managed`);
    assert.equal(hasManagedLabel([{ name: label }]), true, `Expected {name: ${label}} to be managed`);
  }

  assert.equal(hasManagedLabel([]), false);
  assert.equal(hasManagedLabel(["enhancement", "question", CI_RED_LABEL]), false);
  assert.equal(hasManagedLabel([{ name: "documentation" }]), false);
});

// ---------------------------------------------------------------------------
// isBranchExcluded
// ---------------------------------------------------------------------------

test("isBranchExcluded handles default branch, default prefixes/names, case-insensitivity, custom prefixes, and non-excluded branches", () => {
  const cfg = mergeHygieneConfig();

  // Empty branch name
  assert.deepEqual(isBranchExcluded("", "main", cfg), {
    excluded: true,
    reason: "empty_branch",
  });

  // Default branch (main and custom default like dev)
  assert.deepEqual(isBranchExcluded("main", "main", cfg), {
    excluded: true,
    reason: "default_branch",
  });
  assert.deepEqual(isBranchExcluded("dev", "dev", cfg), {
    excluded: true,
    reason: "default_branch",
  });
  assert.deepEqual(isBranchExcluded("main", "dev", cfg), {
    excluded: false,
    reason: null,
  });

  // Default excluded prefixes and bare names
  assert.equal(isBranchExcluded("prototype/bench", "main", cfg).excluded, true);
  assert.equal(isBranchExcluded("prototype", "main", cfg).excluded, true);
  assert.equal(isBranchExcluded("research/spike", "main", cfg).excluded, true);
  assert.equal(isBranchExcluded("research", "main", cfg).excluded, true);
  assert.equal(isBranchExcluded("archive/tauri", "main", cfg).excluded, true);
  assert.equal(isBranchExcluded("archive", "main", cfg).excluded, true);
  assert.equal(isBranchExcluded("assets/icons", "main", cfg).excluded, true);
  assert.equal(isBranchExcluded("assets", "main", cfg).excluded, true);

  // Case-insensitive matching
  assert.equal(isBranchExcluded("Prototype/Bench", "main", cfg).excluded, true);
  assert.equal(isBranchExcluded("PROTOTYPE", "main", cfg).excluded, true);
  assert.equal(isBranchExcluded("Research/Spike", "main", cfg).excluded, true);
  assert.equal(isBranchExcluded("ARCHIVE/TAURI", "main", cfg).excluded, true);
  assert.equal(isBranchExcluded("Assets/Icons", "main", cfg).excluded, true);

  // Custom prefix exclusion
  const customCfg = mergeHygieneConfig({
    excludeBranchPrefixes: ["vendor/", "spikes/"],
    excludeBranchNames: ["release-canary"],
  });
  assert.deepEqual(isBranchExcluded("vendor/sdk", "main", customCfg), {
    excluded: true,
    reason: "excluded_branch_prefix:vendor/",
  });
  assert.deepEqual(isBranchExcluded("VENDOR/SDK", "main", customCfg), {
    excluded: true,
    reason: "excluded_branch_prefix:vendor/",
  });
  assert.deepEqual(isBranchExcluded("spikes", "main", customCfg), {
    excluded: true,
    reason: "excluded_branch_prefix:spikes/",
  });
  assert.deepEqual(isBranchExcluded("Release-Canary", "main", customCfg), {
    excluded: true,
    reason: "excluded_branch_name:release-canary",
  });

  // Non-excluded working branches
  for (const branch of [
    "feat/foo",
    "trae/agent-123",
    "fix/ci-main-red",
    "prototype-v2",
    "researcher/notes",
  ]) {
    assert.deepEqual(
      isBranchExcluded(branch, "main", customCfg),
      { excluded: false, reason: null },
      `Branch ${branch} must not be excluded`
    );
  }
});

// ---------------------------------------------------------------------------
// classifyIssue
// ---------------------------------------------------------------------------

test("classifyIssue always marks ci:main-red as P0_ci_red regardless of age or title prefix", () => {
  const ctx = { nowMs: FIXED_NOW_MS, config: mergeHygieneConfig() };
  const freshRed = classifyIssue(
    {
      number: 101,
      title: "[Visual Status] Scheduled Full Sweep failed on main",
      url: "https://github.com/org/repo/issues/101",
      labels: [CI_RED_LABEL],
      updatedAt: hoursAgoIso(0.05),
    },
    ctx
  );
  assert.equal(freshRed.bucket, "P0_ci_red");
  assert.equal(freshRed.reason, "scheduled_full_sweep_red");
  assert.equal(freshRed.suggestedAction, "diagnose_and_fix_main_red");
  assert.equal(freshRed.ageHours, 0.05);

  // Case-insensitive label object format
  const uppercaseRed = classifyIssue(
    {
      number: 102,
      title: "CI red alert",
      labels: [{ name: "CI:MAIN-RED" }],
      updatedAt: hoursAgoIso(0),
    },
    ctx
  );
  assert.equal(uppercaseRed.bucket, "P0_ci_red");
});

test("classifyIssue ignores [Visual Status] and custom ignoreIssueTitlePrefixes as status_board", () => {
  const ctx = {
    nowMs: FIXED_NOW_MS,
    config: mergeHygieneConfig({
      ignoreIssueTitlePrefixes: ["[Dashboard]", "[Tracker]"],
    }),
  };

  for (const title of [
    "[Visual Status] Unbound UI Gallery",
    "[visual status] lowercase board",
    "[Dashboard] Weekly Metrics",
    "[tracker] Release Status",
  ]) {
    const res = classifyIssue(
      {
        number: 200,
        title,
        labels: ["spec"],
        assignees: ["alice"],
        updatedAt: hoursAgoIso(72),
      },
      ctx
    );
    assert.equal(res.bucket, "ignored", `Title "${title}" should be ignored`);
    assert.equal(res.reason, "status_board");
    assert.equal(res.suggestedAction, "ignore");
  }
});

test("classifyIssue classifies normal issues < 12h as active and >= 12h with linkedMergedPrs as P1_auto_clean", () => {
  const ctx = { nowMs: FIXED_NOW_MS, config: mergeHygieneConfig() };

  const activeIssue = classifyIssue(
    {
      number: 301,
      title: "feat(core): fresh ticket",
      labels: ["ticket:feat"],
      assignees: ["alice"],
      linkedMergedPrs: [{ number: 50, url: "https://github.com/org/repo/pull/50" }],
      updatedAt: hoursAgoIso(11.99),
    },
    ctx
  );
  assert.equal(activeIssue.bucket, "active");
  assert.equal(activeIssue.reason, "within_stale_window");

  // Exactly 12h with linkedMergedPrs -> P1_auto_clean
  const mergedPrIssue = classifyIssue(
    {
      number: 302,
      title: "feat(core): merged PR not closed",
      labels: ["ticket:feat"],
      assignees: ["alice"],
      linkedMergedPrs: [{ number: 51, url: "https://github.com/org/repo/pull/51" }],
      updatedAt: hoursAgoIso(12),
    },
    ctx
  );
  assert.equal(mergedPrIssue.bucket, "P1_auto_clean");
  assert.equal(mergedPrIssue.reason, "linked_pr_already_merged");
  assert.equal(mergedPrIssue.suggestedAction, "verify_and_close_issue");
});

test("classifyIssue classifies stale issues with managed label, assignee, or active project status as P2_stalled_wip", () => {
  const ctx = { nowMs: FIXED_NOW_MS, config: mergeHygieneConfig() };

  // Managed labels
  for (const label of ["spec", "bug", "ticket:feat", "ticket:fix", "ready-for-agent"]) {
    const res = classifyIssue(
      {
        number: 400,
        title: `Managed issue with ${label}`,
        labels: [label],
        updatedAt: hoursAgoIso(24),
      },
      ctx
    );
    assert.equal(res.bucket, "P2_stalled_wip", `Label ${label} should produce P2_stalled_wip`);
    assert.equal(res.reason, "stalled_engineering_issue");
    assert.equal(res.suggestedAction, "resume_or_close_via_go");
  }

  // Assignee (string or object)
  const assignedRes = classifyIssue(
    {
      number: 401,
      title: "Unlabeled but assigned work",
      assignees: [{ login: "bob" }],
      updatedAt: hoursAgoIso(18),
    },
    ctx
  );
  assert.equal(assignedRes.bucket, "P2_stalled_wip");
  assert.deepEqual(assignedRes.assignees, ["bob"]);

  // Active project statuses
  for (const status of ["In progress", "In review", "Todo", "  in progress  "]) {
    const res = classifyIssue(
      {
        number: 402,
        title: "Board-tracked issue",
        projectStatus: status,
        updatedAt: hoursAgoIso(15),
      },
      ctx
    );
    assert.equal(
      res.bucket,
      "P2_stalled_wip",
      `Project status "${status}" should produce P2_stalled_wip`
    );
  }

  // Non-active project status (Backlog) without managed label/assignee/signals -> ignored
  const backlogIdea = classifyIssue(
    {
      number: 403,
      title: "Maybe support dark theme someday",
      projectStatus: "Backlog",
      commentsCount: 0,
      updatedAt: hoursAgoIso(48),
    },
    ctx
  );
  assert.equal(backlogIdea.bucket, "ignored");
  assert.equal(backlogIdea.reason, "user_idea_or_memo");
});

test("classifyIssue distinguishes pure user_idea_or_memo (ignored) from P3_needs_decision signals", () => {
  const ctx = { nowMs: FIXED_NOW_MS, config: mergeHygieneConfig() };

  // Pure memo: unlabeled, unassigned, 0 comments, no handoff keywords, no PR -> ignored
  const memo = classifyIssue(
    {
      number: 500,
      title: "Idea: try out WebGPU compute shaders",
      labels: [],
      assignees: [],
      commentsCount: 0,
      linkedOpenPrs: [],
      updatedAt: hoursAgoIso(36),
    },
    ctx
  );
  assert.equal(memo.bucket, "ignored");
  assert.equal(memo.reason, "user_idea_or_memo");
  assert.equal(memo.suggestedAction, "ignore");

  // With comments -> P3_needs_decision
  const withComments = classifyIssue(
    {
      number: 501,
      title: "Idea with active discussion",
      commentsCount: 2,
      updatedAt: hoursAgoIso(36),
    },
    ctx
  );
  assert.equal(withComments.bucket, "P3_needs_decision");
  assert.equal(withComments.reason, "ambiguous_unlabeled_stale_issue");
  assert.equal(withComments.suggestedAction, "ask_user_decision");

  // With handoff keywords -> P3_needs_decision
  for (const title of [
    "Session handoff notes for parser",
    "WIP: prototype refactor",
    "Blocked on upstream release",
    "Follow-up items from audit",
    "Remaining cleanup items",
  ]) {
    const res = classifyIssue(
      {
        number: 502,
        title,
        commentsCount: 0,
        updatedAt: hoursAgoIso(20),
      },
      ctx
    );
    assert.equal(
      res.bucket,
      "P3_needs_decision",
      `Title "${title}" should route to P3_needs_decision`
    );
  }

  // With linkedOpenPrs -> P3_needs_decision
  const withOpenPr = classifyIssue(
    {
      number: 503,
      title: "Unlabeled issue with open PR",
      commentsCount: 0,
      linkedOpenPrs: [{ number: 77, url: "https://github.com/org/repo/pull/77" }],
      updatedAt: hoursAgoIso(20),
    },
    ctx
  );
  assert.equal(withOpenPr.bucket, "P3_needs_decision");
});

// ---------------------------------------------------------------------------
// classifyPr
// ---------------------------------------------------------------------------

test("classifyPr handles active (<12h) and all stale PR reasons with correct precedence", () => {
  const ctx = { nowMs: FIXED_NOW_MS, config: mergeHygieneConfig() };

  const active = classifyPr(
    {
      number: 10,
      title: "feat: fresh PR",
      isDraft: true,
      mergeable: "CONFLICTING",
      ciState: "FAILURE",
      updatedAt: hoursAgoIso(11.5),
    },
    ctx
  );
  assert.equal(active.bucket, "active");
  assert.equal(active.reason, "within_stale_window");

  // Draft takes precedence over conflicts and CI
  const draft = classifyPr(
    {
      number: 11,
      title: "draft: stalled work",
      isDraft: true,
      mergeable: "CONFLICTING",
      ciState: "FAILURE",
      updatedAt: hoursAgoIso(12),
    },
    ctx
  );
  assert.equal(draft.bucket, "P2_stalled_wip");
  assert.equal(draft.reason, "stalled_draft_pr");
  assert.equal(draft.suggestedAction, "complete_or_close_draft_pr");

  // Merge conflicts take precedence over CI state
  const conflicting = classifyPr(
    {
      number: 12,
      title: "feat: conflicting PR",
      isDraft: false,
      mergeable: "CONFLICTING",
      ciState: "SUCCESS",
      updatedAt: hoursAgoIso(20),
    },
    ctx
  );
  assert.equal(conflicting.bucket, "P2_stalled_wip");
  assert.equal(conflicting.reason, "pr_has_merge_conflicts");
  assert.equal(conflicting.suggestedAction, "rebase_and_verify_pr");

  // Failing CI (FAILURE and ERROR)
  for (const ciState of ["FAILURE", "ERROR"]) {
    const failing = classifyPr(
      {
        number: 13,
        title: `fix: CI ${ciState}`,
        isDraft: false,
        mergeable: "MERGEABLE",
        ciState,
        updatedAt: hoursAgoIso(14),
      },
      ctx
    );
    assert.equal(failing.bucket, "P2_stalled_wip");
    assert.equal(failing.reason, "pr_ci_failing");
    assert.equal(failing.suggestedAction, "fix_ci_and_merge_pr");
  }

  // Green CI forgotten merge
  const green = classifyPr(
    {
      number: 14,
      title: "feat: ready and green",
      isDraft: false,
      mergeable: "MERGEABLE",
      ciState: "SUCCESS",
      updatedAt: hoursAgoIso(16),
    },
    ctx
  );
  assert.equal(green.bucket, "P2_stalled_wip");
  assert.equal(green.reason, "pr_green_forgotten_merge");
  assert.equal(green.suggestedAction, "verify_and_squash_merge");

  // Pending / unknown CI
  for (const ciState of ["PENDING", "UNKNOWN", undefined]) {
    const pending = classifyPr(
      {
        number: 15,
        title: "feat: pending checks",
        isDraft: false,
        mergeable: "MERGEABLE",
        ciState,
        updatedAt: hoursAgoIso(18),
      },
      ctx
    );
    assert.equal(pending.bucket, "P2_stalled_wip");
    assert.equal(pending.reason, "stalled_open_pr");
    assert.equal(pending.suggestedAction, "review_verify_and_merge");
  }
});

// ---------------------------------------------------------------------------
// classifyBranch
// ---------------------------------------------------------------------------

test("classifyBranch covers excluded, active, P1_auto_clean (merged/closed), and P2_stalled_wip (open PR / orphan)", () => {
  const ctx = {
    nowMs: FIXED_NOW_MS,
    defaultBranch: "main",
    config: mergeHygieneConfig(),
  };

  // Excluded branch (even if stale)
  const excluded = classifyBranch(
    {
      name: "prototype/bench",
      sha: "abc123",
      committedDate: hoursAgoIso(200),
      aheadBy: 5,
    },
    ctx
  );
  assert.equal(excluded.bucket, "ignored");
  assert.equal(excluded.reason, "excluded_branch_prefix:prototype/");
  assert.equal(excluded.suggestedAction, "ignore");

  // Active (< 12h)
  const active = classifyBranch(
    {
      name: "feat/fresh",
      sha: "abc124",
      committedDate: hoursAgoIso(3),
      aheadBy: 0,
    },
    ctx
  );
  assert.equal(active.bucket, "active");
  assert.equal(active.reason, "within_stale_window");

  // >= 12h with aheadBy === 0 -> P1_auto_clean
  const mergedIntoDefault = classifyBranch(
    {
      name: "feat/already-in-main",
      sha: "abc125",
      committedDate: hoursAgoIso(24),
      aheadBy: 0,
      behindBy: 4,
    },
    ctx
  );
  assert.equal(mergedIntoDefault.bucket, "P1_auto_clean");
  assert.equal(mergedIntoDefault.reason, "branch_fully_merged_into_default");
  assert.equal(mergedIntoDefault.suggestedAction, "delete_remote_branch");

  // >= 12h with MERGED PR (even if aheadBy > 0 due to squash merge) -> P1_auto_clean
  const mergedPrBranch = classifyBranch(
    {
      name: "feat/squash-merged",
      sha: "abc126",
      committedDate: hoursAgoIso(24),
      aheadBy: 2,
      associatedPr: { number: 88, state: "MERGED", url: "https://github.com/org/repo/pull/88" },
    },
    ctx
  );
  assert.equal(mergedPrBranch.bucket, "P1_auto_clean");
  assert.equal(mergedPrBranch.reason, "branch_pr_merged");
  assert.equal(mergedPrBranch.suggestedAction, "delete_remote_branch");

  // >= 12h with CLOSED PR -> P1_auto_clean
  const closedPrBranch = classifyBranch(
    {
      name: "feat/abandoned",
      sha: "abc127",
      committedDate: hoursAgoIso(30),
      aheadBy: 1,
      associatedPr: { number: 89, state: "CLOSED", url: "https://github.com/org/repo/pull/89" },
    },
    ctx
  );
  assert.equal(closedPrBranch.bucket, "P1_auto_clean");
  assert.equal(closedPrBranch.reason, "branch_pr_closed");
  assert.equal(closedPrBranch.suggestedAction, "delete_remote_branch");

  // >= 12h with aheadBy > 0 and OPEN PR -> P2_stalled_wip (stalled_branch_with_open_pr)
  const openPrBranch = classifyBranch(
    {
      name: "feat/open-pr",
      sha: "abc128",
      committedDate: hoursAgoIso(18),
      aheadBy: 3,
      behindBy: 1,
      associatedPr: { number: 90, state: "OPEN", url: "https://github.com/org/repo/pull/90" },
    },
    ctx
  );
  assert.equal(openPrBranch.bucket, "P2_stalled_wip");
  assert.equal(openPrBranch.reason, "stalled_branch_with_open_pr");
  assert.equal(openPrBranch.suggestedAction, "handle_via_open_pr");

  // >= 12h with aheadBy > 0 and no PR -> P2_stalled_wip (stalled_orphan_branch_no_pr)
  const orphanBranch = classifyBranch(
    {
      name: "trae/orphan-work",
      sha: "abc129",
      committedDate: hoursAgoIso(40),
      aheadBy: 4,
      behindBy: 2,
      associatedPr: null,
    },
    ctx
  );
  assert.equal(orphanBranch.bucket, "P2_stalled_wip");
  assert.equal(orphanBranch.reason, "stalled_orphan_branch_no_pr");
  assert.equal(orphanBranch.suggestedAction, "inspect_open_pr_or_delete");
});

// ---------------------------------------------------------------------------
// scanRepoData & formatMarkdownReport
// ---------------------------------------------------------------------------

test("scanRepoData tallies all buckets accurately and formatMarkdownReport renders non-empty sections and ignored footer", () => {
  const report = scanRepoData(
    {
      repo: "pengjiaxusz/pengj-templates",
      defaultBranch: "main",
      hygieneConfig: { stale_hours: 12 },
      issues: [
        {
          number: 1,
          title: "Scheduled Full Sweep red",
          url: "https://github.com/pengjiaxusz/pengj-templates/issues/1",
          labels: [CI_RED_LABEL],
          updatedAt: hoursAgoIso(0.1),
        },
        {
          number: 2,
          title: "Merged PR issue",
          url: "https://github.com/pengjiaxusz/pengj-templates/issues/2",
          labels: ["ticket:feat"],
          linkedMergedPrs: [{ number: 20, url: "https://github.com/pengjiaxusz/pengj-templates/pull/20" }],
          updatedAt: hoursAgoIso(24),
        },
        {
          number: 3,
          title: "Stalled spec",
          url: "https://github.com/pengjiaxusz/pengj-templates/issues/3",
          labels: ["spec"],
          updatedAt: hoursAgoIso(36),
        },
        {
          number: 4,
          title: "WIP untriaged task",
          url: "https://github.com/pengjiaxusz/pengj-templates/issues/4",
          commentsCount: 1,
          updatedAt: hoursAgoIso(48),
        },
        {
          number: 5,
          title: "[Visual Status] Board",
          url: "https://github.com/pengjiaxusz/pengj-templates/issues/5",
          updatedAt: hoursAgoIso(100),
        },
        {
          number: 6,
          title: "Fresh active issue",
          url: "https://github.com/pengjiaxusz/pengj-templates/issues/6",
          labels: ["bug"],
          updatedAt: hoursAgoIso(2),
        },
      ],
      prs: [
        {
          number: 21,
          title: "feat: forgotten green PR",
          url: "https://github.com/pengjiaxusz/pengj-templates/pull/21",
          isDraft: false,
          mergeable: "MERGEABLE",
          ciState: "SUCCESS",
          updatedAt: hoursAgoIso(18),
        },
      ],
      branches: [
        {
          name: "main",
          sha: "000",
          committedDate: hoursAgoIso(100),
        },
        {
          name: "feat/merged-branch",
          sha: "111",
          committedDate: hoursAgoIso(20),
          aheadBy: 0,
        },
        {
          name: "feat/orphan-branch",
          sha: "222",
          committedDate: hoursAgoIso(25),
          aheadBy: 2,
          behindBy: 1,
        },
      ],
    },
    { nowMs: FIXED_NOW_MS }
  );

  // Counts match bucket lengths exactly
  for (const key of [
    "P0_ci_red",
    "P1_auto_clean",
    "P2_stalled_wip",
    "P3_needs_decision",
    "ignored",
    "active",
  ]) {
    assert.equal(report.counts[key], report.buckets[key].length, `Count mismatch for ${key}`);
  }
  assert.equal(report.counts.P0_ci_red, 1);
  assert.equal(report.counts.P1_auto_clean, 2); // issue #2 + feat/merged-branch
  assert.equal(report.counts.P2_stalled_wip, 3); // issue #3 + PR #21 + feat/orphan-branch
  assert.equal(report.counts.P3_needs_decision, 1); // issue #4
  assert.equal(report.counts.ignored, 2); // issue #5 + main
  assert.equal(report.counts.active, 1); // issue #6

  const md = formatMarkdownReport(report);
  assert.match(md, /## pengjiaxusz\/pengj-templates \(default: `main`, stale >= 12h\)/);
  assert.match(md, /### P0: CI Main Red \(`ci:main-red`\)/);
  assert.match(md, /### P1: Deterministic Auto-Clean/);
  assert.match(md, /### P2: Stalled WIP \(>= threshold\)/);
  assert.match(md, /### P3: Needs Human Decision/);
  assert.match(md, /- Ignored: branches: `main` \| issues: #5\(status_board\)/);
});

test("scanRepoData and formatMarkdownReport handle empty repo cleanly without extra headings", () => {
  const emptyReport = scanRepoData(
    {
      repo: "pengjiaxusz/empty-repo",
      defaultBranch: "main",
      issues: [],
      prs: [],
      branches: [],
    },
    { nowMs: FIXED_NOW_MS }
  );

  assert.deepEqual(emptyReport.counts, {
    P0_ci_red: 0,
    P1_auto_clean: 0,
    P2_stalled_wip: 0,
    P3_needs_decision: 0,
    ignored: 0,
    active: 0,
  });

  const md = formatMarkdownReport([emptyReport]);
  assert.match(md, /## pengjiaxusz\/empty-repo \(default: `main`, stale >= 12h\)/);
  assert.match(
    md,
    /P0 CI Red=0 \| P1 Auto-Clean=0 \| P2 Stalled WIP=0 \| P3 Needs Decision=0 \| Ignored=0 \| Active\(<12h\)=0/
  );
  assert.equal(md.includes("### P0:"), false);
  assert.equal(md.includes("### P1:"), false);
  assert.equal(md.includes("### P2:"), false);
  assert.equal(md.includes("### P3:"), false);
  assert.equal(md.includes("- Ignored:"), false);
});

// ---------------------------------------------------------------------------
// parseCliArgs & direct-entry guard
// ---------------------------------------------------------------------------

test("parseCliArgs parses all supported flags and defaults", () => {
  assert.deepEqual(parseCliArgs([]), {
    repos: [],
    staleHours: undefined,
    excludeBranchPrefixes: [],
    topLevelOnly: false,
    format: "markdown",
    help: false,
  });

  const parsed = parseCliArgs([
    "--repo",
    "org/repo-a",
    "--repos",
    "org/repo-b, org/repo-c ,",
    "--stale-hours",
    "24",
    "--exclude-prefixes",
    "vendor/, spikes/ ,",
    "--json",
    "-h",
  ]);
  assert.deepEqual(parsed, {
    repos: ["org/repo-a", "org/repo-b", "org/repo-c"],
    staleHours: 24,
    excludeBranchPrefixes: ["vendor/", "spikes/"],
    topLevelOnly: false,
    format: "json",
    help: true,
  });

  assert.equal(parseCliArgs(["--json", "--markdown"]).format, "markdown");
  assert.equal(parseCliArgs(["--format", "json"]).format, "json");
  assert.equal(parseCliArgs(["--help"]).help, true);
});

test("repo-hygiene-scan.mjs prints usage via absolute path and symlink/junction, and importing does not execute CLI", () => {
  for (const scriptPath of SCRIPT_COPIES) {
    // 1. Direct absolute path
    const direct = runHelp(scriptPath);
    assert.equal(
      direct.status,
      0,
      `Direct invocation of ${scriptPath} should exit 0, got ${direct.status}: ${direct.stderr}`
    );
    assert.match(direct.stdout, /Usage: node repo-hygiene-scan\.mjs/);

    // 2. Symlink / Windows junction path
    const tempDir = mkdtempSync(join(tmpdir(), "repo-hygiene-link-"));
    try {
      const linkedScript = createLinkedScriptPath(scriptPath, tempDir);
      const linked = runHelp(linkedScript);
      assert.equal(
        linked.status,
        0,
        `Linked invocation of ${scriptPath} should exit 0, got ${linked.status}: ${linked.stderr}`
      );
      assert.match(linked.stdout, /Usage: node repo-hygiene-scan\.mjs/);
    } finally {
      rmSync(tempDir, { recursive: true, force: true });
    }

    // 3. Importing the module must NOT trigger CLI execution
    const importCheck = spawnSync(
      process.execPath,
      [
        "--input-type=module",
        "-e",
        `import * as mod from ${JSON.stringify(pathToFileURL(scriptPath).href)}; if (typeof mod.scanRepoData !== "function") process.exit(2);`,
      ],
      {
        encoding: "utf8",
        env: { ...process.env, GH_TOKEN: "", GITHUB_TOKEN: "" },
      }
    );
    assert.equal(
      importCheck.status,
      0,
      `Importing ${scriptPath} should not execute CLI (status=${importCheck.status}, stderr=${importCheck.stderr})`
    );
    assert.equal(importCheck.stdout, "");
    assert.equal(importCheck.stderr, "");
  }
});

// ---------------------------------------------------------------------------
// M1: Squash-remnant branch check, sub_issues / --top-level-only, [Visual Board] / visual-board
// ---------------------------------------------------------------------------

test("extractIssueNumberFromBranchName extracts dt-/uui-/dunting- and trailing issue numbers", () => {
  assert.equal(extractIssueNumberFromBranchName("feat/dt-1234-fix-layout"), 1234);
  assert.equal(extractIssueNumberFromBranchName("fix/uui-56"), 56);
  assert.equal(extractIssueNumberFromBranchName("chore/dunting-789-deps"), 789);
  assert.equal(extractIssueNumberFromBranchName("feat/DT-42-uppercase"), 42);
  assert.equal(extractIssueNumberFromBranchName("feat/my-slice-301"), 301);
  assert.equal(extractIssueNumberFromBranchName("fix/issue/99"), 99);
  assert.equal(extractIssueNumberFromBranchName("feat/no-number-here"), null);
  assert.equal(extractIssueNumberFromBranchName(""), null);
});

test("buildBatchIssuesQuery deduplicates, sorts, and builds GraphQL issue aliases", () => {
  assert.equal(buildBatchIssuesQuery([]), null);
  const q = buildBatchIssuesQuery([42, 10, 42, -1, 0]);
  assert.ok(q.includes("i_10: issue(number: 10) { number state stateReason url }"));
  assert.ok(q.includes("i_42: issue(number: 42) { number state stateReason url }"));
  assert.ok(q.indexOf("i_10") < q.indexOf("i_42"));
});

test("classifyBranch classifies stale no-PR branch with CLOSED/COMPLETED referencedIssue as P1_auto_clean squash remnant", () => {
  const ctx = {
    nowMs: FIXED_NOW_MS,
    defaultBranch: "main",
    config: mergeHygieneConfig(),
  };

  const completed = classifyBranch(
    {
      name: "feat/dt-1234-done",
      sha: "abc901",
      committedDate: hoursAgoIso(36),
      aheadBy: 3,
      behindBy: 10,
      associatedPr: null,
      referencedIssue: {
        number: 1234,
        state: "CLOSED",
        stateReason: "COMPLETED",
        url: "https://github.com/org/repo/issues/1234",
      },
    },
    ctx
  );
  assert.equal(completed.bucket, "P1_auto_clean");
  assert.equal(completed.reason, "branch_issue_completed_squash_remnant");
  assert.equal(completed.suggestedAction, "delete_remote_branch");

  // NOT_PLANNED or OPEN issue stays P2_stalled_wip
  const notPlanned = classifyBranch(
    {
      name: "feat/dt-1235-dropped",
      sha: "abc902",
      committedDate: hoursAgoIso(36),
      aheadBy: 2,
      associatedPr: null,
      referencedIssue: {
        number: 1235,
        state: "CLOSED",
        stateReason: "NOT_PLANNED",
      },
    },
    ctx
  );
  assert.equal(notPlanned.bucket, "P2_stalled_wip");
  assert.equal(notPlanned.reason, "stalled_orphan_branch_no_pr");

  const stillOpen = classifyBranch(
    {
      name: "feat/uui-88-wip",
      sha: "abc903",
      committedDate: hoursAgoIso(36),
      aheadBy: 2,
      associatedPr: null,
      referencedIssue: {
        number: 88,
        state: "OPEN",
        stateReason: null,
      },
    },
    ctx
  );
  assert.equal(stillOpen.bucket, "P2_stalled_wip");
});

test("classifyIssue ignores [Visual Board] title prefix and visual-board label (except ci:main-red)", () => {
  assert.deepEqual(DEFAULT_IGNORE_ISSUE_LABELS, ["visual-board"]);
  const ctx = { nowMs: FIXED_NOW_MS, config: mergeHygieneConfig() };

  const byTitle = classifyIssue(
    {
      number: 601,
      title: "[Visual Board] Theme Gallery",
      labels: ["spec"],
      assignees: ["alice"],
      updatedAt: hoursAgoIso(72),
    },
    ctx
  );
  assert.equal(byTitle.bucket, "ignored");
  assert.equal(byTitle.reason, "status_board");

  const byLabel = classifyIssue(
    {
      number: 602,
      title: "Component Showcase Gallery",
      labels: ["visual-board"],
      assignees: ["alice"],
      updatedAt: hoursAgoIso(72),
    },
    ctx
  );
  assert.equal(byLabel.bucket, "ignored");
  assert.equal(byLabel.reason, "status_board");

  // ci:main-red still takes P0 priority over visual-board
  const ciRed = classifyIssue(
    {
      number: 603,
      title: "[Visual Board] CI failure",
      labels: ["visual-board", CI_RED_LABEL],
      updatedAt: hoursAgoIso(0.1),
    },
    ctx
  );
  assert.equal(ciRed.bucket, "P0_ci_red");
});

test("parseCliArgs --top-level-only and scanRepoData filter sub-issues with parent while preserving top-level & P0", () => {
  const parsed = parseCliArgs(["--repo", "org/repo", "--top-level-only", "--json"]);
  assert.equal(parsed.topLevelOnly, true);

  const report = scanRepoData(
    {
      repo: "org/repo",
      defaultBranch: "main",
      issues: [
        {
          number: 10,
          title: "spec(core): parent spec",
          labels: ["spec"],
          updatedAt: hoursAgoIso(48),
          parent: null,
        },
        {
          number: 11,
          title: "feat(core): [1/2] child ticket",
          labels: ["ticket:feat"],
          updatedAt: hoursAgoIso(48),
          parent: { number: 10, state: "OPEN" },
        },
        {
          number: 12,
          title: "ci red child",
          labels: [CI_RED_LABEL],
          updatedAt: hoursAgoIso(1),
          parent: { number: 10, state: "OPEN" },
        },
      ],
      prs: [],
      branches: [],
    },
    { nowMs: FIXED_NOW_MS, topLevelOnly: true }
  );

  assert.equal(report.counts.P0_ci_red, 1);
  assert.equal(report.counts.P2_stalled_wip, 1);
  assert.equal(report.buckets.P2_stalled_wip[0].number, 10);
  assert.equal(report.counts.ignored, 1);
  assert.equal(report.buckets.ignored[0].number, 11);
  assert.equal(report.buckets.ignored[0].reason, "sub_issue_filtered");
});

test("repo-hygiene-scan.mjs enables GraphQL-Features: sub_issues and queries parent { number state }", () => {
  const src = readFileSync(TEMPLATE_SCRIPT, "utf8");
  assert.ok(src.includes('"GraphQL-Features": "sub_issues"'));
  assert.ok(src.includes("parent { number state }"));
});

test("classifyMilestone detects stale completed open milestones as P1_auto_clean and renders in report", () => {
  const cfg = mergeHygieneConfig();
  const ctx = { nowMs: FIXED_NOW_MS, config: cfg };

  const activeWithOpen = classifyMilestone(
    { number: 1, title: "M0: Arch", openIssues: 2, closedIssues: 4, updatedAt: hoursAgoIso(48) },
    ctx
  );
  assert.equal(activeWithOpen.bucket, "active");
  assert.equal(activeWithOpen.reason, "milestone_has_open_issues");

  const emptyNew = classifyMilestone(
    { number: 2, title: "M1: Wave 1", openIssues: 0, closedIssues: 0, updatedAt: hoursAgoIso(48) },
    ctx
  );
  assert.equal(emptyNew.bucket, "active");
  assert.equal(emptyNew.reason, "milestone_empty_new");

  const recentCompleted = classifyMilestone(
    { number: 3, title: "M0: Just finished", openIssues: 0, closedIssues: 5, updatedAt: hoursAgoIso(2) },
    ctx
  );
  assert.equal(recentCompleted.bucket, "active");
  assert.equal(recentCompleted.reason, "within_stale_window");

  const zombie = classifyMilestone(
    { number: 4, title: "M0: Forgotten", openIssues: 0, closedIssues: 9, updatedAt: hoursAgoIso(24) },
    ctx
  );
  assert.equal(zombie.bucket, "P1_auto_clean");
  assert.equal(zombie.reason, "milestone_all_issues_closed");
  assert.equal(zombie.suggestedAction, "close_milestone");

  const report = scanRepoData(
    {
      repo: "org/repo",
      defaultBranch: "main",
      issues: [],
      prs: [],
      branches: [],
      milestones: [
        { number: 4, title: "M0: Forgotten", openIssues: 0, closedIssues: 9, updatedAt: hoursAgoIso(24) },
      ],
    },
    { nowMs: FIXED_NOW_MS }
  );
  assert.equal(report.counts.P1_auto_clean, 1);
  const md = formatMarkdownReport(report);
  assert.ok(md.includes("Milestone #4: M0: Forgotten"));
  assert.ok(md.includes("close_milestone"));
});

