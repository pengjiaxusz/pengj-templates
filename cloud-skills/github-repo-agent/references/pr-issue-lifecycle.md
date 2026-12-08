# PR 与 Issue 全生命周期管理规范（开工即开、完工即合/关）

本参考文档规范在 `github-repo-agent` 执行过程中如何全流程管理 GitHub Issue 与 Pull Request，确保每个非只读任务都有清晰的追踪起点与完整的交付闭环。

---

## 一、开工即开启（初始化与首推阶段）

### 1. Issue 先行追踪（`gh issue create`）
- **适用范围**：所有涉及代码修改、缺陷修复、文档重构、CI 调整或功能新增的任务（纯只读查询/代码解读类任务除外）。
- **执行时机**：在克隆仓库、完成初步探索并准备切出工作分支前执行。
- **复用 vs 新建**：
  - 若用户已明确给出目标 Issue 编号（如 `#42`），先调用 `gh issue view 42` 确认状态；若已关闭且任务为重开修复，按需 `gh issue reopen 42` 或新建关联 Issue。
  - 若尚无对应 Issue，**立即创建新 Issue**：
    ```bash
    gh issue create \
      --title "<类型>: <简明扼要的任务目标>" \
      --body "## 背景与目标\n<需求描述>\n\n## 验收标准\n- [ ] <核心交付项 1>\n- [ ] <核心交付项 2>"
    ```
  - 记下返回的 `<issue_number>`，后续分支名（如 `feat/issue-42-xxx` 或 `fix/issue-42-xxx`）与隔离 `worktree` 目录名（`<项目名>-issue-42-<简述>`）统一带上该编号。

### 2. Draft PR 尽早占坑（`gh pr create --draft`）
- **执行时机**：切出工作分支并完成首个基础骨架/阶段性 Commit 首次 `git push -u origin <branch>` 后，**立即创建 Draft PR**，不要等到全部开发结束才建 PR。
- **Draft PR 正文模板**：
  ```markdown
  Closes #<issue_number>

  ## 任务目标
  <简述本次改动解决的问题>

  ## 实施进度 Checklist
  - [x] 初始化分支与基础框架
  - [ ] 核心逻辑实现
  - [ ] 本地门禁 / CI / Dagu 验收通过
  - [ ] 独立代码审查无误

  ## 验证记录
  - 运行中...
  ```

---

## 二、过程中同步更新

- 每当完成一个重要里程碑并 `git push` 新 Commit 后，顺手更新 Draft PR 正文勾选已完成的 Checklist（`gh pr edit <pr_number> --body "..."`），保持远端状态与实际代码进度一致。

---

## 三、完工即合并与关闭（最终交付阶段）

当且仅当满足以下全部条件时，执行自动转正、合并与闭环：
1. 所有变更已完整 `git push` 至远端工作分支；
2. 对应分级路由的全部必需验收（本地门禁 + GitHub Actions CI + 本机 Dagu 真机验证）均已绿灯通过；
3. 独立核查型子 Agent 审查 `git diff` 无逻辑漏洞、无敏感信息泄漏。

### 1. 转正 PR（`gh pr ready`）
- 更新 PR 正文，将 Checklist 全部勾选，补充清晰的「改动摘要」与「验证结果（本地 / CI / Dagu）」：
  ```bash
  gh pr edit <pr_number> --body "<完整交付总结与验证结果>"
  gh pr ready <pr_number>
  ```

### 2. 直接合并 PR（`gh pr merge`）
- **合并策略选择**：
  - 优先遵循目标仓库 `CONTRIBUTING.md`、`AGENTS.md` 或仓库默认设置（可通过 `gh repo view --json squashMergeAllowed,mergeCommitAllowed,rebaseMergeAllowed` 查询）。
  - 默认使用 Squash 合并并清理远端临时分支：
    ```bash
    gh pr merge <pr_number> --squash --delete-branch
    ```
  - 若仓库禁用 Squash 或明确要求保留提交历史，则改用 `--merge --delete-branch` 或 `--rebase --delete-branch`。
- **安全例外（仅在以下情况暂停自动合并）**：
  - 用户在对话中**明确指示**「只提 PR 不要合并」「留给我自己 review 后合并」；
  - 目标仓库启用了严格的分支保护规则（Branch Protection / Ruleset），强制要求外部协作者 Code Review Approval 或特定外部门禁，导致当前凭证调用 `gh pr merge` 被 GitHub 拒绝。
  - 命中上述例外时，保持 PR 处于 `Ready for review`（非 Draft）状态，在最终汇报中明确给出 PR 链接及未自动合并的具体原因。

### 3. 确认关闭关联 Issue（`gh issue close`）
- PR 合并完成后，立即检查关联 Issue 状态：
  ```bash
  gh issue view <issue_number> --json state -q .state
  ```
- 若因为合并目标非默认分支、PR 描述格式原因导致状态仍为 `OPEN`，**显式执行关闭并补充闭环说明**：
  ```bash
  gh issue close <issue_number> --comment "已通过 PR #<pr_number> 完成并合并，相关验证均已通过。"
  ```
- 若 PR 因安全例外暂未合并，则同步保留 Issue 为 `OPEN` 状态（可在 Issue 下评论附上已转正的 PR 链接）。

---

## 四、多仓库与子模块单向隔离铁律

- **允许联调，严禁反向泄漏**：主仓库与框架/子仓库可以在云端沙箱同级目录联合调试；但发往框架/子仓库的任何 Issue 标题、Issue 正文、Commit 信息、PR 标题及 PR 正文中，**严禁提及、引用、链接或暗示主仓库的名称、业务场景或私有信息**。
- **父子仓库闭环顺序**：涉及 Git submodule 时，必须先完成子仓库 PR 合并与 Issue 关闭，确认子仓库默认分支最终合并 Commit SHA 后，更新父仓库子模块指针并推送，最后再合并父仓库 PR 并关闭父仓库 Issue。
