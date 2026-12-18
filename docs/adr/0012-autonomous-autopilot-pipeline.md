# ADR 0012: 删除 `/ship` 并引入全自动端到端编排技能 `/autopilot`

- 状态：已采纳（替代 [ADR 0010](./0010-unified-issue-workflow-and-ship-pipeline.md) 中 `/ship` 流水线与人工共识闸门部分；保留 ADR 0010 的 `gh-issue-ops.mjs`、统一标题规范、精简标签与原生 Issue Status 流转）
- 日期：2026-12-04

## 背景

ADR 0010 引入的 `/ship` 流水线虽然打通了 `to-spec → to-tickets → implement-spec`，但在实际高强度 Agent 协作中仍存在五类结构性瓶颈：

1. **人机边界过于保守**：`/ship` 强制先走交互式 `grill-with-docs` 人工过共识闸门，而在 Agent 编码时代，绝大多数技术选型、架构重构与破坏性接口变更完全可以通过一手调研与可执行原型/基准测试自主收敛，无需打断用户。
2. **缺乏实证原型与长期最优架构约束**：原有流水线缺少“有分歧先做原型/Benchmark、无调研无发言权”的强制机制，也没有明确“非数据库零兼容层、触及架构缺陷即根治重构”的决策准则。
3. **止步于单仓 Ready for Review**：`/ship` 停在 PR Ready for Review，未覆盖绿灯自动合入默认分支，也未把账号/组织内所有关联仓库视为统一整体进行级联模板同步与破坏性适配。
4. **长上下文退化风险**：缺乏明确的极薄指挥官约束与子 Agent 有界上下文强制 `handoff` 接力机制。
5. **固定重流水线不够弹性**：小改动与迷雾重重的大型架构任务走同一入口，缺少按不确定性自适应分流（含自动衔接 `wayfinder`）的状态机。

## 决策

1. **彻底删除 `/ship`（不留兼容别名）**，同时**完整保留所有原子子技能**（`wayfinder`、`grill-with-docs`、`research`、`prototype`、`to-spec`、`to-tickets`、`implement-spec`、`code-review`、`template-sync`、`subrepo-sync`、`handoff`、`verify-routing` 等）供手动独立调用。
2. **新增主动触发的渐进式双语顶层技能 `/autopilot`**（`disable-model-invocation: true`），结构拆分为 `SKILL.md` 与三份按需参考文档（`references/decision-and-evidence.md`、`references/subagent-relay.md`、`references/cross-repo-topology.md`）：
   - **实证先行 + 自适应三档分流**：全档位先侦察核验；遇多方案性能/架构分歧强制先跑一次性原型/基准（服从 `verify-routing` 环境路由）；按复杂度自动走 A 档（清晰小改动）/ B 档（明确中大型需求）/ C 档（自动 `wayfinder` 清除迷雾后转入 B 档）。
   - **长期最优架构与零兼容层**：触及即根治，非数据库变更不留兼容壳，同时锚定因果范围（无关坏味道仅记 `Backlog` Issue）。
   - **极薄指挥官 + 有界上下文接力**：主 Agent 仅持状态面板与指针；单子 Agent 严格限定为 1 阶段/1 切片/1 下游仓，命中重试封顶（3 轮）/任务膨胀/阶段切换阈值时强制落盘 `$TMPDIR`/`%TEMP%` 交接文件并换全新子 Agent 接力。
   - **联邦仓库拓扑与绿灯直合**：通过 GitHub API 动态发现可访问账号/组织下的非归档、非代理仓关联仓库，上游绿灯直合默认分支后，按拓扑序并行拉起下游子 Agent 完成模板同步/破坏性适配、独立审查与 CI 验绿直合，并严格保持公私仓库单向隐私隔离。
   - **极窄熔断红线**：仅在生产数据库/持久化不可逆丢失、外部付费/凭据权限、或跨接力重试死循环无法收敛时才暂停询问用户。
3. **清理过期引用**：将 `to-spec`、`to-tickets`、`ask-matt`、`template-sync` 中的 `/ship` 过期字样更新为 `/autopilot` 或中性编排描述，不改变任何原子子技能的手动行为。

## 权衡与备选方案

- **保留 `/ship` 作为兼容别名**：与本次确立的“非数据库零兼容层”原则直接冲突，徒增维护与认知噪音，故直接删除。
- **将全部原子子技能合并进单个巨型技能**：会破坏用户按需手动调用单个技能（如单跑 `/grill-with-docs` 或 `/wayfinder`）的灵活性，且导致单次加载上下文过重；采用“保留原子积木 + 顶层渐进式 `autopilot` 覆写编排”兼顾手动与全自动。
- **绝对零熔断（连数据库破坏也自动执行）**：数据不可逆丢失的代价远高于一次暂停确认，故保留极窄三条熔断红线。

## 影响

- 所有接入 `agent` 层的下游仓库在执行 `pengj-templates-cli update --sync-skills` 后，会自动清理已移除的 `ship` 技能并安装 `autopilot` 技能及三份参考文档。
- 领域术语表 `GLOSSARY.md` 同步新增全自动编排相关术语。

## 演进修订注记（2026-12-13）

本注记同步记录 ADR-0012 定稿后的状态机演进及 `#346` 薄主控与有界上下文加固，保持 ADR 与现行 `/autopilot` 协议一致：

1. **状态机与治理口径演进拉齐**：
   - 自适应分流由初始三档扩展为 **A / B / C / Q 四档**（新增 Q 档串行分片 QA 巡检与唯一草稿 `spec` 归集）；
   - 既有问题治理口径由“无关坏味道仅记 `Backlog`”升级为**既有问题与非目标缺陷直接根治**（简单顺手修、复杂归集进 Spec/子单根治，后续建议由 `Evaluator` 自主评估并可自主修订/替代过时 ADR）；
   - 熔断停机口径由“三条人工暂停红线”演进为**二态检查点续跑协议**（`【自动续跑：<步骤指纹>】` / `【自动托管完成】`（英文仓对应 `【auto-resume: <step_fingerprint>】` / `【auto-finished】`，替代易触发外部宿主内置规则的旧版大写英文哨兵），严禁输出 `HUMAN` 停机哨兵；遇不可逆数据或外部凭据/付费硬阻断时仅隔离该单点子项并记录检查点，继续合入其余安全改动）。
2. **薄主控与有界上下文四项加固（`#346`）**：
   - **双向精炼回执与 5 态枚举**：除 `Planner` 单次合批反向请示与 `Griller` 对抗拷打外，所有子代理返回 Commander 的最终消息严格 `≤ 15` 行，完整日志/报告外置 `$TMPDIR` 或 PR/Issue 评论，统一采用 `OK` / `NEED_DECISION` / `HANDOFF` / `SPEC_INVALIDATED` / `BLOCKED` 五态枚举；
   - **`to-spec` 负向实现决策子节**：保持 Spec 7 节顶层结构与 `gh-issue-ops.mjs` 零改动，在 `## 实现决策` 下固化 `### 硬约束与不变量` 与 `### 已否决方案及原因` 两个标准子节；
   - **计划级硬伤硬回退（`SPEC_INVALIDATED`）与防抖动护栏**：确立与“既有问题直接根治”的严格二分边界，实证推翻 Spec 核心前提或破坏并行契约时退回阶段 1 原地修订（零脚本改动满足 `verify-spec`）并清理集成分支污染提交；在外置检查点持久化 `spec_invalidated_count`，累计 2 次强制 Spike/C 档实证，第 3 次按单点硬阻断隔离；
   - **Worker Pool 老化上限、跨仓禁复用与诊断收口**：维持 11 角色矩阵不增 `Debugger`，在 `Implementer` 与 `Fixer` 中收紧 CI 诊断并接入 `diagnosing-bugs` 指针；明确 `Implementer`（常规 `≤ 2` / 重型 `1`）、`QA Shard Inspector`（`≤ 2` 批）、`Fixer`（`≤ 2` 轮）无报错老化上限及 3 条重型工单判据，在检查点持久化槽位已执行额度，并明确 `Downstream Propagator` 严格 1 仓 1 全新上下文及其他禁复用角色清单。
