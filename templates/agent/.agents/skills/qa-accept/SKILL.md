---
name: qa-accept
description: >-
{% if options["skill_lang"] == "en" %}
  Generic Agent QA acceptance and self-healing workflow across L1/L2 unit tests, L3 headless rendering, and L3.5 cloud Windows 2025 dual-monitor interactive desktop (Lavapipe + VDD 1080p + live-desktop /screenshot, /uia, /burst-shot, hot incremental rebuild). Grades defects S0–S3 with bounded auto-healing and anti-false-green guardrails.
  Triggers: /qa-accept, qa-accept, qa, visual acceptance, desktop qa, live-desktop qa, self-heal.
{% else %}
  通用 Agent 自动化验收与自愈工作流：串联 L1/L2 单元测试、L3 无头渲染回归与 L3.5 云端 Windows 2025 双屏真桌面验收（Lavapipe + VDD 1080p 副屏 + live-desktop 实时 /screenshot、/uia 控件树、/burst-shot 连拍与热工作区增量重编），按 S0–S3 分级裁决并执行防假绿铁律。
  Triggers: /qa-accept, qa-accept, 自动化验收, 桌面验收, 视觉验收, 批量自愈.
{% endif %}
---

<!-- PENGJ_TEMPLATE_START -->
{% if options["skill_lang"] == "en" %}
# QA Accept — Universal 4-Tier Cloud Acceptance & Self-Healing

Verify GUI, windowing, installer, and interactive desktop changes end-to-end in cloud CI without requiring a physical machine for routine or exploratory visual verification.

## 1. Four-Tier Verification Pyramid

1. **L1 / L2 (Deterministic Logic & Contracts)**: Run unit, integration, and static gate checks via `verify-routing` (`nextest`, `clippy`, `gate`).
2. **L3 (Headless Batch Rendering)**: Run project headless/offscreen rendering suites (e.g., Linux Mesa Lavapipe, `offscreen-test`, `--headless-smoke`, `parity-smoke`) to catch layout, geometry, and state-machine regressions cheaply.
3. **L3.5 (Cloud Windows 2025 Dual-Monitor Interactive Desktop)**: For Win32 windowing (maximize/restore/min-size/DWM bounds/cross-monitor 1080p move), focus/flyout Z-order, GUI installer install/uninstall flows, global hotkeys, or stubborn S0/S1 visual bugs, escalate to `live-desktop.yml` (private repo: `<org>/<worker>`; public repo: repo caller → `live-desktop-reusable.yml`).
4. **L4 (Irreducible Physical Hardware Only)**: Reserve human/physical-machine sign-off strictly for physical GPU vendor driver bugs, hardware video decode (DXVA2/D3D11VA/NVDEC), 120Hz/VRR/HDR feel, and real UAC/Defender prompts.

## 2. L3.5 Interactive Desktop Verification Protocol (`live-desktop`)

1. **Boot Once, Stay Hot**: Trigger `live-desktop.yml` (`runner=windows-2025`, `enable_lavapipe=true`, `enable_vdd=true` adding `1920x1080@60Hz` `\\.\DISPLAY2`, default `transport=auto` (`cloudflared` first with ETag `github-relay` fallback), optional `startup_cmd` for initial build).
2. **Inspect & Drive Step-by-Step** with `live_desktop_client.py --repo <owner/repo> --run-id <RUN_ID>`:
   - `wait` → `status` (verify dual monitors active) → `app start` to launch the real GUI binary;
   - `window list/focus/maximize/restore/move` to verify real Win32 windowing and cross-monitor 1080p layout;
   - `uia` to dump the live Windows UI Automation control tree (`name`, `automation_id`, `rect`, `enabled`, `focused`) before clicking—never guess blind coordinates when UIA exposes them;
   - `input click/double_click/right_click/wheel/keys` to drive real user interactions;
   - `screenshot --mode display2|window` for crisp single-frame visual inspection, or `burst-shot --count 5 --interval-ms 250` to detect flicker, animation stalls, or slow first-frame redraws;
   - **Hot Incremental Rebuild**: After pushing a fix, run `git-sync --ref <branch>` + `exec "<incremental build cmd>"` inside the same warm runner instead of cold-starting a new CI job.
3. **Mandatory Teardown**: Always call `shutdown` immediately when finished so the runner exits and ephemeral private handshakes in `ci-live-sessions` are deleted.

## 3. Severity Grading (S0–S3) & Anti-False-Green Rules

- **`S0` / `S1` (Blocking crash, broken windowing/focus, missing control, wrong state, severe visual clipping)**: Must fix automatically with a regression test, capped at **3 auto-heal waves** per run.
- **`S2` (Minor cosmetic polish)**: Report actionable suggestions without unrequested churn.
- **`S3` (Subjective aesthetic preference)**: Never auto-edit code; present a concise human decision option.
- **Anti-False-Green Iron Rules**:
  1. Never treat `exit_code == 0` alone as visual pass—verify actual rendered pixels (`screenshot`/`burst-shot`) and non-empty UIA/window state.
  2. Never silently skip missing target windows or controls—missing expected UI is an `S1` failure.
  3. Always verify both positive triggers and negative/cleanup states (e.g., close/restore/hover-out/uninstall cleanup).

## 4. PR Visual Delivery (`gh pr comment --attach`)

- **UI / Interactive PRs Only**: When a PR touches UI, layout, windowing, or user interaction, attach **1–4 curated final visuals** (before/after comparison PNGs, 1080p desktop screenshots, or a short `<= 10s` H.264 MP4/GIF; each file `< 10 MB`) to the PR using `gh pr comment <PR> --attach <file>` so reviewers can inspect directly in the GitHub mobile/web app. Skip for pure backend, refactor, or docs PRs.
- **No Comment Spam & Ephemeral Separation**: Keep raw debug frames (`burst-shot` series, logs) inside private draft releases (`ci-artifacts` / `ci-live-sessions`). On repeated iterations of the same PR, update the existing visual review comment (`--edit-last`) instead of posting duplicate comments.
- **Private Repo Isolation**: Never attach private repository screenshots or recordings to public proxy workers (`ci-worker`) or public repositories.

- **Cloud Sandbox & `gh --attach` Operational Guardrails**:
  1. **Split `live-desktop` into Short Steps**: Never bundle dispatch + wait + app start + capture + shutdown into one long synchronous command (cloud sandboxes can time out); split into short steps (dispatch → wait/start → capture/shutdown).
  2. **No `#alt` on Video Attachments**: `gh --attach` accepts `#alt` for images (`--attach shot.png#caption`), but **rejects `#alt` on video files** (`cannot set alt text on video`). Pass videos bare (`--attach demo.mp4`) without `![...](demo.mp4)` image syntax.
  3. **Lavapipe Render Settle Time**: Under Windows Lavapipe CPU rasterization, wait 3–6s (or verify via `burst-shot` `changed_from_prev`) after app launch or resize before capturing final visuals.
  4. **Idempotent `shutdown`**: Treat HTTP `404` on `shutdown` as already cleanly closed (idle auto-shutdown already deleted the ephemeral handshake).
{% else %}
# QA Accept — 通用四级云端验收与现场自愈工作流

面向所有桌面 GUI、图形渲染、安装器与系统工具项目，在不依赖物理真机的前提下，在云端 CI 内完成从逻辑单测到真实 Windows 2025 双屏桌面的端到端验收闭环。

## 1. 四级验收金字塔

1. **L1 / L2（确定性逻辑与契约）**：按 `verify-routing` 执行单测、集成测试与静态门禁（`nextest`、`clippy`、`gate`）。
2. **L3（批处理无头渲染回归）**：运行项目既有的离屏/无头测试（如 Linux Mesa Lavapipe、`offscreen-test`、`--headless-smoke`、`parity-smoke`），低成本拦截布局、几何与状态机回归。
3. **L3.5（云端 Windows 2025 双屏真桌面验收）**：凡涉及真实 Win32 窗口协议（无边框最大化/还原/最小尺寸/DWM 边界/跨屏 1080p 移动）、焦点与浮层 Z-Order、GUI 安装器静默安装卸载、全局热键/窗口自动化，或 L3 出现难以靠静态图定位的复杂 `S0`/`S1` 缺陷，直接升级至 `live-desktop.yml`（私有仓走 `<org>/<worker>`，公开仓走本仓调用壳 → `live-desktop-reusable.yml`）。
4. **L4（物理真机不可约简硬边界）**：仅保留软光栅与虚拟化 Runner 确实无法观测的物理项——物理显卡厂商驱动特异 Bug、硬件视频解码（DXVA2/D3D11VA/NVDEC）、120Hz/VRR/HDR 手感与真实普通用户 UAC/Defender 拦截。

## 2. L3.5 云端常驻真桌面验收规程（`live-desktop`）

1. **编译一次、热机常驻**：按需触发 `live-desktop.yml`（`runner=windows-2025`、`enable_lavapipe=true`、`enable_vdd=true` 扩展 `1920x1080@60Hz` 副屏 `\\.\DISPLAY2`，默认 `transport=auto`（优先 `cloudflared` 零 GitHub API，失败回退带 ETag 的 `github-relay`），可用 `startup_cmd` 完成首次构建）。
2. **使用 `live_desktop_client.py --repo <owner/repo> --run-id <RUN_ID>` 步进验收与排障**：
   - `wait` → `status`（确认双屏就绪）→ `app start` 拉起真实 GUI 程序；
   - `window list/focus/maximize/restore/move` 实测真实 Win32 窗口协议与跨屏 1080p 布局；
   - 优先调用 `uia` 导出窗口 UI Automation 控件树（`name`、`automation_id`、`rect`、`enabled`、`focused`）获取精确控件坐标，避免盲估像素；
   - 使用 `input click/double_click/right_click/wheel/keys` 驱动真实交互；
   - 使用 `screenshot --mode display2|window` 抓单帧 PNG 视觉验收，或 `burst-shot --count 5 --interval-ms 250` 连续抓帧检测闪烁、动画卡顿与大分辨率重绘收敛；
   - **热工作区增量重编**：推送修复提交后，直接执行 `git-sync --ref <branch>` + `exec "<增量构建命令>"` 原地复验，避免反复冷启动 Runner。
3. **强制退场**：验收完毕立即调用 `shutdown` 释放 Runner 并自动销毁私有草稿 Release（`ci-live-sessions`）中的临时握手资产。

## 3. 缺陷分级（S0–S3）与防假绿铁律

- **`S0` / `S1`（崩溃、窗口/焦点异常、目标控件缺失、状态错误、严重视觉裁切/遮挡）**：必须自动修复并补充回归测试，单轮最多连续自愈 **3 波**。
- **`S2`（局部观感瑕疵）**：在验收报告中给出明确改进建议，不擅自扩大改动面。
- **`S3`（主观审美取舍）**：严禁自动改代码，产出简明选项交由人类拍板。
- **防假绿铁律**：
  1. 严禁只凭进程 `exit_code == 0` 判绿——必须结合真实像素截图（`screenshot`/`burst-shot`）与非空窗口/UIA 状态核验；
  2. 严禁静默跳过找不到的窗口或控件——预期元素缺失一律判 `S1` 阻断；
  3. 正反例双验：除验证正向交互生效外，必须验证关闭、还原、移出悬停或卸载清理后的状态回收。

## 4. PR 视觉交付规范（`gh pr comment --attach`）

- **按改动类型触发**：仅当 PR 包含 UI、布局、窗口或交互改动时，使用 `gh pr comment <PR> --attach <文件>` 附带 **1–4 个精选成品视觉文件**（改前/改后对比图、1080p 真桌面截图或 `<= 10s` H.264 MP4/GIF，单文件 `< 10 MB`），方便在手机 GitHub App 直接看图验收；纯后端/重构/文档 PR 跳过。
- **过程帧与成品分离、禁止盖楼**：高频调试帧（`burst-shot` 原始帧、日志包）继续走私有草稿 Release（`ci-artifacts` / `ci-live-sessions`）自动清理；同一 PR 多轮迭代时编辑更新同一条视觉验收评论（`--edit-last`），不重复盖楼。
- **私有仓零泄漏**：私有项目的截图与录屏只允许贴在目标私有仓 PR 下，严禁贴到公开 `ci-worker` 代理仓或公开仓库。

- **云端实操避坑铁律（源自真机替代实测）**：
  1. **分段短步执行，禁单条长阻塞**：不要把 `live-desktop` 派发 + 等待握手 + 启动程序 + 截屏 + 关机塞进一条 3 分钟同步命令（易触发云端沙盒超时停机），拆成“派发 → 握手启动 → 抓图关机”短步执行。
  2. **`gh --attach` 视频严禁带 `#alt`**：图片支持 `--attach a.png#说明`，但视频（`.mp4`/`.mov`/`.webm`）带 `#alt` 会报错 `cannot set alt text on video`；视频须裸传 `--attach demo.mp4` 且正文不用 `![...](demo.mp4)` 图片语法。
  3. **Lavapipe 软光栅收敛等待**：在 Windows Lavapipe 下启动程序或缩放窗口后，预留 3–6 秒（或配合 `focus` + `burst-shot` 观察 `changed_from_prev`）再抓成品图，避免截到未绘制完的深灰过渡帧。
  4. **`shutdown` 幂等容忍 `404`**：若会话已因空闲超时自动退出并清理握手文件，`shutdown` 返回 `404` 视为已安全关闭，不判失败。
{% endif %}
<!-- PENGJ_TEMPLATE_END -->
