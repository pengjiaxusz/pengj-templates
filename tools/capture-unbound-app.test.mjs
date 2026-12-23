import assert from "node:assert/strict";
import { spawnSync } from "node:child_process";
import fs from "node:fs";
import os from "node:os";
import path from "node:path";
import test from "node:test";
import { fileURLToPath } from "node:url";

const __dirname = path.dirname(fileURLToPath(import.meta.url));
const SCRIPT_PATH = path.resolve(
  __dirname,
  "../templates/unbound-ui/.agents/skills/unbound-ui-visual/scripts/capture-unbound-app.mjs",
);

function makeTempDir() {
  return fs.mkdtempSync(path.join(os.tmpdir(), "capture-unbound-test-"));
}

test("capture-unbound-app.mjs source is 100% pure ASCII", () => {
  const src = fs.readFileSync(SCRIPT_PATH, "utf8");
  for (let i = 0; i < src.length; i += 1) {
    assert.ok(
      src.charCodeAt(i) <= 0x7f,
      `Non-ASCII character at index ${i}: ${JSON.stringify(src[i])}`,
    );
  }
});

test("--themes expands dry-run steps per theme with _light / _dark suffixes", () => {
  const outDir = makeTempDir();
  const res = spawnSync(
    process.execPath,
    [
      SCRIPT_PATH,
      "--board-id",
      "shell-chrome",
      "--output-dir",
      outDir,
      "--themes",
      "light,dark",
      "--dry-run",
    ],
    { encoding: "utf8" },
  );
  assert.equal(res.status, 0, res.stderr);
  const report = JSON.parse(res.stdout);
  assert.deepEqual(report.themes, ["light", "dark"]);
  assert.deepEqual(
    report.steps.map((s) => s.output_file),
    ["shell-chrome_default_light.png", "shell-chrome_default_dark.png"],
  );
});

test("explicit --record-seconds appends default flow step when --scenario is omitted", () => {
  const outDir = makeTempDir();
  const res = spawnSync(
    process.execPath,
    [
      SCRIPT_PATH,
      "--board-id",
      "shell-chrome",
      "--output-dir",
      outDir,
      "--record-seconds",
      "4",
      "--dry-run",
    ],
    { encoding: "utf8" },
  );
  assert.equal(res.status, 0, res.stderr);
  const report = JSON.parse(res.stdout);
  assert.deepEqual(
    report.steps.map((s) => [s.kind, s.output_file]),
    [
      ["state", "shell-chrome_default.png"],
      ["flow", "shell-chrome_flow.mp4"],
    ],
  );
});

test("skips interactive/assertion ops with warning + driver-health.json when backend=none, and fails with --strict-actions", () => {
  const outDir = makeTempDir();
  const scenarioPath = path.join(outDir, "scenario.json");
  fs.writeFileSync(
    scenarioPath,
    JSON.stringify({
      board_id: "shell-control-plane",
      settle_ms: 10,
      steps: [
        {
          kind: "state",
          name: "titlebar_context_menu",
          actions: [
            { op: "right_click", target: "titlebar.blank" },
            { op: "assert_visible", role: "menu" },
          ],
        },
        {
          kind: "state",
          name: "devtools_drag",
          actions: [
            { op: "drag", from: "devtools.toolbar.blank", dx: 80, dy: 40 },
            { op: "assert_rect_moved", target: "devtools.window" },
          ],
        },
        {
          kind: "state",
          name: "tabs_overflow",
          actions: [
            { op: "resize", width: 520, height: 640 },
            { op: "assert_visible", label: "Search tabs" },
          ],
        },
      ],
    }),
  );

  // Fake ffmpeg that writes a tiny valid file
  const fakeFfmpeg = path.join(outDir, "fake-ffmpeg.sh");
  fs.writeFileSync(
    fakeFfmpeg,
    "#!/bin/sh\nout=\"\"\nfor arg in \"$@\"; do out=\"$arg\"; done\nprintf 'PNGDATA' > \"$out\"\n",
    { mode: 0o755 },
  );

  const res = spawnSync(
    process.execPath,
    [
      SCRIPT_PATH,
      "--board-id",
      "shell-control-plane",
      "--output-dir",
      outDir,
      "--platform", "windows", "--control-mode",
      "none",
      "--no-launch",
      "--settle-ms",
      "1",
      "--ffmpeg-bin",
      fakeFfmpeg,
      "--scenario",
      scenarioPath,
    ],
    { encoding: "utf8" },
  );
  assert.equal(res.status, 0, res.stderr);
  const report = JSON.parse(res.stdout);
  assert.equal(report.status, "warning");
  assert.ok(
    report.issues.some((i) =>
      i.startsWith("assertion-skipped-no-control-backend:titlebar_context_menu:"),
    ),
    `Expected skipped assertion warning, got: ${JSON.stringify(report.issues)}`,
  );
  assert.ok(
    fs.existsSync(path.join(outDir, "driver-health.json")),
    "driver-health.json must be emitted when assertions are skipped",
  );

  const strictRes = spawnSync(
    process.execPath,
    [
      SCRIPT_PATH,
      "--board-id",
      "shell-control-plane",
      "--output-dir",
      outDir,
      "--platform", "windows", "--control-mode",
      "none",
      "--no-launch",
      "--settle-ms",
      "1",
      "--ffmpeg-bin",
      fakeFfmpeg,
      "--scenario",
      scenarioPath,
      "--strict-actions",
    ],
    { encoding: "utf8" },
  );
  assert.equal(strictRes.status, 1, "strict mode must exit 1 when actions are skipped");
});
