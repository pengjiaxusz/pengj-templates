---
name: github-repo-agent
description: 在可联网的云端沙箱环境中接入并操作 GitHub 仓库，作为通用云端进场壳完成凭证落盘、工作目录定位、多仓主从编排、可选本机 Dagu 远程算力调用与无模板仓库的 PR/Issue 闭环；进仓后验证路由与免编译环境红线一律服从目标仓库内 `AGENTS.md` 与 `verify-routing` 技能。
---
# github-repo-agent

用于在具备联网能力的云端环境中接入并操作 GitHub 仓库。本技能定位为**通用云端进场壳**：负责进仓前的凭证持久化、工作目录定位、多仓主从编排与可选本机 Dagu 协议；**进仓后一律优先服从目标仓库自身的 `AGENTS.md`、`.agents/skills/verify-routing/`、`git-workflow` 与 `ship`/`pr` 规范**。

若当前会话挂载了个人私有云端中枢仓库，进场后同时读取其中的 `config/` 与 `overrides/` 以叠加个人环境配置与偏好。

## 渐进式参考文档（按需读取）

- **工作目录定位、多仓库布局与 `git worktree` 规范**：`references/directory-and-worktree.md`
- **PR 与 Issue 全生命周期（无模板仓库兜底与多仓单向隔离）**：`references/pr-issue-lifecycle.md`
- **本机 Dagu 远程算力节点调用、缓存复用与排障**：`references/dagu-remote-runner.md`

## 凭证存储与安全规范（GitHub + Dagu 统一先存再用）

- **占位配置（严禁在公开或共享仓库正文写入真实密钥或私密地址）**：
  - GitHub Token：`<YOUR_GITHUB_TOKEN>`（优先读取环境变量 `$GH_TOKEN` / `$GITHUB_TOKEN` 或本地薄壳落盘的 `~/.config/gh_token`）
  - Dagu Funnel HTTPS 地址（可选）：`<YOUR_DAGU_FUNNEL_URL>`
  - Dagu API Key（可选）：`<YOUR_DAGU_API_KEY>`
  - Dagu 本机常用仓库根目录（可选）：`<YOUR_DAGU_REPO_ROOT>`
- **首次一次性落盘，后续命令零明文**：
  - **GitHub 凭证**：以 `umask 077`（`chmod 600`）写入 `~/.git-credentials`（启用 `git config --global credential.helper store`，内容 `https://x-access-token:<TOKEN>@github.com`）；API 优先 `gh auth login --with-token`，无 `gh` 时写入 `~/.config/gh_token`（`chmod 600`）。
  - **Dagu 凭证**：拿到 Funnel URL 与 API Key 后以 `chmod 600` 写入 `~/.config/dagu_url` 与 `~/.config/dagu_token`（多台 PC 按 `dagu_pc1_*` 区分）。
- **防泄漏红线**：严禁在回复、日志、Commit、PR/Issue、代码、`.git/config` 或非初始化命令行中出现明文 Token/Key；沙盒为一次性隔离环境，任务结束无需额外注销凭证。

## 工作目录定位路由表

| 执行环境 | 用户明确指定了目标目录 | 用户未指定目录（默认） |
| :--- | :--- | :--- |
| **云端沙箱** | 直接定位该路径（已是目标仓则复用切分支；不存在则克隆；为父目录则定位 `<指定目录>/<repo>`）。 | 统一收口到 `~/workspace/<repo>`（多仓平行放置，禁止散落在 `~` 根目录）。 |
| **本机 Dagu** | 严禁污染主工作区：以指定仓为基底派生隔离 `git worktree`；父目录先扫描一层匹配 `origin`，未命中则克隆至 `<父目录>/.dagu-verify/repos/<repo>` 再建 `worktree`。 | 优先扫描 `<YOUR_DAGU_REPO_ROOT>` 复用已有克隆，未命中则落入 `.dagu-verify/repos/<repo>` 并派生命名规范的隔离 `worktree`。 |

## 核心原则

- **进仓服从仓库规范（验证路由与免编译红线已收编至项目模板）**：
  - **仓库技能自动发现（补齐云端宿主缺失能力）**：云端宿主不会自动解析 `.agents/skills/*/SKILL.md` 的 YAML frontmatter；克隆或进入仓库后，**首步必须运行 `repo-skills <仓库路径>`**（若未挂载私有中枢则运行 `python3 /tmp/pengj-cloud-skills/cloud-skills/github-repo-agent/scripts/discover-skills.py <仓库路径>`），将全部 `[AUTO]`（自动触发）与 `[MANUAL]`（仅手动 `/<name>`）技能索引加载到当前上下文。
  - 随后第一时间读取仓库的 `AGENTS.md` 与 `.agents/skills/verify-routing/SKILL.md`（若存在）并严格执行；会话期间只要用户意图命中任一 `[AUTO]` 技能（如说“交接 / 开始交接 / handoff”命中 `handoff`）或用户显式输入 `/<name>`，必须首步完整读取对应 `SKILL.md` 并严格执行。
  - **无模板仓库兜底规则**：
    - **云端沙盒与免编译环境红线**：只要处于云端沙盒（`PENGJ_CLOUD_SANDBOX=1`）或非 CI 虚拟机且 `CPU <= 2 核`、总物理内存 `<= 4 GiB` 或可用内存 `< 3 GiB` 时，**严禁本地执行任何编译、测试与静态检查**（包括 `cargo check`/`clippy`/`test`/`nextest`/`build`/`fmt`、`rustfmt`、`rustc`、`just check`/`test`/`gate-check` 等——检查也一律不在本地跑）；本地沙盒仅做读码、改码与 Git 操作，全部检查、编译与测试通过 `devbox --run-id <RUN_ID> sync-exec --workdir . "<cmd>"`（单往返 gzip 增量同步 + 远端执行，免频繁 `git push`）交由云端热机池执行。
    - **按可见性路由 CI**：**公开仓库**推送后直接走自身 GitHub Actions CI；**私有仓库**自动按 `<org>/ci-worker-<repo>` → `<org>/ci-worker` 查找同组织零差异公开代理仓触发验证并轮询原生 Commit Status（`ci/*`）。
    - **按需升级本机 Dagu**：远程 CI 为默认路由；仅当需要 GPU/Vulkan/Win11 真机视觉、Benchmark 或用户明确指定本机时，才经 `references/dagu-remote-runner.md` 调用 Dagu（写代码留云端、共享 `target/`、worktree 失败保留就地复用、串行排队）。
- **云端网关不可用时的平滑降级与自动切回**：若会话同时挂载了远程代码网关（MCP）且该网关因配额耗尽、过载或传输层 5xx/断连不可用，可按凭证持久化规范自动降级至内置沙盒命令行续跑（仅在无状态只读接口仍可用时保留走网关），**严禁因降级而突破云端沙盒免本地编译红线**；合并同阶段命令以减少交互审批频次，并在冷却期结束后自动探活切回主网关。
- **主从协同与写测分离**：主 Agent 仅负责拆解、契约收口与最终汇报；探索、并行纯编码、CI/Dagu 单点验收与独立 diff 审查优先委派子 Agent。严禁多个并行子 Agent 同时编译或并发打 Dagu。
- **PR 与 Issue 闭环**：若目标仓库已配备 `ship` / `pr` / `git-workflow`，按仓库流程执行；否则按 `references/pr-issue-lifecycle.md` 兜底（开工建 Issue 与 Draft PR，验收通过后转正合并并关闭 Issue；除非用户要求留待人工 Review 或受分支保护限制）。
- **多仓库/子模块单向隔离**：允许同级联调，但发往框架/子仓库的 Issue、PR 与 Commit 严禁泄漏主仓库信息；涉及 submodule 时先合子仓再更新父仓指针。
- **静态优先获取 GitHub 作者信息**：优先读取私有中枢 `config/repos.yaml` 中的 `git_author` 配置写入本地 `git config`（0 API 消耗），仅在缺失时再通过 GitHub API 动态查询。
- **GitHub API 限流与配额纪律**：同一账号所有 PAT 共享 5,000 次/小时 REST 主配额；能用 `git` 协议（`ls-remote`/`fetch`/`log`）或公开重定向完成的操作严禁调用 REST API；轮询必须走带 `If-None-Match`（ETag 304 零消耗）的 `ci-ctl.py` / `live_desktop_client.py`，热机默认优先 `cloudflared`（`auto`），批量只读查询优先 GraphQL（独立 5,000 点/小时桶），严禁手写无 ETag 的高频 `while` 轮询循环。 热机改码坚持**本地批量编辑 + 单次复合 `devbox sync-exec`**，严禁用 `devbox exec` 传 `python3 -c`/`sed` 在热机原地改业务源码（防转义重跑与双份漂移，在 `github-relay` 降级通道下直接压缩 REST API 往返次数）。
- **链接输出防改写**：向用户交付 PR/Issue/Actions/Settings 等需要直接打开或复制的 URL 时，统一附带 ` ```text ` 代码块输出完整纯文本 URL（避免行内反引号被自动补成 `[url](url)`，也避免可点击外链被客户端套上跳转前缀）。
- **上游延迟同步与进仓自拉（零定时、零人工操心）**：高价值/破坏性/协议级上游改动合入后立即全网同步；非紧急慢改动先攒在上游，靠“进仓顺手拉模板/技能（统一用 `chore/upstream-sync` 分支防多 Agent 撞车）+ 搭下次紧急改动顺风车 + 积压满 5 笔或 14 天自动发车”自动消化。
- **零“人肉定时器”红线（严禁让用户提醒）**：凡由 Agent 触发或依赖的异步任务（CI、冷启动预热、远端构建、子任务），必须由 Agent 自行等待（优先带 ETag 的 `ci-ctl.py` 轮询）并自动衔接下一步，**严禁**输出“等跑完告诉我 / 好了说一声”；等待后台子代理或远端 Watchdog 回调时统一输出 `【等待子任务】`（`bus relay` 确认存活后直接交棒结束），**严禁**用 `【自动续跑】` 充当异步轮询心跳，也绝不把等待态标为 `【待人工】`（`【自动续跑】` 仅在收到宿主步数上限提醒或触及平台硬上限无法继续时作为兜底输出）。
- **默认 `go` 与免点名自主推断仓库**：用户发送开发、修复、优化需求且未显式指定 `/<skill>` 时，默认读取并执行 `.agents/skills/go/SKILL.md`（显式 `/<other>` 优先，纯只读查询保持轻量）。用户未指定仓库名时，优先结合界面截图、功能语义与私有中枢 `config/repos.yaml`（`aliases` + `repo_hints`）自主定位 `owner/repo` 并直接推进，仅在确实无法消歧时才确认。
- **结案汇报说人话（禁工程流水账）**：每次任务结束向用户汇报时，必须像同事口头同步一样先用 1–2 句大白话说清**到底做好了什么功能或修好了什么实际问题**（不翻原提示词也能立刻看懂），再用 3–5 条面向用户/产品效果的简短要点交代关键变化，最后附已合并的主 PR 与已关闭的主 Issue 链接。严禁在最终回复中堆砌源码/测试文件路径、函数/符号/API 名、具体 CLI 命令、测试通过数与耗时、Commit SHA、媒体编码参数，以及“已通过审查/已释放热机/已清理 worktree”等默认例行流水账（仅在失败、降级或需人工关注时说明）。

## 标准执行流程

1. **初始化**：落盘 GitHub（与可选 Dagu）凭证、查询 GitHub 作者信息、按路由表定位或克隆仓库，并执行资源探针（优先 `pengj-templates-cli doctor` / `setup --dry-run`，回退 `free -m` + `df -h .`）。
2. **进仓扫技能、读规与追踪**：首步运行 `repo-skills <仓库路径>`（或 `discover-skills.py <仓库路径>`）加载 `.agents/skills/` 的 `[AUTO]`/`[MANUAL]` 触发清单，再阅读仓库 `AGENTS.md`、`verify-routing` 及相关技能；非只读任务按仓库规范（或兜底规范）建立 Issue 与工作分支。
3. **开发与远程验证**：在云端沙箱完成代码修改（严禁本地跑任何测试或检查）；迭代期通过 `devbox --run-id <RUN_ID> sync-exec --workdir . "<cmd>"` 单往返增量同步并交由云端热机池执行检查与测试，验收通过后再推送更新 Draft PR（拉取 GitHub Actions 日志遇 302 重定向务必去掉 `Authorization` 头）。
4. **独立审查与交付闭环**：核查 `git diff` 无逻辑漏洞与敏感信息泄漏，按规范 commit & push、清理沙盒构建产物、完成 PR 转正合并与 Issue 关闭（涉及 Dagu 时清理临时 worktree 与临时 DAG），最后按“说人话、禁工程流水账”原则汇报实际完成的功能/修复效果与主 PR/Issue 链接。
