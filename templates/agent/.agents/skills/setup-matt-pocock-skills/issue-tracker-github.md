{% if options["repo_lang"] == "en" -%}
# Issue tracker: GitHub

Issues and specs for this repo live as GitHub issues. Use the `gh` CLI and the deterministic helper script `node .agents/skills/setup-matt-pocock-skills/scripts/gh-issue-ops.mjs` for all structured operations.

## Conventions

- **Create an issue (preferred fail-fast preflight)**: `node .agents/skills/setup-matt-pocock-skills/scripts/gh-issue-ops.mjs create-issue --title "..." (--body "..." | --body-file <path>) [--labels <a,b>] [--assignee @me] [--status "<Status>"] [--parent <N>] [--milestone <title|N>] [--draft] [--sub-ticket]`. Runs zero-network local preflight validation before calling any GitHub write API and exits non-zero with structured violations if non-compliant (when `--status` is omitted, status/assignee checks are skipped; pass `--draft` only for unfinalized QA draft specs; pass `--sub-ticket` for child tickets to require `[i/N]` and `## Parent`; when `--parent <N>` is passed without `--milestone`, automatically inherits the parent's Milestone if present). Low-level fallback: `gh issue create --title "..." --body "..." --assignee @me` (use a heredoc for multi-line bodies; always assign `--assignee @me` when creating, claiming, or advancing an issue).
- **Read an issue**: `gh issue view <number> --json number,title,body,labels,comments`.
- **List issues**: `gh issue list --state open --json number,title,body,labels,comments --jq '[.[] | {number, title, body, labels: [.labels[].name], comments: [.comments[].body]}]'` with appropriate `--label` and `--state` filters.
- **Unified title convention**:
  - Spec: `spec(<scope>): <concise title>` (optionally append `(ADR-XXXX)`), labeled `spec`.
  - Standalone / Tier-A issue (no sub-tickets): `<type>(<scope>): <concise title>` (`<type>` in `feat|fix|refactor|test|docs|chore`), labeled `ticket:<type>` (or `fix(<scope>): <concise title>` with label `bug`).
  - Sub-ticket under a spec: `<type>(<scope>): [i/N] <end-to-end behavior>` (`<type>` in `feat|fix|refactor|test|docs|chore`), labeled `ticket:<type>`. Never leak internal grilling question numbers (e.g., `Q1, Q2`) into titles.
  - **In-place normalization of existing idea issues**: whenever work starts from an existing rough idea issue (whether promoted to a spec or executed as a standalone Tier-A issue), update that issue **in place** (`gh issue edit <n> --title ... --body ...`) with a compliant title, structured body (Goal / Acceptance Criteria / Scope) preserving the raw original text under `## Original Idea`, managed labels, and native Status—never create a duplicate issue and never leave raw idea titles/bodies unnormalized.
- **Managed labels & pruning**: run `node .agents/skills/setup-matt-pocock-skills/scripts/gh-issue-ops.mjs sync-labels --prune-defaults` during repo setup to create `spec`, `ticket:feat|fix|refactor|test|docs|chore`, `wayfinder:map|research|prototype|grilling|task`, `bug`, and exception triage labels (`ready-for-human`, `needs-info`, `needs-triage`), while pruning noisy GitHub defaults (`enhancement`, `documentation`, `duplicate`, `invalid`, `question`, `good first issue`, `help wanted`, `accessibility`, `wontfix`, `ready-for-agent`) and strictly preserving `autorelease:*`.
- **Apply labels idempotently**: `node .agents/skills/setup-matt-pocock-skills/scripts/gh-issue-ops.mjs ensure-labels --issue <number> --labels <a,b>`.
- **Make an issue a sub-issue of a parent (verified)**: `node .agents/skills/setup-matt-pocock-skills/scripts/gh-issue-ops.mjs link-sub-issue --parent <parent> --child <child> [--no-inherit-milestone]`. Resolves the numeric database ID `.id`, calls the native sub-issues API, reads back `parent_issue_url`, and automatically inherits the parent's Milestone when the parent has one and the child has none (pass `--no-inherit-milestone` only to opt out). **Never silently fall back** to text-only `Part of #<parent>`.
- **Blocking (verified)**: `node .agents/skills/setup-matt-pocock-skills/scripts/gh-issue-ops.mjs link-blocked-by --child <child> --blocker <b1,b2>`. Calls the native dependencies API and reads back GraphQL `blockedBy`. **Never silently fall back** to text-only `Blocked by`. A ticket is unblocked when every blocker is closed.
- **Assign an issue (`--assignee @me` mandatory)**: `node .agents/skills/setup-matt-pocock-skills/scripts/gh-issue-ops.mjs assign-issue --issue <n> [--assignee @me]`. Creating, claiming, or advancing an issue MUST assign `--assignee @me`.
- **Native Issue Status lifecycle**: use `node .agents/skills/setup-matt-pocock-skills/scripts/gh-issue-ops.mjs set-status --issue <n1,n2> --status "<Status>"` (automatically appends `--add-assignee @me` when transitioning to `In progress`, `In review`, or `Done` if `assignees` is empty):
  - `to-spec` published: `Backlog`
  - `to-tickets` completed: `Todo` (parent spec and all tickets; never bulk-set `In progress`)
  - `implement-spec` implementer starts a frontier ticket: `In progress` (that ticket + parent spec on first start)
  - `implement-spec` enters `code-review` / PR Ready for Review: `In review` (parent spec + completed tickets)
  - Merged / closed: `Done`
- **Verify a single issue (hard gate)**: `node .agents/skills/setup-matt-pocock-skills/scripts/gh-issue-ops.mjs verify-issue --issue <n> [--expect-status "<Status>"] [--draft]`. Hard-checks:
  - Title format vs. primary managed label, no `Q1`/`Q2` leakage, no deprecated noise labels, native Status, and non-empty `assignees` for `In progress`/`In review`/`Done`.
  - **Spec body gate (`spec` label)**: requires all 7 level-2 headings (EN, ZH, or ZH + parenthesized EN) and ≥1 numbered user story under `## User Stories`; pass `--draft` only for unfinalized QA draft specs during accumulation (finalized specs MUST pass without `--draft`).
  - **Ticket body gate (`ticket:*` label)**: standalone tickets (e.g., Tier A) do not require `[i/N]` or `## Parent`, but MUST include `## What to build`, `## Acceptance criteria`, and ≥1 `- [ ]` or `- [x]` task item.
  - **Concrete source file path hard gate**: narrow-regex violation rejecting explicit source/config file paths in the body while exempting URLs, helper script invocations (`gh-issue-ops.mjs`), fenced code blocks, and `## Further Notes` / `## Original Idea`.
- **Verify a spec and its sub-issues (hard gate)**: `node .agents/skills/setup-matt-pocock-skills/scripts/gh-issue-ops.mjs verify-spec --spec <spec> [--draft]`. Reuses full single-issue validation across parent and children, and additionally enforces: `subs.length > 0` whenever the parent Spec status is not `Backlog`; `[i/N]` index, `## Parent`, and denominator `N == subs.length` across every sub-ticket; when the parent Spec carries a Milestone, every sub-ticket must carry a Milestone (skipped when parent has no Milestone); and full 3-section ticket body + source-path gates.
- **Milestones (zero-config horizontal phase / wave container)**: Never use labels for phases or waves. Small repos without Milestones incur zero overhead ("existence activates"). For multi-phase or multi-wave initiatives (e.g., `M0: Architecture`, `M1: Wave 1`, `M2: Wave 2`, typically 3–5 coarse-grained Milestones per goal):
  - Idempotently create/update: `node .agents/skills/setup-matt-pocock-skills/scripts/gh-issue-ops.mjs milestone-create --title "<title>" [--description "<text>"] [--due-on <ISO8601>]` (alias: `ensure-milestone`)
  - Batch attach or clear: `node .agents/skills/setup-matt-pocock-skills/scripts/gh-issue-ops.mjs set-milestone --issue <n1,n2> (--milestone "<title|N>" | --clear)`
  - Inspect 4-state counts & `Work Type` capacity ratios: `node .agents/skills/setup-matt-pocock-skills/scripts/gh-issue-ops.mjs milestone-progress [--milestone "<title|N>"] [--project <N>] [--json]`
  - Close when all issues in the phase are done: `node .agents/skills/setup-matt-pocock-skills/scripts/gh-issue-ops.mjs close-milestone --milestone "<title|N>"`
- **Projects V2 control plane & 4-state Freeze Buffer (`Drafting → Frozen → In Progress → Done`)**:
  - Initialize board & custom fields (`Domain`, `Work Type`, `Scope Lock`, `Phase`): `node .agents/skills/setup-matt-pocock-skills/scripts/gh-issue-ops.mjs project-init (--title "<title>" | --project <N>)`
  - Link issues & set metadata: `node .agents/skills/setup-matt-pocock-skills/scripts/gh-issue-ops.mjs project-link --issue <n1,n2> [--project <N>] [--status Drafting] [--domain <d>] [--work-type <Feature|Debt-Refactor|Meta-CI|Spike>] [--scope-lock <scope>] [--phase <p>]`
  - Query or update Project V2 status/fields: `project-status` and `project-field-set`
  - Guarded state transitions: `freeze <issue>` (`Drafting → Frozen`, requires acceptance criteria + `Scope Lock`), `unfreeze <issue> --reason "<why>"` (`Frozen → Drafting` only), `claim <issue>` (`Frozen → In Progress`, forbids claiming `Drafting` or blocked issues), `complete <issue> [--close]` (`In Progress → Done`, irreversible terminal state).
- **Query the ready frontier (deterministic & conflict-free)**: `node .agents/skills/setup-matt-pocock-skills/scripts/gh-issue-ops.mjs frontier (--milestone "<title|N>" | --map <N> | --spec <N> | --project <N>) [--status Frozen] [--disjoint-scopes] [--max <N>] [--json]`. Returns structured JSON with overall/leaf progress, open buckets (`ready`, `blocked`, `waiting_human`, `containers`), and—when `--disjoint-scopes` / `--status` / `--max` are set—a greedily selected conflict-free `selected` list (`number`, `title`, `status`, `domain`, `workType`, `scopeLock`, `milestone`, `url`).
- **Count open blockers**: `gh api repos/<owner>/<repo>/issues/<n> --jq .issue_dependencies_summary.blocked_by` (open blockers only; 0 means startable).
- **Comment on an issue**: `gh issue comment <number> --body "..."`
- **Close**: post the explanation with `gh issue comment <number> --body "..."`, then `gh issue close <number>`. On an already-closed issue, `gh issue close --comment` drops the comment and still exits 0.

Infer the repo from `git remote -v`; `gh` does this automatically when run inside a clone.

File issues only into the user's own repo. Never file into `mattpocock/skills` (the repo these skills come from) unless the user owns it. In a fork, `gh` can default to the upstream parent, so before the first `gh issue create` of a session, check the target with `gh repo view --json nameWithOwner` and confirm it with the user if it is not their repo.

## Pull requests as a triage surface

**PRs as a request surface: no.** _(Set to `yes` if this repo treats external PRs as feature requests; `/triage` reads this flag.)_

When set to `yes`, PRs run through the same labels and states as issues, using the `gh pr` equivalents:

- **Read a PR**: `gh pr view <number>`, then `gh pr view <number> --comments` (off a TTY, `--comments` prints only the comments, not the body), and `gh pr diff <number>` for the diff.
- **List external PRs for triage**: `gh api --paginate 'repos/{owner}/{repo}/pulls?state=open' --jq '.[] | select(.author_association | IN("OWNER","MEMBER","COLLABORATOR") | not) | {number, title, author: .user.login, author_association, labels: [.labels[].name]}'`.
- **Comment / label / close**: `gh pr comment`, `gh pr edit --add-label`/`--remove-label`, `gh pr close`.

GitHub shares one number space across issues and PRs, so a bare `#42` may be either: resolve with `gh pr view 42` and fall back to `gh issue view 42`.

## When a skill says "publish to the issue tracker"

Create or update a GitHub issue following the conventions above.

## When a skill says "fetch the relevant ticket"

Read it as in **Read an issue** above.

## Wayfinding operations

Used by `/wayfinder`. The **map** is a single issue with **child** issues as tickets.

- **Map**: a single issue labelled `wayfinder:map`, holding the Notes / Decisions-so-far / Fog body.
- **Child ticket**: an issue linked to the map via `gh-issue-ops.mjs link-sub-issue --parent <map> --child <child>`. Labels: `wayfinder:<type>` (`research`/`prototype`/`grilling`/`task`). Once claimed, the ticket is assigned to the driving dev.
- **Blocking**: use `gh-issue-ops.mjs link-blocked-by`.
- **Frontier query**: run `node .agents/skills/setup-matt-pocock-skills/scripts/gh-issue-ops.mjs frontier --map <map>` (or `--milestone "<title>"` when the phase uses a Milestone) to list unblocked `ready` children (`blocked_by == 0`, excluding `waiting_human` and parent `containers`); skip already-assigned tickets and take the first in map order.
- **Claim**: `gh issue edit <n> --add-assignee @me`, the session's first write.
- **Resolve**: `gh issue comment <n> --body "<answer>"`, then `gh issue close <n>`, then append a context pointer (gist + link) to the map's Decisions-so-far.
{%- else -%}
# Issue 跟踪器：GitHub

本仓库的 issue 与 spec 存放在 GitHub Issues 中，常规操作使用 `gh` CLI，结构化写操作统一通过确定性脚本 `node .agents/skills/setup-matt-pocock-skills/scripts/gh-issue-ops.mjs` 执行。

## 约定

- **创建 issue（推荐写前本地预检入口）**：`node .agents/skills/setup-matt-pocock-skills/scripts/gh-issue-ops.mjs create-issue --title "..." (--body "..." | --body-file <path>) [--labels <a,b>] [--assignee @me] [--status "<状态>"] [--parent <N>] [--milestone <title|N>] [--draft] [--sub-ticket]`。在发起任何 GitHub 写 API 前执行零网络本地 Fail-Fast 预检，不合规即输出结构化违规并非零退出（未传 `--status` 时跳过 status/assignee 校验；`--draft` 仅放行未定稿 QA 草稿 Spec；`--sub-ticket` 强制子单校验 `[i/N]` 与 `## Parent`；传入 `--parent <N>` 且未显式指定 `--milestone` 时自动继承父单的 Milestone）。底层兜底：`gh issue create --title "..." --body "..." --assignee @me`（多行正文使用 heredoc；创建、认领或推进 issue 均必须指派 `--assignee @me`）。
- **读取 issue**：`gh issue view <number> --json number,title,body,labels,comments`。
- **列出 issue**：`gh issue list --state open --json number,title,body,labels,comments --jq '[.[] | {number, title, body, labels: [.labels[].name], comments: [.comments[].body]}]'`，按需搭配 `--label` 与 `--state` 过滤。
- **统一标题规范**：
  - Spec：`spec(<scope>): <简明标题>`（关联 ADR 时可选附 `（ADR-XXXX）`），贴 `spec` 标签。
  - 独立单 Issue（如 `/go` A 档，不拆子单）：`<type>(<scope>): <简明标题>`（无 `[i/N]` 编号，`<type>` 取 `feat|fix|refactor|test|docs|chore`），强制贴受管标签 `ticket:<type>`（纯缺陷可用 `fix(<scope>): <简明标题>` + `bug` 标签）。
  - Spec 下的子 Ticket：`<type>(<scope>): [i/N] <端到端行为标题>`，贴 `ticket:<type>` 标签。**严禁**将 `Q1, Q2` 等内部追问编号写进标题。
  - **已有想法 issue 原地规范化**：无论升级为 Spec 还是走 A 档单 Issue，只要任务源自用户已有的随手想法 issue，动工前必须**原地更新**该 issue（`gh issue edit <n> --title ... --body ...`）——重写规范标题、将正文重整为精简结构（目标 / 验收要点 / 范围）并在文末 `## 原始想法` 原样保留用户原话、贴齐受管标签并设置原生 Status，绝不另建重复 issue，也绝不允许保留未规范的原始标题/正文。
- **受管标签与清理**：仓库初始化或维护时运行 `node .agents/skills/setup-matt-pocock-skills/scripts/gh-issue-ops.mjs sync-labels --prune-defaults`，幂等创建 `spec`、`ticket:feat|fix|refactor|test|docs|chore`、`wayfinder:map|research|prototype|grilling|task`、`bug` 与例外分诊标签（`ready-for-human`、`needs-info`、`needs-triage`），同时删除 GitHub 默认噪音标签（`enhancement`、`documentation`、`duplicate`、`invalid`、`question`、`good first issue`、`help wanted`、`accessibility`、`wontfix`、`ready-for-agent`），并严格保护 `autorelease:*`。
- **幂等贴标**：`node .agents/skills/setup-matt-pocock-skills/scripts/gh-issue-ops.mjs ensure-labels --issue <number> --labels <a,b>`。
- **设为父 issue 的子 issue（强制校验）**：`node .agents/skills/setup-matt-pocock-skills/scripts/gh-issue-ops.mjs link-sub-issue --parent <parent> --child <child> [--no-inherit-milestone]`。脚本自动解析数字数据库 ID `.id`、调用原生 sub-issues API 并读回 `parent_issue_url` 校验；当父单已挂 Milestone 且子单未挂时自动继承父单 Milestone（仅显式传 `--no-inherit-milestone` 时跳过）；**禁止静默降级**为正文 `Part of #<parent>`。
- **阻塞关系（强制校验）**：`node .agents/skills/setup-matt-pocock-skills/scripts/gh-issue-ops.mjs link-blocked-by --child <child> --blocker <b1,b2>`。脚本调用原生依赖 API 并通过 GraphQL `blockedBy` 读回校验；**禁止退化**为仅写正文 `Blocked by`。当所有阻塞者均已关闭时，工单解除阻塞。
- **指派负责人（强制 `--assignee @me`）**：`node .agents/skills/setup-matt-pocock-skills/scripts/gh-issue-ops.mjs assign-issue --issue <n> [--assignee @me]`。创建、认领或推进 issue 均必须指派 `--assignee @me`。
- **原生 Issue Status 状态机**：通过 `node .agents/skills/setup-matt-pocock-skills/scripts/gh-issue-ops.mjs set-status --issue <n1,n2> --status "<状态>"` 切换（切至 `In progress` / `In review` / `Done` 时若 `assignees` 为空会自动追加 `--add-assignee @me`）：
  - `to-spec` 发布：`Backlog`
  - `to-tickets` 拆单完成：`Todo`（父 spec 与全部子工单；严禁批量设 `In progress`）
  - `implement-spec` 派发前沿工单开工：`In progress`（仅当前开工工单，首张开工时同步父 spec）
  - `implement-spec` 进入 `code-review` / PR Ready for Review：`In review`（父 spec 与全部已完成工单）
  - 合并关闭：`Done`
- **单 Issue 规范门禁**：`node .agents/skills/setup-matt-pocock-skills/scripts/gh-issue-ops.mjs verify-issue --issue <n> [--expect-status "<状态>"] [--draft]`。硬校验项：
  - 标题格式与主受管标签匹配、禁含 `Q1`/`Q2` 内部编号、无废弃噪音标签、原生 Status 合规，且 `In progress`/`In review`/`Done` 状态必须存在 `assignees`。
  - **Spec 正文门禁（`spec` 标签）**：硬校验 7 节二级标题（兼容纯英文、纯中文与中文加括号英文）及 `## 用户故事`/`## User Stories` 节至少 1 条编号用户故事；仅未定稿 QA 归集草稿允许传 `--draft` 豁免（定稿后必须不带 `--draft` 通过）。
  - **Ticket 正文门禁（`ticket:*` 标签）**：独立单 Issue（如 A 档）不强制 `[i/N]` 与 `## Parent`，但强制要求 `## What to build`、`## Acceptance criteria` 及至少 1 条 `- [ ]` 或 `- [x]` 任务项。
  - **具体源码文件路径硬拦截**：窄正则硬违规拦截正文中的具体源码/配置文件路径，自动豁免 URL、工具脚本调用（`gh-issue-ops.mjs`）、围栏代码块以及 `## 补充说明`/`## Further Notes`/`## 原始想法`/`## Original Idea` 节。
- **整单核验（强门禁）**：`node .agents/skills/setup-matt-pocock-skills/scripts/gh-issue-ops.mjs verify-spec --spec <spec> [--draft]`。对父 Spec 与全部子工单复用完整单 Issue 校验，并额外硬校验：父 Spec 非 `Backlog` 时必含至少 1 张子单（`subs.length > 0`）；全部子单强制校验 `[i/N]`、`## Parent` 与分母 `N == subs.length` 一致；当父 Spec 挂有 Milestone 时，强制校验所有子单均已挂 Milestone（父 Spec 无 Milestone 时自动跳过）；以及完整的 3 节正文与源码路径门禁。
- **Milestone（零配置横向阶段 / 波次容器）**：严禁用 Label 表达阶段或波次。无 Milestone 的中小型仓库零额外成本（“存在即启用”）；跨阶段或多波次大项目（如 `M0: 架构定调`、`M1: Wave 1`、`M2: Wave 2`，每个目标建议控制在 3–5 个粗粒度里程碑）统一使用：
  - 幂等创建/更新：`node .agents/skills/setup-matt-pocock-skills/scripts/gh-issue-ops.mjs milestone-create --title "<标题>" [--description "<说明>"] [--due-on <ISO8601>]`（兼容别名 `ensure-milestone`）
  - 批量挂载或清除：`node .agents/skills/setup-matt-pocock-skills/scripts/gh-issue-ops.mjs set-milestone --issue <n1,n2> (--milestone "<标题|编号>" | --clear)`
  - 统计四态数量与 `Work Type` 产能占比：`node .agents/skills/setup-matt-pocock-skills/scripts/gh-issue-ops.mjs milestone-progress [--milestone "<标题|编号>"] [--project <N>] [--json]`
  - 阶段收口关闭：`node .agents/skills/setup-matt-pocock-skills/scripts/gh-issue-ops.mjs close-milestone --milestone "<标题|编号>"`
- **Projects V2 控制面与四态定型缓冲带（`Drafting → Frozen → In Progress → Done`）**：
  - 初始化看板与通用字段（`Domain`、`Work Type`、`Scope Lock`、`Phase`）：`node .agents/skills/setup-matt-pocock-skills/scripts/gh-issue-ops.mjs project-init (--title "<标题>" | --project <N>)`
  - 挂载工单并写入字段：`node .agents/skills/setup-matt-pocock-skills/scripts/gh-issue-ops.mjs project-link --issue <n1,n2> [--project <N>] [--status Drafting] [--domain <模块>] [--work-type <Feature|Debt-Refactor|Meta-CI|Spike>] [--scope-lock <写锁>] [--phase <阶段>]`
  - 读写 Project V2 状态/字段：`project-status` 与 `project-field-set`
  - 守卫式状态流转：`freeze <issue>`（`Drafting → Frozen`，硬校验验收标准与 `Scope Lock`）、`unfreeze <issue> --reason "<原因>"`（仅限 `Frozen → Drafting`）、`claim <issue>`（`Frozen → In Progress`，严禁领用 `Drafting` 或被阻塞工单）、`complete <issue> [--close]`（`In Progress → Done`，终态不可逆）。
- **前沿领活查询（确定性 & 无冲突并发）**：`node .agents/skills/setup-matt-pocock-skills/scripts/gh-issue-ops.mjs frontier (--milestone "<标题|编号>" | --map <N> | --spec <N> | --project <N>) [--status Frozen] [--disjoint-scopes] [--max <N>] [--json]`。输出结构化 JSON，汇总总体与叶子燃尽进度、分桶列表（`ready`、`blocked`、`waiting_human`、`containers`），并在指定 `--disjoint-scopes` / `--status` / `--max` 时输出按 `Scope Lock` 贪心选出的无冲突并行 `selected` 列表（含 `number`、`title`、`status`、`domain`、`workType`、`scopeLock`、`milestone`、`url`）。
- **统计未关闭的阻塞者数量**：`gh api repos/<owner>/<repo>/issues/<n> --jq .issue_dependencies_summary.blocked_by`（仅统计 open 阻塞者；为 0 表示可开工）。
- **评论 issue**：`gh issue comment <number> --body "..."`
- **关闭 issue**：先用 `gh issue comment <number> --body "..."` 发说明，再执行 `gh issue close <number>`。对于已关闭的 issue，`gh issue close --comment` 会丢弃评论并仍返回 0。

通过 `git remote -v` 推断仓库；在克隆目录中运行 `gh` 时会自动识别。

只向用户自己的仓库提交 issue。除非用户是仓库所有者，否则绝不要把 issue 发到 `mattpocock/skills`（本套技能来源仓库）。在 fork 仓库中，`gh` 可能默认指向上游父仓库，因此在每次会话首次执行 `gh issue create` 前，先用 `gh repo view --json nameWithOwner` 检查目标，若不是用户自己的仓库，先向用户确认。

## 将 Pull Request 作为分诊入口

**PRs as a request surface: no.** _（若本仓库把外部 PR 当作特性请求处理，改为 `yes`；`/triage` 会读取此标记。）_

设为 `yes` 时，PR 与 issue 走相同的标签与状态流转，使用对应的 `gh pr` 命令：

- **读取 PR**：`gh pr view <number>`，再 `gh pr view <number> --comments`（非 TTY 下 `--comments` 只打印评论不打印正文），以及 `gh pr diff <number>` 查看 diff。
- **列出待分诊的外部 PR**：`gh api --paginate 'repos/{owner}/{repo}/pulls?state=open' --jq '.[] | select(.author_association | IN("OWNER","MEMBER","COLLABORATOR") | not) | {number, title, author: .user.login, author_association, labels: [.labels[].name]}'`。
- **评论 / 打标签 / 关闭**：`gh pr comment`、`gh pr edit --add-label`/`--remove-label`、`gh pr close`。

GitHub 的 issue 与 PR 共用同一套编号空间，因此裸写的 `#42` 可能是其中任意一种：先用 `gh pr view 42` 解析，失败再回退到 `gh issue view 42`。

## 当技能说“发布到 issue tracker”时

按上述约定创建或原地更新 GitHub issue。

## 当技能说“拉取相关工单”时

按上文**读取 issue** 的方式读取。

## Wayfinding 操作

供 `/wayfinder` 使用。**地图（map）**是一个单独的 issue，**子 issue** 作为各决策工单。

- **地图**：带 `wayfinder:map` 标签的单个 issue，正文包含 Notes / Decisions-so-far / Fog。
- **子工单**：通过 `gh-issue-ops.mjs link-sub-issue --parent <map> --child <child>` 挂载为地图的原生 sub-issue。标签为 `wayfinder:<type>`（`research`/`prototype`/`grilling`/`task`）。认领后指派给推动该任务的开发者。
- **阻塞关系**：通过 `gh-issue-ops.mjs link-blocked-by` 挂载原生阻塞边。
- **前沿查询**：运行 `node .agents/skills/setup-matt-pocock-skills/scripts/gh-issue-ops.mjs frontier --map <map>`（若阶段启用了 Milestone 也可传 `--milestone "<标题>"`），直接获取已解除阻塞（`blocked_by == 0`）且排除 `waiting_human` 与父级容器的 `ready` 子工单列表；跳过已有指派人的工单，按地图顺序取第一张。
- **认领**：`gh issue edit <n> --add-assignee @me`，作为会话的第一次写操作。
- **解决**：`gh issue comment <n> --body "<answer>"`，然后 `gh issue close <n>`，再向地图的 Decisions-so-far 追加一条上下文指针（要点摘要 + 链接）。
{%- endif %}
