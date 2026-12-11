# GitHub 私有仓与公开仓 Web 及移动端内联媒体托管方案调研

- **调研工单**：[`pengjiaxusz/pengj-templates#324`](https://github.com/pengjiaxusz/pengj-templates/issues/324)
- **关联主地图**：[`pengjiaxusz/pengj-templates#323`](https://github.com/pengjiaxusz/pengj-templates/issues/323)（只读上下文，本调研不修改主地图）
- **调研日期**：2026-12-11
- **适用仓库**：
  - 私有仓：`DuntingProject/dunting`（`private: true`）、`ChahuProject/chahu-render-debugger`（`private: true`）
  - 公开仓：`unbound-ui/unbound-ui`（`private: false`）
  - 公开代理仓（安全边界参照）：`pengjiaxusz/ci-worker`（`private: false`）

---

## 1. 一句话核心结论

**在所有 4 种原生路径中，唯有方案 A（GitHub 原生 `user-attachments` 配合官方 `gh >= v2.99.0` 的 `--attach` 参数，建议统一升级至 `v2.107.0`）能同时满足「私有仓与公开仓一致鉴权、GitHub Web 桌面端与 Mobile App（iOS/Android）原生内联渲染 PNG/GIF/WebP + 原生 `<video>` 播放 H.264 MP4、零仓库体积膨胀、防死链且零公开代理仓泄漏」的全部硬约束。**

`qa-accept` 第 7 节引用的 `gh pr comment --attach` **已在官方 GitHub CLI `v2.99.0`（2026-09-01）正式 GA**，但当前运行容器预装的 Debian 源 `gh` 版本为 **`v2.23.0`（2023-02-27）** 且无扩展，故本地直接调用会缺失该参数；此外，经查 `cli/cli` 源码，**`uploads.github.com/user-attachments/assets` 并非对所有 GitHub App 安装令牌（`ghs_`）开放**，CI 侧若使用自定义 GitHub App 令牌（如 `ci-worker/scripts/gh_app_token.py`）需实测或改用目标仓写权限 PAT（`ghp_` / `github_pat_`）。

---

## 2. 环境与 `gh --attach` 生态实测核验

### 2.1 当前运行环境实测（2026-12-11）

| 检查项 | 实测结果 | 影响 |
| :--- | :--- | :--- |
| 当前容器 `gh --version` | `gh version 2.23.0 (2023-02-27 Debian 2.23.0+dfsg1-1)` | 落后官方最新版（`v2.107.0`，2026-12-10 发布）3 年以上；无 `--attach` 参数，且 `gh issue view` 因 GraphQL `projectCards` 废弃而报错 |
| 已安装扩展 `gh extension list` | 空（无任何扩展） | 未安装 `gh-attach` / `gh-image` 等第三方扩展 |
| 当前鉴权凭证 `gh auth status` | `ghp_***`（Classic PAT，scopes: `read:org, read:user, repo, user:email, workflow`） | 权限与令牌类型完全满足官方 `gh --attach` 要求，**唯一阻塞仅为 `gh` 二进制版本过旧** |

### 2.2 `gh --attach` 官方机制与源码级核查

1. **官方 GA 与覆盖命令**：GitHub CLI 在 [`v2.99.0`（2026-09-01）](https://github.com/cli/cli/releases/tag/v2.99.0) 正式 GA `--attach` 参数（[GitHub Changelog](https://blog.github.com/changelog/2026-09-01-github-cli-media-in-issues-pull-requests-and-comments/)、[GitHub Docs: Attaching files with GitHub CLI](https://docs.github.com/en/github-cli/github-cli/attaching-files-with-github-cli)），覆盖全部 6 个写 Markdown 命令：`gh issue create/edit/comment` 与 `gh pr create/edit/comment`（可与 `--edit-last` 联用实现原地更新不盖楼）。
2. **底层上传协议（源自 `cli/cli` 源码 `internal/attachments/client.go` 与 `internal/ghinstance/host.go`）**：
   - 上传端点：`POST https://uploads.github.com/user-attachments/assets?name=<basename>&content_type=<mime>&repository_id=<numeric_repo_id>`
   - 请求头：`Content-Type: application/octet-stream`、`Accept: application/vnd.github+json`、`Authorization: Bearer <token>`
   - 响应体：`{"url": "https://github.com/user-attachments/assets/<uuid>"}`
   - 权限要求：目标仓需具备 `WRITE` / `MAINTAIN` / `ADMIN` 权限（`READ` / `TRIAGE` 端点返回 `404`）；不支持 GitHub Enterprise Server（GHES），支持 GitHub.com 与 GitHub Enterprise Cloud。
3. **支持格式与硬性上限（源自 `cli/cli` `internal/attachments/userasset.go`、`flags.go` 与 [GitHub Docs: Attaching files](https://docs.github.com/en/get-started/writing-on-github/working-with-advanced-formatting/attaching-files)）**：
   - **支持扩展名**：`.png`、`.jpg`/`.jpeg`、`.gif`、`.webp`、`.svg`、`.mp4`、`.mov`、`.webm`。
   - **体积上限**：图片与 GIF **10 MB**；视频在 Free 计划下 **10 MB**，付费计划（Pro/Team/Enterprise）下 **100 MB**（需为组织成员、外部协作者或付费账户）。
   - **单次数量上限**：单条命令最多重复 **50** 个 `--attach`（`maxAttachments = 50`）。
   - **视频语法约束**：视频仅当裸 URL 独占一个段落时才会被 GitHub 渲染为原生 HTML5 `<video>` 播放器；传 `--attach demo.mp4#alt` 会报错，包裹在 `![alt](url)` 中会破坏播放。
4. **关键边界发现 —— Token 类型演进（源自 `cli/cli` 提交历史）**：
   - 初始 PR [`cli/cli#14180`](https://github.com/cli/cli/pull/14180) 仅允许 `gho_`（OAuth）、`ghp_`（Classic PAT）、`github_pat_`（Fine-grained PAT）。
   - 2026-09-24（`9b6eae1`）与 2026-10-23（`fa812ef`、`17ac598`）后，`cli/cli` 移除客户端白名单改为交由服务端判定，但源码明确注释：`// The credential is left to the endpoint, which accepts tokens from only some GitHub Apps.`
   - **工程含义**：个人 PAT（`ghp_` / `github_pat_`）与 OAuth（`gho_`）**100% 稳定可用**；但 `ci-worker` 中通过 `scripts/gh_app_token.py` 签发的自定义 GitHub App 安装令牌（`ghs_`）**可能被 `uploads.github.com` 拒收**，在接入 CI 自动上传前必须实测，或在热机/CI 交付环节准备专用最小权限 PAT。
5. **第三方扩展定位**：社区早期扩展（如 `drogers0/gh-image`、`Addono/gh-attach`）依赖抓取浏览器会话 Cookie（`user_session`），在无头 CI/2FA/SSO 环境下极易失效，且已被官方 `gh v2.99.0+ --attach` 完全替代，**不再推荐引入**。

---

## 3. 四种方案全维度实证对比矩阵

| 维度 | 方案 A：GitHub 原生 `user-attachments`（`gh --attach`） | 方案 B：目标仓孤儿分支（如 `visual-evidence`）+ `?raw=true` / `raw.githubusercontent.com` | 方案 C：私有草稿 Release（`untagged-...`）/ 正式 Release 资产 | 方案 D：GitHub Actions Artifact / GitHub Pages / Secret Gist |
| :--- | :--- | :--- | :--- | :--- |
| **私有仓 PNG / GIF / WebP（Web 桌面端）** | **原生内联**（已登录会话自动签发短时 JWT 渲染） | `blob/<ref>/...?raw=true` 登录后可内联；裸 `raw.githubusercontent.com` **失败**（无 `?token=` 时返回 404，Camo 无法匿名拉取） | **不稳定 / 易死链**：草稿 Release `untagged-...` 实测已 404（见 §4.3）；正式 Release 仅作链接或不稳定渲染 | **Actions Artifact**：完全不可内联（仅 ZIP 下载）<br>**Pages**：**严重泄漏红线**（非 Enterprise Cloud 强制公开） |
| **私有仓 PNG / GIF / WebP（Mobile App iOS/Android）** | **原生内联**（App 会话自动解析 `user-attachments` 为短时签名图） | **存在已知失效风险**（GitHub Mobile iOS 对私有仓相对路径/`blob?raw=true` 存在白屏/裂图报告，见 `community#160922`） | **不可靠**（移动端不保证携带草稿 Release 下载重定向鉴权，且 `untagged` 易失效） | **完全不可内联** |
| **公开仓 PNG / GIF / WebP（Web + Mobile）** | **原生内联** | **原生内联**（实测 `unbound-ui` `blob?raw=true` 302 跳转与 `raw.githubusercontent.com` 均返回 200） | 正式 Release 资产可作图片链接，但非设计用途且污染 Releases 列表 | Actions Artifact 仍仅 ZIP 下载；Pages 可公网展示但需构建部署延迟（最长 10 分钟） |
| **H.264 MP4 原生内联 `<video>` 播放（私有 & 公开）** | **唯一原生支持**（Web 桌面端与 Mobile App 均渲染原生播放器） | **不支持**（实测 `POST /markdown` 剥离 `<video>` 标签为空段落；裸 URL 仅作 `<a>` 链接且 `raw` 返回 `application/octet-stream` 触发下载） | **不支持**（实测 `POST /markdown` 剥离 `<video src=".../releases/download/...">` 为空段落，仅支持下载） | **不支持**（Artifact 仅 ZIP 下载；Gist 不支持内联视频） |
| **单文件体积与总量上限** | 图片/GIF **10 MB**；视频 Free **10 MB** / 付费 **100 MB**；单次最多 50 文件；**不占 Git 仓库体积** | Git 单文件 >50 MiB 警告、**>100 MiB 硬拒绝**；仓库总大小建议 <1 GB、强建议 <5 GB；持续推图会膨胀 clone 体积 | 单文件 **2 GiB**，总容量与带宽无硬上限；但 `ci-artifacts` 脚本设 **20 个滚动清理上限** | Artifact 受计划存储配额限制；Pages 站点软上限 1 GB |
| **保留周期与防死链机制** | **永久绑定仓库生命周期**，无滚动淘汰；删除评论链接不会自动删除底层对象（需联系 Support 硬删） | 只要不删文件/不强推即持久；但若为控体积定期 `force-push` 清理孤儿分支，**历史 PR 评论图片全部死链** | **草稿 Release 极易死链**：`untagged-<hash>` 每次保存草稿可变更，`ci-artifacts` 滚动 20 个自动删除旧资产 | Artifact 公开仓最长 **90 天**、私有仓最长 **400 天**（默认 90 天，2026-10-01 起同步覆盖 runs/logs） |
| **API 配额与维护成本** | 极低（每文件 1 次上传 POST + 1 次评论写入/编辑） | 中等（每次需 Git 提交与推送，或 Contents API base64 上传，消耗写操作与触发分支事件） | 中高（查询/创建草稿 Release + 上传资产 + 滚动清理 DELETE 请求） | 仅适用于 CI 临时包，不适合人工验收消费 |
| **私有仓零泄漏保证** | **强隔离**：资产绑定目标 `repository_id`，私有仓未登录访问返回 `404`（仅持短时 ~5 分钟签名 URL 者可短期访问） | **强隔离**：文件仅存于目标私有仓 Git 对象库，未登录访问 `404` | **强隔离**（仅存于目标私有仓草稿 Release），但不得误传至公开 `ci-worker` | **高泄漏风险**：`ci-worker` 为公开仓，其 Artifact 公开可见；私有仓开 GitHub Pages 在 Free/Pro/Team 计划下**强制公网公开** |

---

## 4. 关键技术点实证记录

### 4.1 Markdown 渲染与 `<video>` 清洗实测（`POST /markdown`）

在 `context=DuntingProject/dunting` 下直接调用 GitHub 官方 `POST /markdown`（`mode=gfm`）验证各方案渲染输出：

- `![img-blob](https://github.com/DuntingProject/dunting/blob/visual-evidence/a.png?raw=true)` → 渲染为 `<img src="...">`
- `<video src="https://raw.githubusercontent.com/DuntingProject/dunting/visual-evidence/demo.mp4"></video>` → **被清洗为空段落 `<p dir="auto"></p>`**
- `<video src="https://github.com/DuntingProject/dunting/blob/visual-evidence/demo.mp4?raw=true"></video>` → **被清洗为空段落 `<p dir="auto"></p>`**
- `<video src="https://github.com/DuntingProject/dunting/releases/download/v0.1.9/demo.mp4"></video>` → **被清洗为空段落 `<p dir="auto"></p>`**
- 裸链接 `https://raw.githubusercontent.com/DuntingProject/dunting/visual-evidence/demo.mp4` → 仅渲染为普通 `<a href="...">`，**不触发播放器**

这与 GitHub 官方文档（[About anonymized URLs](https://docs.github.com/en/authentication/keeping-your-account-and-data-secure/about-anonymized-urls)）及社区确认一致：**GitHub 仅对托管在 `github.com/user-attachments/assets/...` 的视频自动升级为内联 `<video>` 播放器，不支持外部、分支 raw 或 Release URL 的内联视频播放。**

### 4.2 私有仓 vs 公开仓 `?raw=true` 与 `raw.githubusercontent.com` HTTP 实测

2026-12-11 对 `DuntingProject/dunting`（私有）与 `unbound-ui/unbound-ui`（公开）现有图片资源实测：

| 仓库 | URL 形态 | 未鉴权 HTTP | `Bearer GH_TOKEN` HTTP | 说明 |
| :--- | :--- | :--- | :--- | :--- |
| `DuntingProject/dunting`（私有） | `/blob/main/assets/icons/mascots/mascot_01_day_256.png?raw=true` | `404` | `404` | 依赖浏览器登录 Cookie 触发 302 跳转至带短期 `?token=` 的 `raw` 地址；Bearer Token 与匿名代理（Camo）均拿不到 |
| `DuntingProject/dunting`（私有） | `raw.githubusercontent.com/.../mascot_01_day_256.png` | `404` | `200 (image/png)` | API/脚本带 Header 可拉取，但浏览器 `<img>` 与 Camo 不携带 PAT，在私有仓 Markdown 中直接引用裸 `raw.githubusercontent.com` 会裂图 |
| `unbound-ui/unbound-ui`（公开） | `/blob/main/assets/icons/unbound-ui-dark.svg?raw=true` | `302` → `/raw/refs/heads/main/...` | — | 公开仓可直接无鉴权重定向 |
| `unbound-ui/unbound-ui`（公开） | `raw.githubusercontent.com/.../unbound-ui-dark.svg` | `200 (image/svg+xml)` | — | 公开仓直接返回资源 |

### 4.3 `dunting#1542` 历史草稿 Release 链接与 `ci-artifacts` 滚动上限实测

1. **历史死链实证**：[`DuntingProject/dunting#1542`](https://github.com/DuntingProject/dunting/pull/1542) 评论曾内嵌：
   `https://github.com/DuntingProject/dunting/releases/download/untagged-289e0454a5958b99df3a/qa-1542-code-viewer-wrap-on.png`
   2026-12-11 实测无论**未鉴权**还是**携带有效 `Bearer GH_TOKEN`**，该 URL 均已返回 **`HTTP 404`**。
2. **根因确认**：
   - `pengjiaxusz/ci-worker` 的 [`scripts/upload_private_artifacts.py`](https://github.com/pengjiaxusz/ci-worker/blob/main/scripts/upload_private_artifacts.py) 硬编码 `DEFAULT_ARTIFACT_TAG = "ci-artifacts"` 与 `DEFAULT_MAX_ASSETS = 20`，仅保留最新 20 个打包归档（`.tar.gz`），超出自动删除。
   - `DuntingProject/dunting` 当前活跃草稿 Release `ci-live-sessions`（ID `476602570`）承载 244 个热机握手 JSON，属于高频清理的临时通信槽位。
   - GitHub 草稿 Release 的 `untagged-<hash>` 路径本身会在草稿编辑保存或发布时发生哈希变化（见 [`cli/cli#2964`](https://github.com/cli/cli/issues/2964)），**绝不可作为 PR/Spec 长期视觉证据的永久链接**。

---

## 5. 推荐落地架构与强制风险红线

### 5.1 推荐分层托管策略（三仓统一）

| 资产层级 | 适用场景 | 推荐承载方案 | 体积 / 格式约束 | 更新与保留策略 |
| :--- | :--- | :--- | :--- | :--- |
| **成品视觉证据**（PR 改动级 / 父 Spec 功能级 / `[Visual Status]` 置顶总览） | 改前/改后对比图、1080p 真桌面终态截图、交互录屏 | **方案 A：`gh >= v2.107.0 --attach`**（直传目标仓 `user-attachments`） | PNG / WebP / GIF `< 10 MB`；H.264 MP4 `<= 10s` 且 `< 10 MB`（Free 计划安全线），裸链接独占行 | 永久保留；同一 PR 或置顶总览用 `--edit-last` / `gh issue edit --attach` 原地更新，禁止盖楼 |
| **高频过程调试资产**（`burst-shot` 原始帧、日志包、大体积诊断归档） | 故障排查、渲染帧序列分析、超过 10 MB 的临时包 | **方案 C（仅限下载归档）：目标私有仓草稿 Release `ci-artifacts`** | `.tar.gz` 打包（单文件上限 2 GiB） | 遵循 `DEFAULT_MAX_ASSETS = 20` 自动滚动清理；**严禁**将 `untagged-...` 链接贴入 PR 正文作展示图 |
| **极端降级兜底**（仅当某执行节点短期无法升级 `gh >= v2.99.0` 且仅需静态图） | 临时无视频的静态 PNG/WebP 验收 | **方案 B：目标仓孤儿分支 `visual-evidence` + `blob/<sha>/...?raw=true`** | 单文件 `< 5 MB`，严禁传 MP4 | 仅作过渡；须接受 Mobile App iOS 潜在裂图与未来清理断链代价，**不推荐作为长期标准** |

### 5.2 必须同步补齐的工程前提

1. **统一升级 `gh` CLI**：将所有 Agent 容器、本地开发机与云端热机/CI Runner 中的 `gh` 从 `2.23.0` 升级至 **`>= v2.107.0`**（最低 `v2.99.0`）。
2. **明确 CI/热机上传凭据**：鉴于 `uploads.github.com/user-attachments/assets` 对自定义 GitHub App 安装令牌（`ghs_`）存在服务端白名单限制，建议在 `ci-worker` 视觉交付步骤中**优先使用目标仓写权限 PAT（`ghp_` / `github_pat_`）**，或先对现有 `gh_app_token.py` 签发的 App Token 做一次端到端实测验证后再决定是否复用。
3. **对齐 `qa-accept` 规程**：`qa-accept` 第 7 节已有的两条规则经实证完全准确——视频 `--attach demo.mp4` 严禁带 `#alt` 且正文不用 `![]()`；单文件严格控制在 `< 10 MB` 以兼容所有账户计划。

### 5.3 绝对禁止触碰的安全与稳定性红线

1. **严禁向公开代理仓 `pengjiaxusz/ci-worker` 上传任何私有仓视觉资产**：`ci-worker` 为公开仓（`private: false`），其 Actions Artifacts、Issues、Releases 均对公网可见，私有仓（`dunting`、`chahu-render-debugger`）截图与录屏只允许经 `repository_id` 直传至对应目标私有仓。
2. **严禁在私有仓启用 GitHub Pages 托管视觉资产**：根据 [GitHub Docs: Changing the visibility of your GitHub Pages site](https://docs.github.com/en/enterprise-cloud@latest/pages/getting-started-with-github-pages/changing-the-visibility-of-your-github-pages-site)，私有访问控制仅限 **GitHub Enterprise Cloud**，在 Free/Pro/Team 计划下启用 Pages 会将私有仓内容**公开发布到互联网**。
3. **严禁在 PR / Issue Markdown 中内嵌 `releases/download/untagged-...` 链接**：已实证 `dunting#1542` 历史链接全面 `404`。
4. **严禁使用 Secret Gist 或外部图床托管私有仓截图**：Secret Gist 不受仓库 RBAC 保护（持链接即公开），且违背纯 GitHub 原生消费与零外部依赖原则。

---

## 6. 一手参考来源索引

1. GitHub Changelog — [GitHub CLI: Media in issues, pull requests, and comments (2026-09-01)](https://blog.github.com/changelog/2026-09-01-github-cli-media-in-issues-pull-requests-and-comments/)
2. GitHub Docs — [Attaching files with GitHub CLI](https://docs.github.com/en/github-cli/github-cli/attaching-files-with-github-cli)
3. GitHub Docs — [Attaching files (formats, size limits, private repo access)](https://docs.github.com/en/get-started/writing-on-github/working-with-advanced-formatting/attaching-files)
4. GitHub Docs — [About anonymized URLs (Camo & user-attachments deletion behavior)](https://docs.github.com/en/authentication/keeping-your-account-and-data-secure/about-anonymized-urls)
5. GitHub Docs — [About large files on GitHub (50 MiB warn / 100 MiB block / 1–5 GB repo guidance)](https://docs.github.com/en/repositories/working-with-files/managing-large-files/about-large-files-on-github)
6. GitHub Docs — [About releases (2 GiB asset limit)](https://docs.github.com/en/repositories/releasing-projects-on-github/about-releases)
7. GitHub Docs — [Configuring the retention period for checks, workflow runs, commit statuses, artifacts, and logs](https://docs.github.com/en/organizations/managing-organization-settings/configuring-the-retention-period-for-github-actions-artifacts-and-logs-in-your-organization)
8. GitHub Docs — [Changing the visibility of your GitHub Pages site (Enterprise Cloud requirement)](https://docs.github.com/en/enterprise-cloud@latest/pages/getting-started-with-github-pages/changing-the-visibility-of-your-github-pages-site)
9. GitHub CLI 源码 — [`cli/cli` Release `v2.99.0`](https://github.com/cli/cli/releases/tag/v2.99.0)、[`internal/attachments/client.go`](https://github.com/cli/cli/blob/trunk/internal/attachments/client.go)、[`internal/attachments/userasset.go`](https://github.com/cli/cli/blob/trunk/internal/attachments/userasset.go)、[`internal/attachments/flags.go`](https://github.com/cli/cli/blob/trunk/internal/attachments/flags.go)、[`cli/cli#2964`](https://github.com/cli/cli/issues/2964)
10. GitHub Community 实证讨论 — [GitHub Mobile private repo JWT image rendering (`community#109034`)](https://github.com/orgs/community/discussions/109034)、[GitHub Mobile iOS private repo PNG failure (`community#160922`)](https://github.com/orgs/community/discussions/160922)、[Markdown MP4 relative/raw video limitation (`community#133813`)](https://github.com/orgs/community/discussions/133813)
11. 内部仓库源码与实测 — [`pengjiaxusz/ci-worker/scripts/upload_private_artifacts.py`](https://github.com/pengjiaxusz/ci-worker/blob/main/scripts/upload_private_artifacts.py)、[`DuntingProject/dunting#1542`](https://github.com/DuntingProject/dunting/pull/1542)
