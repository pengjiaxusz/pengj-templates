# 声明式视觉交付契约规范（v2）

> 关联主地图：`pengjiaxusz/pengj-templates#323`
> 关联架构决策：`docs/adr/0016-live-visual-capture-ci-and-unbound-ui-layer.md`
> 关联父 Spec：`pengjiaxusz/pengj-templates#426`

本文档定义跨仓无 PC 网页端异步视觉交付与主干实况视觉画廊的统一契约（v2），供所有业务仓通过 `visual-delivery` 模板层、`gate.yml` / `gate check-visual`、`visual-capture-reusable.yml`、`visual-boards` 与 `qa-accept` 技能协同消费。

---

## 1. 领域术语边界

| 术语 | 定义 | 适用范围 |
| :--- | :--- | :--- |
| **主干实况视觉画廊（Live Visual Board）** | 由独立 CI 采集真实构建产物后如实覆盖上墙的常驻 GitHub Discussion（兼容旧 `carrier = "issue"` 模式）；异常画面原地加告警标记，不再被旧健康图遮蔽 | 默认分支持续可视化监控 |
| **免编译实况视觉采集 CI（Visual Capture CI）** | `visual-capture-reusable.yml` 通用可复用工作流，永不从零编译，直接消费预编译安装包/便携包按 `platform × board` 二维矩阵实拍 | Release/主干产物就绪、手动重采与水位线补跑 |
| **界面覆盖对账（Surface Coverage Reconciliation）** | 通过 `[capture].coverage_check_cmd` 挂接项目级对账钩子，确保新增页面/模块均已登记到画廊与默认态 | `gate check-visual` 第 2 层防漏门禁 |
| **采图即 QA（Capture-as-QA）** | PR 级或人工/Agent 肉眼验收环节，保留 `--qa-checked` 向后兼容 | PR 验收收敛，不阻塞主干实况画廊 |

---

## 2. `.github/visual-manifest.toml` Schema（v2 三级声明契约）

顶部双语受管说明块（`PENGJ_TEMPLATE_START/END`）随 `pengj-templates-cli update` 自动刷新，下方配置值列入 `update_ignore` 由业务仓自主维护。

| 字段 | 类型 | 必填 | 说明 |
| :--- | :--- | :--- | :--- |
| `schema_version` | integer | 是 | v2 固定为 `2`（`sync-visual-board.mjs` 兼容解析 v1） |
| `platforms` | `string[]` | 是 | 显式目标平台列表（如 `["windows", "linux"]`、可扩展 `"macos"` / `"android"` / `"web"` 等），不写死双平台 |
| `ui_paths` | `string[]` | 是 | POSIX glob 列表（支持 `**`）；PR 改动命中时触发服务端视觉证据与清单联动检查 |
| `[capture].artifact_source` | `"release" \| "workflow-artifact"` | 否 | 预编译产物来源，默认 `"release"` |
| `[capture].artifact_pattern` | string | 否 | 可选产物文件名匹配模式 |
| `[capture].driver` | string | 否 | 可选框架无关采图驱动脚本/命令入口 |
| `[capture].coverage_check_cmd` | string | 否 | 可选界面覆盖对账钩子命令（由 `gate check-visual` 执行） |
| `[capture].settle_timeout_ms` | integer | 否 | 软光栅首帧/重绘收敛等待上限（毫秒，默认 `8000`） |
| `[defaults].viewport` | string | 否 | 默认视口尺寸，如 `"1920x1080"` |
| `[defaults].launch_cmd` | string | 否 | 可选本地/热机交互验收启动命令 |
| `[overlay].bridge_input_trace` | boolean | 否 | 热机侧是否叠加点击/拖拽轨迹与标尺（默认 `true`） |
| `[overlay].app_debug_env` | string | 否 | 可选应用侧调试热区环境变量名 |
| `[visual_status].issue_title` | string | 否 | 总览/画廊 Issue 标题前缀，默认 `"[Visual Status]"` |
| `[visual_status].issue_number` | integer | 否 | 可选总览或单板 Issue 编号覆盖（建议留空由隐藏锚点自动发现） |
| `[visual_status].mode` | `"single-board" \| "hub-and-boards"` | 否 | 画廊模式（默认按是否声明 `[[visual_boards]]` 自动推断） |
| `[visual_status].label` | string | 否 | 常驻视觉画廊标签名，默认 `"visual-board"` |
| `[visual_status].regression_issue_title` | string | 否 | 仓库唯一视觉回归追踪 Issue 标题，默认 `"[Visual Regression]"` |
| `[visual_status].regression_issue_number` | integer | 否 | 可选回归追踪 Issue 编号覆盖（建议留空由 `<!-- visual-regression-tracker -->` 自动发现） |
| `[visual_status].regression_label` | string | 否 | 回归追踪 Issue 标签名，默认 `"visual-regression"` |
| `[[visual_boards]]` | table[] | 否 | **第一级（模块画廊）**：含 `id`、`name`、可选 `watch_paths`（增量触发）、可选 `issue_number`（留空由锚点自发现建单） |
| `[[surfaces]]` | table[] | 否 | **第二/三级（界面 → 状态/录屏）**：含 `id`、`board`、`name`、`description`、`viewport`、`overlay`、`states`（WebP 截图列表）与 `flows`（H.264 MP4 录屏列表，支持可选 `audio = true`、`audio_min_peak_db = -50.0` 与 `ui_trigger` 声明 UI 动作触发的音视频联动实证）；每个条目必须绑定非空可执行 `script` |

---

## 3. 自适应多平台排版与省流量媒体红线

- **静态图**：统一 WebP（`q=82–85`，目标 `< 300 KB`、硬上限 `1 MiB`）；`--check-file` 硬拦截 PNG。
- **短视频（支持无声与带声多模态实证）**：
  - 无声交互流（默认 `audio = false`）：`libx264` + `yuv420p` + `CRF 28` + `15–20fps` + `-movflags +faststart` + `-an`，`<= 20s`、目标 `< 1.5 MiB`、硬上限 `4 MiB`。
  - 带声交互流（`flows` 声明 `audio = true`，如 UI 点击播放触发音视频联动录屏）：`libx264` + `yuv420p` + `CRF 28` + `15–20fps` + `aac`（`-c:a aac -b:a 96k -ac 2`）+ `-movflags +faststart`（严禁加 `-an`），`<= 20s`、目标 `< 2 MiB`、硬上限 `4 MiB`，确保 GitHub Issue/PR 原生内联带声播放（不单独上传裸 `.wav`/`.mp3`）。
  - **音频流健康度校验**：CI 采集（`visual-capture-reusable.yml`）与本地预检（`sync-visual-board.mjs --check-file <mp4> --require-audio`）对 `audio = true` 的短视频自动校验音轨存在性（`ffprobe` `codec_type=audio`）与非静音峰值（`volumedetect` `max_volume >= audio_min_peak_db`，默认 `-50.0 dB`）；缺失音轨或全静音时自动记为 `missing-audio-stream` / `silent-audio-track` 异常并按既有 `--status anomaly` 机制原地告警。
  - `--check-file` 硬拦截 WebM 与 GIF；裸链接独占一行，严禁放进 Markdown 表格。
- **自适应 N 平台排版**：
  - **1 平台**：直接单图展示，不留空列；
  - **2–3 平台**：渲染并排对比表（`| P1 | P2 |` 或 `| P1 | P2 | P3 |`）；
  - **4+ 平台与短视频**：按平台纵向堆叠展示。

---

## 4. GitHub Discussions 默认载体、隐藏锚点自发现、异常告警与回归追踪

1. **GitHub Discussions 默认载体与零反向改仓自发现**：`[visual_status].carrier` 默认为 `"discussion"`（可选 `discussion_category = "Visual Boards"`，缺失时自动降级到 `"Show and tell"` / `"General"`，未启用 Discussions 时自动开启）。模块画廊正文顶部保留隐藏锚点 `<!-- visual-board-id: <board_id> -->` 幂等查找；找不到时自动新建 Discussion 并刷新总览目录，全程绝不向默认分支回写编号，也不在 Issues 列表制造常驻噪音（仅显式设 `carrier = "issue"` 或 `--issue <N>` 时兼容旧 Issue 模式）。
2. **主干实况如实覆盖**：`sync-visual-board.mjs` 默认采用实况模式（`--live`），不再强制要求 `--qa-checked`（保留 `--qa-checked` 作为 PR 验收向后兼容选项）。
3. **单条目异常原地告警**：通过 `--status anomaly --anomaly-reason "<原因>"` 写入醒目告警行与隐藏标记 `<!-- visual-anomaly: <item_key> | <原因> -->`；重采恢复 `--status ok` 时自动清除。
4. **总览异常计数与事件驱动回归追踪 Issue**：
   - `--sync-hub` 刷新无图总览目录 Discussion（使用完整 Discussion URL）并汇总各模块异常数；
   - `--sync-regression-issue` 通过 `<!-- visual-regression-tracker -->` 锚点幂等维护仓库唯一 `[Visual Regression]` Issue：**活跃异常 > 0 时新建或自动 Reopen，异常清零时自动关闭（`completed`）**，干净仓库不创建空壳 Issue。
5. **存量迁移**：`--migrate-issues-to-discussions` 可一键将既有 Open `visual-board` Issue 迁入 Discussions、重写 Hub 链接并关闭旧 Issue。

---

## 5. 三层防漏门禁与纯 ASCII 约束

1. **硬拦截空壳脚本**：所有场景/状态/录屏条目必须绑定非空可执行脚本。
2. **界面覆盖对账钩子**：配置 `[capture].coverage_check_cmd` 后，未登记到画廊的新页面/新模块直接阻断。
3. **PR `ui_paths` 联动**：改动命中 `ui_paths` 却未同步清单或脚本时，须在 PR 显式声明 `[visual-scenes-unchanged: <理由>]`（新增页面/模块不可豁免）。
4. **脚本纯 ASCII**：`.agents/skills/visual-boards/scripts/sync-visual-board.mjs` 源码保持 100% 纯英文/ASCII 以通过双向 `i18n_audit`。
