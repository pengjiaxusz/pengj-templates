---
name: qa-accept
description: >-
{% if options["repo_lang"] == "en" %}
  Generic Agent QA acceptance and self-healing workflow across L1/L2 unit tests, L3 headless/GPU rendering, and L3.5 Cloud Desktop Live DevBox (Windows 2025 VDD 1080p / Ubuntu Xvfb :99 with Mesa Lavapipe, live-desktop /screenshot, /uia, /burst-shot, ffmpeg high-compression H.264 MP4 recording, Pillow debug overlays, and hot incremental rebuild). Supports standalone manual mode (sharded sweep → single draft spec → to-tickets, stop for review) and /go /qa-accept (or /qa-accept --auto) Tier-Q full autonomous loop, with zero-damage hardware guardrails, pre-capture sanitization, 6-point Capture-as-QA visual veto gates with auto defect triage, bandwidth-friendly WebP/MP4 gh >= v2.107.0 --attach delivery, and visual-boards gallery delegation.
  Triggers: /qa-accept, qa-accept, qa, visual acceptance, desktop qa, live-desktop qa, self-heal.
{% else %}
  通用 Agent 自动化验收与自愈工作流：串联 L1/L2 单元测试、L3 无头/GPU 渲染回归与 L3.5 云端桌面热机（软光栅实机 / Live DevBox：Windows 2025 VDD 1080p 副屏或 Ubuntu Xvfb :99 + Mesa Lavapipe + live-desktop 实时 /screenshot、/uia 控件树、/burst-shot 连拍、ffmpeg 高压缩 H.264 MP4 录屏、Pillow 调试叠加与热工作区增量重编），支持单独手动模式（分片巡检 → 唯一草稿 Spec 归集 → 拆单停在人工审阅）与 `/go /qa-accept`（或 `/qa-accept --auto`）Q 档全自动闭环，内置物理显卡实机零破坏安全红线、采集前脱敏门禁、6 项采图即 QA 一票否决视觉门禁与自动缺陷分流、省流量 WebP/MP4 `gh >= v2.107.0 --attach` 原生交付及 `visual-boards` 画廊委派规范。
  Triggers: /qa-accept, qa-accept, 自动化验收, 桌面验收, 视觉验收, 批量自愈.
{% endif %}
---

<!-- PENGJ_TEMPLATE_START -->
{% if options["repo_lang"] == "en" %}
# QA Accept — Universal 4-Tier Acceptance, Visual Delivery & Safety Redlines

Verify GUI, windowing, installer, and interactive desktop changes end-to-end across **Cloud Desktop Live DevBox (software-rasterized real OS desktop)** and **Physical GPU Machines (L4 hardware machines)** without false greens, secret leaks, or workspace damage.

## 1. Invocation Modes (Orthogonal Responsibility)

- **Standalone `/qa-accept` (Default Manual Mode)**: Runs the ultra-thin coordinator + serial sharded QA subagents (3–5 batches) + single `Backlog` draft `spec` aggregation + `to-spec` / `to-tickets` splitting, then **stops with tickets ready for human review** (never auto-fixes or merges unless explicitly asked).
- **Combined `/go /qa-accept` (or `/qa-accept --auto`)**: Automatically activates **`go` Tier Q** full autonomous closed loop—extending the same sharded sweep with Adversarial Grill (`Griller ↔ Commander`), `implement-spec` concurrent fixes, unified merge to default branch, post-merge final verification, and QA watermark advancement.

## 2. Universal 5-Stage QA Orchestration Skeleton

1. **Stage 1 — Watermark & Shard Planning**: Inspect the QA watermark, `.github/visual-manifest.toml` scenes, and changed scope, then partition checks into **3–5 serial batches** (keeping subagent session usage bounded and main context ultra-thin).
2. **Stage 2 — Serial Sharded QA Subagent Sweep**: Dispatch fresh-context QA shard subagents sequentially across L1/L2, L3, and L3.5/L4 targets so each batch returns concise defect evidence + artifact pointers without bloating the coordinator.
3. **Stage 3 — Single Draft `spec` Defect Aggregation (Zero Scattered Bare Issues)**: **Never** open separate bare `bug` issues per batch. On the first confirmed defect, open exactly **1** `Backlog` draft `spec` Issue (`spec(<scope>): ...`) and append every subsequent batch's confirmed defects, repro commands, and screenshots in place to that same draft `spec`.
4. **Stage 4 — Spec & Ticket Planning (`to-spec` → `to-tickets`)**: Finalize the draft `spec` and split into vertical, non-overlapping fix tickets (`verify-spec`). **Standalone `/qa-accept` stops here** for human review.
5. **Stage 5 — Autonomous Closure (`go` Tier Q Only)**: Run Adversarial Grill (`Griller ↔ Commander`) before `to-tickets` → execute `implement-spec` parallel fixers with strict file boundaries → unified merge to default branch (bouncing any `main`-drift conflicts back to the owning fixer subagent via `send_message`) → post-merge final verification (reusing a completed subagent where possible) → clean up temporary worktrees/DAGs and advance the QA watermark.

## 3. Physical GPU Machine Zero-Damage Safety Redlines

When executing QA on a **Physical GPU Machine** (e.g., local PC Dagu node) vs a **Cloud Desktop Live DevBox**:
1. **Isolated Worktree Only**: Always run in a dedicated temporary worktree (e.g., `<verify-root>/worktrees/<task>`). **Strictly forbidden** to modify, reset, checkout, or delete files in the user's main working tree or any personal directories.
2. **Shared Target & `bque` Queueing**: Reuse the isolated shared `CARGO_TARGET_DIR` (e.g., `<verify-root>/target/<repo>`) and wrap heavy build/test/probe commands with `bque run --` to avoid CPU/disk contention.
3. **No `sccache` on Windows Shared Target**: Explicitly unset `RUSTC_WRAPPER` (`sccache`) when building on a Windows shared target directory to avoid `os error 206` (command-line / filename length overflow) and cache lock contention.
4. **Physical GPU vs Cloud Software Rasterizer Auto-Switch**: On a Physical GPU Machine, run hardware GPU probes (`UNBOUND_TEST_GPU=gpu`, `UNBOUND_L3_REQUIRED=1`); on a Cloud Desktop Live DevBox without a physical GPU, automatically switch to Mesa Lavapipe software rasterization (`UNBOUND_TEST_GPU=cpu`).
5. **Mandatory Immediate Cleanup**: Immediately delete temporary DAGs and remove temporary QA worktrees/ephemeral artifacts once verification completes.

## 4. Four-Tier Verification Pyramid (Strict Machine Terminology)

Avoid ambiguous "real machine" wording; strictly distinguish **Cloud Desktop Live DevBox** from **Physical GPU Machine (L4)**:

1. **L1 / L2 (Deterministic Logic & Contracts)**: Run unit, integration, and static gate checks via `verify-routing` (`nextest`, `clippy`, `gate`).
2. **L3 (Headless Batch Rendering)**: Run project headless/offscreen rendering suites (Physical GPU Machine or Linux Mesa Lavapipe, `offscreen-test`, `--headless-smoke`, `parity-smoke`) to catch layout, geometry, and state-machine regressions cheaply.
3. **L3.5 (Cloud Desktop Live DevBox — Software-Rasterized Real OS Desktop)**: Primary real-OS desktop verification environment (Windows 2025 + Lavapipe + VDD `1920x1080` secondary monitor, or Ubuntu Xvfb `:99`). Covers real Win32 windowing (maximize/restore/min-size/DWM bounds/cross-monitor 1080p move), focus/flyout Z-order, GUI installer install/uninstall flows, global hotkeys, and interactive visual capture via `live-desktop.yml` (private repo: `<org>/<worker>`; public repo: repo caller → `live-desktop-reusable.yml`).
4. **L4 (Physical GPU Machine — Irreducible Hardware Boundary Only)**: Reserve L4 hardware sign-off strictly for physical GPU vendor driver bugs, hardware video decode (DXVA2/D3D11VA/NVDEC), 120Hz/VRR/HDR feel, real DWM/Mica hardware compositing, and real UAC/Defender prompts. If a UI change has no physical-GPU dependency, explicitly record **"None"** on the L4 checklist.

## 5. L3.5 Cloud Desktop Live DevBox Protocol (`live-desktop`)

1. **Thin Boot, Stay Hot**: Trigger `live-desktop.yml` as a thin fast-boot entry (`runner=windows-2025`, `enable_lavapipe=true`, `enable_vdd=true` adding `1920x1080@60Hz` `\\.\DISPLAY2`, default `transport=auto` (`cloudflared` first with ETag `github-relay` fallback)); do not run builds during boot—once `Session READY`, acquire the worker and run the initial build inside the session via `exec`.
2. **Drive & Capture per `.github/visual-manifest.toml`** with `live_desktop_client.py --repo <owner/repo> --run-id <RUN_ID>`:
   - `wait` → `status` (verify dual monitors active) → `app start` using `[defaults].launch_cmd` from `.github/visual-manifest.toml`;
   - `window list/focus/maximize/restore/move` to verify real Win32 windowing and cross-monitor 1080p layout;
   - `uia` to dump the live Windows UI Automation control tree (`name`, `automation_id`, `rect`, `enabled`, `focused`) before clicking—never guess blind coordinates when UIA exposes them;
   - `input click/double_click/right_click/drag/wheel/keys` to drive real user interactions;
   - `screenshot --mode display2|window` (transcoded to bandwidth-friendly **WebP `q=82–85`**, target `< 300 KB`, hard cap `1 MiB`) or Pillow Before/After collages, `burst-shot --count 5 --interval-ms 250` for flicker/settle checks, and `ffmpeg` high-compression **H.264 MP4** recording (`libx264`, `yuv420p`, `CRF 28`, `15–20fps`, `-movflags +faststart`, `-an` when silent, `<= 20s`, target `< 1.5 MiB`, hard cap `4 MiB`) for interactive/drag/zoom/3D flows;
   - **Two-Layer Debug Overlay**: Use host-side Pillow input/drag trace + viewport ruler overlays by default (`[overlay].bridge_input_trace = true`), and enable `[overlay].app_debug_env` when inspecting internal control hitboxes/safe areas, outputting **dual frames (clean final WebP + diagnostic overlay WebP; PNG only as a PR exception when lossless pixel-level comparison is explicitly required)** for hitbox/focus/drag/avoidance changes;
   - **Hot Incremental Rebuild**: After pushing a fix, run `git-sync --ref <branch>` + `exec "<incremental build cmd>"` inside the same warm runner instead of cold-starting a new CI job.
3. **Pool-First Teardown**: Return the warm worker to the pool via `release --owner <agent-id>` (or call `shutdown` when intentionally scaling down); **never** raw-cancel the workflow (`gh run cancel`).

## 6. Severity Grading (S0–S3) & Anti-False-Green Rules

- **`S0` / `S1` (Blocking crash, broken windowing/focus, missing control, wrong state, severe visual clipping)**: Must fix with a regression test (auto-healed in Tier Q, capped at **3 auto-heal waves** per run).
- **`S2` (Minor cosmetic polish)**: Record in the draft `spec` with concrete fix guidance without unrequested scope churn.
- **`S3` (Subjective aesthetic preference)**: Never auto-edit code; present a concise human decision option.
- **Anti-False-Green Iron Rules**:
  1. Never treat `exit_code == 0` alone as visual pass—verify actual rendered pixels (`screenshot`/`burst-shot`/MP4) and non-empty UIA/window state.
  2. Never silently skip missing target windows or controls—missing expected UI is an `S1` failure (`optional_when_absent: false`).
  3. Always verify both positive triggers and negative/cleanup states (e.g., close/restore/hover-out/auto-hide/uninstall cleanup).
  4. **Desktop Pool Saturation (`0/N` Free) / No `DISPLAY` Protocol**: When desktop executors are saturated (`0/N` available) or no display session exists, **wait/retry**, dispatch `live-desktop`, or report **`BLOCKED`** with a checkpoint resume anchor. **Strictly forbid** downgrading visual/desktop acceptance to "conditional PASS" or headless unit-test PASS.

## 7. Bandwidth-Friendly Visual Delivery (`gh >= v2.107.0 --attach` & Native `user-attachments`)

- **Trigger & Unified Media Spec (Driven by `.github/visual-manifest.toml`)**:
  - When PR changes match `ui_paths` in `.github/visual-manifest.toml`, deliver **1–3 curated final visuals** via **`gh >= v2.107.0 --attach`** (GitHub native `user-attachments`—never use draft release `untagged-*` links or orphan branches).
  - **Static images (comparisons & diagnostics)**: Unified **WebP (`q=82–85`)**, target **`< 300 KB`**, hard cap **`1 MiB`** (including Before/After collages and clean + diagnostic overlay dual frames). Gallery sync (`sync-visual-board.mjs --check-file`) hard-blocks PNG; PR diagnostic overlays may attach PNG **only** as an explicit exception when lossless pixel-level comparison is required.
  - **Short videos (dynamic interactions / drag / zoom / animations / 3D rotation / audio playback)**: Unified **high-compression H.264 MP4** (`libx264` + `yuv420p` + `CRF 28` + `15–20fps` + `-movflags +faststart`; add `-an` when silent, or retain a real **`aac` audio track** when `flows` declares `audio = true`), **`<= 20s`**, target **`< 1.5 MiB`** (silent) / **`< 2 MiB`** (with audio), hard cap **`4 MiB`**, bare URL on its own line (never `#alt`, never inside Markdown tables); **WebM and GIF are strictly rejected**.
  - Pure non-visual refactors touching `ui_paths` must state `[skip-visual: <reason>]` in the PR body or comment; non-UI PRs skip automatically.
- **Pre-Capture Sanitization & Private Repo Isolation (Hard Redlines)**:
  - Before capturing any screenshot or recording, clear the screen and keep only the target application window visible—**never** allow PATs, secrets, environment variables, or unrelated windows into frame.
  - Private repository visuals may only be attached to the target private repository; **never** upload private media to public `ci-worker` proxy repositories or public repos.
- **In-Place Updates & Ephemeral Separation**:
  - Keep raw debug bursts and log bundles in private draft releases (`ci-artifacts` / `ci-live-sessions`), never as PR display links.
  - On repeated iterations of the same PR, update the single visual comment in place (`--edit-last`) instead of stacking duplicate comments.
- **Cloud Desktop Operational Guardrails**:
  1. **Split `live-desktop` into Short Steps**: Never bundle dispatch + wait + app start + capture + shutdown into one long synchronous command; split into short steps.
  2. **No `#alt` or Tables on Video Attachments**: `gh --attach` accepts `#alt` for images (`--attach shot.webp#caption`), but **rejects `#alt` on video files** (`cannot set alt text on video`). Pass videos bare (`--attach demo.mp4`) on their own line without `![...](demo.mp4)` and never embed videos inside Markdown tables.
  3. **Lavapipe Render Settle Time**: Under Lavapipe CPU rasterization, wait for frame convergence (3–6s or `wait_stable` / `burst-shot` `changed_from_prev`) after launch or resize before capturing final visuals.
  4. **Idempotent `shutdown`**: Treat HTTP `404` on `shutdown` as already cleanly closed.
  5. **Cold-State Real-Input Page Switching & 3D Viewport Baseline**: In cloud `live-desktop` acceptance, drive multi-round cross-page navigation clicks directly with real input **before** triggering any screenshot/readback sync pipeline, so in-flight GPU sync or buffer race crashes (`SIGSEGV`) are reliably surfaced. Combine pixel sampling (transparent full-bleed titlebar matching viewport sky RGB and reverting to opaque surface on settings pages), bounding-box clearance assertions (banner-to-toolbar and drawer-to-Gizmo/scale-bar zero overlap), and A11y tree locale sync checks (zero internal codenames). For 3D viewports, verify upright Vulkan Y-flip orientation, intuitive vertical orbit drag synchronized with the orientation Gizmo, and real CSM shadow resolution scaling per tier (e.g., `1024/2048/4096px`, no `0px` degradation).
  6. **Mesa 25.2.8 Lavapipe Viewport Width Pitfall**: Under Linux software Vulkan (Mesa 25.2.8 Lavapipe), desktop app viewports with width `<= 1500px` rendering complex audio/mixer panels (e.g., `mastering_rack`, `drum_pad_16`) can trigger an upstream LLVMpipe JIT `SIGSEGV`; standardize cloud `live-desktop.yml` Linux acceptance resolutions on `1600x900` or `1920x1080`.
  7. **Audio / Multimedia Desktop App Dual-Mode Live Acceptance**: For desktop apps with audio output or playback, `live-desktop.yml` MUST produce an H.264 MP4 with a real `aac` audio track (configuring `audio = true`, `audio_min_peak_db`, and `ui_trigger` in `.github/visual-manifest.toml` `flows` instead of downgrading to silent `-an`), and automatically verify non-silence and visual gallery archival via `sync-visual-board.mjs --require-audio`.

## 8. Capture-as-QA 6-Point Veto Gate, Auto Defect Triage & `visual-boards` Delegation

Treat every screenshot and recording capture as a quality gate—**never blind-upload** raw outputs:

- **6-Point Veto Visual QA Gate** (every single image/video MUST pass visual inspection before attaching to a PR or syncing to a visual board):
  1. **Glyph Completeness**: Zero missing glyphs, tofu boxes, garbled characters, or clipped labels across all scripts and numbers.
  2. **Icons & Theme Materials Intact**: Zero missing/white-box icons, broken SVGs, black/transparent artifact patches, or light/dark theme tearing.
  3. **100% Scene Accuracy**: The frame matches the exact declared scene, state, and focus/selection target—zero wrong pages, empty placeholders, or mid-transition renders.
  4. **Zero Abnormal Environment Pollution**: Zero unexpected error banners, crash dialogs, stray debug HUDs (except explicit diagnostic frames), or unrelated windows/secrets in frame.
  5. **Authentic Platform Labels**: Platform labels (`Windows` / `Linux` or custom platform pairs) strictly match the actual OS/environment that produced the frame—never reuse one platform's capture for another.
  6. **Bandwidth-Friendly Format & Size Compliance**: WebP (`q=82–85`, target `< 300 KB`, hard cap `1 MiB`, no PNG on boards) or high-compression H.264 MP4 (`libx264`, `yuv420p`, `CRF 28`, `15–20fps`, `+faststart`, `<= 20s`, target `< 1.5 MiB` silent / `< 2 MiB` with audio, hard cap `4 MiB`, no WebM/GIF), passing `sync-visual-board.mjs --check-file` (plus `--require-audio` for `audio = true` flows).
- **Automatic Defect Triage**:
  - **Capture script or runner environment defect**: Fix the script or environment on the spot and re-capture until all 6 gates pass.
  - **Real product rendering or UI bug**: **Strictly forbidden** to upload a defective capture to a visual board as filler; leave the slot marked `_Pending capture after fix_` and aggregate the confirmed bug into the single `Backlog` draft `spec` Issue per Section 2.
- **Four-Skill Responsibility Boundary & `visual-boards` Delegation**:
  - **`qa-accept` (this skill)**: Warm-runner acceptance, L1–L4 sweeps, raw capture & transcoding, 6-point Capture-as-QA gate, and automatic defect triage; **never** duplicates persistent gallery layout maintenance. Once captures pass all 6 gates and `--check-file`, delegate persistent gallery updates to **`visual-boards`** (running `sync-visual-board.mjs` with `--qa-checked`).
  - **`visual-boards`**: Persistent gallery layout (single/multi-board, single/dual-platform), pre-publish 6-point visual gate, 5 pure-display rules (full-expanded, zero `<details>`, zero engineering metadata noise), and deterministic in-place sync.
  - **`pr`**: Attaches 1–3 curated bandwidth-friendly `user-attachments` PR visuals to pass `gate.yml`; does not maintain persistent main-branch galleries.
  - **`go`**: End-to-end orchestration; posts the 4-section Visual Closure Brief and delegates persistent gallery updates to `visual-boards` when UI changes merge or UI parent `spec` issues close (no `<details>` hand-edits).
{% else %}
# QA Accept — 通用四级验收、视觉交付与安全红线

面向所有桌面 GUI、图形渲染、安装器与系统工具项目，在**云端桌面热机（软光栅实机 / Live DevBox）**与**物理显卡实机（L4 硬件实机）**之间协同完成从逻辑单测到离屏/桌面交互的端到端验收，杜绝假绿、凭据入镜与工作区误伤。

## 1. 调用模式与正交职责

- **单独调用 `/qa-accept`（默认手动模式）**：执行「极薄总控 + 串行分片 QA 子代理（3–5 批）+ 唯一 `Backlog` 草稿 Spec 原地归集 + `to-spec` / `to-tickets` 拆单」，随后**停在工单就绪供人工审阅**（不擅自开工修复与合入）。
- **组合调用 `/go /qa-accept`（或 `/qa-accept --auto`）**：自动激活 **`go` Q 档**全自动闭环——在上述分片巡检归集完成后，自动衔接对抗式 Grill（`Griller ↔ Commander`）、`implement-spec` 并发修复、统一合入默认分支、合后终验与 QA 水位线推进。

## 2. 通用 5 段式 QA 编排骨架

1. **第 1 段 — 水位线与分片规划**：读取 QA 水位线、`.github/visual-manifest.toml` 声明场景与变更范围，将巡检任务切分为 **3–5 个串行批次**（既隔离上下文，又防止触及子代理会话上限）。
2. **第 2 段 — 串行分片 QA 子代理巡检**：按批次依次拉起全新上下文的 QA 分片子代理覆盖 L1/L2、L3 与 L3.5/L4 目标，每批仅向极薄总控回传结构化缺陷实证与工件指针。
3. **第 3 段 — 唯一草稿 `spec` 原地归集（禁建零散裸 Issue）**：**严禁**每批建零散裸 `bug` Issue；首次发现缺陷时建立**唯一 1 份 `Backlog` 草稿 `spec` Issue**（`spec(<scope>): ...`），后续每批发现的缺陷、复现命令与截图证据原地追加至该草稿 `spec`。
4. **第 4 段 — `to-spec` / `to-tickets` 规划拆单**：将草稿 `spec` 定稿并拆分为文件边界无交集的垂直修复工单（通过 `verify-spec`）。**单独调用 `/qa-accept` 止步于此**供人工审阅。
5. **第 5 段 — 全自动闭环（仅 `go` Q 档）**：在 `to-tickets` 前执行对抗式 Grill（`Griller ↔ Commander`）→ 派发 `implement-spec` 并发修复子代理 → 统一合入默认分支（若 `main` 漂移导致 PR 冲突，主代理通过 `send_message` 回派对应修复子代理变基复验，严禁主代理手解冲突）→ 合后终验（优先复用已完成子代理节约额度）→ 清理临时 worktree/DAG 并推进 QA 水位线。

## 3. 物理显卡实机零破坏安全红线

在**物理显卡实机**（如本地 PC Dagu 节点）与**云端桌面热机**间切换执行 QA 时，必须严格遵守以下安全红线：
1. **隔离 worktree 作业**：所有检出与测试一律在独立临时 worktree（如 `<verify-root>\worktrees\<task>`）内执行；**绝对禁止**修改、重置、切换或清理用户主工作树及任何个人目录文件。
2. **共享 `CARGO_TARGET_DIR` + `bque` 排队**：统一复用独立共享 `CARGO_TARGET_DIR`（如 `<verify-root>\target\<repo>`），且所有重型编译、测试与探针命令必须经 `bque run --` 排队执行，避免 CPU 与磁盘锁争用。
3. **Windows 共享 target 禁 `sccache`**：在 Windows 共享 `CARGO_TARGET_DIR` 下显式清除 `RUSTC_WRAPPER`（不设 `sccache`），防止触发 `os error 206`（命令行/路径超长）与缓存锁冲突。
4. **物理显卡实机 GPU 与云端软光栅自动切换**：在物理显卡实机默认启用硬件 GPU 离屏（`UNBOUND_TEST_GPU=gpu`、`UNBOUND_L3_REQUIRED=1`）；在无独显云端桌面热机自动切换为 Mesa Lavapipe 软光栅（`UNBOUND_TEST_GPU=cpu`）。
5. **用完即清**：验证全部结束后立即删除临时 DAG 并清理临时 QA worktree 与临时工件目录。

## 4. 四级验收金字塔（严格区分两类实机）

严禁使用含糊的“真机”称呼，统一区分**云端桌面热机（软光栅实机 / Live DevBox）**与**物理显卡实机（L4 硬件实机）**：

1. **L1 / L2（确定性逻辑与契约）**：按 `verify-routing` 执行单测、集成测试与静态门禁（`nextest`、`clippy`、`gate`）。
2. **L3（批处理无头渲染回归）**：运行项目既有的离屏/无头测试（物理显卡实机硬件 GPU 或 Linux Mesa Lavapipe、`offscreen-test`、`--headless-smoke`、`parity-smoke`），低成本拦截布局、几何与状态机回归。
3. **L3.5（云端桌面热机 / 软光栅实机验收）**：主力实机验证环境（Windows 2025 + Lavapipe + VDD `1920x1080` 副屏，或 Ubuntu Xvfb `:99`），覆盖绝大部分不依赖物理 GPU 硬件的 UI、布局、Win32 窗口协议（无边框最大化/还原/最小尺寸/DWM 边界/跨屏 1080p 移动）、焦点与浮层 Z-Order、GUI 安装器静默安装卸载、全局热键与交互录制，通过 `live-desktop.yml` 执行（私有仓走 `<org>/<worker>`，公开仓走本仓调用壳 → `live-desktop-reusable.yml`）。
4. **L4（物理显卡实机 / 硬件不可约简边界）**：**仅**保留软光栅与云端桌面热机确实无法观测的物理硬件项——物理显卡厂商驱动特异 Bug、硬件视频解码（DXVA2/D3D11VA/NVDEC）、120Hz/VRR/HDR 手感、真实 DWM/Mica 合成与真实普通用户 UAC/Defender 拦截。普通 UI 改动若不涉及物理显卡边界，L4 清单直接标明“**无**”。

## 5. L3.5 云端桌面热机验收规程（`live-desktop`）

1. **薄入口秒启、热机常驻**：按需以薄入口触发 `live-desktop.yml`（`runner=windows-2025`、`enable_lavapipe=true`、`enable_vdd=true` 扩展 `1920x1080@60Hz` 副屏 `\\.\DISPLAY2`，默认 `transport=auto`（优先 `cloudflared` 零 GitHub API，失败回退带 ETag 的 `github-relay`））；热机启动期不跑编译，待 `Session READY` 后通过控制桥 `acquire` + `exec` 在热机内部完成首次构建与后续增量重编。
2. **按 `.github/visual-manifest.toml` 步进验收与采集**（`live_desktop_client.py --repo <owner/repo> --run-id <RUN_ID>`）：
   - `wait` → `status`（确认双屏就绪）→ 按清单 `[defaults].launch_cmd` 执行 `app start` 拉起真实 GUI 程序；
   - `window list/focus/maximize/restore/move` 实测真实 Win32 窗口协议与跨屏 1080p 布局；
   - 优先调用 `uia` 导出窗口 UI Automation 控件树（`name`、`automation_id`、`rect`、`enabled`、`focused`）获取精确控件坐标，避免盲估像素；
   - 使用 `input click/double_click/right_click/drag/wheel/keys` 驱动真实交互；
   - 静态图用 `screenshot --mode display2|window`（转码为省流量 **WebP `q=82–85`**，目标 `< 300 KB`、硬上限 `1 MiB`）或 Pillow Before/After 拼图，闪烁检测用 `burst-shot --count 5 --interval-ms 250`，动态交互/拖拽/缩放/动画/3D 旋转用 `ffmpeg` 录制高压缩 **H.264 MP4**（`libx264` + `yuv420p` + `CRF 28` + `15–20fps` + `-movflags +faststart`，无声加 `-an`，`<= 20s`，目标 `< 1.5 MiB`、硬上限 `4 MiB`）；
   - **调试叠加层双层协作**：默认由热机侧 Pillow 通用叠加鼠标点击点、拖拽轨迹与视口标尺（`[overlay].bridge_input_trace = true`），涉及控件内部几何热区/安全区时按需开启 `[overlay].app_debug_env`，统一输出**干净成品图 + 调试诊断叠加图**双帧对照（默认 WebP，仅在 PR 明确要求无损像素级比对时可特例附 PNG）；
   - **热工作区增量重编**：推送修复提交后，直接执行 `git-sync --ref <branch>` + `exec "<增量构建命令>"` 原地复验，避免反复冷启动 Runner。
3. **归还优先退场**：验收完毕优先调用 `release --owner <agent-id>` 归还热机复用（仅在主动缩容时调用 `shutdown` 优雅退出并自动销毁 `ci-live-sessions` 握手资产）；**严禁**直接 `gh run cancel` 强杀工作流。

## 6. 缺陷分级（S0–S3）与防假绿铁律

- **`S0` / `S1`（崩溃、窗口/焦点异常、目标控件缺失、状态错误、严重视觉裁切/遮挡）**：必须修复并补充回归测试（Q 档自动闭环，单轮最多连续自愈 **3 波**）。
- **`S2`（局部观感瑕疵）**：归集进草稿 `spec` 并给出明确改进建议，不擅自扩大改动面。
- **`S3`（主观审美取舍）**：严禁自动改代码，产出简明选项交由人类拍板。
- **防假绿铁律**：
  1. 严禁只凭进程 `exit_code == 0` 判绿——必须结合真实像素截图（`screenshot`/`burst-shot`/MP4）与非空窗口/UIA 状态核验；
  2. 严禁静默跳过找不到的窗口或控件——预期元素缺失一律判 `S1` 阻断（显式 `optional_when_absent: false`）；
  3. 正反例双验：除验证正向交互生效外，必须验证关闭、还原、移出悬停、静置自动隐藏或卸载清理后的状态回收。
  4. **桌面执行器池满载（`0/N` 空闲）或无 `DISPLAY` 处理路径**：当桌面热机池满载（`0/N` 空闲）或无可用显示会话时，应**等待重试**、拉起 `live-desktop`，或输出 **`BLOCKED`** 与检查点续跑锚点；**严禁**写成“有条件 PASS”或降级为无头单测 PASS。

## 7. 省流量视觉交付规范（`gh >= v2.107.0 --attach` 原生 `user-attachments`）

- **按 `.github/visual-manifest.toml` `ui_paths` 触发与统一媒体口径**：
  - 仅当 PR 改动命中 `ui_paths` 时，通过 **`gh >= v2.107.0 --attach`** 上传 **1–3 个精选成品视觉文件**至目标仓 GitHub 原生 `user-attachments`（**彻底废弃**草稿 Release `untagged-*` 链接与孤儿分支方案）。
  - **静态图（对比图与诊断图）**：统一使用 **WebP（`q=82–85`）**，单张目标 **`< 300 KB`**、硬上限 **`1 MiB`**（含 Before/After 拼图及热区/焦点/拖拽/避让双帧诊断图）。画廊端 `sync-visual-board.mjs --check-file` **硬拦截 PNG**；PR 诊断图仅在明确要求无损像素级比对时可特例附 PNG。
  - **短视频（动态交互/拖拽/缩放/动画/3D 旋转/音频回放）**：统一使用**高压缩 H.264 MP4**（`libx264` + `yuv420p` + `CRF 28` + `15–20fps` + `-movflags +faststart`，无声加 `-an`，`flows` 声明 `audio = true` 时保留真 **`aac` 音轨**），时长 **`<= 20s`**、目标无声 **`< 1.5 MiB`** / 带声 **`< 2 MiB`**、硬上限 **`4 MiB`**，裸链接独占一行（严禁 `#alt`、严禁进 Markdown 表格）；**硬拦截 WebM 与 GIF**。
  - 纯重构等无视觉变化改动须在 PR 正文或评论中显式声明 `[skip-visual: <理由>]` 豁免；未命中 `ui_paths` 的纯后端/CI/文档 PR 自动放行。
- **采集前脱敏门禁与私有仓零泄漏红线**：
  - 截录前强制清屏且仅保留目标应用窗口，**严禁** PAT、密钥、环境变量或非目标窗口入镜。
  - 私有项目的截图与录屏只允许上传并贴在目标私有仓 PR 下，**严禁**上传或贴到公开 `ci-worker` 代理仓或公开仓库。
- **过程帧与成品分离、原地更新禁盖楼**：
  - 高频调试帧（`burst-shot` 原始帧、日志包）继续走私有草稿 Release（`ci-artifacts` / `ci-live-sessions`）自动清理，严禁作为 PR 展示图链接；
  - 同一 PR 多轮迭代时通过 `--edit-last` 原地更新唯一视觉验收评论，严禁重复盖楼。
- **云端桌面热机实操避坑铁律**：
  1. **分段短步执行，禁单条长阻塞**：不要把 `live-desktop` 派发 + 等待握手 + 启动程序 + 截屏 + 关机塞进一条 3 分钟同步命令，拆成“派发 → 握手启动 → 抓图关机”短步执行。
  2. **`gh --attach` 视频严禁带 `#alt` 或进表格**：图片支持 `--attach a.webp#说明`，但视频（`.mp4`/`.mov`/`.webm`）带 `#alt` 会报错 `cannot set alt text on video`；视频须裸传 `--attach demo.mp4` 且裸链接独占一行，正文不用 `![...](demo.mp4)` 语法，且严禁嵌入 Markdown 表格。
  3. **Lavapipe 软光栅收敛等待**：在 Lavapipe 软光栅下启动程序或缩放窗口后，预留 3–6 秒（或配合 `wait_stable` / `burst-shot` 观察 `changed_from_prev`）再抓成品图，避免截到未绘制完的过渡帧。
  4. **`shutdown` 幂等容忍 `404`**：若会话已因空闲超时自动退出并清理握手文件，`shutdown` 返回 `404` 视为已安全关闭，不判失败。
  5. **冷状态直点跨页与 3D 视口严苛断言**：云端 `live-desktop` 实机验收必须在**未预先触发截屏/回读同步管线**的冷状态下，直接用真实输入连续多轮点击跨页导航，以稳定捕获帧内 GPU 同步/缓冲竞争崩溃（`SIGSEGV`）；同时结合像素采样验证全出血标题栏真透明融合（与视口天空 RGB 一致，切回设置页恢复不透明底色）、边界框几何断言验证零叠压/零遮挡（更新横幅→工具条、抽屉→Gizmo/比例尺净空）及 A11y 树多语种同步（零内部代号）。涉及 3D 视口时，须实测验证 Vulkan 坐标系 Y 翻转朝向正确、垂直轨道拖拽符合直觉且与方向 Gizmo 同步、CSM 阴影分辨率按档位（如 `1024/2048/4096px`）真实生效无 `0px` 退化。
  6. **Mesa 25.2.8 Lavapipe 视口宽度避坑**：在 Linux 软件 Vulkan（Mesa 25.2.8 Lavapipe）下，桌面应用视口宽度 `<= 1500px` 触发复杂音频/混音面板（如 `mastering_rack`、`drum_pad_16`）可能触发上游 LLVMpipe JIT `SIGSEGV`；云端 `live-desktop.yml` Linux 实机验收应统一采用标准桌面分辨率 `1600×900` 或 `1920×1080`。
  7. **音频/多媒体桌面应用双模实机验收范式**：对于含音频输出或回放的桌面应用，`live-desktop.yml` 应产出带真 `AAC` 音轨的 H.264 MP4（在 `.github/visual-manifest.toml` `flows` 中配置 `audio = true`、`audio_min_peak_db`、`ui_trigger`，严禁静默降级为无声 `-an`），并通过 `sync-visual-board.mjs --require-audio` 自动校验非静音与视觉留档同步。

## 8. 采图即 QA 6 项一票否决门禁、自动缺陷分流与 `visual-boards` 画廊委派

将每次截图与录屏采集视为带一票否决权的质量关卡——**严禁盲传**原始产出：

- **6 项一票否决视觉 QA 门禁**（每张静态图与每段短视频在附入 PR 或上墙画廊前，必须逐项通过肉眼验收）：
  1. **字形完整**：无缺字、豆腐块（□）、乱码或文字裁切（覆盖中/英/数字与状态标签）。
  2. **图标与主题材质完整**：无白方块/缺失图标、SVG 破损、黑块/透明噪斑或明暗主题撕裂。
  3. **页面 100% 对号入座**：画面严格匹配声明的场景、状态与焦点/选中目标，无错页、空占位或未绘制完的过渡帧。
  4. **零异常环境污染**：画面内无意外报错条、崩溃弹窗、非诊断帧的调试 HUD 残留，以及非目标窗口或敏感凭据。
  5. **平台标签真实一致**：平台标注（`Windows` / `Linux` 或自定义平台对）与实际产图环境 100% 一致，严禁拿单平台截图冒充另一平台。
  6. **省流量格式与体积达标**：静态图为 WebP（`q=82–85`，目标 `< 300 KB`、硬上限 `1 MiB`，画廊禁 PNG），短视频为高压缩 H.264 MP4（`libx264`、`yuv420p`、`CRF 28`、`15–20fps`、`+faststart`、`<= 20s`，目标无声 `< 1.5 MiB` / 带声 `< 2 MiB`、硬上限 `4 MiB`，禁 WebM/GIF），并通过 `sync-visual-board.mjs --check-file` 预检（带声流须追加 `--require-audio`）。
- **自动缺陷分流**：
  - **采图脚本或热机环境问题**：当场自修脚本或环境并重采，直至 6 项门禁全部通过。
  - **产品真实渲染或 UI 缺陷**：**严禁将残次图硬塞画廊充数**；保持对应槽位为 `_待修复后补采_`，并按本技能第 2 节规则归集进唯一 `Backlog` 草稿 `spec` Issue。
- **四技能职责边界与 `visual-boards` 委派**：
  - **`qa-accept`（本技能）**：负责热机验收、L1–L4 巡检、原始截录与转码、6 项采图即 QA 门禁与自动缺陷分流，**不重复维护**常驻画廊排版；采集通过全部 6 项门禁与 `--check-file` 后，统一委派 **`visual-boards`**（带 `--qa-checked` 调用 `sync-visual-board.mjs`）原地更新画廊。
  - **`visual-boards`**：负责常驻画廊展示维度与排版（单板/多板、单/双平台）、上墙前 6 项一票否决视觉门禁、5 条纯展示铁律（全展开、零 `<details>`、零工程噪声）与确定性原地换图。
  - **`pr`**：仅在 PR 正文或评论放 1–3 个精选省流量 `user-attachments` 视觉证据以通过 `gate.yml`，不维护主干常驻画廊。
  - **`go`**：负责端到端编排；涉及 UI 改动合入或父 `spec` 关单时发布 4 段式《视觉收口简报》并委派 `visual-boards` 更新画廊（不再手写 `<details>` 折叠面板）。
{% endif %}
<!-- PENGJ_TEMPLATE_END -->
