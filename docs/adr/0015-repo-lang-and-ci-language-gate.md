# ADR 0015: 统一仓库主语言（`repo_lang`）与 CI 工作流语言门禁

- **状态**：已采纳
- **日期**：2026-12-18

## 背景

此前仓库面向人的语言配置被拆分为两条独立轴：`manifest.json` 中的 `options.skill_lang`（模板文案/技能文档语言）与 `options.commit_zh`（对应 `gate.toml` 的 `commit.subject_lang`，提交主题语言）。这种分裂带来了三类问题：

1. 同一仓库几乎总是使用统一的协作语言，拆分后每次初始化都要同时传 `--skill-lang en --no-commit-zh`，且 `gate.toml` 模板对缺省 `commit_zh` 曾出现与引擎默认不一致的边界 bug。
2. `.github/workflows/*.yml` 中的工作流 `name:`、step `name:` 与输入 `description:` 缺乏自动化门禁，导致中文仓库出现英文/中英混杂的工作流名称，英文仓库偶尔漏入中文提示。
3. 存量仓库的 `manifest.json` 仍持久化旧键 `skill_lang` / `commit_zh`，需要无痛平滑迁移。

## 决策

1. **统一为单一仓库主语言 `repo_lang`（`"zh"` | `"en"`，默认 `"zh"`）**：
   - `manifest.json` 统一落盘 `options.repo_lang`，同时与代码语言轴 `options.chinese_programming` 及恒为英文的技能脚本保持正交。
   - 读取存量 `manifest.json` 时自动兼容推导（`repo_lang` > `skill_lang` > `commit_zh` > `"zh"`），执行 `init` / `adopt` / `update` 写回时归一化为 `options.repo_lang` 并清理旧键。
   - CLI 提供 `--repo-lang <zh|en>` 作为主参数，保留隐藏的 `--skill-lang` / `--no-commit-zh` 兼容解析。
   - `gate.toml` 引入顶层 `repo_lang = "zh" | "en"`（缺省回退读旧 `commit.subject_lang`，两者缺省默认 `"zh"`），同时驱动提交主题语言校验与 CI 语言校验。
2. **新增 CI 工作流语言门禁（`pengj-templates-cli gate check-ci-lang`）**：
   - 扫描 `.github/workflows/*.yml` / `*.yaml`：
     - `repo_lang = "zh"`：每个非纯内部 `workflow_call` 的用户可见工作流，其顶层 `name:` 必须包含至少 1 个汉字；job ID 与 required status check 名称保持 ASCII 不受限。
     - `repo_lang = "en"`：顶层 `name:`、step `name:` 与输入 `description:` 均不得包含任何汉字。
   - 接入 `templates/ci/.github/workflows/gate.yml`、`.github/workflows/gate-reusable.yml`、`just gate-check` 与本地 `pre-commit` / `pre-push` 门禁，可通过 `[project] disabled = ["ci-lang"]` 按需关闭。

## 后果

- **正面**：新老仓库均以单一 `repo_lang` 保持文档、提交信息与 CI 工作流语言一致；存量项目升级零破坏。
- **负面**：若个别中文仓库有意保留纯英文用户可见工作流名称，需在 `.pengj-templates/gate.toml` 的 `[project] disabled` 中显式豁免 `"ci-lang"`。
