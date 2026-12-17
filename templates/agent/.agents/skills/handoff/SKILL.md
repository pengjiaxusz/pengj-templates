---
name: handoff
description: >-
{%- if options["skill_lang"] == "en" %}
  Auto-invocable PR-first session handoff workflow: trigger whenever the user says "handoff", "hand off", "pass to the next agent", or wants another agent to pick up the work. Stops subagents, releases devbox leases, commits/pushes pending changes to a Draft PR, posts a structured handoff comment on the PR or primary Issue, and outputs an ultra-short copy-pasteable baton-pass prompt.
{%- else %}
  可自动触发的 PR 优先会话交接工作流：每当用户说“交接”、“handoff”、“让下一个 agent 接手”或希望移交当前进度时自动激活。按序停止子代理并归还热机、将未落盘改动提交推送至 Draft PR、把结构化交接文档以评论发布到 PR 或主 Issue，并输出可直接复制的 3–5 行超短接棒提示词。
{%- endif %}
argument-hint: "What will the next session focus on?"
---

{% if options["skill_lang"] == "en" -%}
# PR-First Session Handoff

Execute these 4 steps in order whenever handing off an active session so the next agent can resume with zero lost state:

1. **Stop Subagents & Release Hot Runner**:
   - Stop dispatching new subagents and settle/record any active subagents (do not leave orphaned background work).
   - Release any acquired remote hot runner (`devbox --run-id <ID> release --owner <owner>`) immediately to prevent lease leaks.

2. **Commit & Push Pending Code to a PR**:
   - Inspect all modified repositories and worktrees (`git status`).
   - Commit valid WIP or completed edits to the current feature branch (if currently on the default branch, create a `wip/<slug>` branch first) and `git push -u origin <branch>`.
   - If no PR exists for the branch yet, open a **Draft PR** (`gh pr create --draft`) so zero orphan local edits remain stranded.

3. **Post Structured Handoff Comment to the PR (or Primary Issue)**:
   - Post the handoff document as a comment on the active PR (or on the primary Issue if no code PR applies; fall back to `$TMPDIR` / `%TEMP%` only as a last resort when neither PR nor Issue exists).
   - Always use a single-quoted heredoc (`cat <<'EOF'`) when passing Markdown containing backticks to GitHub CLI so backticks are never expanded by the shell.
   - Include:
     - **Goal** (tailored to any user arguments for the next session)
     - **Completed & Commit SHAs** (plain-text `owner/repo#N` + short SHAs)
     - **Remaining TODOs & Exact Entry Points** (file paths, commands, or next wave)
     - **Key Decisions & Dead Ends Ruled Out** (link to existing Specs/ADRs/diffs instead of duplicating them)
     - **Suggested Skills** (exact skill names the next agent should invoke)
   - Redact all secrets, API keys, tokens, passwords, and PII.

4. **Output a 3–5 Line Copy-Pasteable Baton-Pass Prompt**:
   - End your reply with a concise 3–5 line prompt the user can copy-paste straight into the next agent, containing:
     - Plain-text repo/PR or Issue identifier (e.g., `owner/repo#123`, never Markdown link syntax that link rewriters can corrupt)
     - Handoff comment URL
     - One-sentence continuation goal
     - Suggested trigger command (e.g., `/autopilot`)
{%- else -%}
# PR 优先会话交接工作流

当需要向下一任 Agent 交接当前进度时，严格按以下 4 步执行，确保零上下文丢失、零孤儿改动、零热机泄露：

1. **停止子代理并归还热机**：
   - 立即停止派发新子代理，记录/收束全部活跃子代理状态。
   - 立即归还已租用的远程热机（`devbox --run-id <ID> release --owner <owner>`），避免租约泄露。

2. **提交并推送未落盘代码到 PR**：
   - 检查所有已改动的仓库与 worktree（`git status`）。
   - 将有效 WIP 或已完成改动提交到当前特性分支（若当前在默认分支，先切出 `wip/<slug>` 分支）并 `git push -u origin <branch>`。
   - 若该分支尚无 PR，立即创建 **Draft PR**（`gh pr create --draft`），绝不在本地遗留孤儿改动。

3. **交接文档以评论发布到 PR（或主 Issue）**：
   - 将结构化交接文档作为评论发布到当前 PR（若无代码 PR 则发到主 Issue；仅当两者均不存在时才以 `$TMPDIR` / `%TEMP%` 作为最后兜底）。
   - 向 GitHub 写入含反引号的 Markdown 时，一律使用单引号 heredoc（`cat <<'EOF'`），防止反引号被 Shell 展开。
   - 交接评论需包含：
     - **目标**（若用户传入参数，据此聚焦下一轮会话方向）
     - **已完成项与 Commit SHA**（纯文本 `owner/repo#N` 与短 SHA）
     - **未完成待办与精确入口**（文件路径、命令或下一波次动作）
     - **关键决策与已排除踩坑**（已有 Spec/ADR/diff 仅附路径或 URL，不重复粘贴）
     - **建议加载的技能（Suggested Skills）**（列出下一个 Agent 应调用的技能名）
   - 严格脱敏，剔除所有 API 密钥、Token、密码与敏感信息。

4. **输出 3–5 行可直接复制的接棒提示词**：
   - 回复末尾提供一段 3–5 行超短提示词供用户直接粘贴给下一个 Agent，包含：
     - 纯文本仓库与 PR/Issue 编号（如 `owner/repo#123`，避免平台改写 Markdown 链接）
     - 交接评论 URL
     - 一句话续跑目标
     - 建议触发词（如 `/autopilot`）
{%- endif %}
