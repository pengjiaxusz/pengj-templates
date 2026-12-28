import test from "node:test";
import assert from "node:assert/strict";
import { execFileSync, spawnSync } from "node:child_process";
import { mkdtempSync, readFileSync, rmSync, symlinkSync, writeFileSync } from "node:fs";
import { tmpdir } from "node:os";
import { resolve, dirname, join } from "node:path";
import { fileURLToPath } from "node:url";

import {
  DEFAULT_PRIVATE_REPO_KEYWORDS,
  PROJECT_V2_CUSTOM_FIELDS,
  PROJECT_V2_STATUSES,
  PROJECT_V2_WORK_TYPES,
  assembleTicketBody,
  buildCreateTicketInput,
  computeFrontier,
  computeMilestoneProgress,
  extractMetadataFromBody,
  formatAcceptanceCriteria,
  hasClearAcceptanceCriteria,
  loadPrivateRepoKeywords,
  matchMilestoneRef,
  normalizeMilestone,
  normalizeProjectStatus,
  normalizeWorkType,
  parseArgs,
  parseNumberList,
  parseScopeLockTokens,
  preflightCreateIssue,
  resolveEffectiveMilestoneNumber,
  resolveLabelsFlag,
  resolveSpecIdFlag,
  resolveTicketLabels,
  scopesConflict,
  selectDisjointScopeFrontier,
  extractClosingIssueNumbersFromPr,
  formatUnknownCommandError,
  matchBranchesForIssueNumbers,
  validateCommandFlags,
  validateIssueRecord,
  validateSpecBundle,
  validateStateTransition,
} from "../../templates/agent/.agents/skills/setup-matt-pocock-skills/scripts/gh-issue-ops.mjs";

const __dirname = dirname(fileURLToPath(import.meta.url));
const REPO_ROOT = resolve(__dirname, "../..");
const TEMPLATE_SCRIPT = resolve(
  REPO_ROOT,
  "templates/agent/.agents/skills/setup-matt-pocock-skills/scripts/gh-issue-ops.mjs"
);

// Every shipped copy of the helper, so a partial fix cannot pass the suite.
const SCRIPT_COPIES = [
  TEMPLATE_SCRIPT,
  resolve(REPO_ROOT, ".agents/skills/setup-matt-pocock-skills/scripts/gh-issue-ops.mjs"),
];

// Build a path that reaches the script through a link, forcing the direct-entry
// guard to resolve the real file. Windows uses a directory junction (no elevated
// privileges required), other platforms use a file symbolic link.
function createLinkedScriptPath(scriptPath, tempDir) {
  if (process.platform === "win32") {
    const linkDir = join(tempDir, "junction-link");
    symlinkSync(dirname(scriptPath), linkDir, "junction");
    return join(linkDir, "gh-issue-ops.mjs");
  }
  const linkPath = join(tempDir, "symlink-link.mjs");
  symlinkSync(scriptPath, linkPath);
  return linkPath;
}

// Run the helper and report what it produced without throwing on a non-zero exit.
function runHelp(scriptPath) {
  const result = spawnSync(process.execPath, [scriptPath, "--help"], { encoding: "utf8" });
  return {
    status: result.status,
    stdout: result.stdout || "",
    stderr: result.stderr || "",
  };
}

function makeEnglishSpecBody(overrides = {}) {
  const sections = {
    problem: "Current workflow lacks strict issue body validation.",
    solution: "Add structured section checks and preflight validation.",
    stories: "1. As a maintainer, I want invalid specs rejected before creation.",
    impl: "- Validate required headings and checklist items.",
    testing: "- Run native Node unit tests via workspace CI.",
    oos: "- Do not alter unrelated CLI commands.",
    notes: "- Compatible with existing workflow conventions.",
    ...overrides,
  };
  return [
    "## Problem Statement",
    sections.problem,
    "",
    "## Solution",
    sections.solution,
    "",
    "## User Stories",
    sections.stories,
    "",
    "## Implementation Decisions",
    sections.impl,
    "",
    "## Testing Decisions",
    sections.testing,
    "",
    "## Out of Scope",
    sections.oos,
    "",
    "## Further Notes",
    sections.notes,
  ].join("\n");
}

function makeChineseSpecBody() {
  return [
    "## 问题陈述",
    "当前流程缺少正文结构校验。",
    "",
    "## 解决方案",
    "补齐正文门禁与写前预检。",
    "",
    "## 用户故事",
    "1. 作为维护者，我希望在创建前拦截不合规规格。",
    "",
    "## 实现决策",
    "- 校验 7 节二级标题。",
    "",
    "## 测试决策",
    "- 使用原生测试套件回归验证。",
    "",
    "## 范围之外",
    "- 不改动无关命令。",
    "",
    "## 补充说明",
    "- 保持脚本纯英文源码。",
  ].join("\n");
}

function makeMixedSpecBody() {
  return [
    "## 问题陈述（Problem Statement）",
    "当前流程缺少正文结构校验。",
    "",
    "## 解决方案（Solution）",
    "补齐正文门禁与写前预检。",
    "",
    "## 用户故事（User Stories）",
    "1. 作为维护者，我希望在创建前拦截不合规规格。",
    "",
    "## 实现决策（Implementation Decisions）",
    "- 校验 7 节二级标题。",
    "",
    "## 测试决策（Testing Decisions）",
    "- 使用原生测试套件回归验证。",
    "",
    "## 范围之外（Out of Scope）",
    "- 不改动无关命令。",
    "",
    "## 补充说明（Further Notes）",
    "- 保持脚本纯英文源码。",
  ].join("\n");
}

function makeTicketBody({ includeParent = true, criteria = "- [ ] First verifiable criterion" } = {}) {
  const parts = [];
  if (includeParent) {
    parts.push("## Parent", "", "#314", "");
  }
  parts.push(
    "## What to build",
    "",
    "Implement deterministic validation gates for issues.",
    "",
    "## Acceptance criteria",
    "",
    criteria
  );
  return parts.join("\n");
}

test("gh-issue-ops.mjs source contains zero literal Han characters", () => {
  const src = readFileSync(TEMPLATE_SCRIPT, "utf8");
  assert.equal(/\p{Script=Han}/u.test(src), false, "Script source must not contain literal Han characters");
});

test("Spec body validation accepts English, Chinese, and mixed bilingual 7-section headings", () => {
  for (const [label, body] of [
    ["English", makeEnglishSpecBody()],
    ["Chinese", makeChineseSpecBody()],
    ["Mixed", makeMixedSpecBody()],
  ]) {
    const res = validateIssueRecord({
      title: "spec(agent): add issue body gate",
      body,
      labels: ["spec"],
      status: "Todo",
    });
    assert.equal(res.ok, true, `${label} spec should pass, got: ${res.violations.join("; ")}`);
  }
});

test("Spec body validation rejects missing required sections and unnumbered user stories", () => {
  const missingSectionBody = makeEnglishSpecBody().replace("## Out of Scope", "## Extra");
  const missingRes = validateIssueRecord({
    title: "spec(agent): missing section",
    body: missingSectionBody,
    labels: ["spec"],
    status: "Todo",
  });
  assert.equal(missingRes.ok, false);
  assert.ok(
    missingRes.violations.some((v) => v.includes("Out of Scope")),
    `Expected missing Out of Scope violation, got: ${missingRes.violations.join("; ")}`
  );

  const unnumberedStoriesBody = makeEnglishSpecBody({
    stories: "- As a user, I want unnumbered bullets to fail.",
  });
  const storyRes = validateIssueRecord({
    title: "spec(agent): unnumbered stories",
    body: unnumberedStoriesBody,
    labels: ["spec"],
    status: "Todo",
  });
  assert.equal(storyRes.ok, false);
  assert.ok(
    storyRes.violations.some((v) => v.includes("User Stories")),
    `Expected User Stories violation, got: ${storyRes.violations.join("; ")}`
  );
});

test("Spec --draft option exempts 7-section and numbered user story checks", () => {
  const res = validateIssueRecord(
    {
      title: "spec(agent): early QA draft",
      body: "Collecting open questions before finalizing the spec.",
      labels: ["spec"],
      status: "Backlog",
    },
    { draft: true }
  );
  assert.equal(res.ok, true, `Draft spec should pass, got: ${res.violations.join("; ")}`);
});

test("Standalone ticket requires What to build and Acceptance criteria with checklist, without requiring Parent or [i/N]", () => {
  const okUnchecked = validateIssueRecord({
    title: "feat(agent): standalone feature ticket",
    body: makeTicketBody({ includeParent: false, criteria: "- [ ] Works as expected" }),
    labels: ["ticket:feat"],
    status: "Todo",
  });
  assert.equal(okUnchecked.ok, true, `Standalone ticket should pass: ${okUnchecked.violations.join("; ")}`);

  const okChecked = validateIssueRecord({
    title: "fix(agent): completed standalone ticket",
    body: makeTicketBody({ includeParent: false, criteria: "- [x] Already verified" }),
    labels: ["ticket:fix"],
    status: "Done",
    assignees: ["alice"],
  });
  assert.equal(okChecked.ok, true, `Checked criterion should pass: ${okChecked.violations.join("; ")}`);

  const missingChecklist = validateIssueRecord({
    title: "feat(agent): missing checklist",
    body: makeTicketBody({ includeParent: false, criteria: "- plain bullet without checkbox" }),
    labels: ["ticket:feat"],
    status: "Todo",
  });
  assert.equal(missingChecklist.ok, false);
  assert.ok(
    missingChecklist.violations.some((v) => v.includes("Acceptance criteria")),
    `Expected checklist violation, got: ${missingChecklist.violations.join("; ")}`
  );

  const missingBuild = validateIssueRecord({
    title: "feat(agent): missing what to build",
    body: "## Acceptance criteria\n\n- [ ] Something",
    labels: ["ticket:feat"],
    status: "Todo",
  });
  assert.equal(missingBuild.ok, false);
  assert.ok(
    missingBuild.violations.some((v) => v.includes("What to build")),
    `Expected What to build violation, got: ${missingBuild.violations.join("; ")}`
  );
});

test("Sub-ticket requires [i/N], denominator match, and ## Parent section", () => {
  const missingParentAndIndex = validateIssueRecord(
    {
      title: "feat(agent): missing sub-ticket index",
      body: makeTicketBody({ includeParent: false }),
      labels: ["ticket:feat"],
      status: "Todo",
    },
    { requireSubTicketIndex: true, expectedSubTicketTotal: 2 }
  );
  assert.equal(missingParentAndIndex.ok, false);
  assert.ok(missingParentAndIndex.violations.some((v) => v.includes("[i/N]")));
  assert.ok(missingParentAndIndex.violations.some((v) => v.includes("Parent")));

  const wrongDenominator = validateIssueRecord(
    {
      title: "feat(agent): [1/3] mismatched denominator",
      body: makeTicketBody({ includeParent: true }),
      labels: ["ticket:feat"],
      status: "Todo",
    },
    { requireSubTicketIndex: true, expectedSubTicketTotal: 2 }
  );
  assert.equal(wrongDenominator.ok, false);
  assert.ok(
    wrongDenominator.violations.some((v) => v.includes("denominator") || v.includes("expected 2")),
    `Expected denominator mismatch violation, got: ${wrongDenominator.violations.join("; ")}`
  );

  const validSub = validateIssueRecord(
    {
      title: "feat(agent): [1/2] valid sub-ticket",
      body: makeTicketBody({ includeParent: true }),
      labels: ["ticket:feat"],
      status: "Todo",
    },
    { requireSubTicketIndex: true, expectedSubTicketTotal: 2 }
  );
  assert.equal(validSub.ok, true, `Valid sub-ticket should pass: ${validSub.violations.join("; ")}`);
});

test("validateSpecBundle rejects empty sub-issues when spec status is not Backlog", () => {
  const baseSpec = {
    number: 314,
    title: "spec(agent): active spec without sub-issues",
    body: makeEnglishSpecBody(),
    labels: ["spec"],
    assignees: ["alice"],
  };

  const backlogRes = validateSpecBundle({ ...baseSpec, status: "Backlog" }, []);
  assert.equal(backlogRes.ok, true, `Backlog spec with 0 sub-issues should pass: ${backlogRes.spec.violations.join("; ")}`);

  const todoRes = validateSpecBundle({ ...baseSpec, status: "Todo" }, []);
  assert.equal(todoRes.ok, false);
  assert.ok(
    todoRes.spec.violations.some((v) => v.includes("sub-issue")),
    `Expected empty sub-issues violation for Todo spec, got: ${todoRes.spec.violations.join("; ")}`
  );

  const inProgressRes = validateSpecBundle({ ...baseSpec, status: "In progress" }, []);
  assert.equal(inProgressRes.ok, false);
  assert.ok(inProgressRes.spec.violations.some((v) => v.includes("sub-issue")));
});

test("Narrow source-path rule rejects concrete source file paths and allows safe expressions and excluded sections", () => {
  const withConcretePath = validateIssueRecord({
    title: "feat(agent): concrete path violation",
    body: makeTicketBody({
      includeParent: false,
      criteria: "- [ ] Update crates/core/src/i18n_audit.rs to add checks",
    }),
    labels: ["ticket:feat"],
    status: "Todo",
  });
  assert.equal(withConcretePath.ok, false);
  assert.ok(
    withConcretePath.violations.some((v) => v.includes("crates/core/src/i18n_audit.rs")),
    `Expected concrete path violation, got: ${withConcretePath.violations.join("; ")}`
  );

  const withConfigPath = validateIssueRecord({
    title: "spec(agent): config path violation",
    body: makeEnglishSpecBody({
      impl: "- Edit .github/workflows/ci.yml directly.",
    }),
    labels: ["spec"],
    status: "Todo",
  });
  assert.equal(withConfigPath.ok, false);
  assert.ok(withConfigPath.violations.some((v) => v.includes(".github/workflows/ci.yml")));

  const allowedBody = [
    makeEnglishSpecBody({
      problem: "Support CI/CD pipelines, en/zh parity, and [1/3] tracking without false positives.",
      solution:
        "See https://github.com/org/repo/blob/main/crates/core/src/lib.rs and run node .agents/skills/setup-matt-pocock-skills/scripts/gh-issue-ops.mjs verify-spec --spec 314.",
      impl: [
        "- Prototype snippet:",
        "```js",
        "// crates/core/src/engine.rs and tools/tests/demo.test.mjs inside code fence are allowed",
        "```",
      ].join("\n"),
      notes: "- Historical reference: crates/core/src/i18n_audit.rs and templates/agent/layer.toml.",
    }),
    "",
    "## Original Idea",
    "Initial draft mentioned src/main.rs and docs/guide.md.",
  ].join("\n");

  const allowedRes = validateIssueRecord({
    title: "spec(agent): safe slash expressions and exclusions",
    body: allowedBody,
    labels: ["spec"],
    status: "Todo",
  });
  assert.equal(allowedRes.ok, true, `Safe expressions should pass, got: ${allowedRes.violations.join("; ")}`);

  const allowedZhExclusions = [
    makeMixedSpecBody(),
    "- 补充说明里的 crates/core/src/i18n_audit.rs 允许出现。",
    "",
    "## 原始想法（Original Idea）",
    "最初草稿提到 src/lib.rs 与 config/app.toml。",
  ].join("\n");

  const allowedZhRes = validateIssueRecord({
    title: "spec(agent): chinese excluded sections",
    body: allowedZhExclusions,
    labels: ["spec"],
    status: "Todo",
  });
  assert.equal(allowedZhRes.ok, true, `Chinese excluded sections should pass: ${allowedZhRes.violations.join("; ")}`);
});

test("create-issue fails fast locally without network when preflight validation fails", () => {
  let failed = false;
  let stdout = "";
  try {
    execFileSync(
      process.execPath,
      [
        TEMPLATE_SCRIPT,
        "create-issue",
        "--title",
        "spec(agent): incomplete spec",
        "--body",
        "Only one paragraph without required sections.",
        "--labels",
        "spec",
      ],
      {
        encoding: "utf8",
        env: {
          ...process.env,
          GH_ISSUE_OPS_TRANSPORT: "fetch",
          GH_TOKEN: "",
          GITHUB_TOKEN: "",
        },
        stdio: ["ignore", "pipe", "pipe"],
      }
    );
  } catch (err) {
    failed = true;
    stdout = String(err.stdout || "");
    assert.notEqual(err.status, 0);
  }
  assert.equal(failed, true, "create-issue should exit non-zero on preflight failure");
  const parsed = JSON.parse(stdout);
  assert.equal(parsed.ok, false);
  assert.ok(Array.isArray(parsed.violations) && parsed.violations.length > 0);
  assert.ok(
    !parsed.violations.some((v) => v.includes("Native Issue Status")),
    `Status check should be skipped when --status is omitted, got: ${parsed.violations.join("; ")}`
  );
});

test("create-issue preflight enforces --sub-ticket and --status rules when provided", () => {
  let failed = false;
  let stdout = "";
  try {
    execFileSync(
      process.execPath,
      [
        TEMPLATE_SCRIPT,
        "create-issue",
        "--title",
        "feat(agent): missing index for sub-ticket",
        "--body",
        makeTicketBody({ includeParent: false }),
        "--labels",
        "ticket:feat",
        "--sub-ticket",
        "--status",
        "In progress",
      ],
      {
        encoding: "utf8",
        env: {
          ...process.env,
          GH_ISSUE_OPS_TRANSPORT: "fetch",
          GH_TOKEN: "",
          GITHUB_TOKEN: "",
        },
        stdio: ["ignore", "pipe", "pipe"],
      }
    );
  } catch (err) {
    failed = true;
    stdout = String(err.stdout || "");
    assert.notEqual(err.status, 0);
  }
  assert.equal(failed, true);
  const parsed = JSON.parse(stdout);
  assert.equal(parsed.ok, false);
  assert.ok(parsed.violations.some((v) => v.includes("[i/N]")));
  assert.ok(parsed.violations.some((v) => v.includes("Parent")));
  assert.ok(parsed.violations.some((v) => v.includes("assignee")));
});

test("validateSpecBundle enforces sub-ticket denominator match against linked sub-issue count", () => {
  const spec = {
    number: 314,
    title: "spec(agent): linked sub-tickets check",
    body: makeEnglishSpecBody(),
    labels: ["spec"],
    status: "In progress",
    assignees: ["alice"],
  };
  const goodSubs = [
    {
      number: 315,
      title: "feat(agent): [1/2] first ticket",
      body: makeTicketBody({ includeParent: true }),
      labels: ["ticket:feat"],
      status: "In progress",
      assignees: ["alice"],
    },
    {
      number: 316,
      title: "docs(agent): [2/2] second ticket",
      body: makeTicketBody({ includeParent: true }),
      labels: ["ticket:docs"],
      status: "Todo",
      assignees: [],
    },
  ];
  const goodRes = validateSpecBundle(spec, goodSubs);
  assert.equal(goodRes.ok, true, `Valid bundle should pass: ${JSON.stringify(goodRes)}`);

  const badSubs = [
    goodSubs[0],
    {
      ...goodSubs[1],
      title: "docs(agent): [2/3] wrong total",
    },
  ];
  const badRes = validateSpecBundle(spec, badSubs);
  assert.equal(badRes.ok, false);
  assert.equal(badRes.tickets[1].ok, false);
  assert.ok(badRes.tickets[1].violations.some((v) => v.includes("expected 2")));
});

test("create-issue --draft allows draft spec preflight without 7 sections", () => {
  const res = validateIssueRecord(
    {
      title: "spec(agent): incremental QA draft",
      body: "Draft notes only.",
      labels: ["spec"],
      status: "",
    },
    { requireStatus: false, draft: true }
  );
  assert.equal(res.ok, true, `Draft create-issue preflight should pass: ${res.violations.join("; ")}`);
});

test("gh-issue-ops.mjs prints usage when reached through a junction or symlink path", () => {
  for (const scriptPath of SCRIPT_COPIES) {
    const tempDir = mkdtempSync(join(tmpdir(), "gh-issue-ops-link-"));
    try {
      const linkedScript = createLinkedScriptPath(scriptPath, tempDir);
      const result = runHelp(linkedScript);
      assert.equal(
        result.status,
        0,
        `Linked invocation of ${scriptPath} should exit 0, got ${result.status}: ${result.stderr}`
      );
      assert.ok(
        result.stdout.trim().length > 0,
        `Linked invocation of ${scriptPath} produced no output; the entry guard skipped the run`
      );
      assert.match(result.stdout, /Usage: node gh-issue-ops\.mjs/);
    } finally {
      rmSync(tempDir, { recursive: true, force: true });
    }
  }
});

test("gh-issue-ops.mjs prints usage when reached through a normal absolute path", () => {
  for (const scriptPath of SCRIPT_COPIES) {
    const result = runHelp(scriptPath);
    assert.equal(
      result.status,
      0,
      `Absolute-path invocation of ${scriptPath} should exit 0, got ${result.status}: ${result.stderr}`
    );
    assert.ok(
      result.stdout.trim().length > 0,
      `Absolute-path invocation of ${scriptPath} produced no output`
    );
    assert.match(result.stdout, /Usage: node gh-issue-ops\.mjs/);
  }
});

test("Public repo privacy guard defaults to empty keyword list and loads from env or config file", () => {
  assert.deepEqual(DEFAULT_PRIVATE_REPO_KEYWORDS, []);

  const tempDir = mkdtempSync(join(tmpdir(), "gh-issue-ops-privacy-"));
  const prevEnv = process.env.PENGJ_PRIVATE_REPO_KEYWORDS;
  try {
    delete process.env.PENGJ_PRIVATE_REPO_KEYWORDS;
    const missingFile = join(tempDir, "non-existent-keywords");
    assert.deepEqual(loadPrivateRepoKeywords({ keywordsFilePath: missingFile }), []);

    // Empty keyword list never blocks by default.
    const defaultPass = preflightCreateIssue({
      title: "feat(ci): adapt cache layout for SecretCorp",
      body: makeTicketBody({ includeParent: false, criteria: "- [ ] Sync with internal-app workflow" }),
      labels: ["ticket:feat"],
      repo: "unbound-ui/unbound-ui",
      keywordsFilePath: missingFile,
    });
    assert.equal(defaultPass.ok, true, `Empty keyword config should pass: ${defaultPass.violations.join("; ")}`);

    // Config file with comments and blank lines.
    const kwFile = join(tempDir, "pengj-private-keywords");
    writeFileSync(kwFile, "# Private org/app patterns\n\nSecretCorp\n\\binternal-app\\b\n", "utf8");
    assert.deepEqual(loadPrivateRepoKeywords({ keywordsFilePath: kwFile }), ["SecretCorp", "\\binternal-app\\b"]);

    const blockedFromFile = preflightCreateIssue({
      title: "feat(ci): adapt cache layout for internal-app",
      body: makeTicketBody({ includeParent: false, criteria: "- [ ] Sync with SecretCorp workflow" }),
      labels: ["ticket:feat"],
      repo: "unbound-ui/unbound-ui",
      keywordsFilePath: kwFile,
    });
    assert.equal(blockedFromFile.ok, false, "Public repo issue matching config file keywords must be blocked");
    assert.ok(
      blockedFromFile.violations.some(
        (v) => v.includes("Public repository privacy guard") && v.includes("internal-app") && v.includes("SecretCorp")
      ),
      `Expected privacy guard violation, got: ${blockedFromFile.violations.join("; ")}`
    );

    // Env var takes precedence over config file and supports comma or pipe separators.
    process.env.PENGJ_PRIVATE_REPO_KEYWORDS = "AcmeSecret,\\bstealth-proj\\b|TopSecretOrg";
    assert.deepEqual(loadPrivateRepoKeywords({ keywordsFilePath: kwFile }), [
      "AcmeSecret",
      "\\bstealth-proj\\b",
      "TopSecretOrg",
    ]);

    const blockedFromEnv = preflightCreateIssue({
      title: "fix(render): align shader with stealth-proj",
      body: makeTicketBody({ includeParent: false }),
      labels: ["ticket:fix"],
      isPublicRepo: true,
      keywordsFilePath: kwFile,
    });
    assert.equal(blockedFromEnv.ok, false, "isPublicRepo=true must block env-configured private keyword");
    assert.ok(blockedFromEnv.violations.some((v) => v.includes("stealth-proj")));

    // Explicit --allow-private-ref overrides block.
    const allowedWithOverride = preflightCreateIssue({
      title: "fix(render): align shader with stealth-proj",
      body: makeTicketBody({ includeParent: false }),
      labels: ["ticket:fix"],
      repo: "unbound-ui/unbound-ui",
      allowPrivateRef: true,
      keywordsFilePath: kwFile,
    });
    assert.equal(
      allowedWithOverride.ok,
      true,
      `--allow-private-ref should allow explicit override, got: ${allowedWithOverride.violations.join("; ")}`
    );

    // Private repo is allowed.
    const allowedPrivateRepo = preflightCreateIssue({
      title: "feat(ci): adapt cache layout for stealth-proj",
      body: makeTicketBody({ includeParent: false, criteria: "- [ ] Sync with AcmeSecret workflow" }),
      labels: ["ticket:feat"],
      repo: "AcmePrivateOrg/internal-app",
      isPublicRepo: false,
      keywordsFilePath: kwFile,
    });
    assert.equal(
      allowedPrivateRepo.ok,
      true,
      `Private repo should pass, got: ${allowedPrivateRepo.violations.join("; ")}`
    );

    // Clean public repo issue is allowed.
    const allowedCleanPublic = preflightCreateIssue({
      title: "feat(ci): add rolling cache warmer workflow",
      body: makeTicketBody({ includeParent: false, criteria: "- [ ] Verify zstd archive upload" }),
      labels: ["ticket:feat"],
      repo: "pengjiaxusz/pengj-templates",
      keywordsFilePath: kwFile,
    });
    assert.equal(
      allowedCleanPublic.ok,
      true,
      `Clean public repo issue should pass, got: ${allowedCleanPublic.violations.join("; ")}`
    );
  } finally {
    if (prevEnv === undefined) {
      delete process.env.PENGJ_PRIVATE_REPO_KEYWORDS;
    } else {
      process.env.PENGJ_PRIVATE_REPO_KEYWORDS = prevEnv;
    }
    rmSync(tempDir, { recursive: true, force: true });
  }
});

test("CLI create-issue blocks private references in public repo offline when PENGJ_PRIVATE_REPO_KEYWORDS is set", () => {
  let blocked = false;
  let stdout = "";
  try {
    execFileSync(
      process.execPath,
      [
        TEMPLATE_SCRIPT,
        "create-issue",
        "--repo",
        "unbound-ui/unbound-3d",
        "--title",
        "feat(render): mention internal-app pipeline",
        "--body",
        makeTicketBody({ includeParent: false }),
        "--labels",
        "ticket:feat",
      ],
      {
        encoding: "utf8",
        env: {
          ...process.env,
          PENGJ_PRIVATE_REPO_KEYWORDS: "SecretCorp|internal-app",
          GH_ISSUE_OPS_TRANSPORT: "fetch",
          GH_TOKEN: "",
          GITHUB_TOKEN: "",
        },
        stdio: ["ignore", "pipe", "pipe"],
      }
    );
  } catch (err) {
    blocked = true;
    stdout = String(err.stdout || "");
    assert.notEqual(err.status, 0);
  }
  assert.equal(blocked, true, "CLI create-issue should exit non-zero on public repo private keyword");
  const parsed = JSON.parse(stdout);
  assert.equal(parsed.ok, false);
  assert.equal(parsed.preflight, true);
  assert.ok(parsed.violations.some((v) => v.includes("Public repository privacy guard")));
});

test("resolveTicketLabels preserves explicit ticket/bug labels and infers missing ones from title", () => {
  assert.deepEqual(resolveTicketLabels("feat(cli): add create-ticket"), ["ticket:feat"]);
  assert.deepEqual(resolveTicketLabels("fix(gate): handle empty diff", "needs-triage"), [
    "ticket:fix",
    "needs-triage",
  ]);
  assert.deepEqual(resolveTicketLabels("bug(ui): crash on resize"), ["bug"]);
  assert.deepEqual(resolveTicketLabels("docs(readme): refresh guide", "ticket:docs,needs-info"), [
    "ticket:docs",
    "needs-info",
  ]);
  assert.deepEqual(resolveTicketLabels("fix(cli): bug report", "bug"), ["bug"]);
});

test("assembleTicketBody builds compliant sections with optional parent and auto-formatted criteria", () => {
  const standalone = assembleTicketBody({
    what: "Add create-ticket subcommand with local preflight.",
    criteria: "Parses flags cleanly\nPasses preflight checks",
  });
  assert.match(standalone, /^## What to build\n\nAdd create-ticket subcommand/);
  assert.match(standalone, /## Acceptance criteria\n\n- \[ \] Parses flags cleanly\n- \[ \] Passes preflight checks$/);
  assert.ok(!standalone.includes("## Parent"));

  const withParent = assembleTicketBody({
    parent: "#314",
    what: "Wire child ticket helper.",
    criteria: "- [x] Already checked item",
  });
  assert.match(withParent, /^## Parent\n\n#314\n\n## What to build/);
  assert.match(withParent, /- \[x\] Already checked item$/);

  const fromBody = assembleTicketBody({
    body: "Use plain body text as What to build.",
    criteria: "- Single dashed item",
  });
  assert.match(fromBody, /^## What to build\n\nUse plain body text/);
  assert.match(fromBody, /- \[ \] Single dashed item$/);

  assert.equal(formatAcceptanceCriteria("- [ ] Keep checkbox"), "- [ ] Keep checkbox");
  assert.throws(() => assembleTicketBody({ parent: "not-a-number", what: "x", criteria: "y" }), /Invalid --parent/);
});

test("buildCreateTicketInput parses CLI args, defaults assignee/status, and passes preflight", () => {
  const { cmd, flags } = parseArgs([
    "node",
    "gh-issue-ops.mjs",
    "create-ticket",
    "--title",
    "feat(agent): add create-ticket helper",
    "--what",
    "Provide a single-command ticket creation helper.",
    "--criteria",
    "Validates ticket body locally",
    "--parent",
    "390",
  ]);
  assert.equal(cmd, "create-ticket");
  const input = buildCreateTicketInput(flags);
  assert.equal(input.assignee, "@me");
  assert.equal(input.status, "In progress");
  assert.deepEqual(input.labels, ["ticket:feat"]);
  assert.ok(input.body.includes("## Parent\n\n#390"));
  assert.ok(input.body.includes("## What to build"));
  assert.ok(input.body.includes("## Acceptance criteria\n\n- [ ] Validates ticket body locally"));

  const preflight = preflightCreateIssue({
    title: input.title,
    body: input.body,
    labels: input.labels,
    assignee: input.assignee,
    status: input.status,
    subTicket: false,
    repo: "pengjiaxusz/pengj-templates",
    keywordsFilePath: join(tmpdir(), "non-existent-kw-file"),
  });
  assert.equal(preflight.ok, true, `Assembled ticket should pass preflight: ${preflight.violations.join("; ")}`);
});

test("CLI create-ticket fails fast locally without network on invalid title or concrete source path", () => {
  let failed = false;
  let stdout = "";
  try {
    execFileSync(
      process.execPath,
      [
        TEMPLATE_SCRIPT,
        "create-ticket",
        "--title",
        "feat(agent): update script",
        "--what",
        "Modify crates/core/src/engine.rs directly.",
        "--criteria",
        "Tests pass",
      ],
      {
        encoding: "utf8",
        env: {
          ...process.env,
          GH_ISSUE_OPS_TRANSPORT: "fetch",
          GH_TOKEN: "",
          GITHUB_TOKEN: "",
        },
        stdio: ["ignore", "pipe", "pipe"],
      }
    );
  } catch (err) {
    failed = true;
    stdout = String(err.stdout || "");
    assert.notEqual(err.status, 0);
  }
  assert.equal(failed, true, "CLI create-ticket should exit non-zero on concrete source path violation");
  const parsed = JSON.parse(stdout);
  assert.equal(parsed.ok, false);
  assert.equal(parsed.preflight, true);
  assert.ok(parsed.violations.some((v) => v.includes("crates/core/src/engine.rs")));
});

test("resolveLabelsFlag and buildCreateTicketInput accept --label as an alias for --labels", () => {
  assert.equal(resolveLabelsFlag({ label: "ticket:fix,needs-triage" }), "ticket:fix,needs-triage");
  assert.equal(resolveLabelsFlag({ labels: "ticket:feat", label: "bug" }), "ticket:feat");

  const { flags } = parseArgs([
    "node",
    "gh-issue-ops.mjs",
    "create-ticket",
    "--title",
    "fix(cli): accept singular label flag",
    "--what",
    "Support --label alias alongside --labels.",
    "--criteria",
    "Singular --label is parsed identically",
    "--label",
    "bug,needs-triage",
  ]);
  validateCommandFlags("create-ticket", flags);
  const input = buildCreateTicketInput(flags);
  assert.deepEqual(input.labels, ["bug", "needs-triage"]);
});

test("validateCommandFlags and CLI fail fast on unknown flags with nearest-flag hint", () => {
  assert.doesNotThrow(() =>
    validateCommandFlags("create-ticket", {
      title: "feat(a): ok",
      what: "x",
      criteria: "y",
      label: "ticket:feat",
    })
  );

  assert.throws(
    () => validateCommandFlags("create-ticket", { titel: "feat(a): typo", stauts: "Todo" }),
    (err) =>
      err.message.includes("--titel") &&
      err.message.includes('did you mean "--title"') &&
      err.message.includes("--stauts") &&
      err.message.includes('did you mean "--status"')
  );

  let failed = false;
  let stderr = "";
  try {
    execFileSync(
      process.execPath,
      [TEMPLATE_SCRIPT, "create-ticket", "--titel", "feat(a): typo", "--what", "x", "--criteria", "y"],
      {
        encoding: "utf8",
        env: {
          ...process.env,
          GH_ISSUE_OPS_TRANSPORT: "fetch",
          GH_TOKEN: "",
          GITHUB_TOKEN: "",
        },
        stdio: ["ignore", "pipe", "pipe"],
      }
    );
  } catch (err) {
    failed = true;
    stderr = String(err.stderr || "");
    assert.notEqual(err.status, 0);
  }
  assert.equal(failed, true, "CLI should fail fast on unknown flag");
  assert.match(stderr, /Unknown flag\(s\) for command "create-ticket"/);
  assert.match(stderr, /did you mean "--title"/);
});

// ---------------------------------------------------------------------------
// M2: cleanup-merged-branches helper & flag validation tests
// ---------------------------------------------------------------------------

test("extractClosingIssueNumbersFromPr merges PR body closing keywords and GraphQL closingIssuesReferences", () => {
  const body = [
    "Summary of changes.",
    "Closes #101, #102",
    "Fixes org/repo#205",
    "Resolves #102",
    "Related mention #999 without closing keyword.",
  ].join("\n");
  const nums = extractClosingIssueNumbersFromPr(body, [{ number: 300 }, { number: 101 }]);
  assert.deepEqual(nums, [101, 102, 205, 300]);
});

test("matchBranchesForIssueNumbers matches sub-ticket branches safely and skips default/protected branches", () => {
  const branches = [
    "main",
    "dev",
    "feat/dt-101-login",
    "fix/uui-102",
    "chore/issue-205-cleanup",
    "feat/slice-300",
    "feat/unrelated-999",
    "prototype/dt-101-bench",
    "research/uui-102-notes",
    "archive/300",
  ];
  const matched = matchBranchesForIssueNumbers(branches, [101, 102, 205, 300], "main");
  assert.deepEqual(matched, [
    "chore/issue-205-cleanup",
    "feat/dt-101-login",
    "feat/slice-300",
    "fix/uui-102",
  ]);

  // Custom default branch is never matched even if named numerically
  assert.deepEqual(matchBranchesForIssueNumbers(["101", "feat/101"], [101], "101"), ["feat/101"]);
  assert.deepEqual(matchBranchesForIssueNumbers(branches, [], "main"), []);
});

test("cleanup-merged-branches validates allowed flags and rejects unknown flags", () => {
  assert.doesNotThrow(() =>
    validateCommandFlags("cleanup-merged-branches", {
      pr: "395",
      repo: "pengjiaxusz/pengj-templates",
      "dry-run": true,
    })
  );
  assert.throws(
    () =>
      validateCommandFlags("cleanup-merged-branches", {
        pr: "395",
        dryrun: true,
      }),
    /Unknown flag.*--dryrun.*--dry-run/
  );
});

// ---------------------------------------------------------------------------
// Retro Q Item 3: --repo/global flags anywhere & unknown subcommand typo hints
// ---------------------------------------------------------------------------

test("parseArgs accepts --repo and global flags before or after the subcommand", () => {
  const before = parseArgs([
    "node",
    "gh-issue-ops.mjs",
    "--repo",
    "pengjiaxusz/pengj-templates",
    "--dry-run",
    "cleanup-merged-branches",
    "--pr",
    "396",
  ]);
  assert.equal(before.cmd, "cleanup-merged-branches");
  assert.equal(before.flags.repo, "pengjiaxusz/pengj-templates");
  assert.equal(before.flags["dry-run"], true);
  assert.equal(before.flags.pr, "396");

  const after = parseArgs([
    "node",
    "gh-issue-ops.mjs",
    "next-adr",
    "--json",
    "--repo=pengjiaxusz/pengj-templates",
  ]);
  assert.equal(after.cmd, "next-adr");
  assert.equal(after.flags.json, true);
  assert.equal(after.flags.repo, "pengjiaxusz/pengj-templates");

  const jsonBefore = parseArgs([
    "node",
    "gh-issue-ops.mjs",
    "--json",
    "next-adr",
    "--dir",
    "docs/adr",
  ]);
  assert.equal(jsonBefore.cmd, "next-adr");
  assert.equal(jsonBefore.flags.json, true);
  assert.equal(jsonBefore.flags.dir, "docs/adr");
});

test("formatUnknownCommandError and CLI emit exact correction hints for common subcommand typos", () => {
  assert.match(formatUnknownCommandError("add-sub-issue"), /did you mean "link-sub-issue"/);
  assert.match(formatUnknownCommandError("add-blocker"), /did you mean "link-blocked-by"/);
  assert.match(formatUnknownCommandError("remove-sub-issue"), /did you mean "unlink-sub-issue"/);
  assert.match(formatUnknownCommandError("remove-blocker"), /did you mean "unlink-blocked-by"/);
  assert.match(formatUnknownCommandError("create"), /did you mean "create-issue"/);
  assert.match(formatUnknownCommandError("link-sub-isue"), /did you mean "link-sub-issue"/);

  const res = spawnSync(
    process.execPath,
    [TEMPLATE_SCRIPT, "--repo", "pengjiaxusz/pengj-templates", "add-sub-issue", "--parent", "1", "--child", "2"],
    { encoding: "utf8" }
  );
  assert.notEqual(res.status, 0);
  assert.match(res.stderr, /Unknown command: "add-sub-issue" \(did you mean "link-sub-issue"\?\)/);
});

// ---------------------------------------------------------------------------
// Retro R Item 6a: verify-spec --issue alias for --spec
// ---------------------------------------------------------------------------

test("verify-spec accepts --issue as a compatible alias for --spec", () => {
  const withSpec = parseArgs([
    "node",
    "gh-issue-ops.mjs",
    "verify-spec",
    "--spec",
    "314",
    "--repo",
    "pengjiaxusz/pengj-templates",
  ]);
  const withIssue = parseArgs([
    "node",
    "gh-issue-ops.mjs",
    "verify-spec",
    "--issue",
    "314",
    "--repo",
    "pengjiaxusz/pengj-templates",
  ]);
  assert.doesNotThrow(() => validateCommandFlags(withSpec.cmd, withSpec.flags));
  assert.doesNotThrow(() => validateCommandFlags(withIssue.cmd, withIssue.flags));
  assert.deepEqual(
    parseNumberList(resolveSpecIdFlag(withIssue.flags), "spec"),
    parseNumberList(resolveSpecIdFlag(withSpec.flags), "spec")
  );
  assert.deepEqual(parseNumberList(resolveSpecIdFlag(withIssue.flags), "spec"), [314]);
  // --spec remains primary when both are passed
  assert.equal(resolveSpecIdFlag({ spec: "314", issue: "999" }), "314");
});

// ---------------------------------------------------------------------------
// Milestone & Frontier workflow (ADR-0018)
// ---------------------------------------------------------------------------

test("normalizeMilestone, matchMilestoneRef, and resolveEffectiveMilestoneNumber handle numbers, titles, and inheritance", () => {
  assert.equal(normalizeMilestone(null), null);
  assert.deepEqual(normalizeMilestone({ number: 3, title: "M0: Arch" }), { number: 3, title: "M0: Arch" });
  assert.deepEqual(normalizeMilestone(5), { number: 5, title: null });
  assert.deepEqual(normalizeMilestone("M1: Wave 1"), { number: null, title: "M1: Wave 1" });

  const milestones = [
    { number: 1, title: "M0: Architecture", state: "open" },
    { number: 2, title: "M1: Wave 1", state: "open" },
  ];
  assert.equal(matchMilestoneRef(milestones, "1")?.number, 1);
  assert.equal(matchMilestoneRef(milestones, "m1: wave 1")?.number, 2);
  assert.equal(matchMilestoneRef(milestones, "none"), null);
  assert.equal(matchMilestoneRef(milestones, "M99"), null);

  assert.equal(
    resolveEffectiveMilestoneNumber({ explicitMilestone: 2, parentMilestone: { number: 1 } }),
    2
  );
  assert.equal(
    resolveEffectiveMilestoneNumber({ explicitMilestone: null, parentMilestone: { number: 1 } }),
    1
  );
  assert.equal(
    resolveEffectiveMilestoneNumber({
      explicitMilestone: null,
      parentMilestone: { number: 1 },
      noInheritMilestone: true,
    }),
    null
  );
  assert.equal(
    resolveEffectiveMilestoneNumber({ explicitMilestone: null, parentMilestone: null }),
    null
  );
});

test("validateSpecBundle enforces sub-ticket Milestone only when parent spec has a Milestone", () => {
  const baseSpec = {
    number: 100,
    title: "spec(engine): milestone gate test",
    body: makeEnglishSpecBody(),
    labels: ["spec"],
    status: "Todo",
    assignees: ["alice"],
  };
  const validSub = {
    number: 101,
    title: "feat(engine): [1/1] implement core",
    body: makeTicketBody({ includeParent: true }),
    labels: ["ticket:feat"],
    status: "Todo",
    assignees: [],
  };

  // Zero-config: parent has no Milestone -> sub-ticket without Milestone passes
  const noMs = validateSpecBundle(baseSpec, [validSub]);
  assert.equal(noMs.ok, true, `Without parent milestone should pass: ${JSON.stringify(noMs)}`);

  // Parent has Milestone -> sub-ticket missing Milestone fails
  const missingSubMs = validateSpecBundle(
    { ...baseSpec, milestone: { number: 1, title: "M1: Wave 1" } },
    [validSub]
  );
  assert.equal(missingSubMs.ok, false);
  assert.ok(
    missingSubMs.tickets[0].violations.some((v) => v.includes("missing a Milestone") && v.includes("set-milestone")),
    `Expected missing Milestone violation, got: ${missingSubMs.tickets[0].violations.join("; ")}`
  );

  // Parent has Milestone and sub-ticket has Milestone -> passes (even if sub-ticket is in a different wave Milestone)
  const withSubMs = validateSpecBundle(
    { ...baseSpec, milestone: { number: 1, title: "M1: Wave 1" } },
    [{ ...validSub, milestone: { number: 2, title: "M2: Wave 2" } }]
  );
  assert.equal(withSubMs.ok, true);
  assert.deepEqual(withSubMs.spec.milestone, { number: 1, title: "M1: Wave 1" });
  assert.deepEqual(withSubMs.tickets[0].milestone, { number: 2, title: "M2: Wave 2" });
});

test("computeFrontier separates containers, ready, blocked, and waiting_human and computes progress", () => {
  const issues = [
    {
      number: 36,
      title: "Architecture Map",
      state: "open",
      labels: [{ name: "wayfinder:map" }],
      sub_issues_summary: { total: 4, completed: 1, percent_completed: 25 },
      issue_dependencies_summary: { blocked_by: 0, total_blocked_by: 0 },
    },
    {
      number: 37,
      title: "Research done",
      state: "closed",
      labels: [{ name: "wayfinder:research" }],
      issue_dependencies_summary: { blocked_by: 0, total_blocked_by: 0 },
    },
    {
      number: 41,
      title: "Ready grilling",
      state: "open",
      labels: [{ name: "wayfinder:grilling" }],
      issue_dependencies_summary: { blocked_by: 0, total_blocked_by: 0 },
    },
    {
      number: 42,
      title: "Blocked grilling",
      state: "open",
      labels: [{ name: "wayfinder:grilling" }],
      issue_dependencies_summary: { blocked_by: 1, total_blocked_by: 1 },
    },
    {
      number: 43,
      title: "Human decision needed",
      state: "open",
      labels: [{ name: "ticket:feat" }, { name: "ready-for-human" }],
      issue_dependencies_summary: { blocked_by: 0, total_blocked_by: 0 },
    },
    {
      number: 99,
      title: "PR should be ignored",
      state: "open",
      pull_request: { url: "https://example.com/pr/99" },
    },
  ];

  const frontier = computeFrontier(issues, { scope: { kind: "milestone" } });
  assert.deepEqual(frontier.progress, { total: 5, open: 4, closed: 1, percent_completed: 20 });
  assert.deepEqual(frontier.leaf_progress, { total: 4, open: 3, closed: 1, percent_completed: 25 });
  assert.deepEqual(frontier.counts, { ready: 1, blocked: 1, waiting_human: 1, containers: 1 });
  assert.deepEqual(frontier.ready.map((i) => i.number), [41]);
  assert.deepEqual(frontier.blocked.map((i) => i.number), [42]);
  assert.deepEqual(frontier.waiting_human.map((i) => i.number), [43]);
  assert.deepEqual(frontier.containers.map((i) => i.number), [36]);
});

test("Milestone and frontier commands validate allowed flags and reject unknown flags", () => {
  assert.doesNotThrow(() =>
    validateCommandFlags("ensure-milestone", { title: "M0: Arch", description: "Phase 0" })
  );
  assert.doesNotThrow(() =>
    validateCommandFlags("set-milestone", { issue: "36,37", milestone: "M0: Arch" })
  );
  assert.doesNotThrow(() =>
    validateCommandFlags("set-milestone", { issue: "36", clear: true })
  );
  assert.doesNotThrow(() =>
    validateCommandFlags("close-milestone", { milestone: "M0: Arch" })
  );
  assert.doesNotThrow(() =>
    validateCommandFlags("frontier", { milestone: "M0: Arch", json: true })
  );
  assert.doesNotThrow(() =>
    validateCommandFlags("link-sub-issue", { parent: "36", child: "41", "no-inherit-milestone": true })
  );
  assert.throws(
    () => validateCommandFlags("frontier", { bogus: "1" }),
    /Unknown flag/
  );
});

test("Projects V2 schema constants and normalizers enforce 4-state Status and Work Type vocabulary", () => {
  assert.deepEqual(PROJECT_V2_STATUSES, ["Drafting", "Frozen", "In Progress", "Done"]);
  assert.deepEqual(PROJECT_V2_WORK_TYPES, ["Feature", "Debt-Refactor", "Meta-CI", "Spike"]);
  assert.deepEqual(
    PROJECT_V2_CUSTOM_FIELDS.map((f) => f.name),
    ["Domain", "Work Type", "Scope Lock", "Phase"]
  );

  assert.equal(normalizeProjectStatus("drafting"), "Drafting");
  assert.equal(normalizeProjectStatus("FROZEN"), "Frozen");
  assert.equal(normalizeProjectStatus("in_progress"), "In Progress");
  assert.equal(normalizeProjectStatus("In-Progress"), "In Progress");
  assert.equal(normalizeProjectStatus("done"), "Done");
  assert.equal(normalizeProjectStatus("Todo"), null);

  assert.equal(normalizeWorkType("feature"), "Feature");
  assert.equal(normalizeWorkType("debt-refactor"), "Debt-Refactor");
  assert.equal(normalizeWorkType("meta-ci"), "Meta-CI");
  assert.equal(normalizeWorkType("spike"), "Spike");
  assert.equal(normalizeWorkType("unknown"), null);
});

test("Four-state freeze buffer guards enforce Drafting -> Frozen -> In Progress -> Done transitions", () => {
  const validBody = [
    "## What to build",
    "",
    "Add conflict-free frontier selection.",
    "",
    "- **Scope Lock**: `crates/core`",
    "",
    "## Acceptance criteria",
    "",
    "- [ ] Unit tests cover disjoint scope selection",
  ].join("\n");

  const bodyWithoutCriteria = "## What to build\n\nSome work.\n\nScope Lock: crates/core";
  const bodyWithoutScope = "## What to build\n\nSome work.\n\n## Acceptance criteria\n\n- [ ] Works";

  // freeze: Drafting -> Frozen succeeds with criteria + Scope Lock
  const freezeOk = validateStateTransition({
    action: "freeze",
    currentStatus: "Drafting",
    body: validBody,
  });
  assert.equal(freezeOk.ok, true);
  assert.equal(freezeOk.from, "Drafting");
  assert.equal(freezeOk.to, "Frozen");

  // freeze: rejects missing acceptance criteria or Scope Lock
  const freezeNoCriteria = validateStateTransition({
    action: "freeze",
    currentStatus: "Drafting",
    body: bodyWithoutCriteria,
  });
  assert.equal(freezeNoCriteria.ok, false);
  assert.ok(freezeNoCriteria.violations.some((v) => /acceptance criteria/i.test(v)));

  const freezeNoScope = validateStateTransition({
    action: "freeze",
    currentStatus: "Drafting",
    body: bodyWithoutScope,
  });
  assert.equal(freezeNoScope.ok, false);
  assert.ok(freezeNoScope.violations.some((v) => /Scope Lock/i.test(v)));

  // freeze: explicit scopeLock argument satisfies Scope Lock check
  const freezeWithArgScope = validateStateTransition({
    action: "freeze",
    currentStatus: "Drafting",
    body: bodyWithoutScope,
    scopeLock: "crates/cli",
  });
  assert.equal(freezeWithArgScope.ok, true);

  // claim: FORBIDS Drafting -> In Progress
  const claimDrafting = validateStateTransition({
    action: "claim",
    currentStatus: "Drafting",
    body: validBody,
  });
  assert.equal(claimDrafting.ok, false);
  assert.ok(claimDrafting.violations.some((v) => /Drafting/i.test(v) && /freeze/i.test(v)));

  // claim: FORBIDS claiming blocked issue
  const claimBlocked = validateStateTransition({
    action: "claim",
    currentStatus: "Frozen",
    blockedByOpen: 2,
  });
  assert.equal(claimBlocked.ok, false);
  assert.ok(claimBlocked.violations.some((v) => /blocked by 2/i.test(v)));

  // claim: Frozen -> In Progress succeeds when unblocked
  const claimOk = validateStateTransition({
    action: "claim",
    currentStatus: "Frozen",
    blockedByOpen: 0,
  });
  assert.equal(claimOk.ok, true);
  assert.equal(claimOk.to, "In Progress");

  // unfreeze: requires explicit --reason and only allowed from Frozen
  const unfreezeNoReason = validateStateTransition({
    action: "unfreeze",
    currentStatus: "Frozen",
    reason: "",
  });
  assert.equal(unfreezeNoReason.ok, false);
  assert.ok(unfreezeNoReason.violations.some((v) => /--reason/i.test(v)));

  const unfreezeOk = validateStateTransition({
    action: "unfreeze",
    currentStatus: "Frozen",
    reason: "Need to revise acceptance criteria after design review",
  });
  assert.equal(unfreezeOk.ok, true);
  assert.equal(unfreezeOk.to, "Drafting");

  // unfreeze: FORBIDS In Progress -> Drafting
  const unfreezeInProgress = validateStateTransition({
    action: "unfreeze",
    currentStatus: "In Progress",
    reason: "Changed mind",
  });
  assert.equal(unfreezeInProgress.ok, false);
  assert.ok(unfreezeInProgress.violations.some((v) => /In Progress/i.test(v)));

  // complete: In Progress -> Done succeeds; Frozen/Drafting -> Done forbidden
  assert.equal(
    validateStateTransition({ action: "complete", currentStatus: "In Progress" }).ok,
    true
  );
  assert.equal(
    validateStateTransition({ action: "complete", currentStatus: "Frozen" }).ok,
    false
  );

  // Done is strictly terminal and irreversible for all actions
  for (const act of ["freeze", "unfreeze", "claim", "complete"]) {
    const res = validateStateTransition({
      action: act,
      currentStatus: "Done",
      body: validBody,
      scopeLock: "crates/core",
      reason: "revert",
    });
    assert.equal(res.ok, false, `Done must reject action "${act}"`);
    assert.ok(res.violations.some((v) => /terminal and irreversible/i.test(v)));
  }
});

test("parseScopeLockTokens, scopesConflict, and selectDisjointScopeFrontier greedily pick max non-conflicting Frozen set", () => {
  assert.deepEqual(parseScopeLockTokens("./crates/core/, crates/cli; crates/core"), [
    "crates/core",
    "crates/cli",
  ]);
  assert.equal(scopesConflict("crates/core", "crates/core/src/engine.rs"), true);
  assert.equal(scopesConflict("crates/core", "crates/core-extra"), false);
  assert.equal(scopesConflict("*", "docs"), true);

  const issues = [
    // Wide lock covering both core and cli -> should lose to the 2 single-scope issues (#11, #12)
    {
      number: 10,
      title: "refactor(workspace): wide change",
      state: "open",
      projectStatus: "Frozen",
      domain: "workspace",
      workType: "Debt-Refactor",
      scopeLock: "crates/core, crates/cli",
      milestone: { number: 1, title: "M1: Core" },
      html_url: "https://github.com/org/repo/issues/10",
      blocked_by_open: 0,
    },
    {
      number: 11,
      title: "feat(core): add parser",
      state: "open",
      projectStatus: "Frozen",
      domain: "core",
      workType: "Feature",
      scopeLock: "crates/core",
      milestone: { number: 1, title: "M1: Core" },
      html_url: "https://github.com/org/repo/issues/11",
      blocked_by_open: 0,
    },
    {
      number: 12,
      title: "feat(cli): add command",
      state: "open",
      projectStatus: "Frozen",
      domain: "cli",
      workType: "Feature",
      scopeLock: "crates/cli",
      milestone: { number: 1, title: "M1: Core" },
      html_url: "https://github.com/org/repo/issues/12",
      blocked_by_open: 0,
    },
    // Conflicts via nested path under crates/core
    {
      number: 13,
      title: "fix(core): nested file fix",
      state: "open",
      projectStatus: "Frozen",
      domain: "core",
      workType: "Feature",
      scopeLock: "crates/core/src/render.rs",
      milestone: { number: 1, title: "M1: Core" },
      html_url: "https://github.com/org/repo/issues/13",
      blocked_by_open: 0,
    },
    // Blocked by open prerequisite -> must be excluded
    {
      number: 14,
      title: "feat(mcp): blocked work",
      state: "open",
      projectStatus: "Frozen",
      domain: "mcp",
      workType: "Feature",
      scopeLock: "crates/mcp",
      html_url: "https://github.com/org/repo/issues/14",
      blocked_by_open: 1,
    },
    // Still Drafting -> excluded when filtering --status Frozen
    {
      number: 15,
      title: "feat(gate): still drafting",
      state: "open",
      projectStatus: "Drafting",
      domain: "gate",
      workType: "Feature",
      scopeLock: "crates/gate",
      html_url: "https://github.com/org/repo/issues/15",
      blocked_by_open: 0,
    },
    // Missing Scope Lock -> excluded under --disjoint-scopes
    {
      number: 16,
      title: "chore(ci): no scope lock",
      state: "open",
      projectStatus: "Frozen",
      domain: "ci",
      workType: "Meta-CI",
      scopeLock: "",
      html_url: "https://github.com/org/repo/issues/16",
      blocked_by_open: 0,
    },
    // Independent third non-conflicting issue (with metadata extracted from body)
    {
      number: 17,
      title: "chore(ci): update workflow",
      state: "open",
      projectStatus: "Frozen",
      body: "Domain: ci\nWork Type: Meta-CI\nScope Lock: .github/workflows",
      milestone: { number: 2, title: "M2: Ops" },
      html_url: "https://github.com/org/repo/issues/17",
      blocked_by_open: 0,
    },
  ];

  const selected = selectDisjointScopeFrontier(issues, {
    status: "Frozen",
    disjointScopes: true,
  });
  assert.deepEqual(
    selected.map((i) => i.number),
    [11, 12, 17]
  );
  assert.deepEqual(selected[0], {
    number: 11,
    title: "feat(core): add parser",
    status: "Frozen",
    domain: "core",
    workType: "Feature",
    scopeLock: "crates/core",
    milestone: { number: 1, title: "M1: Core" },
    url: "https://github.com/org/repo/issues/11",
  });
  assert.equal(selected[2].domain, "ci");
  assert.equal(selected[2].workType, "Meta-CI");
  assert.equal(selected[2].scopeLock, ".github/workflows");

  // Respects --max limit
  const capped = selectDisjointScopeFrontier(issues, {
    status: "Frozen",
    disjointScopes: true,
    max: 2,
  });
  assert.deepEqual(
    capped.map((i) => i.number),
    [11, 12]
  );
});

test("computeMilestoneProgress tallies 4-state status counts and Work Type capacity ratios", () => {
  const milestones = [
    { number: 1, title: "M1: Core", state: "open", html_url: "https://github.com/org/repo/milestone/1" },
    { number: 2, title: "M2: Polish", state: "open", html_url: "https://github.com/org/repo/milestone/2" },
  ];
  const issues = [
    { number: 1, state: "closed", projectStatus: "Done", workType: "Feature", milestone: { number: 1 } },
    { number: 2, state: "open", projectStatus: "In Progress", workType: "Feature", milestone: { number: 1 } },
    { number: 3, state: "open", projectStatus: "Frozen", workType: "Feature", milestone: { number: 1 } },
    { number: 4, state: "open", projectStatus: "Drafting", workType: "Feature", milestone: { number: 1 } },
    { number: 5, state: "closed", workType: "Debt-Refactor", milestone: { number: 1 } },
    { number: 6, state: "open", projectStatus: "Frozen", workType: "Meta-CI", milestone: { number: 2 } },
    { number: 7, state: "open", projectStatus: "Drafting", workType: "Spike", milestone: { number: 2 } },
    // PR must be ignored
    { number: 99, state: "open", pull_request: { url: "x" }, milestone: { number: 1 } },
  ];

  const report = computeMilestoneProgress(milestones, issues);
  assert.equal(report.summary.milestone_count, 2);
  assert.equal(report.summary.total_issues, 7);
  assert.deepEqual(report.milestones[0].status_counts, {
    Drafting: 1,
    Frozen: 1,
    "In Progress": 1,
    Done: 2,
    Unassigned: 0,
  });
  assert.equal(report.milestones[0].percent_completed, 40);
  // 4 Feature (80%) + 1 Debt-Refactor (20%)
  assert.equal(report.milestones[0].work_type_ratios.Feature, 80);
  assert.equal(report.milestones[0].work_type_ratios["Debt-Refactor"], 20);
  assert.equal(report.milestones[0].capacity_split.feature_percent, 80);
  assert.equal(report.milestones[0].capacity_split.maintenance_percent, 20);

  assert.equal(report.milestones[1].work_type_ratios["Meta-CI"], 50);
  assert.equal(report.milestones[1].work_type_ratios.Spike, 50);
});

test("CLI arg parser and flag validator support Projects V2, state transitions, disjoint frontier, and milestones", () => {
  const parsedFreeze = parseArgs([
    "node",
    "gh-issue-ops.mjs",
    "freeze",
    "42",
    "--scope-lock",
    "crates/core",
    "--json",
  ]);
  assert.equal(parsedFreeze.cmd, "freeze");
  assert.deepEqual(parsedFreeze.positionals, ["42"]);
  assert.equal(parsedFreeze.flags["scope-lock"], "crates/core");
  assert.equal(parsedFreeze.flags.json, true);

  const parsedFrontier = parseArgs([
    "node",
    "gh-issue-ops.mjs",
    "frontier",
    "--status",
    "Frozen",
    "--disjoint-scopes",
    "--max",
    "4",
    "--json",
  ]);
  assert.equal(parsedFrontier.cmd, "frontier");
  assert.equal(parsedFrontier.flags.status, "Frozen");
  assert.equal(parsedFrontier.flags["disjoint-scopes"], true);
  assert.equal(parsedFrontier.flags.max, "4");
  assert.equal(parsedFrontier.flags.json, true);

  assert.doesNotThrow(() =>
    validateCommandFlags("project-init", { title: "Delivery Board", repo: "org/repo", json: true })
  );
  assert.doesNotThrow(() =>
    validateCommandFlags("project-link", {
      project: "3",
      issue: "10,11",
      status: "Drafting",
      domain: "core",
      "work-type": "Feature",
      "scope-lock": "crates/core",
      phase: "M1",
    })
  );
  assert.doesNotThrow(() =>
    validateCommandFlags("project-status", { project: "3", issue: "10", status: "Frozen" })
  );
  assert.doesNotThrow(() =>
    validateCommandFlags("project-field-set", {
      project: "3",
      issue: "10",
      field: "Scope Lock",
      value: "crates/core",
    })
  );
  assert.doesNotThrow(() =>
    validateCommandFlags("freeze", { issue: "10", "scope-lock": "crates/core" })
  );
  assert.doesNotThrow(() =>
    validateCommandFlags("unfreeze", { issue: "10", reason: "Re-scoping" })
  );
  assert.doesNotThrow(() =>
    validateCommandFlags("claim", { issue: "10", assignee: "@me" })
  );
  assert.doesNotThrow(() =>
    validateCommandFlags("complete", { issue: "10", close: true })
  );
  assert.doesNotThrow(() =>
    validateCommandFlags("milestone-create", { title: "M1: Core", json: true })
  );
  assert.doesNotThrow(() =>
    validateCommandFlags("milestone-progress", { milestone: "M1: Core", json: true })
  );
  assert.doesNotThrow(() =>
    validateCommandFlags("frontier", {
      status: "Frozen",
      "disjoint-scopes": true,
      max: "3",
      json: true,
    })
  );
  assert.throws(() => validateCommandFlags("freeze", { bogus: "1" }), /Unknown flag/);
  assert.throws(() => validateCommandFlags("project-init", { bogus: "1" }), /Unknown flag/);

  const helpOut = execFileSync(process.execPath, [TEMPLATE_SCRIPT, "--help"], { encoding: "utf8" });
  for (const token of [
    "project-init",
    "project-link",
    "project-status",
    "project-field-set",
    "freeze",
    "unfreeze",
    "claim",
    "complete",
    "milestone-create",
    "milestone-progress",
    "--disjoint-scopes",
  ]) {
    assert.ok(helpOut.includes(token), `--help output should mention "${token}"`);
  }
});

test("extractMetadataFromBody and hasClearAcceptanceCriteria handle EN and ZH sections without code fences", () => {
  const body = [
    "```md",
    "Scope Lock: ignored/inside/fence",
    "```",
    "- **Domain**: renderer",
    "- **Work Type**: Debt-Refactor",
    "- **Scope Lock**: crates/render",
    "- **Phase**: M1",
    "",
    "## \u9a8c\u6536\u6807\u51c6",
    "",
    "- [ ] passes tests",
  ].join("\n");

  assert.deepEqual(extractMetadataFromBody(body), {
    domain: "renderer",
    workType: "Debt-Refactor",
    scopeLock: "crates/render",
    phase: "M1",
  });
  assert.equal(hasClearAcceptanceCriteria(body), true);
});


