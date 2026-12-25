# 引入北极星自主目标编排器 `/goal` 与通用上游进化器 `skill-evolver`

**Status**: accepted

在 ADR-0012（全自动 `/go` 流水线）、ADR-0018（GitHub Milestone + 确定性 Frontier 引擎）与 `agent-bus` 多账号调度总线的既有底座之上，我们新增 **`/goal`（北极星目标自主推进与自我进化编排器）**，并按零兼容层原则将原 `ui-skill-evolver` 升级整合为通用 **`skill-evolver`**，打通「多维发现 → 前沿并发 `/go` → 分级独立裁判 → 异步门禁/技能进化」的双环自治飞轮。

## 背景

既有 `/go` 属于**单次需求闭环（Task-scoped）**：它需要人类先明确提出一个需求或痛点，完成研发直合后即停机，不会对照项目长期目标自主发现下一轮最高价值切口，也缺少跨轮次的客观适应度标尺与通用工程自我进化闭环。同时，当团队拥有多账号 `agent-bus` 并发槽位但 Token 预算并非无限时，盲目堆砌并发或默认多方案赛马反而会引发 Git 合并冲突与 Token 空转。

## 关键决策

1. **三层算力放大拓扑（严守 L0 零碰代码红线）**：
   - **L0 `Goal Director`**：运行在 `agent-bus` `Bus Dispatcher` 槽位（继承 ADR-0002），只读 Goal 账本、查 `bus accounts` 容量与按波次派单；达 25–30 轮或 2 次压缩时主动 `bus parent handoff` 热交接，长周期支持 `bus poll` 零 Token 守候。
   - **L1 跨账号 `Remote Worker` 集群**：按需派发 `Discovery Scout`、`Racer`、`Track Commander`（挂载 `@gh /go`）、`Independent Judge` 与异步 `Skill Evolver`。
   - **L2 `Local Subagent` 池**：每个 L1 `Track Commander` 内部继续并行拉起本地子代理，形成两级并发放大。

2. **Token 性价比 × 并行速度平衡法则**：
   - **有存量前沿直奔施工**：Goal Milestone 已有就绪 `frontier` 工单时直接跳过 Discovery（0 探索 Token）。
   - **严控赛马准入门槛**：默认关闭赛马，仅在不可逆架构或预期差距 `≥ 30%` 且无法靠单次读码判别时，开最多 2 路轻量 Spike。
   - **有效并发度封顶**：`K = min(账号池可用槽位, 文件无交集的独立前沿轨道数)`，杜绝跨 Worker 改重叠文件制造 rebase 返工；文件无交集轨道默认各自直合 `main`，仅跨轨耦合走 1 个专职 `Consolidator`。
   - **分级裁判**：纯机械/量化指标直接以确定性脚本退出码作为裁判（0 额外 LLM 裁判 Token）；仅主观视觉/体验/架构权衡才启全新上下文 `Independent Judge`，并设连续 2 轮 `STALLED` / 连续倒退硬熔断。

3. **唯一共享事实源：GitHub 置顶 Goal Issue + Milestone**：
   - 跨账号沙盒物理隔离且 L0 会跨会话交接，因此将 Goal Contract（北极星终态、Fitness Function、红线、预算）与 Round Ledger 全部外置在 GitHub 置顶 Goal Issue + Milestone，零 Git 冲突。

4. **零兼容层升级：`ui-skill-evolver` → 通用 `skill-evolver`**：
   - 统一覆盖静态门禁（`crates/gate`/CI lint 优先）、工程工作流、跨框架 UI 设计与特定框架约束 4 类上游真源；保持懒触发（绿灯无异常轮次 0 进化开销）、置信度门槛（`S0/S1` 或复现 `≥ 2` 次才准入）与去重防膨胀铁律，并经 `bus relay` 异步执行不阻塞主线。

## Considered Options

- **仅在仓库内维护 `GOAL.md` 而不使用 GitHub Goal Issue**：多账号并行 Worker 同时回写轮次账本会制造无意义的 Git 合并冲突，且不利于 `bus poll` 的 `github_query` 零 Token 探测，因此否决。
- **所有并行轨道一律强制走 PR + 专职 `Consolidator` 单口合入**：对完全无文件交集的独立模块增加了额外等待与 Token 成本；采用“无交集各自直合、跨轨耦合才派 `Consolidator`”在吞吐与稳定性间取得最佳平衡。
- **保留 `ui-skill-evolver` 并另建独立的 `eng-skill-evolver`**：会导致触发词、置信度门槛与双速分发逻辑分裂，违背零兼容层原则，因此直接整合为统一的 `skill-evolver`。
