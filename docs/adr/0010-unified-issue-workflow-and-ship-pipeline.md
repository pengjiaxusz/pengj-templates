# ADR 0010: 统一 GitHub Issue 工作流、精简标签体系与 `/ship` 一条龙流水线

- 状态：已采纳
- 日期：2026-12-03

## 背景

在多个接入 `pengj-templates` 的仓库（`dunting`、`unbound-ui`、`pengj-templates` 等）中，原有基于纯提示词约定的 `grill-with-docs → to-spec → to-tickets → implement-spec` 流程暴露出五类结构性漂移：

1. **父子挂载与原生阻塞边不稳定**：提示词允许 Agent 自行拼接 `gh` / REST API 命令并在失败时静默降级为正文 `Part of #N` 或纯文本 `## Blocked by`，导致大量子工单成为孤儿或丢失原生依赖图。
2. **原生 Issue Status 缺失与 WIP 失真**：GitHub 已提供原生 Issue Status（`Backlog` / `Todo` / `In progress` / `In review` / `Done`），但旧技能未接管该字段，导致拆单后停留在 `Backlog` 或被一次性批量标为 `In progress`。
3. **标题分裂与双胞胎 issue**：随手记录的想法 issue 在 `to-spec` 时常另建新 issue，留下旧想法悬空；工单标题则混杂 `Spec:`、`[01] ...（Q2, Q5）`、`feat(scope): [1/5]` 等多种格式。
4. **标签噪音与 `ready-for-agent` 冗余**：GitHub 默认的 `enhancement` / `documentation` 常被 Agent 误贴到 `test(...)` 切片上；而在原生 Issue Status 接管流转后，`ready-for-agent` 对 99% 默认归 Agent 执行的工单成为冗余噪音。
5. **端到端交互割裂**：用户每次完成 `grill-with-docs` 后还需手工依次触发 `to-spec`、`to-tickets`、`implement-spec` 并经历多次重复确认。

## 决策

1. **新增 `/ship` 端到端一条龙技能**：保留 `grill-with-docs` 作为严格 HITL 阶段（并将测试接缝确认前移到追问尾声）；用户明确确认共识后，后半段 `to-spec → to-tickets → implement-spec` 全自动贯通至 PR Ready for Review。
2. **引入零依赖确定性薄脚本 `gh-issue-ops.mjs`**：随 `templates/agent/.agents/skills/setup-matt-pocock-skills/scripts/` 分发（纯英文输出以满足 `i18n_audit` 双向语言门禁），统一收口四项操作并强制读回校验：
   - `link-sub-issue`（自动解析 `.id` + 校验 `parent_issue_url`，禁止静默降级）
   - `link-blocked-by`（原生依赖 API + GraphQL `blockedBy` 校验，禁止退化纯文本）
   - `set-status`（通过 GraphQL `planningStatuses` 动态解析 `statusId` 并校验写回）
   - `sync-labels --prune-defaults` / `ensure-labels`（幂等补齐受管标签并清理废弃默认标签，严格保护 `autorelease:*`）
3. **统一标题规范与原地升级**：Spec 统一为 `spec(<scope>): <简明标题>`，Ticket 统一为 `<type>(<scope>): [i/N] <端到端行为>`（禁止 `Q1, Q2` 追问编号泄漏进标题）；源头为已有想法 issue 时，`to-spec` 必须原地更新其标题与正文。
4. **精简标签体系并由原生 Issue Status 接管状态**：
   - 启用 `spec`、`ticket:feat|fix|refactor|test|docs|chore`、`wayfinder:*`、`bug` 及例外分诊标签（`ready-for-human`、`needs-info`、`needs-triage`）。
   - 废弃 `ready-for-agent`、`wontfix` 及 GitHub 默认噪音标签（`enhancement`、`documentation`、`duplicate`、`invalid`、`question`、`good first issue`、`help wanted`、`accessibility`）。
   - 状态严格流转：`to-spec` → `Backlog`；`to-tickets` → `Todo`（父 spec 与全部子工单）；`implement-spec` 仅在实际拉起实现者时将单张前沿工单（及首张时的父 spec）切为 `In progress`；进入 `code-review` / PR Ready for Review 时切为 `In review`；合并关闭为 `Done`。

## 权衡与备选方案

- **仅收紧提示词而不引入脚本**：零新增文件，但无法消除模型在多轮长上下文中漏查数字 `.id` 或跳过校验的随机漂移；薄脚本不足 300 行且零三方依赖，收益远大于维护成本。
- **保留 `ready-for-agent` 并在关闭时删除**：与原版 `/triage` 最接近，但会与原生 Status 的 `Todo` 语义双重重叠；改用“默认给 Agent + `ready-for-human` 标例外”信息熵更低。
- **将 `grill-with-docs` 也改成全自动自问自答**：彻底违背 HITL 原则，极易在错误假设下并发返工，故明确以“共识闸门”作为人机边界。

## 影响

- 所有接入 `agent` 层的下游仓库在 `pengj-templates update` 后自动获得 `/ship` 与 `gh-issue-ops.mjs`。
- 存量受管仓库需执行一次标签同步清理与历史 issue 规范化回溯，以消除旧默认标签与未挂载子 issue 的历史欠账。
