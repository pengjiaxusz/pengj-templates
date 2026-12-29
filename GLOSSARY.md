# 模板引擎

pengj-templates 把「仓库模板」建模成若干**层**，勾选即生成、模板演进即同步。仓库里的一切产物都从模板来，因此这里的术语描述的是**模板机制本身**，而不是任何具体项目的代码。

## 语言（Language）

**层（Layer）**：
一个可勾选的模板单元，由模板根下的一个目录与其中的元数据文件界定。层之间有依赖关系，勾选时自动补齐。
_避免使用_：插件、模块、包

**托管块（Managed Block）**：
模板产物文件内由起止标记界定的一段区域。`update` 只原位替换这块区域，块外的项目内容永不改动。
_避免使用_：受管区域、模板区块

**受管说明块**：
托管块的一种用法，专门承载「会随模板演进而变化的说明文字」。说明写在块外就等于埋下一条永不更新的过期文案。
_避免使用_：注释块、文档块

**更新黑名单（update_ignore）**：
层内声明的文件清单。这些文件的**配置值**归项目所有、模板不再覆盖，但其中的受管说明块照常刷新。
_避免使用_：冻结列表、跳过列表

**结构化合并**：
某些产物文件（当前是 Cargo 的本地配置）不做整体覆盖，而是按表与键做并集，等值去重，异值冲突则跳过并上报。
_避免使用_：智能合并、深合并

**迁移提示（Migration Note）**：
破坏性模板变更向存量项目投递的一条说明，含旧行为、新行为与项目应采取的动作。
_避免使用_：升级公告、破坏性变更日志

**半接入**：
层已启用、但与之配套的技能或入口没有一起装上的状态。审计会给出非阻断提示。
_避免使用_：部分启用、配置漂移

**仓库主语言（`repo_lang`）**：
统一控制项目面向人的模板文案、约定式提交主题语言与 GitHub Actions 工作流语言的单一配置轴（`zh` | `en`，默认 `zh`，见 [ADR 0015](./docs/adr/0015-repo-lang-and-ci-language-gate.md)）；取代原先分裂的 `skill_lang` 与 `commit_zh`，与代码语言轴 `chinese_programming` 正交。
_避免使用_：`skill_lang`、`commit_zh`

**CI 语言门禁（`check-ci-lang`）**：
内置于 `crates/gate` 的工作流元信息语言守卫（`pengj-templates-cli gate check-ci-lang`），确保 `.github/workflows/` 的用户可见名称与描述严格对齐 `gate.toml` 的 `repo_lang`。
_避免使用_：workflow 拼写检查

## 子仓库（Subrepo）

**子仓库**：
宿主项目依赖的、由另一份独立仓库提供的代码或资源。宿主通过受控流程升级它，并评估升级带来的影响面。
_避免使用_：依赖、第三方库

**子模块（Submodule）**：
以 gitlink 形式登记在宿主仓库中的子仓库。宿主锁定它的提交指针，克隆时按需拉取。
_避免使用_：子仓库、嵌套仓库

**登记表（Registry）**：
宿主持有的子仓库清单，逐条记录名称、位置、依赖模式与上游来源。
_避免使用_：清单、配置表

**依赖模式**：
一个子仓库与宿主之间的耦合形态，决定它如何被引入与升级。
_避免使用_：集成方式、接入方式

## 多工作树（Multi-worktree）

**工作树（Worktree）**：
同一个 git 仓库同时检出的另一份工作目录，各持一条分支，共享同一份对象库。
_避免使用_：工作副本、检出目录

**共享编译目录**：
多个工作树共同指向的同一份编译产物目录，用来避免重复编译依赖与重复占用磁盘。实现上它就是**主工作树的 `target/`**（见 [ADR 0004](./docs/adr/0004-shared-target-is-main-worktree-target.md)），链接工作树通过 `CARGO_TARGET_DIR` 指过去。
_避免使用_：共享 target、共享缓存、产物中心

**产物覆盖（Artifact Clash）**：
共享编译目录下最终二进制路径固定，多个工作树互相覆盖同一文件的现象。中间产物不受影响，因为编译器的指纹机制按源码状态隔离它们。
_避免使用_：产物冲突、bin 冲突

## 环境治理（Environment Governance）

**体检（Doctor）**：
以项目 manifest 为唯一事实源执行的只读环境核查与纯离线本地状态修复（`--fix`），永不发起外网下载。
_避免使用_：环境检查、初始化脚本、装机

**装机（Setup）**：
显式触发的联网环境准备动作，按项目 manifest 声明的层与项目扩展自动安装缺失工具链、拉齐子模块并完成本地初始化。
_避免使用_：自动修复、一键部署、引导安装

**临时受限环境（Ephemeral Environment）**：
CI 运行器或磁盘空间受限的一次性虚拟机环境，装机时自动关闭增量编译并注入用户级或 CI 级配置，以节省磁盘与冷编译耗时且不污染项目仓库。
_避免使用_：沙盒模式、云端模式、低配模式

**免编译环境（No-Build Environment）**：
总物理内存 `<= 4 GiB`（或可用内存 `< 3 GiB`）且非 CI 运行器的临时受限环境子档位；仅允许不触发编译的秒级门禁（如格式化与提交守卫），禁止本地运行编译与测试命令，改由远程 CI 验证。
_避免使用_：极低配模式、禁编模式、纯写模式

**产物修剪（Target Prune）**：
对项目 `target/`（含多工作树的共享编译目录）执行保守、分层的陈旧产物回收——优先清理过期增量编译会话、按 `.fingerprint` 单元成组淘汰超期未用产物，并在低盘压或超容量水位线时按 LRU 回收，同时硬保护近期热产物与并发构建锁。
_避免使用_：清理、cargo clean、清缓存

## 测试与 CI（Testing & CI）

**测试分区（Test Partition）**：
在 `.pengj-templates/test-partitions.toml` 中声明的一组逻辑相关的 workspace crate，附带该分区所需的特性、预构建包、前置探针、系统依赖与环境变量；本机与 CI 共用同一份分区表。
_避免使用_：测试组、分片、shard

**按需测试（Affected Testing）**：
根据 `git diff` 变动文件与 Cargo 工作区内部反向依赖图，精确计算并仅运行受本次改动直接或传递影响的 crate（以及可选声明的路径→模块过滤子集）；全局构建配置变动或主干推送时自动回退为全量执行。
_避免使用_：增量测试、差分测试

**PR 快测门禁（PR Fast Gate）**：
面向多 Agent 高频迭代的 PR 合并前快速验证契约：基于精确按需测试与 `[profile.pr]` 跳过 `slow_` / `gui_` / `e2e_` 重型用例，同时自动显式放行本次 PR 新增或修改的全部测试，配合受影响 crate 的 `clippy`、`fmt` 与 `gate` 实现秒级～分钟级反馈。
_避免使用_：轻量测试、免全量 PR

**定时全量巡检（Scheduled Full Sweep）**：
脱离 PR 同步阻塞路径、按高频周期（默认每 30 分钟）触发的主分支后台全量回归机制；仅当默认分支存在未验证新提交时，利用联邦热机池并行跑完含无头、桌面 GUI 与 E2E 在内的全部测试，失败时自动维护唯一回归追踪 Issue。
_避免使用_：夜间构建、Nightly、离线全量

**绿灯水位线（Green Watermark）**：
持久化于仓库变量（`CI_FULL_GREEN_SHA`）中的最近一次主分支全量巡检通过提交 SHA；定时全量巡检启动前先比对默认分支 `HEAD` 与水位线，一致时 5 秒退出且零热机开销。
_避免使用_：上次提交记录、缓存指针

**CI 代理仓（CI Worker）**：
与私有目标仓库同组织的公开 GitHub 仓库（零差异 Fork 自上游 `pengjiaxusz/ci-worker`），读取目标仓库声明式配置并在免费公开 runner 上执行验证、回写原生 Commit Status。
_避免使用_：CI 中继、构建代理、代理工作流

**代理作业清单（Worker Manifest）**：
目标私有仓库内 `.pengj-templates/ci-worker.toml` 声明的远程作业定义，是 CI 代理仓动态调度的单一事实源。
_避免使用_：worker 配置、远程作业表

## 视觉交付与交互验收（Visual Delivery & Interactive Acceptance）

**云端桌面热机（软光栅实机 / Live DevBox）**：
运行在云端 CI Runner（Windows 2025 VDD 1080p 副屏或 Ubuntu Xvfb `:99`）上、搭载 Mesa Lavapipe 软光栅驱动的真实操作系统桌面与完整应用进程环境；作为主力实机验证环境，覆盖绝大部分不依赖物理 GPU 硬件的 UI、布局、窗口协议与交互验收。
_避免使用_：真机、仿真器、假桌面

**物理显卡实机（L4 硬件实机）**：
配备真实物理 GPU 与真实显示器的本地主机；**仅**用于物理显卡厂商驱动特异 Bug、硬件视频解码（DXVA2/D3D11VA/NVDEC）、120Hz/VRR/HDR 手感、真实 DWM/Mica 合成或真实普通用户 UAC/Defender 拦截等极少数显卡/硬件专属项。非显卡依赖项不列入 L4 清单。
_避免使用_：真机、本机验证

**视觉场景清单（Visual Manifest）**：
业务仓根目录 `.github/visual-manifest.toml` 声明的视觉交付契约，定义触发服务端视觉门禁的 `ui_paths`、可扩展目标平台列表（如 `windows`/`linux`/`macos`/`android`）、制品来源与模块画廊（`[[visual_boards]]`），以及按「模块 → 界面（`[[surfaces]]`）→ 多状态截图（`states`）与交互录屏（`flows`）」组织的可执行采集清单（见 [ADR 0016](./docs/adr/0016-live-visual-capture-ci-and-unbound-ui-layer.md)）。
_避免使用_：截图配置、UI 清单

**实况视觉画廊（Live Visual Board）**：
全展开、零折叠、零工程噪声的常驻界面展示画廊（默认承载于 **GitHub Discussions**，彻底隔离 Issues 待办列表；支持单板或 `1+N` 目录+多模块画廊模式，以及按声明平台数自适应的跨平台排版），如实反映最新真实安装包的全部界面状态与交互录屏；异常画面照常上墙并附带机器告警标记，通过正文隐藏锚点自发现复用、仅原地更新正文不刷评论；仓库唯一 `[Visual Regression]` Issue 改为事件驱动自动开关（有异常才开、异常清零自动关闭）。
_避免使用_：截图汇总、图片楼、视觉日志

**视觉采集流水线（Visual Capture CI）**：
独立于源码编译的可复用 CI 工作流（`visual-capture-reusable.yml`），直接下载并静默安装最新构建产物，按「目标平台 × 模块画廊」二维矩阵并行驱动真实应用截屏/录屏、执行机器异常检测、原地刷新实况视觉画廊并自动归集异常至唯一视觉回归追踪 Issue。
_避免使用_：截图脚本、手工采图、离屏截图测试

**界面覆盖对账（Surface Coverage Reconciliation）**：
将代码中的页面注册表或路由清单与 `.github/visual-manifest.toml` 做机械比对的门禁机制，配合空脚本拦截与 `ui_paths` 变更联动，确保新增页面、模块或状态不会从实况视觉画廊遗漏。
_避免使用_：人工抽查、页面核对清单

**`unbound-ui` 模板层（Unbound-UI Layer）**：
`pengj-templates` 中独立可选的框架专属模板层（`templates/unbound-ui/`），仅在项目显式启用时注入 `unbound-ui` 设计规范、`unbound-installer` 静默安装适配与基于 `unbound-agent` 语义树的统一实况采图驱动器，实现通用视觉底座与框架专用能力解耦。
_避免使用_：UI 开关、内置框架配置

**采图即 QA（Capture-as-QA）**：
面向 PR 级交付核验的人工或 Agent 肉眼验收纪律（6 项视觉门禁与缺陷分流）；主干常驻实况视觉画廊已交由视觉采集流水线自动如实刷新与机器告警，不再受人工验收卡口阻塞。
_避免使用_：盲截、跑完就传

**调试叠加层（Debug Overlay）**：
面向热区、焦点、拖拽轨迹与安全区等不可见交互逻辑的双层诊断叠加协议——热机侧由控制桥通用绘制鼠标点击点、拖拽轨迹与视口标尺，应用侧按需通过环境变量开关渲染控件内部几何热区框，统一输出干净成品图与调试诊断图双帧对照。
_避免使用_：辅助线、调试水印

## 增量发布（Delta Release）

**增量发布清单（Update Manifest）**：
纯静态托管的 `update-manifest.json`（Schema v1），记录目标版本的文件哈希、单文件完整归档地址、差分补丁索引与待删除文件列表，作为客户端更新规划与校验的唯一事实源。
_避免使用_：更新描述文件、版本清单、patch list

**不可变组件（Immutable Component）**：
跨版本内容未发生变化时按内容 SHA-256 寻址并直接复用首次发布所在 Release 不可变下载 URL 的重型组件或文件，实现发布端零重复上传与客户端零重复下载。
_避免使用_：静态依赖、共享运行时包、冷组件

**滑动窗口差分（Sliding-Window Delta）**：
仅针对最近 $K$ 个历史版本为高频变动大二进制文件生成单跳直达纯 Rust `bsdiff` 补丁的策略；补丁超过体积阈值时自动省略，超出窗口或校验失败时无缝回退单文件完整归档，兼顾下载流量最小化与发布端存储可控。
_避免使用_：全量差分矩阵、链式补丁、滚动补丁

## 全自动编排（/go）

**全自动托管（/go）**：
由用户主动触发的顶层端到端编排技能。用户只需提出痛点或目标，编排器即可全自动完成调研、实证原型、架构决策、拆单实现、审查验绿、直合主分支及关联仓库级联更新，同时不破坏各原子子技能的独立手动能力。
_避免使用_：一条龙、ship、全自动脚本

**实证先行（Evidence First）**：
以一手源码、官方文档或可运行原型/基准数据作为所有工程判断唯一依据的纪律；存在多方案分歧或未验证假设时禁止凭直觉拍板。
_避免使用_：经验判断、先写再说

**有界上下文接力（Bounded-Context Relay）**：
通过极薄主指挥官、双向精炼通信（主 → 子纯指针派单、子 → 主 `≤ 15` 行固定 5 态回执且长产物外置）、单职责子 Agent、无报错槽位老化上限、事中强制交接阈值及计划级硬伤硬回退（`SPEC_INVALIDATED`），将每次子 Agent 执行严格控制在清晰上下文窗口内的协作模式；触及接力或老化阈值时将状态落盘到系统临时目录并换全新子 Agent 接力。
_避免使用_：长会话硬撑、上下文压缩

**联邦仓库拓扑（Federated Repo Topology）**：
将当前凭证可访问的个人账号与组织下所有非归档、非代理关联仓库视为一个整体，按模板与依赖关系动态构建的实时有向图；上游绿灯合入后沿拓扑序自动级联更新并直合下游默认分支。
_避免使用_：多仓清单、静态仓库表

**熔断红线（Circuit Breaker）**：
全自动托管流程中触发单点硬阻断隔离的硬边界，严格限定于生产数据库/持久化数据不可逆风险、外部付费或凭据权限缺失，以及经实证仍反复失效的计划级硬伤（第 3 次 `SPEC_INVALIDATED`）；命中时仅隔离该单点子项、继续推进其余安全改动并在检查点记录精确前置证据，严守二态哨兵铁律（严禁输出 `HUMAN` 停机哨兵）。
_避免使用_：人工确认点、审批卡点

**Bus Dispatcher（总线调度官）**：
运行在 `bus` 主对话中的 L0 纯路由与监控总控，仅负责意图分发、配额调度、Watchdog 监控与结果汇总，零业务代码阅读、零仓库工具调用、零构建与合并执行。
_避免使用_：总控主 Agent、bus 指挥官、全能主对话

**Go Commander（工程指挥官）**：
运行在 `/go` 会话中的 L1 工程决策与编排角色，负责方案讨论、对抗式 Grill 裁决、架构拍板与波次编排，严禁亲自通读源码、写代码、跑构建或提交合并 PR（见 [ADR 0017](./docs/adr/0017-go-commander-command-isolation-and-worker-fallback.md)）。
_避免使用_：执行主 Agent、编码主控

**Local Subagent（本地子代理）**：
同一账号会话内通过 `invoke_subagent` 拉起的有界上下文执行者，受宿主工具权限与单回合槽位上限约束。
_避免使用_：内部 worker、子会话

**Remote Worker（跨账号执行代理）**：
通过 `bus dispatch` 或 `bus relay` 在独立账号会话中拉起的完整执行者，拥有独立云端沙盒与完整读写工具权限；当宿主 `Local Subagent` 不可写或任务需要独立长周期施工时承接执行。
_避免使用_：远端主对话、备用账号

## 跨仓依赖迁移与级联（Cross-Repo Dependency Migration & Cascade）

**迁移账本（Migration Ledger）**：
上游仓库按「单变更单文件」落盘于 `docs/migrations/YYYY-MM-DD-<slug>.md` 的结构化分片迁移目录，每条文件携带统一 YAML Frontmatter（`id`、`kind`、`crates`/`scope`、`adrs`、`summary`、`verification`），供下游按 `(old_ref, new_ref]` 区间确定性消费，并行 PR 零合并冲突（见 [ADR 0014](./docs/adr/0014-cross-repo-dependency-migration-and-cascade.md)）。
_避免使用_：升级日志、CHANGELOG、迁移总表

**迁移水位线（Migration Watermark）**：
下游仓库提交在 `.pengj-templates/migrations.toml` 中的上游消费进度真源（列入 `update_ignore`，顶部保留受管说明块），逐条记录 `last_migrated_ref`、`applied_ids` 与 `dismissed_ids`；一旦检测到 `current_ref != last_migrated_ref`，Agent 静默执行 `dependency-migrate` 完成适配并推进水位线。
_避免使用_：同步记录、上游版本号缓存

**依赖接入形态（Dependency Kind）**：
下游迁移水位线对上游消费方式的封闭三选一枚举：`submodule`（本地 git 子模块）、`cargo-git`（`Cargo.toml` Git `rev` 锁定）与 `release-pin`（打包脚本或发布工作流中的二进制版本锁定），决定脚本与体检读取当前引用和提取迁移区间的方式。
_避免使用_：引入类型、依赖来源

**DAG 级联清账表（DAG Cascade Reconciliation Table）**：
由 `discover-dependents.mjs` 扫描当前凭证可访问的全部非归档、非 Fork 活跃仓库（自适应各自真实 `default_branch`）后按拓扑序生成的受影响下游清单；`go` 级联阶段要求表中所有活跃仓全部升级合入或显式记录豁免后方可结案。
_避免使用_：下游名单、手工升级表

## 原型与双轨发版体系（Archetypes & Dual-Track Release）

**项目原型预设（Archetype）**：
面向三类典型 Rust 仓库（`rust-cli` 命令行工具、`rust-lib-workspace` 多 Crate 库工作区、`rust-desktop-app` 重型桌面应用）定义的一等组合预设；与可见性轨道（`public` / `private`）正交组合，在底层展开为标准原子层清单与默认选项（如 `desktop_app`、`release_mode`），并持久化在 `.pengj-templates/manifest.json` 供建仓一键满配与后续 `doctor` 缺层/漂移体检使用，同时支持通过 `--layers` 追加叠加层或省略原型完全自定义选层。
_避免使用_：静态默认层清单、模板套餐、8 层默认模板

**双轨发版（Dual-Track Release）**：
按仓库可见性自动分流的统一发版架构：开源仓库走 `release` 层（声明式 `.pengj-templates/release.toml` + 极简薄壳 `.github/workflows/release.yml` 委托上游可复用发版流水线），私有仓库走 `ci-worker` 层（同组织公开代理仓 `release-run.yml`）；两条轨道共享跨轨无依赖的 `delta-release` 增量发布基础设施与 `auto-release` 定时哨兵路由。
_避免使用_：开源发版脚本、双套发版系统

**开源声明式发版清单（Declarative Release Manifest）**：
由 `release` 层产出的 `.pengj-templates/release.toml`（列入 `update_ignore` 且顶部保留受管说明块），以声明式配置覆盖 `cli` / `desktop` / `library` 三类发版模式的目标包、构建档、目标平台矩阵、构建后冒烟校验、多路打包钩子、独立符号归档、策展更新日志与增量更新开关，由上游可复用发版流水线直接解析执行。
_避免使用_：发版脚本配置、release-config

**独立符号归档（Separate Symbol Archiving）**：
在 `[profile.dist]` 保留行号表（`debug = "line-tables-only"`, `strip = false`）编译后，由发版流水线将 `.pdb` / `.dwp` / `.dSYM` 等调试符号文件收集并单独打包为符号归档产物上传至 Release，同时严格禁止调试符号混入面向终端用户的便携包或安装器包体的分发策略。
_避免使用_：带符号安装包、内嵌 PDB

**四档编译配置（Four-Tier Compile Profiles）**：
面向 Rust 仓库按开发、测试、日常快编与正式发包场景分级的 Cargo 编译档基线体系：对齐外部依赖复用（`dev` / `test` 第三方依赖统一 `opt-level = 2, debug = 0`，工作区 `test` 默认 `debug = 0` 防 Windows 4 GiB PDB 上限）、本地快编（`release` 工作区 `opt-level = 1, CGU = 32, lto = "off", incremental = true` + 外部依赖 `opt-level = 3`）、崩溃诊断（`rel-diag` 继承 `release` 恢复行号表）与正式发包（`dist` 启用 `opt-level = 3, lto = "thin"`，按桌面/CLI 原型区分符号保留与剥离策略）。
_避免使用_：默认 Cargo Profile、双档编译

**基线漂移体检（Baseline Drift Check）**：
由 `pengj-templates-cli doctor` 基于项目 manifest 中的原型声明与已启用层执行的声明式健康核查：覆盖原型缺失标配层识别与一键 `add-layer` 补层提示、多 Crate/桌面原型 `cargo-hakari` 工具链就绪检测，以及 `Cargo.toml` 四档编译配置基线漂移检测与只增不改的安全补齐（绝不覆盖用户自定义热点依赖优化档、测试分组或私有代理配置）。
_避免使用_：强制覆盖升级、Cargo 模板重写
