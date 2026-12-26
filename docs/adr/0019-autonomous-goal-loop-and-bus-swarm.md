# 引入全自主滚动视野北极星编排器 `/goal` 与通用上游进化器 `skill-evolver`

**Status**: accepted

在 ADR-0012（全自动 `/go` 流水线）、ADR-0018（GitHub Milestone + 确定性 Frontier 引擎）与 `agent-bus` 多账号调度总线的既有底座之上，我们建立并演进 **`/goal`（全自主滚动视野北极星目标编排器）**，同时按零兼容层原则将原 `ui-skill-evolver` 升级整合为通用 **`skill-evolver`**，打通「零散大方向提炼 → 每轮站在最新代码现实重新眺望（Re-Horizon）→ 双代理对抗细化（`Wayfinder Lead` 扮代理人类 ↔ L2 `wayfinder` + `grill-with-docs`）→ 并发 `/go` 直合与活迷雾回流 → 双条件独立审计与异步技能进化」的左脚踩右脚螺旋上升飞轮。

## 背景

既有 `/go` 属于**单次需求闭环（Task-scoped）**：它需要明确提出一个需求或痛点，完成研发直合后即停机；而初版 `/goal` 仍偏向“终态与量化适应度表一开始就已写死”的中短期指标优化器，面对“做一个游戏引擎”这类长期、多模块、充满战争迷雾的宏大北极星目标时存在三处明显短板：
1. 无法从用户多段零散文字自动提炼北极星宪法与初始种子迷雾；
2. 依赖“前沿清空 + 指标缺口”才触发零散 Scout，缺少每阶段站在最新 `main` 上重新眺望、自主发掘新小方向与剪枝过时假设的滚动机制；
3. 未将“全程不插手的双代理对抗探索（L1 扮代理人类 ↔ L2 `wayfinder` + `grill-with-docs`）”拆为与 `/go` 施工解耦的并行轨道，且单靠局部指标全绿易误判宏大目标提前收敛。

## 关键决策

1. **三层算力放大拓扑与 L0 零碰代码红线（全走 `agent-bus`）**：
   - **L0 `Goal Director`**：运行在 `agent-bus` `Bus Dispatcher` 槽位（继承 ADR-0002），永远不动业务代码，只维护置顶 Goal Issue 账本、查 `bus accounts` 容量与按双轨波次派单；达 25–30 轮或 2 次压缩时主动 `bus parent handoff` 热交接，长周期支持 `bus poll` 零 Token 守候。
   - **L1 跨账号 `Remote Worker` 集群**：按需派发 `Goal Bootstrapper`、`Horizon Explorer`、`Wayfinder Lead`、`Racer`、`Track Commander`（挂载 `@gh /go` 已定稿直通车）、`Independent Judge / North Star Auditor` 与异步 `Skill Evolver`。
   - **L2 `Local Subagent` 池**：探索轨 L1 内部拉起 `wayfinder`、`grill-with-docs`、`research`、`prototype` 子代理与自己形成“代理人类 ↔ Agent”严格隔离对抗；施工轨 L1 内部照常按 `@gh /go` 并发拉起本地子代理。

2. **左脚踩右脚滚动视野（Rolling-Horizon Spiral）**：
   - **大方向不变，小方向永不一次性画死**：Phase 0 由 `Goal Bootstrapper` 将零散描述提炼为不变的北极星宪法（North Star + Taste & Invariants）与初始种子迷雾。
   - **每轮站在最新 `main` 重新眺望（Re-Horizon）**：每落地一波真实代码，由 `Horizon Explorer` 结合北极星、当前 `main` 真实能力与 `Living Fog of War`（活战争迷雾），自主发现当前阶段杠杆率最高的 `1–3` 个新小方向，并废弃过时假设、剪枝偏离方向到 `Out of Scope` 以防方向爆炸。
   - **活迷雾双向回流**：`Wayfinder Lead` 细化与 `/go` 施工过程中暴露的新衍生问题、深层依赖或缺失模块统一回流 `Living Fog of War`，成为下一轮螺旋的新输入。

3. **探索轨与施工轨解耦并行 + Token 性价比护栏**：
   - **双轨流水线**：优先用无冲突已定稿前沿喂饱 Track B（`/go` 并发施工，`K_exec = min(可用槽位, 文件无交集前沿数)`），同时用空闲 `bus` 槽位跑 Track A（`Horizon Explorer` / `Wayfinder Lead`）提前为下一波探路。
   - **严控赛马准入门槛**：默认关闭赛马，仅在不可逆架构或预期差距 `≥ 30%` 且无法靠单次读码判别时，开最多 2 路轻量 Spike。
   - **无交集直合**：文件无交集轨道默认各自直合 `main`，仅跨轨耦合走 1 个专职 `Consolidator`。

4. **双条件独立裁判（五态裁决）与长周期熔断**：
   - **门禁 1（局部适应度）**：纯机械指标走确定性脚本退出码（0 额外 LLM Token）；主观体验/架构质量派全新上下文 `Independent Judge`。
   - **门禁 2（北极星完备度审计）**：活跃子目标前沿清空时由全新上下文 `North Star Auditor` 核查宏观完备度，区分 `EPOCH_ADVANCED`（局部达标、踩着新高度回到 Re-Horizon 螺旋上升）与 `CONVERGED`（大目标真正收敛），杜绝局部测试全绿即提前收工。
   - **长周期友好熔断**：默认不设短促固定总轮次上限（`max_epochs: unlimited`），以连续 `2` 轮 `STALLED` 或连续 `2` 波 `REGRESS` 作为硬刹车。

5. **唯一共享事实源与零兼容层 `skill-evolver`**：
   - 全部持久化契约与波次账本外置在 GitHub 置顶 Goal Issue（零 Git 冲突），按子目标挂载动态 Milestone 与 `wayfinder:map`。
   - `skill-evolver` 保持懒触发（绿灯无异常波次 0 进化开销）、置信度门槛（`S0/S1` 或复现 `≥ 2` 次才准入）并经 `bus relay` 异步执行不阻塞主线。

## Considered Options

- **在 Phase 0 一次性规划出全部子模块清单再顺序施工**：阶段 0 无法看清阶段 3 的真实约束与涌现问题，容易被过时静态清单绑架，因此否决，改为每轮站在最新 `main` 上 `Re-Horizon` 滚动演进。
- **在 `goal` 中引入人工 HITL 审批闸门来跑 `wayfinder` / `grill-with-docs`**：会打断全自动无人值守节奏；改为由手持北极星宪法的 L1 扮演“代理人类”与 L2 `wayfinder`/`grill-with-docs` 子代理严格隔离对抗，实现全程不插手的高质量决策收敛。
- **把大型模块探索直接塞进单个 `@gh /go` C 档**：单个 `/go` 上下文易过载且无法在探索裂变出多个并行模块时回调 L0 拆发多账号并发，因此将 `Wayfinder Lead` 提升为独立 L1 探索轨，收敛后的前沿再分发给多个 `/go` 直通车并发落地。
- **仅在仓库内维护 `GOAL.md` 而不使用 GitHub Goal Issue**：多账号并行 Worker 同时回写轮次账本会制造无意义的 Git 合并冲突，且不利于 `bus poll` 的 `github_query` 零 Token 探测，因此否决。
- **保留 `ui-skill-evolver` 并另建独立的 `eng-skill-evolver`**：违背零兼容层原则，因此直接整合为统一的 `skill-evolver`。
