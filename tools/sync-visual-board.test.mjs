import test from "node:test";
import assert from "node:assert/strict";
import { spawnSync } from "node:child_process";
import { chmodSync, mkdirSync, mkdtempSync, readFileSync, rmSync, writeFileSync } from "node:fs";
import { tmpdir } from "node:os";
import { dirname, join, resolve } from "node:path";
import { fileURLToPath } from "node:url";

const __dirname = dirname(fileURLToPath(import.meta.url));
const SCRIPT_PATH = resolve(
  __dirname,
  "../templates/visual-delivery/.agents/skills/visual-boards/scripts/sync-visual-board.mjs",
);

const URL_A = "https://github.com/user-attachments/assets/11111111-1111-1111-1111-111111111111";
const URL_B = "https://github.com/user-attachments/assets/22222222-2222-2222-2222-222222222222";
const URL_C = "https://github.com/user-attachments/assets/33333333-3333-3333-3333-333333333333";
const URL_D = "https://github.com/user-attachments/assets/44444444-4444-4444-4444-444444444444";
const URL_E = "https://github.com/user-attachments/assets/55555555-5555-5555-5555-555555555555";
const URL_F = "https://github.com/user-attachments/assets/66666666-6666-6666-6666-666666666666";

function withTempDir(fn) {
  const dir = mkdtempSync(join(tmpdir(), "sync-visual-board-test-"));
  try {
    return fn(dir);
  } finally {
    rmSync(dir, { recursive: true, force: true });
  }
}

function makeWebpBuffer(sizeBytes) {
  const buf = Buffer.alloc(sizeBytes, 0x20);
  buf.write("RIFF", 0, "ascii");
  buf.writeUInt32LE(Math.max(0, sizeBytes - 8), 4);
  buf.write("WEBP", 8, "ascii");
  return buf;
}

function makeMp4Buffer(sizeBytes) {
  const buf = Buffer.alloc(sizeBytes, 0x00);
  buf.writeUInt32BE(24, 0);
  buf.write("ftypisom", 4, "ascii");
  return buf;
}

function makePngBuffer(sizeBytes) {
  const buf = Buffer.alloc(sizeBytes, 0x00);
  Buffer.from([0x89, 0x50, 0x4e, 0x47, 0x0d, 0x0a, 0x1a, 0x0a]).copy(buf, 0);
  return buf;
}

function makeWebmBuffer(sizeBytes) {
  const buf = Buffer.alloc(sizeBytes, 0x00);
  Buffer.from([0x1a, 0x45, 0xdf, 0xa3]).copy(buf, 0);
  return buf;
}

function makeGifBuffer(sizeBytes) {
  const buf = Buffer.alloc(sizeBytes, 0x00);
  buf.write("GIF89a", 0, "ascii");
  return buf;
}

function setupFakeBin(
  dir,
  {
    ghRepo = "acme/demo-app",
    ghRepoFails = false,
    gitOrigin = "",
    initialBody = "",
    issues = [],
    nextIssueNumber = 500,
    hasDiscussionsEnabled = true,
    discussionCategories = [
      { id: "CAT_ANN", name: "Announcements", slug: "announcements" },
      { id: "CAT_GEN", name: "General", slug: "general" },
      { id: "CAT_SHOW", name: "Show and tell", slug: "show-and-tell" },
    ],
    discussions = [],
    nextDiscussionNumber = 700,
  } = {},
) {
  const binDir = join(dir, "bin");
  const statePath = join(dir, "gh-state.json");
  const bodyPath = join(dir, "issue-body.md");
  writeFileSync(bodyPath, initialBody, "utf8");
  writeFileSync(
    statePath,
    JSON.stringify({
      calls: [],
      editedBody: null,
      editedByNumber: {},
      created: [],
      issues,
      nextIssueNumber,
      closedIssues: [],
      reopenedIssues: [],
      comments: [],
      hasDiscussionsEnabled,
      discussionCategories,
      discussions,
      createdDiscussions: [],
      updatedDiscussions: [],
      nextDiscussionNumber,
    }),
    "utf8",
  );

  const ghScript = `#!/usr/bin/env node
const { readFileSync, writeFileSync } = require("node:fs");
const args = process.argv.slice(2);
const statePath = ${JSON.stringify(statePath)};
const bodyPath = ${JSON.stringify(bodyPath)};
const state = JSON.parse(readFileSync(statePath, "utf8"));
state.calls.push(args);
if (args[0] === "repo" && args[1] === "view") {
  writeFileSync(statePath, JSON.stringify(state), "utf8");
  if (${JSON.stringify(ghRepoFails)}) {
    process.stderr.write("not logged in\\n");
    process.exit(1);
  }
  process.stdout.write(${JSON.stringify(ghRepo)} + "\\n");
  process.exit(0);
}
if (args[0] === "api") {
  if (args.includes("PATCH") && args.some((a) => a.includes("has_discussions=true"))) {
    state.hasDiscussionsEnabled = true;
    writeFileSync(statePath, JSON.stringify(state), "utf8");
    process.stdout.write(JSON.stringify({ has_discussions: true }) + "\\n");
    process.exit(0);
  }
  if (args[1] === "graphql") {
    const vars = {};
    for (let i = 2; i < args.length; i += 1) {
      if ((args[i] === "-f" || args[i] === "-F") && args[i + 1]) {
        const eq = args[i + 1].indexOf("=");
        if (eq !== -1) {
          vars[args[i + 1].slice(0, eq)] = args[i + 1].slice(eq + 1);
        }
        i += 1;
      }
    }
    const q = vars.query || "";
    if (q.includes("createDiscussion")) {
      const num = state.nextDiscussionNumber++;
      const url = "https://github.com/" + ${JSON.stringify(ghRepo)} + "/discussions/" + num;
      const created = {
        id: "D_" + num,
        number: num,
        title: vars.title || "",
        body: vars.body || "",
        url,
        closed: false,
        category: state.discussionCategories.find((c) => c.id === vars.categoryId) || state.discussionCategories[0],
      };
      state.discussions.unshift(created);
      state.createdDiscussions.push(created);
      writeFileSync(statePath, JSON.stringify(state), "utf8");
      process.stdout.write(JSON.stringify({ data: { createDiscussion: { discussion: created } } }) + "\\n");
      process.exit(0);
    }
    if (q.includes("updateDiscussion")) {
      const target = state.discussions.find((d) => d.id === vars.discussionId);
      if (target) {
        target.body = vars.body;
        if (vars.title) target.title = vars.title;
        state.updatedDiscussions.push({ id: target.id, number: target.number, body: target.body });
      }
      writeFileSync(statePath, JSON.stringify(state), "utf8");
      process.stdout.write(JSON.stringify({ data: { updateDiscussion: { discussion: target || { id: vars.discussionId, number: 0, url: "" } } } }) + "\\n");
      process.exit(0);
    }
    writeFileSync(statePath, JSON.stringify(state), "utf8");
    process.stdout.write(JSON.stringify({
      data: {
        repository: {
          id: "REPO_1",
          hasDiscussionsEnabled: state.hasDiscussionsEnabled,
          discussionCategories: { nodes: state.discussionCategories },
          discussions: {
            pageInfo: { hasNextPage: false, endCursor: null },
            nodes: state.discussions,
          },
        },
      },
    }) + "\\n");
    process.exit(0);
  }
}
if (args[0] === "label" && args[1] === "create") {
  writeFileSync(statePath, JSON.stringify(state), "utf8");
  process.exit(0);
}
if (args[0] === "issue" && args[1] === "list") {
  const labelIdx = args.indexOf("--label");
  const label = labelIdx !== -1 ? args[labelIdx + 1] : "";
  const stateIdx = args.indexOf("--state");
  const wantState = stateIdx !== -1 ? args[stateIdx + 1].toLowerCase() : "open";
  let filtered = state.issues;
  if (wantState === "open") {
    filtered = filtered.filter((i) => String(i.state || "OPEN").toUpperCase() === "OPEN");
  } else if (wantState === "closed") {
    filtered = filtered.filter((i) => String(i.state || "OPEN").toUpperCase() === "CLOSED");
  }
  if (label) {
    filtered = filtered.filter((i) => !i.labels || i.labels.includes(label));
  }
  writeFileSync(statePath, JSON.stringify(state), "utf8");
  process.stdout.write(JSON.stringify(filtered) + "\\n");
  process.exit(0);
}
if (args[0] === "issue" && args[1] === "close") {
  const num = Number(args[2]);
  const reasonIdx = args.indexOf("--reason");
  const reason = reasonIdx !== -1 ? args[reasonIdx + 1] : "completed";
  const existing = state.issues.find((i) => i.number === num);
  if (existing) existing.state = "CLOSED";
  state.closedIssues.push({ number: num, reason });
  writeFileSync(statePath, JSON.stringify(state), "utf8");
  process.exit(0);
}
if (args[0] === "issue" && args[1] === "reopen") {
  const num = Number(args[2]);
  const existing = state.issues.find((i) => i.number === num);
  if (existing) existing.state = "OPEN";
  state.reopenedIssues.push(num);
  writeFileSync(statePath, JSON.stringify(state), "utf8");
  process.exit(0);
}
if (args[0] === "issue" && args[1] === "comment") {
  const num = Number(args[2]);
  const bodyIdx = args.indexOf("--body");
  state.comments.push({ number: num, body: bodyIdx !== -1 ? args[bodyIdx + 1] : "" });
  writeFileSync(statePath, JSON.stringify(state), "utf8");
  process.exit(0);
}
if (args[0] === "issue" && args[1] === "create") {
  const titleIdx = args.indexOf("--title");
  const labelIdx = args.indexOf("--label");
  const bodyIdx = args.indexOf("--body");
  const num = state.nextIssueNumber++;
  const url = "https://github.com/" + ${JSON.stringify(ghRepo)} + "/issues/" + num;
  const created = {
    number: num,
    title: titleIdx !== -1 ? args[titleIdx + 1] : "",
    labels: labelIdx !== -1 ? [args[labelIdx + 1]] : [],
    body: bodyIdx !== -1 ? args[bodyIdx + 1] : "",
    url,
    state: "OPEN",
  };
  state.created.push(created);
  state.issues.push(created);
  writeFileSync(statePath, JSON.stringify(state), "utf8");
  process.stdout.write(url + "\\n");
  process.exit(0);
}
if (args[0] === "issue" && args[1] === "view") {
  const num = Number(args[2]);
  const existing = state.issues.find((i) => i.number === num);
  writeFileSync(statePath, JSON.stringify(state), "utf8");
  process.stdout.write(existing ? existing.body : readFileSync(bodyPath, "utf8"));
  process.exit(0);
}
if (args[0] === "issue" && args[1] === "edit") {
  const num = Number(args[2]);
  const bodyIdx = args.indexOf("--body");
  if (bodyIdx !== -1 && args[bodyIdx + 1] !== undefined) {
    state.editedBody = args[bodyIdx + 1];
    state.editedByNumber[String(num)] = state.editedBody;
    const existing = state.issues.find((i) => i.number === num);
    if (existing) {
      existing.body = state.editedBody;
    }
    writeFileSync(bodyPath, state.editedBody, "utf8");
  }
  writeFileSync(statePath, JSON.stringify(state), "utf8");
  process.exit(0);
}
writeFileSync(statePath, JSON.stringify(state), "utf8");
process.exit(0);
`;

  const gitScript = `#!/usr/bin/env node
const args = process.argv.slice(2);
if (args[0] === "remote" && args[1] === "get-url" && args[2] === "origin") {
  const url = ${JSON.stringify(gitOrigin)};
  if (!url) {
    process.stderr.write("no origin\\n");
    process.exit(1);
  }
  process.stdout.write(url + "\\n");
  process.exit(0);
}
process.exit(1);
`;

  mkdirSync(binDir, { recursive: true });
  const ghPath = join(binDir, "gh");
  const gitPath = join(binDir, "git");
  writeFileSync(ghPath, ghScript, "utf8");
  writeFileSync(gitPath, gitScript, "utf8");
  chmodSync(ghPath, 0o755);
  chmodSync(gitPath, 0o755);

  return {
    env: { ...process.env, PATH: `${binDir}:${process.env.PATH || ""}` },
    readState: () => JSON.parse(readFileSync(statePath, "utf8")),
  };
}

function runCli(args, { cwd, env } = {}) {
  return spawnSync(process.execPath, [SCRIPT_PATH, ...args], {
    cwd,
    env: env || process.env,
    encoding: "utf8",
  });
}

test("--check-file accepts valid WebP and MP4 and warns above soft targets", () => {
  withTempDir((dir) => {
    const okWebp = join(dir, "ok.webp");
    const warnWebp = join(dir, "warn.webp");
    const okMp4 = join(dir, "ok.mp4");
    writeFileSync(okWebp, makeWebpBuffer(64 * 1024));
    writeFileSync(warnWebp, makeWebpBuffer(400 * 1024));
    writeFileSync(okMp4, makeMp4Buffer(512 * 1024));

    const res = runCli(["--check-file", okWebp, "--check-file", warnWebp, "--check-file", okMp4]);
    assert.equal(res.status, 0, res.stderr);
    assert.match(res.stdout, /WebP/i);
    assert.match(res.stdout, /MP4/i);
    assert.match(res.stderr, /300 KB|soft target/i);
  });
});

test("--check-file blocks PNG, WebM, GIF, empty files, and oversized media", () => {
  withTempDir((dir) => {
    const cases = [
      ["png", makePngBuffer(4096), /PNG/i],
      ["webm", makeWebmBuffer(4096), /WebM/i],
      ["gif", makeGifBuffer(4096), /GIF/i],
      ["tiny", makeWebpBuffer(512), /small|empty/i],
      ["big-webp", makeWebpBuffer(1024 * 1024 + 1024), /1 MiB/i],
      ["big-mp4", makeMp4Buffer(4 * 1024 * 1024 + 1024), /4 MiB/i],
    ];

    for (const [label, buf, pattern] of cases) {
      const p = join(dir, `${label}.bin`);
      writeFileSync(p, buf);
      const res = runCli(["--check-file", p]);
      assert.notEqual(res.status, 0, `${label} should fail`);
      assert.match(res.stderr, pattern, `${label} stderr mismatch: ${res.stderr}`);
    }
  });
});

test("live mode allows writes without --qa-checked while keeping --qa-checked and --dry-run compatible", () => {
  withTempDir((dir) => {
    const manifest = join(dir, "visual-manifest.toml");
    writeFileSync(
      manifest,
      `schema_version = 2\n[visual_status]\ncarrier = "issue"\nissue_title = "[Visual Status]"\nissue_number = 42\nmode = "single-board"\n`,
      "utf8",
    );
    const { env, readState } = setupFakeBin(dir, { initialBody: "# Visual Status\n" });

    const dry = runCli(
      [
        "--manifest",
        manifest,
        "--dry-run",
        "--scene",
        "main-overview",
        "--title",
        "Main Workspace",
        "--image",
        `Default View|Startup workspace layout.|${URL_A}`,
      ],
      { env },
    );
    assert.equal(dry.status, 0, dry.stderr);
    assert.match(dry.stdout, /#42/);
    assert.equal(readState().calls.length, 0);

    const liveWrite = runCli(
      [
        "--manifest",
        manifest,
        "--live",
        "--scene",
        "main-overview",
        "--title",
        "Main Workspace",
        "--image",
        `Default View|Startup workspace layout.|${URL_A}`,
      ],
      { env },
    );
    assert.equal(liveWrite.status, 0, liveWrite.stderr);
    const liveState = readState();
    assert.ok(liveState.calls.some((c) => c[0] === "issue" && c[1] === "edit" && c[2] === "42"));
    assert.match(liveState.editedBody, /<!-- SCENE_START:main-overview -->/);

    const qaWrite = runCli(
      [
        "--manifest",
        manifest,
        "--qa-checked",
        "--scene",
        "main-overview",
        "--title",
        "Main Workspace",
        "--image",
        `Default View|Startup workspace layout.|${URL_B}`,
      ],
      { env },
    );
    assert.equal(qaWrite.status, 0, qaWrite.stderr);
    const state = readState();
    assert.match(state.editedBody, /\*\*Default View\*\*: Startup workspace layout\./);
    assert.match(state.editedBody, new RegExp(URL_B));
  });
});

test("auto-infers --repo from gh repo view and falls back to git remote origin", () => {
  withTempDir((dir) => {
    const { env: envGh, readState: readGh } = setupFakeBin(dir, {
      ghRepo: "org-one/sample-gui",
      initialBody: "# Board\n",
    });
    const res1 = runCli(
      [
        "--issue",
        "77",
        "--qa-checked",
        "--scene",
        "home",
        "--title",
        "Home",
        "--image",
        `Landing|Clean startup view.|${URL_A}`,
      ],
      { env: envGh },
    );
    assert.equal(res1.status, 0, res1.stderr);
    const edit1 = readGh().calls.find((c) => c[0] === "issue" && c[1] === "edit");
    assert.ok(edit1.includes("org-one/sample-gui"), `expected inferred repo in ${edit1}`);

    const dir2 = join(dir, "fallback");
    mkdirSync(dir2, { recursive: true });
    const { env: envGit, readState: readGit } = setupFakeBin(dir2, {
      ghRepoFails: true,
      gitOrigin: "git@github.com:org-two/another-app.git",
      initialBody: "# Board\n",
    });
    const res2 = runCli(
      [
        "--issue",
        "88",
        "--qa-checked",
        "--scene",
        "home",
        "--title",
        "Home",
        "--image",
        `Landing|Clean startup view.|${URL_A}`,
      ],
      { env: envGit },
    );
    assert.equal(res2.status, 0, res2.stderr);
    const edit2 = readGit().calls.find((c) => c[0] === "issue" && c[1] === "edit");
    assert.ok(edit2.includes("org-two/another-app"), `expected git fallback repo in ${edit2}`);
  });
});

test("hub-and-boards resolves --board and protects hub issue when --board is omitted", () => {
  withTempDir((dir) => {
    const manifest = join(dir, "visual-manifest.toml");
    writeFileSync(
      manifest,
      `schema_version = 1
[visual_status]
carrier = "issue"
issue_title = "[Visual Status]"
issue_number = 100
mode = "hub-and-boards"

[[visual_boards]]
id = "shell"
name = "Shell Workspace"
issue_number = 101

[[visual_boards]]
id = "settings"
name = "Settings"
issue_number = 102
`,
      "utf8",
    );

    const missingBoard = runCli([
      "--manifest",
      manifest,
      "--dry-run",
      "--scene",
      "s1",
      "--title",
      "Shell",
      "--image",
      `Main|Main window.|${URL_A}`,
    ]);
    assert.notEqual(missingBoard.status, 0);
    assert.match(missingBoard.stderr, /--board/);

    const okBoard = runCli([
      "--manifest",
      manifest,
      "--board",
      "settings",
      "--dry-run",
      "--scene",
      "s2",
      "--title",
      "Settings Panel",
      "--image",
      `General|General preferences page.|${URL_A}`,
    ]);
    assert.equal(okBoard.status, 0, okBoard.stderr);
    assert.match(okBoard.stdout, /#102/);
  });
});

test("blocks pure-display noise, non-attachment URLs, identical pair URLs, and duplicate board URLs", () => {
  withTempDir(() => {
    const noiseCases = [
      ["<details> tag", "--title", "<details>Main</details>", /details/i],
      ["Lavapipe", "--title", "Lavapipe Main View", /environment noise/i],
      ["PR number", "--title", "Main PR #123", /PR or Spec/i],
      ["Spec number", "--title", "Spec #45 Overview", /PR or Spec/i],
      ["ISO date", "--title", "Overview 2026-12-15", /ISO date/i],
    ];
    for (const [label, flag, val, pattern] of noiseCases) {
      const res = runCli([
        "--issue",
        "10",
        "--dry-run",
        "--scene",
        "s1",
        flag,
        val,
        "--image",
        `View|Clean view.|${URL_A}`,
      ]);
      assert.notEqual(res.status, 0, `${label} should be rejected`);
      assert.match(res.stderr, pattern, `${label} stderr mismatch: ${res.stderr}`);
    }

    const badUrl = runCli([
      "--issue",
      "10",
      "--dry-run",
      "--scene",
      "s1",
      "--title",
      "Clean",
      "--image",
      "View|Clean view.|https://example.com/pic.webp",
    ]);
    assert.notEqual(badUrl.status, 0);
    assert.match(badUrl.stderr, /user-attachments/i);

    const samePair = runCli([
      "--issue",
      "10",
      "--dry-run",
      "--scene",
      "s1",
      "--title",
      "Clean",
      "--image-pair",
      `Split View|Side by side.|${URL_A}|${URL_A}`,
    ]);
    assert.notEqual(samePair.status, 0);
    assert.match(samePair.stderr, /identical/i);

    const dupInBlock = runCli([
      "--issue",
      "10",
      "--dry-run",
      "--scene",
      "s1",
      "--title",
      "Clean",
      "--image",
      `First|First state.|${URL_A}`,
      "--image",
      `Second|Second state.|${URL_A}`,
    ]);
    assert.notEqual(dupInBlock.status, 0);
    assert.match(dupInBlock.stderr, /Duplicate media URLs/i);
  });
});

test("supports bilingual formatting (--lang zh|en & auto-detect), custom --platforms, and bilingual in-place replacement", () => {
  withTempDir((dir) => {
    const zhBody = [
      "<!-- SCENE_START:split -->",
      "## \u5206\u5C4F\u5E03\u5C40",
      "",
      "**\u5355\u56FE\u6837\u4F8B**\uFF1A\u539F\u59CB\u8BF4\u660E\u3002",
      "",
      `![\u5355\u56FE\u6837\u4F8B](${URL_A})`,
      "",
      "**\u5DE6\u53F3\u5206\u5C4F**\uFF1A\u53CC\u5E73\u53F0\u5E03\u5C40\u5BF9\u6BD4\u3002",
      "",
      "| Windows | Linux |",
      "| :---: | :---: |",
      `| ![\u5DE6\u53F3\u5206\u5C4F - Windows](${URL_B}) | ![\u5DE6\u53F3\u5206\u5C4F - Linux](${URL_C}) |`,
      "",
      "**\u5207\u6362\u5F55\u5C4F\uFF08Windows\uFF09**\uFF1A\u52A8\u6001\u6F14\u793A\u3002",
      "",
      URL_D,
      "",
      "**\u5207\u6362\u5F55\u5C4F\uFF08Linux\uFF09**\uFF1A\u52A8\u6001\u6F14\u793A\u3002",
      "",
      URL_E,
      "<!-- SCENE_END:split -->",
      "",
    ].join("\n");

    const { env: envZh, readState: readZh } = setupFakeBin(dir, { initialBody: zhBody });
    const repZh = runCli(
      [
        "--issue",
        "55",
        "--qa-checked",
        "--replace-image",
        `\u5355\u56FE\u6837\u4F8B||${URL_F}`,
        "--replace-image-win",
        `\u5DE6\u53F3\u5206\u5C4F||https://github.com/user-attachments/assets/77777777-7777-7777-7777-777777777777`,
        "--replace-video-pair",
        `\u5207\u6362\u5F55\u5C4F||https://github.com/user-attachments/assets/88888888-8888-8888-8888-888888888888|https://github.com/user-attachments/assets/99999999-9999-9999-9999-999999999999`,
      ],
      { env: envZh },
    );
    assert.equal(repZh.status, 0, repZh.stderr);
    const updatedZh = readZh().editedBody;
    assert.match(
      updatedZh,
      new RegExp(`\\*\\*\u5355\u56FE\u6837\u4F8B\\*\\*\uFF1A\u539F\u59CB\u8BF4\u660E\u3002\\n\\n!\\[\u5355\u56FE\u6837\u4F8B\\]\\(${URL_F}\\)`),
    );
    assert.match(updatedZh, /77777777-7777-7777-7777-777777777777/);
    assert.match(updatedZh, /88888888-8888-8888-8888-888888888888/);
    assert.match(updatedZh, /99999999-9999-9999-9999-999999999999/);

    // Explicit --lang zh on ASCII title produces full-width punctuation
    const zhDry = runCli([
      "--issue",
      "55",
      "--dry-run",
      "--lang",
      "zh",
      "--scene",
      "demo",
      "--title",
      "Demo",
      "--video-pair",
      `Playback|Smooth clip.|${URL_A}|${URL_B}`,
    ]);
    assert.equal(zhDry.status, 0, zhDry.stderr);
    assert.match(zhDry.stdout, /\*\*Playback\uFF08Windows\uFF09\*\*\uFF1ASmooth clip\./);

    // Custom platforms + English auto-detect + --replace-image-left / --replace-video-pair + scene upsert
    const dirEn = join(dir, "en");
    mkdirSync(dirEn, { recursive: true });
    const { env: envEn, readState: readEn } = setupFakeBin(dirEn, { initialBody: "# Gallery\n" });
    const createEn = runCli(
      [
        "--issue",
        "56",
        "--qa-checked",
        "--platforms",
        "macOS,Linux",
        "--scene",
        "toolbar",
        "--title",
        "Toolbar States",
        "--image-pair",
        `Split Layout|Two-pane comparison.|${URL_A}|${URL_B}`,
        "--video-pair",
        `Drag Flow|Smooth drag transition.|${URL_C}|${URL_D}`,
      ],
      { env: envEn },
    );
    assert.equal(createEn.status, 0, createEn.stderr);
    const createdEnBody = readEn().editedBody;
    assert.match(createdEnBody, /\| macOS \| Linux \|/);
    assert.match(createdEnBody, /\*\*Split Layout\*\*: Two-pane comparison\./);
    assert.match(createdEnBody, /\*\*Drag Flow \(macOS\)\*\*: Smooth drag transition\./);
    assert.match(createdEnBody, /\*\*Drag Flow \(Linux\)\*\*: Smooth drag transition\./);

    const replaceEn = runCli(
      [
        "--issue",
        "56",
        "--qa-checked",
        "--platforms",
        "macOS,Linux",
        "--replace-image-left",
        `Split Layout||${URL_E}`,
        "--replace-video-pair",
        `Drag Flow||${URL_F}|https://github.com/user-attachments/assets/aaaaaaaa-aaaa-aaaa-aaaa-aaaaaaaaaaaa`,
      ],
      { env: envEn },
    );
    assert.equal(replaceEn.status, 0, replaceEn.stderr);
    const replacedEnBody = readEn().editedBody;
    assert.match(replacedEnBody, new RegExp(`!\\[Split Layout - macOS\\]\\(${URL_E}\\)`));
    assert.match(replacedEnBody, new RegExp(`!\\[Split Layout - Linux\\]\\(${URL_B}\\)`));
    assert.match(replacedEnBody, new RegExp(URL_F));
    assert.match(replacedEnBody, /aaaaaaaa-aaaa-aaaa-aaaa-aaaaaaaaaaaa/);
  });
});

test("parseManifest supports TOML single-quoted strings and rejects invalid mode values", () => {
  withTempDir((dir) => {
    const singleQuotedManifest = join(dir, "single-quoted.toml");
    writeFileSync(
      singleQuotedManifest,
      `schema_version = 1
[visual_status]
carrier = 'issue'
issue_title = '[Visual Status]'
issue_number = 200
mode = 'hub-and-boards'

[[visual_boards]]
id = 'canvas'
name = 'Canvas View'
issue_number = 201
`,
      "utf8",
    );

    const okRes = runCli([
      "--manifest",
      singleQuotedManifest,
      "--board",
      "canvas",
      "--dry-run",
      "--scene",
      "zoom",
      "--title",
      "Zoom Controls",
      "--image",
      `Default Zoom|Crisp canvas rendering.|${URL_A}`,
    ]);
    assert.equal(okRes.status, 0, okRes.stderr);
    assert.match(okRes.stdout, /#201/);
    assert.match(okRes.stdout, /Canvas View/);

    const badModes = [
      ["typo double-quoted", 'mode = "hub-and-board"'],
      ["unknown single-quoted", "mode = 'multi-board'"],
      ["empty string", 'mode = ""'],
      ["unquoted token", "mode = single-board"],
    ];
    for (const [label, modeLine] of badModes) {
      const badManifest = join(dir, `bad-${label.replace(/\s+/g, "-")}.toml`);
      writeFileSync(
        badManifest,
        `schema_version = 1
[visual_status]
issue_title = "[Visual Status]"
issue_number = 42
${modeLine}
`,
        "utf8",
      );
      const res = runCli([
        "--manifest",
        badManifest,
        "--dry-run",
        "--scene",
        "s1",
        "--title",
        "Main",
        "--image",
        `View|Clean view.|${URL_A}`,
      ]);
      assert.notEqual(res.status, 0, `${label} should fail`);
      assert.match(res.stderr, /Invalid \[visual_status\]\.mode/, `${label} stderr mismatch: ${res.stderr}`);
    }
  });
});

test("parsePlatforms rejects platform labels with pure-display noise", () => {
  const badPlatformCases = [
    ["Win2025", "Win2025,Linux", /environment noise/i],
    ["Lavapipe", "Windows,Lavapipe", /environment noise/i],
    ["details tag", "<details>,Linux", /details/i],
    ["PR ref", "Windows,PR #12", /PR or Spec/i],
    ["ISO date", "2026-12-15,Linux", /ISO date/i],
  ];
  for (const [label, platformsArg, pattern] of badPlatformCases) {
    const res = runCli([
      "--issue",
      "10",
      "--dry-run",
      "--platforms",
      platformsArg,
      "--scene",
      "s1",
      "--title",
      "Clean",
      "--image-pair",
      `Split|Side by side.|${URL_A}|${URL_B}`,
    ]);
    assert.notEqual(res.status, 0, `${label} should be rejected`);
    assert.match(res.stderr, pattern, `${label} stderr mismatch: ${res.stderr}`);
  }
});

test("sync-visual-board.mjs source is 100% pure ASCII", () => {
  const buf = readFileSync(SCRIPT_PATH);
  for (let i = 0; i < buf.length; i += 1) {
    assert.ok(buf[i] < 128, `Non-ASCII byte 0x${buf[i].toString(16)} at offset ${i}`);
  }
});

test("supports adaptive N-platform layout (1 single, 2-3 table, 4+ stacked) and stacked videos", () => {
  // 1 platform -> single image, no table
  const one = runCli([
    "--issue",
    "10",
    "--dry-run",
    "--platforms",
    "macOS",
    "--scene",
    "s1",
    "--title",
    "Single Platform",
    "--image-multi",
    `Home|Clean startup view.|${URL_A}`,
  ]);
  assert.equal(one.status, 0, one.stderr);
  assert.match(one.stdout, /\*\*Home \(macOS\)\*\*: Clean startup view\./);
  assert.match(one.stdout, new RegExp(`!\\[Home \\(macOS\\)\\]\\(${URL_A}\\)`));
  assert.doesNotMatch(one.stdout, /\| :---: \|/);

  // 3 platforms -> 3-column side-by-side table
  const three = runCli([
    "--issue",
    "10",
    "--dry-run",
    "--platforms",
    "Windows,Linux,macOS",
    "--scene",
    "s3",
    "--title",
    "Three Platforms",
    "--image-multi",
    `Workspace|Side-by-side across three OSes.|${URL_A}|${URL_B}|${URL_C}`,
  ]);
  assert.equal(three.status, 0, three.stderr);
  assert.match(three.stdout, /\| Windows \| Linux \| macOS \|/);
  assert.match(three.stdout, /\| :---: \| :---: \| :---: \|/);

  // 4 platforms -> vertically stacked images + stacked videos
  const four = runCli([
    "--issue",
    "10",
    "--dry-run",
    "--platforms",
    "Windows,Linux,macOS,Android",
    "--scene",
    "s4",
    "--title",
    "Four Platforms",
    "--image-multi",
    `Dashboard|Stacked across four platforms.|${URL_A}|${URL_B}|${URL_C}|${URL_D}`,
    "--video-multi",
    `Scroll Flow|Smooth scrolling.|${URL_E}|${URL_F}`,
  ]);
  assert.equal(four.status, 0, four.stderr);
  assert.doesNotMatch(four.stdout, /\| Windows \| Linux \| macOS \| Android \|/);
  assert.match(four.stdout, /\*\*Windows\*\*\n\n!\[Dashboard - Windows\]/);
  assert.match(four.stdout, /\*\*Android\*\*\n\n!\[Dashboard - Android\]/);
  assert.match(four.stdout, /\*\*Scroll Flow \(Windows\)\*\*: Smooth scrolling\.\n\nhttps:\/\/github\.com\/user-attachments\/assets\/55555555/);
  assert.match(four.stdout, /\*\*Scroll Flow \(Linux\)\*\*: Smooth scrolling\.\n\nhttps:\/\/github\.com\/user-attachments\/assets\/66666666/);
});

test("anchor self-discovery finds existing board or auto-creates new issue without editing manifest", () => {
  withTempDir((dir) => {
    const manifestContent = `schema_version = 2
platforms = ["windows", "linux", "macos"]

[capture]
artifact_source = "release"
coverage_check_cmd = "node scripts/check-coverage.mjs"

[visual_status]
carrier = "issue"
issue_title = "[Visual Status]"
mode = "hub-and-boards"
label = "visual-board"
regression_issue_title = "[Visual Regression]"
regression_label = "visual-regression"

[[visual_boards]]
id = "shell"
name = "Shell Workspace"
watch_paths = ["crates/shell/**"]

[[visual_boards]]
id = "editor"
name = "Editor"
watch_paths = ["crates/editor/**"]

[[surfaces]]
id = "main-shell"
board = "shell"
name = "Main Shell"
`;
    const manifest = join(dir, "visual-manifest.toml");
    writeFileSync(manifest, manifestContent, "utf8");

    const { env, readState } = setupFakeBin(dir, {
      issues: [
        {
          number: 301,
          title: "[Visual Status] Shell Workspace",
          labels: ["visual-board"],
          body: "<!-- visual-board-id: shell -->\n\n# Shell Workspace\n",
          url: "https://github.com/acme/demo-app/issues/301",
          state: "OPEN",
        },
      ],
      nextIssueNumber: 400,
    });

    // Existing board discovered by anchor
    const resExisting = runCli(
      [
        "--manifest",
        manifest,
        "--board",
        "shell",
        "--scene",
        "main-shell",
        "--title",
        "Main Shell",
        "--image",
        `Startup|Ready.|${URL_A}`,
      ],
      { env },
    );
    assert.equal(resExisting.status, 0, resExisting.stderr);
    const state1 = readState();
    assert.equal(state1.created.length, 0);
    assert.match(state1.editedByNumber["301"], /<!-- visual-board-id: shell -->/);
    assert.match(state1.editedByNumber["301"], new RegExp(URL_A));

    // Missing board auto-created with hidden anchor
    const resCreate = runCli(
      [
        "--manifest",
        manifest,
        "--board",
        "editor",
        "--scene",
        "editor-main",
        "--title",
        "Editor View",
        "--image",
        `Code|Syntax highlighted.|${URL_B}`,
      ],
      { env },
    );
    assert.equal(resCreate.status, 0, resCreate.stderr);
    const state2 = readState();
    assert.equal(state2.created.length, 1);
    assert.equal(state2.created[0].number, 400);
    assert.match(state2.editedByNumber["400"], /<!-- visual-board-id: editor -->/);
    assert.equal(readFileSync(manifest, "utf8"), manifestContent, "manifest file must never be mutated");
  });
});

test("supports anomaly alerting, clearing on ok, hub anomaly summary, and regression tracker payload", () => {
  withTempDir((dir) => {
    const manifest = join(dir, "visual-manifest.toml");
    writeFileSync(
      manifest,
      `schema_version = 2
platforms = ["windows", "linux"]

[visual_status]
carrier = "issue"
issue_title = "[Visual Status]"
issue_number = 200
mode = "hub-and-boards"
label = "visual-board"
regression_issue_title = "[Visual Regression]"
regression_label = "visual-regression"

[[visual_boards]]
id = "compare"
name = "Image Compare"
`,
      "utf8",
    );

    const { env, readState } = setupFakeBin(dir, {
      issues: [
        {
          number: 200,
          title: "[Visual Status]",
          labels: ["visual-board"],
          body: "<!-- visual-hub -->\n\n# [Visual Status]\n",
          url: "https://github.com/acme/demo-app/issues/200",
          state: "OPEN",
        },
        {
          number: 201,
          title: "[Visual Status] Image Compare",
          labels: ["visual-board"],
          body: [
            "<!-- visual-board-id: compare -->",
            "",
            "<!-- SCENE_START:cmp -->",
            "## Image Compare",
            "",
            "**Diff View**: Side-by-side compare panel.",
            "",
            `![Diff View](${URL_A})`,
            "<!-- SCENE_END:cmp -->",
            "",
          ].join("\n"),
          url: "https://github.com/acme/demo-app/issues/201",
          state: "OPEN",
        },
      ],
      nextIssueNumber: 600,
    });

    // Replace with anomaly + sync hub + sync regression tracker
    const resAnomaly = runCli(
      [
        "--manifest",
        manifest,
        "--board",
        "compare",
        "--status",
        "anomaly",
        "--anomaly-reason",
        "Stuck waiting for first frame",
        "--replace-image",
        `Diff View||${URL_B}`,
        "--sync-hub",
        "--sync-regression-issue",
      ],
      { env },
    );
    assert.equal(resAnomaly.status, 0, resAnomaly.stderr);
    const state1 = readState();
    assert.match(state1.editedByNumber["201"], /<!-- visual-anomaly: diff-view \| Stuck waiting for first frame -->/);
    assert.match(state1.editedByNumber["201"], /Stuck waiting for first frame/);
    assert.match(state1.editedByNumber["200"], /https:\/\/github\.com\/acme\/demo-app\/issues\/201/);
    assert.match(state1.editedByNumber["200"], /Total anomalies: 1/);
    assert.equal(state1.created.length, 1);
    assert.equal(state1.created[0].number, 600);
    assert.match(state1.created[0].body, /<!-- visual-regression-tracker -->/);
    assert.match(state1.created[0].body, /Stuck waiting for first frame/);

    // Clear anomaly with --status ok and re-sync hub + regression tracker
    const resClear = runCli(
      [
        "--manifest",
        manifest,
        "--board",
        "compare",
        "--status",
        "ok",
        "--replace-image",
        `Diff View||${URL_C}`,
        "--sync-hub",
        "--sync-regression-issue",
      ],
      { env },
    );
    assert.equal(resClear.status, 0, resClear.stderr);
    const state2 = readState();
    assert.doesNotMatch(state2.editedByNumber["201"], /visual-anomaly:/);
    assert.match(state2.editedByNumber["200"], /Total anomalies: 0/);
    assert.match(state2.editedByNumber["600"], /No active visual anomalies detected\./);
  });
});

test("--ci-report batch-syncs boards (auto-create + N-platform table), hub anomaly counts, and regression tracker", () => {
  withTempDir((dir) => {
    const helpRes = runCli(["--help"]);
    assert.equal(helpRes.status, 0, helpRes.stderr);
    assert.match(helpRes.stdout, /--ci-report/);

    const manifest = join(dir, "visual-manifest.toml");
    writeFileSync(
      manifest,
      `schema_version = 2
platforms = ["windows", "linux"]

[visual_status]
carrier = "issue"
issue_title = "[Visual Status]"
mode = "hub-and-boards"
label = "visual-board"
regression_issue_title = "[Visual Regression]"
regression_label = "visual-regression"

[[visual_boards]]
id = "shell"
name = "Shell Workspace"

[[visual_boards]]
id = "settings"
name = "Settings"
`,
      "utf8",
    );

    const { env, readState } = setupFakeBin(dir, {
      ghRepo: "acme/demo-app",
      issues: [
        {
          number: 300,
          title: "[Visual Status]",
          labels: ["visual-board"],
          body: "<!-- visual-hub -->\n\n# [Visual Status]\n",
          url: "https://github.com/acme/demo-app/issues/300",
          state: "OPEN",
        },
        {
          number: 301,
          title: "[Visual Status] Shell Workspace",
          labels: ["visual-board"],
          body: "<!-- visual-board-id: shell -->\n\n# Shell Workspace\n",
          url: "https://github.com/acme/demo-app/issues/301",
          state: "OPEN",
        },
      ],
      nextIssueNumber: 700,
    });

    // Run 1: shell has 2-platform media (healthy), settings is auto-created with an anomaly and no uploaded media
    const reportPath1 = join(dir, "publish-report-1.json");
    writeFileSync(
      reportPath1,
      JSON.stringify({
        repo: "acme/demo-app",
        manifest,
        platforms: ["windows", "linux"],
        watermark: "sha-111",
        regression_issue_title: "[Visual Regression]",
        reports: [
          {
            platform: "windows",
            board_id: "shell",
            board_name: "Shell Workspace",
            status: "ok",
            issues: [],
            media: [{ kind: "image", file: "main_view.webp" }],
          },
          {
            platform: "linux",
            board_id: "shell",
            board_name: "Shell Workspace",
            status: "ok",
            issues: [],
            media: [{ kind: "image", file: "main_view.webp" }],
          },
          {
            platform: "linux",
            board_id: "settings",
            board_name: "Settings",
            status: "error",
            issues: ["driver-exit-nonzero:2"],
            media: [],
          },
        ],
        attachments: {
          "windows/shell/main_view.webp": URL_A,
          "linux/shell/main_view.webp": URL_B,
        },
      }),
      "utf8",
    );

    const res1 = runCli(["--manifest", manifest, "--ci-report", reportPath1], { env });
    assert.equal(res1.status, 0, res1.stderr);
    const s1 = readState();
    assert.match(s1.editedByNumber["301"], /\| windows \| linux \|/);
    assert.match(s1.editedByNumber["301"], new RegExp(URL_A));
    assert.match(s1.editedByNumber["301"], new RegExp(URL_B));
    // Auto-created settings board (#700) and regression tracker (#701)
    assert.equal(s1.created.length, 2);
    assert.match(s1.editedByNumber["700"], /<!-- visual-board-id: settings -->/);
    assert.match(s1.editedByNumber["700"], /driver-exit-nonzero:2/);
    assert.match(s1.editedByNumber["300"], /Total anomalies: 1/);
    assert.match(s1.created[1].body, /<!-- visual-regression-tracker -->/);
    assert.match(s1.created[1].body, /driver-exit-nonzero:2/);

    // Run 2: settings recovers with healthy media -> anomaly cleared
    const reportPath2 = join(dir, "publish-report-2.json");
    writeFileSync(
      reportPath2,
      JSON.stringify({
        repo: "acme/demo-app",
        manifest,
        platforms: ["windows", "linux"],
        watermark: "sha-222",
        reports: [
          {
            platform: "linux",
            board_id: "settings",
            board_name: "Settings",
            status: "ok",
            issues: [],
            media: [{ kind: "image", file: "settings_panel.webp" }],
          },
        ],
        attachments: {
          "linux/settings/settings_panel.webp": URL_C,
        },
      }),
      "utf8",
    );

    const res2 = runCli(["--manifest", manifest, "--ci-report", reportPath2], { env });
    assert.equal(res2.status, 0, res2.stderr);
    const s2 = readState();
    assert.doesNotMatch(s2.editedByNumber["700"], /visual-anomaly:/);
    assert.match(s2.editedByNumber["700"], new RegExp(URL_C));
    assert.match(s2.editedByNumber["300"], /Total anomalies: 0/);
    assert.match(s2.editedByNumber["701"], /No active visual anomalies detected\./);
  });
});
test("--ci-report pairs matching light and dark captures into side-by-side table on single-platform boards", () => {
  const tmpDir = mkdtempSync(join(tmpdir(), "visual-board-theme-"));
  const manifestPath = join(tmpDir, "visual-manifest.toml");
  const reportPath = join(tmpDir, "publish-report.json");
  writeFileSync(
    manifestPath,
    [
      'schema_version = 2',
      'platforms = ["windows"]',
      'themes = ["light", "dark"]',
      '',
      '[visual_status]',
      'mode = "hub-and-boards"',
      '',
      '[[visual_boards]]',
      'id = "installer-wizard"',
      'name = "Wizard Core"',
    ].join("\n"),
    "utf8",
  );
  const lightUrl = "https://github.com/user-attachments/assets/aaaaaaaa-aaaa-4aaa-8aaa-aaaaaaaaaaaa";
  const darkUrl = "https://github.com/user-attachments/assets/bbbbbbbb-bbbb-4bbb-8bbb-bbbbbbbbbbbb";
  writeFileSync(
    reportPath,
    JSON.stringify({
      repo: "example/app",
      manifest: manifestPath,
      platforms: ["windows"],
      reports: [
        {
          platform: "windows",
          board_id: "installer-wizard",
          board_name: "Wizard Core",
          status: "ok",
          issues: [],
          media: [
            { kind: "image", file: "welcome_light.webp" },
            { kind: "image", file: "welcome_dark.webp" },
          ],
        },
      ],
      attachments: {
        "windows/installer-wizard/welcome_light.webp": lightUrl,
        "windows/installer-wizard/welcome_dark.webp": darkUrl,
      },
    }),
    "utf8",
  );

  const res = spawnSync(process.execPath, [SCRIPT_PATH, "--manifest", manifestPath, "--ci-report", reportPath, "--lang", "zh", "--dry-run"], { encoding: "utf8" });
  assert.equal(res.status, 0, res.stderr);
  assert.match(res.stdout, /\| 浅色（Light） \| 深色（Dark） \|/);
  assert.ok(res.stdout.includes(lightUrl), "should include light image URL");
  assert.ok(res.stdout.includes(darkUrl), "should include dark image URL");
});

test("default discussion carrier auto-enables Discussions, uses category fallback, creates board/hub Discussions, and skips empty regression issue", () => {
  withTempDir((dir) => {
    const manifest = join(dir, "visual-manifest.toml");
    writeFileSync(
      manifest,
      `schema_version = 2
platforms = ["windows", "linux"]

[visual_status]
issue_title = "[Visual Status]"
mode = "hub-and-boards"
regression_issue_title = "[Visual Regression]"

[[visual_boards]]
id = "shell"
name = "Shell Workspace"
`,
      "utf8",
    );

    const { env, readState } = setupFakeBin(dir, {
      ghRepo: "acme/demo-app",
      hasDiscussionsEnabled: false,
    });

    const res = runCli(
      [
        "--manifest",
        manifest,
        "--board",
        "shell",
        "--scene",
        "main-overview",
        "--title",
        "Main Overview",
        "--image-pair",
        `Startup|Main startup layout.|${URL_A}|${URL_B}`,
        "--sync-hub",
        "--sync-regression-issue",
      ],
      { env },
    );
    assert.equal(res.status, 0, res.stderr);

    const s = readState();
    assert.equal(s.hasDiscussionsEnabled, true, "should auto-enable Discussions");
    assert.equal(s.created.length, 0, "should create ZERO issues when carrier is discussion and anomalies == 0");
    assert.equal(s.createdDiscussions.length, 2, "should create 1 board discussion and 1 hub discussion");
    const boardDisc = s.discussions.find((d) => d.body.includes("<!-- visual-board-id: shell -->"));
    const hubDisc = s.discussions.find((d) => d.body.includes("<!-- visual-hub -->"));
    assert.ok(boardDisc, "board discussion should exist");
    assert.ok(hubDisc, "hub discussion should exist");
    assert.equal(boardDisc.category.name, "Show and tell", "should fall back to Show and tell when Visual Boards category is absent");
    assert.match(hubDisc.body, new RegExp(`https://github\\.com/acme/demo-app/discussions/${boardDisc.number}`));
    assert.match(hubDisc.body, /Total anomalies: 0/);
  });
});

test("regression tracker issue auto-opens on anomaly, auto-closes when cleared, and auto-reopens on new anomaly", () => {
  withTempDir((dir) => {
    const manifest = join(dir, "visual-manifest.toml");
    writeFileSync(
      manifest,
      `schema_version = 2
platforms = ["windows"]

[visual_status]
issue_title = "[Visual Status]"
mode = "hub-and-boards"
regression_issue_title = "[Visual Regression]"

[[visual_boards]]
id = "shell"
name = "Shell Workspace"
`,
      "utf8",
    );

    const { env, readState } = setupFakeBin(dir, { ghRepo: "acme/demo-app" });

    // 1. Report an anomaly -> creates [Visual Regression] issue linking to the Discussion
    const r1 = runCli(
      [
        "--manifest",
        manifest,
        "--board",
        "shell",
        "--status",
        "anomaly",
        "--anomaly-reason",
        "blank-black frame",
        "--scene",
        "s1",
        "--title",
        "Main",
        "--image",
        `Home|Home view.|${URL_A}`,
        "--sync-regression-issue",
      ],
      { env },
    );
    assert.equal(r1.status, 0, r1.stderr);
    let s = readState();
    assert.equal(s.created.length, 1, "should create regression tracker issue on first anomaly");
    const regNum = s.created[0].number;
    assert.equal(s.created[0].state, "OPEN");
    assert.match(s.created[0].body, /https:\/\/github\.com\/acme\/demo-app\/discussions\//);
    assert.match(s.created[0].body, /blank-black frame/);

    // 2. Clear anomaly -> updates body and auto-closes [Visual Regression]
    const r2 = runCli(
      [
        "--manifest",
        manifest,
        "--board",
        "shell",
        "--status",
        "ok",
        "--scene",
        "s1",
        "--title",
        "Main",
        "--image",
        `Home|Home view.|${URL_B}`,
        "--sync-regression-issue",
      ],
      { env },
    );
    assert.equal(r2.status, 0, r2.stderr);
    s = readState();
    assert.equal(s.closedIssues.length, 1, "should auto-close regression tracker when anomalies drop to 0");
    assert.equal(s.closedIssues[0].number, regNum);
    assert.equal(s.closedIssues[0].reason, "completed");

    // 3. New anomaly -> auto-reopens [Visual Regression]
    const r3 = runCli(
      [
        "--manifest",
        manifest,
        "--board",
        "shell",
        "--status",
        "anomaly",
        "--anomaly-reason",
        "stuck loading",
        "--scene",
        "s1",
        "--title",
        "Main",
        "--image",
        `Home|Home view.|${URL_C}`,
        "--sync-regression-issue",
      ],
      { env },
    );
    assert.equal(r3.status, 0, r3.stderr);
    s = readState();
    assert.deepEqual(s.reopenedIssues, [regNum], "should auto-reopen regression tracker when new anomaly occurs");
    assert.match(s.editedByNumber[String(regNum)], /stuck loading/);
  });
});

test("--migrate-issues-to-discussions migrates boards and hub, rewrites hub links, closes old issues, and auto-closes 0-anomaly regression issue", () => {
  withTempDir((dir) => {
    const manifest = join(dir, "visual-manifest.toml");
    writeFileSync(
      manifest,
      `schema_version = 2
[visual_status]
mode = "hub-and-boards"
[[visual_boards]]
id = "shell"
name = "Shell Workspace"
`,
      "utf8",
    );

    const { env, readState } = setupFakeBin(dir, {
      ghRepo: "acme/demo-app",
      hasDiscussionsEnabled: false,
      issues: [
        {
          number: 10,
          title: "[Visual Status]",
          labels: ["visual-board"],
          body: "<!-- visual-hub -->\n\n| Module | Board | Anomalies |\n| Shell | https://github.com/acme/demo-app/issues/11 | 0 |\n",
          url: "https://github.com/acme/demo-app/issues/10",
          state: "OPEN",
        },
        {
          number: 11,
          title: "[Visual Status] Shell Workspace",
          labels: ["visual-board"],
          body: `<!-- visual-board-id: shell -->\n\n# Shell Workspace\n\n![Home](${URL_A})\n`,
          url: "https://github.com/acme/demo-app/issues/11",
          state: "OPEN",
        },
        {
          number: 12,
          title: "[Visual Regression]",
          labels: ["visual-regression"],
          body: "<!-- visual-regression-tracker -->\n\nNo active visual anomalies detected.\n",
          url: "https://github.com/acme/demo-app/issues/12",
          state: "OPEN",
        },
        {
          number: 13,
          title: "feat: real engineering issue",
          labels: ["enhancement"],
          body: "Keep this open.",
          url: "https://github.com/acme/demo-app/issues/13",
          state: "OPEN",
        },
      ],
    });

    const res = runCli(["--manifest", manifest, "--migrate-issues-to-discussions"], { env });
    assert.equal(res.status, 0, res.stderr);

    const s = readState();
    assert.equal(s.hasDiscussionsEnabled, true);
    assert.equal(s.createdDiscussions.length, 2, "should create 1 board discussion and 1 hub discussion");
    const boardDisc = s.discussions.find((d) => d.body.includes("<!-- visual-board-id: shell -->"));
    const hubDisc = s.discussions.find((d) => d.body.includes("<!-- visual-hub -->"));
    assert.ok(boardDisc);
    assert.ok(hubDisc);
    assert.match(hubDisc.body, new RegExp(`https://github\\.com/acme/demo-app/discussions/${boardDisc.number}`));
    assert.doesNotMatch(hubDisc.body, /\/issues\/11\b/);

    // Old visual-board issues (#10, #11) closed as "not planned", empty regression (#12) closed as "completed", real issue (#13) untouched!
    assert.deepEqual(
      s.closedIssues.map((c) => `${c.number}:${c.reason}`).sort(),
      ["10:not planned", "11:not planned", "12:completed"],
    );
    const realIssue = s.issues.find((i) => i.number === 13);
    assert.equal(realIssue.state, "OPEN");
  });
});

