# ADR 0016: 独立免编译实况视觉采集 CI、三层防漏门禁与 `unbound-ui` 独立模板层

- **状态**：已采纳
- **日期**：2026-12-21

## 背景

存量视觉交付体系（`visual-delivery` 层与 `visual-boards` 技能）在 `dunting` 等复杂桌面项目中暴露出四类结构性失效：

1. **手工触发且缓慢**：画廊更新依赖 Agent 手工拉起云端桌面热机、从源码编译并逐张采图，高频迭代下画廊迅速过期（多个模块画廊停滞一周以上）。
2. **「禁坏图上墙」反致盲区**：原「采图即 QA（Capture-as-QA）」强制要求 `--qa-checked` 且禁止异常画面覆盖画廊（保留旧健康图），导致真实构建中已损坏的界面（如图片对比卡在「等待首帧纹理上传…」）无法在画廊中被审查者直观发现。
3. **清单空壳化与页面漏拍**：旧版 `visual-manifest.toml` 为扁平 `[[scenes]]`，允许 `script = ""` 空壳条目，且未与代码中的页面注册表或模块路径做机械对账；新增页面、新状态或新目录漏出 `ui_paths` 后会悄悄从画廊消失。
4. **跨项目通用性与 `unbound-ui` 专用性纠缠，且平台写死**：`ui-design` 的 `L3-unbound-ui` 片段硬塞在通用 `agent` 层中，而画廊脚本又假设固定 `Windows | Linux` 双平台，难以扩展至 `macOS`、`Android` 或其他 UI 框架。

## 决策

1. **画廊升级为「主干实况视觉画廊（Live Visual Board）」**：
   - 独立 CI 采集真实构建产物后**如实覆盖上墙**，解除对 Agent 人工 `--qa-checked` 的强依赖；坏图不再被旧图遮蔽。
   - 同步执行机器视觉与运行态健康检测（白屏/黑屏/纯色异常、超时卡加载占位文案、进程崩溃、异常弹窗）；单点异常**不中断**其余模块采集，画廊对应条目原地加醒目告警标记，总览目录汇总异常计数，并自动更新仓库唯一「视觉回归追踪 Issue」。
   - 原「采图即 QA」的人工/Agent 肉眼验收定位收敛至 PR 级交付核验，不再阻塞主干实况画廊刷新。
2. **独立免编译「视觉采集流水线（Visual Capture CI）」与可扩展多平台矩阵**：
   - 在 `pengj-templates` 提供通用可复用工作流 `visual-capture-reusable.yml`，**永不从零编译**，直接消费已有发布/构建流水线产出的安装包或便携包，在目标平台云端环境中**静默安装真实发行包**后启动真实应用进程并做真实桌面截屏/FFmpeg 录屏（禁止以离屏单测假图冒充实况画廊）。
   - 触发时机三轨并行：① Release 或主干预编译产物就绪时自动触发；② `workflow_dispatch` 手动全量或单模块重采；③ 低频水位线兜底（主干产物 SHA 领先画廊记录 SHA 时补跑）。
   - **不写死平台**：业务仓在 `.github/visual-manifest.toml` 中显式声明当前支持的目标平台列表（如 `["windows", "linux"]`，后续可按需扩展 `"macos"`、`"android"`、`"web"` 等），CI 按 **`platform × board` 二维矩阵**并行分片执行；发正式 Release、手动全量或改动命中全局基础层时跑全量矩阵，日常改动仅命中特定模块 `watch_paths` 时仅重跑受影响模块；画廊排版按实际声明平台数自适应（单平台单图、2–3 平台并排对比表、4+ 平台与短视频按平台纵向堆叠）。
3. **三级声明契约、锚点自发现建单与三层防漏门禁**：
   - `.github/visual-manifest.toml` 升级为三级结构：**`[[visual_boards]]`（模块画廊 Issue）→ `[[surfaces]]`（界面）→ `states`（多状态 WebP 截图）+ `flows`（交互操作 H.264 MP4 录屏）**。
   - **新模块自动建单且不反向改仓**：新增模块在配置中只需声明 `id` 与 `name`（无需手填 `issue_number`），CI 通过画廊正文顶部隐藏锚点 `<!-- visual-board-id: <board_id> -->` 与 `visual-board` 标签幂等自发现——存在则原地更新，不存在则自动新建 Issue 并刷新总览目录，CI 全程不向默认分支反向提交 commit 或开 PR。
   - **三层机械防漏门禁（`gate`）**：① 硬拦截任何空脚本/未绑定可执行入口的场景条目；② 支持项目挂接「界面覆盖对账（Surface Coverage Reconciliation）」钩子（如对账页面注册表枚举），未登记到画廊与默认态的新页面/新模块直接阻断；③ PR 命中 `ui_paths` 却未同步更新清单或采图脚本时，强制显式声明 `[visual-scenes-unchanged: <理由>]`（新增页面/模块不可豁免）。
4. **新增一等模板层 `unbound-ui`（通用底座 + 框架专用整合）**：
   - 在 `pengj-templates` 新增 `templates/unbound-ui/` 作为独立可选模板层（通过 `manifest.json` 的 `layers` 显式开启）。
   - **通用 `visual-delivery` 层**保持框架无关，提供声明契约、多平台可复用视觉 CI、异常检测与画廊同步脚本，任何技术栈项目按约定输入/输出目录契约自备驱动入口即可接入。
   - **开启 `unbound-ui` 层时**自动装配全套框架专属能力：从通用 `agent` 层拆出的 `unbound-ui` 设计规范与技能、`unbound-installer` 静默安装适配器，以及基于 `unbound-agent`（无障碍语义树，零坐标依赖）的统一实况采图驱动器；未开启该层的项目完全零注入。

## 备选方案（Considered Options）

- **保留 Agent 肉眼验收 + 坏图不覆盖旧图**：已验证在高频迭代中导致画廊长期停滞且掩盖真实回归，否决。
- **在 `agent` / `visual-delivery` 中用布尔开关条件渲染 `unbound-ui` 内容**：会造成通用层混杂框架专属逻辑且破坏 `layer.toml` 的按层依赖/技能声明模型，不如独立 `unbound-ui` 层清晰，否决。
- **CI 建完新模块 Issue 后自动提 PR / 直推回写 `issue_number`**：容易与开发分支冲突且受分支保护限制，不如 Issue 隐藏锚点自发现稳健，否决。

## 后果

- **正面**：所有项目获得“下载安装即开拍、几分钟并行刷新全量多平台画廊、坏了立刻可见并自动沉淀回归追踪、新增页面/状态受机械门禁兜底”的统一视觉基础设施；`unbound-ui` 生态项目进一步复用统一的语义驱动与安装适配，非 `unbound-ui` 项目保持彻底干净。
- **负面**：业务仓（如 `dunting`）需由 Agent 随功能迭代持续维护真实安装态的语义采图脚本与页面覆盖对账钩子，并补齐存量空壳场景；跨平台（如后续扩展 `macos`/`android`）会按矩阵增加对应平台 Runner 消耗，需依靠模块级增量触发控制成本。

## 修订记录（2026-12-29：常驻画廊迁入 GitHub Discussions 与回归单事件驱动开关）

- **背景**：将永不关闭的 `visual-board` 与零异常 `[Visual Regression]` 全部放在 GitHub Issues 中，导致下游仓库 Open Issues 列表被常驻画廊严重淹没（例如 `dunting` 8/9、`unbound-daw` 11/12 为视觉 Issue），日常分诊与人工判断真实待办时被迫每次手动过滤。
- **修订决策**：
  1. **常驻视觉画廊与总览目录默认迁入 GitHub Discussions**（`[visual_status].carrier = "discussion"`，优先匹配 `Visual Boards` 分类并自动降级至 `Show and tell` / `General`，未开启 Discussions 时自动启用）。继续沿用 `<!-- visual-board-id: <board_id> -->` 与 `<!-- visual-hub -->` 隐藏锚点幂等发现与原地更新，`visual-capture-reusable.yml` 补充 `discussions: write` 权限并直传 rolling release `visual-gallery-media`，彻底零 Open Issue 噪音。
  2. **`[Visual Regression]` 留在 Issues，但改为事件驱动自动开关**：活跃异常数 > 0 时新建或自动 Reopen；异常清零时自动 Close（`completed`），干净仓库不再生成空壳 Open Issue。
  3. **活看板与阶段快照分离**：`[[visual_boards]]` 仅登记固定模块活看板；一次性 Epoch/Milestone 交付验收快照归档至 PR 评论、Release Notes 或已关闭记录，禁止标为永久 Open。
  4. **存量一键迁移**：`sync-visual-board.mjs --migrate-issues-to-discussions` 幂等迁移各仓存量 Open `visual-board` Issue 至 Discussions、重写总览链接、关闭旧 Issue，并同步/关闭零异常回归单。
