{% if options["skill_lang"] == "en" -%}
# Decision & Evidence Protocol (Autopilot Reference)

## 1. Evidence-First Mandate (No Research, No Opinion)

Never rely on intuition, memory, or "it probably works" for any engineering judgment:
- **Codebase facts**: Verify actual call sites, types, configs, and CI workflows by reading the files before proposing changes.
- **External facts**: Consult primary documentation, specs, or upstream source code via a fresh **Researcher subagent** (following `research` conventions).
- **Comparative tradeoffs**: Whenever ≥2 viable designs compete on performance, memory footprint, compile time, API ergonomics, or edge-case behavior, **do not pick by gut feel**—run an executable prototype or benchmark first.

## 2. Autonomous Prototype & Benchmark Rules

1. **Trigger**: Mandatory whenever a decision hinges on unverified runtime/performance/behavioral tradeoffs.
2. **Environment Routing (`verify-routing`)**:
   - In a **No-Build Environment** (RAM ≤ 4 GiB or avail < 3 GiB), **never** compile or benchmark locally—run the benchmark on a configured high-performance PC Dagu node first (Windows + WSL2 Linux, skipping slow cloud CI), falling back to remote CI when no Dagu node is available.
3. **Isolation & Cleanup**:
   - Keep throwaway spike/benchmark code in a scratch directory or an unmerged `prototype/<slug>` branch; **never** merge prototype scaffolding into the default branch.
   - Record the quantitative results (numbers, environment, winning option, rejected options) directly inside the Spec, ADR, or resolution comment as permanent evidence.

## 3. Long-Term Optimal Architecture, Zero-Compat Policy & Direct Fixing of Pre-Existing Issues

- **Ignore Code Volume as an Excuse**: Agents produce and refactor code rapidly. Choose the cleanest long-term architecture even if it touches many files or requires rewriting a subsystem.
- **Architecture Health Gate (Fix Rot On Contact)**: During both design and independent `code-review`, explicitly test: *"Does this change leave behind special cases, duct tape, or awkward abstractions?"* If yes, expand the plan to refactor the root cause cleanly instead of patching around it.
- **Zero Compatibility Layers (Non-Database)**:
  - Outside production databases or persistent user-data schemas, **do not** introduce backward-compatibility shims, deprecated aliases, or legacy fallback branches.
  - Break APIs/configs/templates cleanly, remove dead code immediately, and cascade updates to all accessible downstream repositories (see `cross-repo-topology.md`).
  - For wide mechanical refactors within a repo, use clean expand-contract slices or a single green integration branch—leaving zero legacy code at merge time.
- **Direct Fixing of Discovered Pre-Existing & Non-Target Issues (Never Report-Only)**:
  - **Hard Mandate**: Any pre-existing defect, baseline test failure, toolchain/IPC blocker, or upstream/subrepo issue uncovered during investigation, testing, review, or inspection **must be root-caused, fixed, verified green, and merged into its default branch**.
  - **Zero Excuses for Skipping**: It is strictly forbidden to report a discovered problem without fixing it under excuses such as *"pre-existing on `main`"*, *"unrelated to this change"*, or *"deferred to a follow-up ticket"*.
  1. **Simple / Local Issues**: Fix them directly in-flight (in the current branch or a clean companion commit) and verify green rather than deferring to backlog.
  2. **Complex, Multi-Slice, or Upstream/Subrepo Issues**: Open a compliant child or upstream issue (`<type>(<scope>): <concise title>`, label `ticket:<type>`, verified via `gh-issue-ops.mjs verify-issue`) and dispatch a fresh bounded subagent to root-cause, fix, verify green, merge into the default branch, and close as `Done`. When the root cause lives in an upstream/subrepo, follow strict one-way isolation (fix and merge the upstream repo without leaking downstream context, then sync the parent repo pointer).
  3. **Only Allowed Pause & Non-Defect Vision Proposals**: Pause and escalate **only** if fixing the issue triggers a hard circuit breaker (irreversible production/persistent-data loss, external billing/credentials authorization, or explicit user stop). Only non-defect long-term architectural vision improvements may be recorded as proposal issues (`spec(<scope>): <concise title>`, label `spec`, status `Backlog`, verified via `gh-issue-ops.mjs verify-issue`) and surfaced in Phase 4.

## 4. Hard Circuit-Breaker Boundaries (Only Allowed Pauses)

`autopilot` must resolve 99% of decisions and discovered defects autonomously. Pause and ask the user **only** when one of these hard circuit breakers triggers:
1. **Irreversible Persistent/Database Data Risk**: Dropping production tables/columns, destructive schema migrations without verified data preservation, or irreversible deletion of persistent user data.
2. **External Billing, Credentials, or Account Permissions**: Paid services, missing tokens/secrets, OAuth consent, or org-level repository permissions the current token lacks.
3. **Explicit User Stop Order**: The user explicitly instructs stopping or pausing execution.
4. **Unrecoverable Convergence Loop**: After exhausting bounded retries and fresh-context handoff relays (e.g., ≥2 full relay cycles / 6 failed attempts on the same blocker), the root cause still cannot be resolved autonomously.

When a circuit breaker triggers, stop immediately and report: (a) what was already completed/merged, (b) the exact blocker and evidence collected, and (c) 1–2 concrete recommended resolutions for the user to approve.
{%- else -%}
# 实证决策与架构红线协议（Autopilot 参考文档）

## 1. 实证先行律（无调研无发言权）

所有工程判断严禁凭感觉、凭旧记忆或“大概率可以”拍板：
- **代码事实**：提出改动前必须实读调用点、类型定义、配置与 CI 工作流，杜绝臆测。
- **外部事实**：涉及第三方库、编译器、系统 API 或协议规范时，派全新 **调研子 Agent（Researcher）** 查阅一手官方文档或源码并留存来源指针。
- **方案博弈**：凡存在 ≥2 个可行方案且涉及性能、内存、编译耗时、接口演进或边界行为优劣对比时，**严禁纸上谈兵**，必须先做可执行原型或基准测试拿数据。

## 2. 自主原型与性能基准规范

1. **强制触发**：只要关键架构/算法选型存在未实测的假设，即派发 **原型子 Agent（Prototyper）** 进行 Spike 或 Benchmark 验证。
2. **严格遵守 `verify-routing` 环境路由**：
   - 在 **免编译环境**（总内存 ≤ 4 GiB 或可用内存 < 3 GiB）中，**严禁**本地编译或跑 Rust Benchmark，已配置高性能 PC Dagu 节点时默认全走 Dagu（Windows + 同机 WSL2 Linux）直接跳过慢速云端 CI，未配置 Dagu 时再回落远程 CI。
3. **隔离与结论沉淀**：
   - 一次性原型代码只放临时目录或永不合并的 `prototype/<slug>` 分支，**绝不**把原型脚手架带入主分支；
   - 将量化数据（指标、硬件/环境、胜出方案、淘汰理由）直接沉淀进 Spec、ADR 或工单结论评论，作为永久一手依据。

## 3. 长期最优架构、零兼容层与既有问题直接根治

- **不因代码量大而妥协**：当前是 Agent 编码时代，重构工作量不再是妥协理由；面对“省事的补丁”与“长期更干净的架构”，一律选后者。
- **架构健康度门禁（触及即根治）**：在设计阶段与独立 `code-review` 阶段都必须拷问——“这么改完之后，模块里是不是多了特判、补丁或别扭的胶水？”只要答案是“是”，就**不妥协，直接把根因重构纳入本次任务**。
- **非数据库零兼容层**：
  - 除生产数据库与持久化用户数据迁移外，**绝不**保留向后兼容层、废弃别名或旧接口过渡分支；
  - 直接做干净的破坏性变更、当场删除旧实现，并把受影响的关联下游仓库一同改造更新（见 `cross-repo-topology.md`）；
  - 单仓大范围机械重构可按扩展—收缩切片或单集成分支推进，但合入主分支时必须已彻底清理旧形态。
- **既有问题与非目标缺陷直接根治（严禁只报不修）**：
  - **硬性铁律**：排查、测试、审查或巡检过程中顺路发现的**任何既有缺陷、基线测试红灯、工具链/IPC 阻断或上游子仓库问题，一律直接根治并验绿合入默认分支**。
  - **严禁借口搁置**：**严禁以“属于 `main` 既有问题 / 与本次改动无关 / 留待后续工单”为由只汇报不修复**或推入 Backlog 吃灰。
  1. **简单/局部问题**：顺路发现的非目标小缺陷、过时配置或明显错误，**直接一并顺手修掉并验绿**，不推给 Backlog。
  2. **复杂/跨模块或上游子仓库问题**：超出单步顺手修复范围的既有缺陷、基线红灯、工具链/IPC 阻断或上游子仓库问题，**主动开规范子 Issue 或上游 Issue（`<type>(<scope>): <简明标题>` + `ticket:<type>`，通过 `gh-issue-ops.mjs verify-issue` 校验）并派发全新有界子 Agent 彻底根治、验绿、合并进默认分支并关闭为 `Done`**；涉及上游子仓库时严格按单向隔离先修合子仓（不泄漏父仓信息），再同步更新父仓指针。
  3. **唯一允许暂停边界与非缺陷架构提案**：仅当修复过程命中硬熔断红线（不可逆生产数据丢失、外部付费/凭据授权、用户明确叫停）时才允许暂停上报。仅针对非缺陷类的纯粹远期重大架构演进方向，可记录规范提案 Issue（`spec(<scope>): <简明标题>` + `spec` + `Backlog`，通过 `gh-issue-ops.mjs verify-issue` 校验），并在**阶段 4 最终总结中一并带出**。

## 4. 硬熔断红线（唯一允许暂停问人的边界）

`autopilot` 默认全程零打断自决并直接根治已发现问题；**仅**在命中以下硬熔断红线之一时才允许暂停上报：
1. **生产数据库 / 持久化数据不可逆风险**：删库、破坏性 schema 变更且无可靠数据迁移方案、或不可逆删除用户持久化数据。
2. **外部付费、缺失凭据或权限不足**：需要开通付费服务、补充新 Token/密钥，或当前 Token 缺乏目标组织/仓库写权限。
3. **用户明确叫停**：用户显式指示暂停或中止当前执行。
4. **验证死循环无法收敛**：同一阻塞点经过完整有界接力重试（如 ≥2 轮跨子 Agent 交接 / 累计 6 次修复尝试）仍无法跑通。

触发熔断时立刻止损并向用户清晰汇报：（1）已完成/已合入的部分；（2）精确阻塞点与已采集日志证据；（3）1–2 个可直接拍板的推荐处置方案。
{%- endif %}
