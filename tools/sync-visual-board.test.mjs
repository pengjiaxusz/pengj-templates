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

function setupFakeBin(dir, { ghRepo = "acme/demo-app", ghRepoFails = false, gitOrigin = "", initialBody = "" } = {}) {
  const binDir = join(dir, "bin");
  const statePath = join(dir, "gh-state.json");
  const bodyPath = join(dir, "issue-body.md");
  writeFileSync(bodyPath, initialBody, "utf8");
  writeFileSync(statePath, JSON.stringify({ calls: [], editedBody: null }), "utf8");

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
if (args[0] === "issue" && args[1] === "view") {
  writeFileSync(statePath, JSON.stringify(state), "utf8");
  process.stdout.write(readFileSync(bodyPath, "utf8"));
  process.exit(0);
}
if (args[0] === "issue" && args[1] === "edit") {
  const bodyIdx = args.indexOf("--body");
  if (bodyIdx !== -1 && args[bodyIdx + 1] !== undefined) {
    state.editedBody = args[bodyIdx + 1];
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

test("--qa-checked is required for writes and exempted for --dry-run", () => {
  withTempDir((dir) => {
    const manifest = join(dir, "visual-manifest.toml");
    writeFileSync(
      manifest,
      `schema_version = 1\n[visual_status]\nissue_title = "[Visual Status]"\nissue_number = 42\nmode = "single-board"\n`,
      "utf8",
    );
    const { env, readState } = setupFakeBin(dir, { initialBody: "# Visual Status\n" });

    const blocked = runCli(
      [
        "--manifest",
        manifest,
        "--scene",
        "main-overview",
        "--title",
        "Main Workspace",
        "--image",
        `Default View|Startup workspace layout.|${URL_A}`,
      ],
      { env },
    );
    assert.notEqual(blocked.status, 0);
    assert.match(blocked.stderr, /--qa-checked/);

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

    const write = runCli(
      [
        "--manifest",
        manifest,
        "--qa-checked",
        "--scene",
        "main-overview",
        "--title",
        "Main Workspace",
        "--image",
        `Default View|Startup workspace layout.|${URL_A}`,
      ],
      { env },
    );
    assert.equal(write.status, 0, write.stderr);
    const state = readState();
    assert.ok(state.calls.some((c) => c[0] === "issue" && c[1] === "edit" && c[2] === "42"));
    assert.match(state.editedBody, /<!-- SCENE_START:main-overview -->/);
    assert.match(state.editedBody, /\*\*Default View\*\*: Startup workspace layout\./);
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
