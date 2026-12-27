# 模板层说明

本目录按「层」组织模板内容，每个子目录是一个层：

- `layer.toml`：层元数据（名称、描述、依赖的其他层），不会写入生成的项目
- 其余文件/目录：模板内容，支持 minijinja 占位符（如 `{{ project_name }}`、`{{ project_slug }}`）

## 层合并规则

- 生成时按依赖顺序合并：先 `common`，再依赖它的各层
- 后合并的层覆盖先合并层的同名文件（`toolchain.toml` 等仅存在于 rust 层的文件只发给 rust 项目）
- `.gitignore`、`.gitattributes` 例外：按层**累积拼接**而不是覆盖——每个层各贡献一段规则，生成的项目拿到合并后的完整清单（各段带来源层注释）
- 模板不产出 Node 清单文件（`package.json` 等），存量项目里已有的这类文件既不被合并也不被删除，原样归用户所有
- `.cargo/config.toml` 的受管块在更新/纳管时走 TOML 结构化合并（表级并集、等值去重、冲突跳过并上报）——模板里**不要**把项目可能自定义的表写到受管块之外
- 含受管块（`PENGJ_TEMPLATE_START/END`）的文本文件更新时只替换块区间，块外内容归用户所有
- 生成后会在项目根写入 `.pengj-templates/manifest.json` manifest，记录使用的层与模板托管文件的哈希，供 `update` 使用
- **模板产物统一收在 `.pengj-templates/` 下**：`manifest.json`、`gate.toml`、`scripts/doctor.d/`（自定义环境检查扩展点）、`just/`（各层配方模块）。这是硬约定，新增层不要往根的 `scripts/`、`just/` 或`.xxx.toml` 里落文件——那两个名字留给项目自己用。唯一例外是根 `justfile`：just 只认项目根的 `justfile`，且它含受管块需要原位更新，必须留在根上。

## 项目原型预设（Archetype）与原子层拓扑

模板体系由 **17 个通用原子层**（`common`、`just`、`bque`、`gate`、`ci`、`agent`、`vscode`、`rust`、`rust-workspace`、`rust-ci`、`ci-worker`、`release`、`delta-release`、`auto-release`、`subrepo`、`worktree`、`visual-delivery`）与按需显式叠加的框架专属层（如 `unbound-ui`）组成，全部原子层保持零破坏向后兼容。

为消除新开 Rust 仓库手工选层与漏配基建的心智负担，引擎提供三类一等 **项目原型预设（`--archetype`）× 可见性轨道（`--visibility public|private`）** 正交装配（`pengj-templates-cli list-archetypes` 可查看完整展开清单），并在 `.pengj-templates/manifest.json` 中记录原型名称供 `doctor` 后续漂移巡检；所有 Rust 原型均默认包含 6 个基础层（`common, just, gate, ci, agent, vscode`）及 `worktree`、`bque` 标配，同时保留通过 `--layers` 追加额外叠加层（如 `unbound-ui,subrepo`）或省略 `--archetype` 完全自定义原子层的灵活入口：

| 原型预设 | `public` 开源轨道展开层 | `private` 私有轨道展开层 | 默认选项 |
| --- | --- | --- | --- |
| `rust-cli`（命令行工具） | 基础 6 层 + `worktree, bque, rust, rust-ci, release, auto-release` | 基础 6 层 + `worktree, bque, rust, ci-worker, auto-release` | `desktop_app = false`，开源轨 `release_mode = "cli"` |
| `rust-lib-workspace`（多 Crate 库工作区） | 基础 6 层 + `worktree, bque, rust-workspace, rust-ci, release, auto-release` | 基础 6 层 + `worktree, bque, rust-workspace, ci-worker, auto-release` | `desktop_app = false`，开源轨 `release_mode = "library"` |
| `rust-desktop-app`（重型桌面应用） | 基础 6 层 + `worktree, bque, rust-workspace, visual-delivery, delta-release, rust-ci, release, auto-release` | 基础 6 层 + `worktree, bque, rust-workspace, visual-delivery, delta-release, ci-worker, auto-release` | `desktop_app = true`，开源轨 `release_mode = "desktop"`（特定 UI 框架层如 `unbound-ui` 保持显式按需叠加） |

## Rust 编译、内存、测试基线与四档编译配置

- **Cargo 本地配置受管块（`.cargo/config.toml`）**：在快速链接器（`rust-lld` / `cc -fuse-ld=lld`）、并行前端（`-Z threads=4`）、大页 PDB（`/pdbpagesize:16384`）与关闭冗余元数据嵌入（`embed-metadata = false`）之外，统一为 Windows MSVC 目标补齐 **8 MiB 主线程栈上限**（`-C link-arg=/STACK:8388608`），对齐类 Unix 默认栈上限防止开发态爆栈。
- **分级四档编译配置（`Cargo.toml`）**：
  - **`dev` / `test` 对齐档**：第三方外部依赖统一保持 `opt-level = 2` 与 `debug = 0`，确保 `dev` 与 `test` 100% 复用同一份已编译依赖图；单仓 `rust` 层的 `[profile.test]` 保留 `line-tables-only`，多 Crate `rust-workspace` 层的 `[profile.test]` 默认 `debug = 0`，防止大型工作区测试二进制在 Windows 下触及 4 GiB PDB 上限。
  - **`release` 本地快编档**：工作区原型采用 `opt-level = 1`、`codegen-units = 32`、`lto = "off"`、`incremental = true`、`debug = 0`，同时将第三方依赖保持 `opt-level = 3`，兼顾本地迭代编译速度与运行时性能。
  - **`rel-diag` 诊断档**：继承 `release` 并恢复 `debug = "line-tables-only"`，专供本地崩溃堆栈与性能火焰图排查。
  - **`dist` 正式发包档**：启用 `opt-level = 3`、`lto = "thin"`、`codegen-units = 16`、`incremental = false`；桌面原型（`desktop_app = true`）保留 `debug = "line-tables-only"` 且 `strip = false` 供发版流水线独立归档调试符号，轻量命令行原型默认 `debug = 0`、`strip = true`（支持按需通过 `options["dist_debug"]` 覆写）。
- **依赖特性统一闭环（`cargo-hakari`）**：`rust-workspace` 层提供列入 `update_ignore` 且带顶部受管说明块的 `.config/hakari.toml` 模板（内置子模块框架、过程宏与原生 C 绑定排除指引），并在 `.pengj-templates/just/rust-workspace.just` 提供 `just hakari`、`just hakari-check`、`just hakari-verify` 快捷配方。
- **测试运行器骨架（`.config/nextest.toml`）**：受管说明块固化 `gpu-timing` 互斥测试组与无头 Linux 过滤档标准范式，桌面原型开箱直接写入启用骨架；`worktree` 与 `bque` 升为全部 Rust 原型默认标配。

## just / bque 排队装配

- `just` 层产出**唯一的**根 `justfile`：框架区在 `# PENGJ_TEMPLATE_START/END` 托管块内（`set shell`、`default`、按层条件 `import`），块外的「项目专属区」归项目所有，`update` 只替换块内，不再整页覆盖。
- `just` 层同时产出 `.pengj-templates/just/release.just`（统一暴露 `just release [VERSION] [REF]`、`just release-draft [VERSION] [REF]` 与 `just release-dry [VERSION] [REF]`），并在选中 `ci-worker`、`rust-ci`、`ci` 或 `release` 层时由根 `justfile` 托管块自动条件导入：含 `ci-worker` 层时自动路由至同组织代理仓的 `release-run.yml`（按 `<org>/ci-worker-<repo>` → `<org>/ci-worker` 顺序探测，支持 `CI_WORKER_REPO` 覆盖），其余公开仓自动路由至本仓手动发版工作流 `release.yml`。
- `gate` 层产出 `.pengj-templates/just/gate.just`（`gate-check` / `gate-lang` / `gate-selftest`）；`rust` 与 `rust-workspace` 层分别产出 `.pengj-templates/just/rust.just` / `.pengj-templates/just/rust-workspace.just`；`subrepo` 层产出 `.pengj-templates/just/subrepo.just`（`subrepo-list` / `subrepo-check`）；`worktree` 层产出 `.pengj-templates/just/worktree.just`（`wt-target` / `wt-check` / `wt-fix` / `wt-create`）；`delta-release` 层产出 `.pengj-templates/just/delta-release.just`（`delta-pack` / `delta-verify`）。主 justfile 在选中 `just` 层时按 `layers` 条件 import；`rust` / `rust-workspace` / `subrepo` / `worktree` / `delta-release` 的 `depends` 含 `just`，`gate` / `bque` 只依赖 `common`——未选 just 时它的模块不被 import，门禁与自检仍由 `.githooks` 与 `pengj-templates-cli doctor` 提供。
- `bque` 层**不产出任何配方**，只做声明：把 `bque` 技能并入技能清单、让 doctor 检测本机 bque 是否安装。原先的 `.pengj-templates/just/bque.just`（`q-run` / `q-bench` / `queue-*`）已撤掉——`just` 包装只能转发命令，传不进 bque 自己的 `--cwd` / `--observer` / `--priority`，适配不了真实调用；重型命令请在项目专属区的配方里直接写 `bque run -- <cmd>`，临时命令在终端里直接调 `bque`。
- 环境自检与钩子激活已内置在 `pengj-templates-cli doctor`（`just` 层在根 justfile 里提供跨平台单条 `doctor` 配方直调它），`common` 层只保留 `.pengj-templates/scripts/doctor.d/` 扩展点说明，不再产出 `doctor.sh` / `doctor.ps1`。`just doctor --fix`（或 `pengj-templates-cli doctor --fix`）是生成项目**唯一的初始化入口**（不提供独立的 setup 配方）：doctor 读取 `.pengj-templates/manifest.json`，检查已选层与技能实际用到的工具（`git` / `just` / `pwsh` / `cargo` / `cargo-hakari` / `bque` / `node`），执行原型缺层诊断（对照 manifest 记录的原型标配层并给出 `add-layer` 一键补层提示）、Cargo 四档编译配置基线漂移体检（`--fix` 执行只增不改的安全补齐，严禁覆盖用户自定义热点优化档、测试分组或私有代理配置），并在进程内执行 `gate` 钩子检查、`agent` 工作区链接、`subrepo` 子仓库体检与 `worktree` 共享编译目录检查；`--fix` 永不联网，只在本地进程内激活钩子（也可单独执行 `pengj-templates-cli gate hooks install`）、创建 `.trae` / `.claude/skills` / `.workbuddy/skills` 工作区链接（`.trae` 整目录链到 `.agents`，另两条只链 `skills`，因为 `.claude` / `.workbuddy` 里还有客户端自己的状态；链接路径由 agent 层的 `.gitignore` 忽略，Trae 写进 `.agents/` 的 `specs|plans|documents` 由随附的 `.agents/.gitignore` 挡住）、补齐仓库级 Git 配置（存在 `.gitmodules` 时开启 `submodule.recurse`，跟踪符号链接时开启 `core.symlinks`）、初始化尚未初始化的子模块并准备共享编译目录。用户把自定义检查与修复脚本放进 `.pengj-templates/scripts/doctor.d/` 即可扩展（退出码非 0 记为失败），契约见该目录的 `README.md`。
- `options["just_recipes"]`：`"rust"` / `"workspace"` 显式指定语言配方；`"none"` 关闭语言配方导入（已有自定义编排的项目只接入排队基础设施）；未设置时按所选层自动推断。
- 层与技能的联动是**声明式**的：在 `layer.toml` 里写 `skills = [...]`，勾该层时这些技能会自动并入 `options["skills"]`（生成 / 纳管 / 更新 / 增量加层四个入口一致），避免「有配方没文档」的半接入（`bque` → `bque`、`just` → `write-just`、`subrepo` → `subrepo-sync`、`worktree` → `worktree`、`delta-release` → `delta-release`、`visual-delivery` → `qa-accept` + `visual-boards`；显式空技能列表仍然不注入任何技能）；勾 `gate` 层时会自动并入 `ci` 层，保证「未装 CLI 的机器由服务端 CI 兜底」始终成立；`audit` 对半接入、以及缺少 justfile 托管块的项目给出配置提示。
- 存量项目加层走 `add-layer --dir <项目> --layers just,bque`：只合并层清单并重跑 `update`，不做全量重纳管。
- bque 是 Windows 全局锁；`[unix]` 分支的同一批配方直接透传，CI 与 Unix 裸跑属预期行为。

## 子仓库与工作树

- `subrepo` 层只产出一份**机器可读**的登记表 `.pengj-templates/subrepo.toml`（受管说明块 + 归项目的 `[[subrepo]]` 条目，列为 `update_ignore`：条目冻结、说明随模板刷新）。依赖模式是封闭枚举 `submodule` / `fetch` / `local`，未知值或缺必填字段是硬错误。技能、配方与 `pengj-templates-cli subrepo check` 读的是同一份文件，所以三方对「有哪些子仓库」永远一致。体检覆盖嵌套工作区红线（自带工作区定义却没进宿主 `[workspace] exclude`）、子模块就绪与指针漂移；检查逻辑只在 CLI 里实现一份，doctor 只做转发。
- `worktree` 层把共享编译目录定为**主工作树的 `target/`**（`git worktree list --porcelain` 的第一条，同一仓库的所有工作树推出同一个值，推导逻辑只在 `crates/core/src/worktree.rs`），并由构建配方注入 `CARGO_TARGET_DIR` 到链接工作树。配方通过 `pengj-templates-cli worktree target-dir` 取值，不自己拼路径；**不要**把 `target-dir` 写进 `.cargo/config.toml`（结构化合并遇到同名表头会整文件不写盘）。共享的只有中间产物：最终二进制跨工作树互相覆盖，隔离由项目自理（写进 AGENTS.md 红线，模板不实现）；在主工作树里 `cargo clean` 会清掉所有工作树的中间产物（ADR 0004）。`just wt-create <name>` 建在主工作树同级并复用 `repo init` 补子模块。
- 两个层互不依赖，各自只在被勾选时产出；层专属技能可以放在该层自己的 `.agents/skills/<name>/`（如 `templates/worktree/.agents/skills/worktree/`），不勾该层就零影响。

## 视觉交付（`visual-delivery`）

- `visual-delivery` 层依赖 `common`、`ci`，并通过 `layer.toml` 声明式联动 `qa-accept` 与 `visual-boards` 技能（`visual-boards` 物理归属 `templates/visual-delivery/.agents/skills/visual-boards/`，含双语 `SKILL.md` 与 100% 纯 ASCII 确定性原地同步脚本 `scripts/sync-visual-board.mjs`，仅勾选该层时下发，对非 GUI 仓库零增量污染）；产出 `.github/visual-manifest.toml`（列入 `update_ignore`：顶部双语受管说明块随模板刷新，块下 `ui_paths` / `[defaults]` / `[overlay]` / `[visual_status]` / `[[visual_boards]]` / `[[scenes]]` 归项目所有，原生兼容 `single-board` 与 `hub-and-boards` 双模式）。云端按需网页直连预览由 `pengj-cloud-agent` 统一承载，不纳入业务仓模板。
- 全链路统一省流量媒体红线（静态图 WebP `q=82–85`、目标 `< 300 KB`、硬上限 `1 MiB`，画廊硬拦截 PNG；短视频高压缩 H.264 MP4、`<= 20s`、目标 `< 1.5 MiB`、硬上限 `4 MiB`，硬拦截 WebM/GIF）、全展开零 `<details>` 纯展示画廊铁律与 6 项采图即 QA 视觉门禁。
- 配套 `ci` 层 `gate.yml` 与 `.github/workflows/gate-reusable.yml` 均内置基于 `.github/visual-manifest.toml` `ui_paths` 的服务端视觉门禁：未配置清单或改动未命中 `ui_paths` 时自动放行；命中时保持向后兼容校验 PR 正文或评论存在 GitHub 原生 `user-attachments` 链接（`gh >= v2.107.0 --attach`）或 `[skip-visual: <理由>]` 显式豁免，提示文案与 PR 模板统一指向 WebP / 高压缩 H.264 MP4 口径。完整契约见 `docs/spec/visual-delivery-manifest.md`。

## 开源与私有双轨发版（`release` / `ci-worker`）与增量更新发布（`delta-release`）

- **开源轨（`release` 层 + 上游可复用流水线）**：`release` 层依赖 `common`、`just`、`ci`，产出 `.pengj-templates/release.toml`（列入 `update_ignore`：顶部双语受管说明块随模板刷新、块下项目配置值冻结，通过 `options["release_mode"]` 支持 `cli` / `desktop` / `library` 三种模式，统一声明目标包、二进制名、构建档、目标平台矩阵、构建后冒烟命令、多路打包钩子、独立调试符号归档、策展更新日志与增量开关）与极简薄壳 `.github/workflows/release.yml`（全权委托上游可复用发版流水线 `release-manual-reusable.yml@main`）。
- **独立调试符号归档不变量**：桌面与开启符号归档的构建在编译时使用 `[profile.dist]`（`debug = "line-tables-only"`, `strip = false`），由上游发版流水线将 `.pdb` / `.dwp` / `.dSYM` 等调试符号独立打包归档上传至 Release，并严格拦截其混入面向终端用户的便携包或安装器包体。
- **私有轨（`ci-worker` 层）**：私有仓库通过 `.pengj-templates/ci-worker.toml` 委托同组织公开代理仓执行 CI 与 `release-run.yml` 发版，与开源轨正交并保持现有代理配置协议 100% 向后兼容。
- **跨轨共享增量发布（`delta-release` 层）**：`delta-release` 层仅依赖 `common`、`just`（已解除对私有代理层 `ci-worker` 的跨轨硬依赖），使开源仓（配合 `release` 层的 `.pengj-templates/release.toml`）与私有仓（配合 `ci-worker` 层的 `.pengj-templates/ci-worker.toml`）共享同一份 `.pengj-templates/delta-release.toml`（列入 `update_ignore`：顶部双语受管说明块随模板刷新、块下项目配置值冻结）与 `.pengj-templates/just/delta-release.just`（`delta-pack` / `delta-verify` 跨平台配方），并通过 `layer.toml` 声明式联动专属技能 `.agents/skills/delta-release/SKILL.md`。
- **定时自动发版哨兵（`auto-release` 层）**：保持纯定时哨兵职责，按仓库轨道自动路由：含 `ci-worker` 层时以 `dispatch_mode: ci-worker` 派发代理仓 `release-run.yml`，其余公开仓以 `dispatch_mode: templates` 派发本仓 `release.yml`。

## 语言轴 / Language axes

- `repo_lang`（`zh` / `en`）决定**所有层**面向人的文案：注释、报错提示、脚本日志、`.gitignore` 拼接段标题以及 agent 层文档。模板统一用 `{% if options["repo_lang"] == "en" %}…{% else %}…{% endif %}` **行内分支**（不引入额外空行），中文分支渲染结果必须与改动前逐字节一致，避免存量中文项目漂移。`pengj-templates-cli doctor` 同样按 `manifest.options.repo_lang`（可由 `--lang zh|en` 覆盖）全链路双语输出；注意 `tools/install.*` 一键安装脚本随 Release 独立分发、不经模板渲染，其语言走**系统语言**（`zh-*` 显示中文，其余英文），与 `repo_lang` 无关。
- `commit_zh` 独立控制门禁的提交主题语言规则（`zh` / `en`）与提交规范技能文档。
- **代码类产物按语言拆文件，而不是在脚本里写双语分支**：同一份逻辑各写一版完整文件，
  命名 `<stem>.<lang>.<ext>`（跟随 `repo_lang`）或 `<stem>.commit.<lang>.<ext>`（跟随 `commit_zh`，
  用于提交校验类产物）。生成时只写命中那份，产物路径去掉语言标记，另一版不会落到项目里，
  因此英文项目的脚本里不会残留中文校验逻辑，反之亦然。
- 全英文项目用 `--skill-lang en --no-commit-zh`；生成后所有文本文件零汉字（`crates/core` 有端到端单测保障）。`.agents/skills/*/scripts/` 恒为英文，不受语言轴影响。
- **文档语言双向门禁**：`crates/core/src/i18n_audit.rs` 对全部生成文本文件双向判定——英文项目不得出现汉字，中文项目里面向人的文案必须含汉字。只查 en 不查 zh 会漏掉「纯英文、没写双语分支」的模板（`doctor.d/README.md` 就是这么把英文文档带进中文项目的）。机器产物走窄白名单：`.json`、`.agents/skills/*/scripts/*`、`Cargo.toml`、`rust-toolchain.toml`、`src/main.rs`。已生成项目跑 `pengj-templates-cli check-lang --dir <项目>`（可 `--lang zh|en` 覆盖、`--json`）或 `just gate-lang`，只审计 manifest 里的模板托管文件；模板改动由 `skill_lang_drives_every_generated_file_language` 端到端测试在 CI 拦截。
- **全仓禁止代码注释门禁**：`gate` 层产出 `.pengj-templates/gate.toml`（配置）与 `.githooks/*`（钩子），通过 `pengj-templates-cli gate check-comments`（同时挂载于 `pre-push`、`gate audit` 与服务端 CI）拦截 Rust 源码中的解释性与文档注释，仅放行 4 类白名单标记（`// SAFETY:` 及同缩进续行、`// ui-copy-ok:`、`// PENGJ_TEMPLATE_START` / `// PENGJ_TEMPLATE_END`、`// SPDX-License-Identifier:`）。门禁是纯 Rust 实现、零 Node 依赖，已收编进 `pengj-templates-cli`（唯一入口 `pengj-templates-cli gate ...`），不另有独立二进制。
- **提交门禁装配**：`gate` 层依赖 `common`，产出 `.pengj-templates/gate.toml`（首次生成后归用户所有，列入 `update_ignore`）与 `.githooks/pre-commit` / `.githooks/commit-msg`（模板托管，随更新同步）。钩子脚本在写盘后补可执行位——git 在 Unix 上靠它决定跑不跑钩子，缺位会静默跳过。生成项目后（或新克隆后）跑 `just doctor --fix`（无 just 时用 `pengj-templates-cli doctor --fix`，单独激活钩子用 `pengj-templates-cli gate hooks install`）：doctor 检查工具链并在进程内把 `core.hooksPath` 指向 `.githooks`、补齐索引可执行位；CLI 安装器不再写全局 `core.hooksPath`——钩子激活一律按仓库本地 `core.hooksPath` 判定。`gate` 层自动带上 `ci` 层，服务端跑的是同一个二进制。钩子只负责找到 CLI 并把活交给它，**模板不带任何兜底脚本**：没装 CLI 时 `commit-msg` 与 `pre-commit` 都拦下提交并打印安装命令；也没有 `$PENGJ_GATE` / 独立 `gate` / 仓库 URL 之类的多级回退分支。
- **历史层名迁移**：老的 `lefthook` 层已被 `gate` 层取代。存量项目的 manifest 里仍写着 `lefthook`，引擎按 `LEGACY_LAYER_ALIASES` 映射到 `gate`，不会被当成「已移除的层」静默丢弃。

## 没装 CLI 时

门禁只有在 `pengj-templates-cli` 里的一份实现，模板不自带第二套脚本。所以没装 CLI 时：

- **本地**：`.githooks/commit-msg` 与 `.githooks/pre-commit` 都拦下提交，打印安装命令后退出——不放行，也不用一套更宽松的 shell 规则顶替。
- **服务端**：`ci` 层的 `gate` 任务跑同一个二进制，`.github/rulesets/gate.json` 把它设成必需状态检查，PR 一样过不去。CI 失败时把可操作的修复提示写进 `GITHUB_STEP_SUMMARY`。

安装好 CLI 后，运行 `just doctor --fix`（或 `pengj-templates-cli doctor --fix` / `pengj-templates-cli gate hooks install`）即可在进程内把 `core.hooksPath` 指向 `.githooks` 并补上索引可执行位。

`ci` 层的 workflow 里 job 名固定为 `gate`：必需状态检查引用的就是这个名字，不能因为 `repo_lang` 切换而失效。

## `.githooks/` 的语言写法

`.githooks/` 下的脚本（`commit-msg`、`pre-commit`、`pre-push`）用**行内双语分支**而不是 `<stem>.<lang>.<ext>` 拆文件：它们是一套钩子的三个入口，拆成两份完整副本会让修复只落到一半。渲染结果仍然满足「英文项目零汉字」——每个中文字符串都在 `{% if %}` 分支里。

## 跨平台云端热机池（Live DevBox Pool）与传统冷启动 CI 裁撤指引

- **热机池替代传统重型冷启动 CI**：`rust-ci` 层提供薄调用壳 `.github/workflows/live-desktop.yml`（委托上游 `pengjiaxusz/pengj-templates/.github/workflows/live-desktop-reusable.yml@main` 与 `pengjiaxusz/ci-worker@main` 控制桥），统一支持 Linux（`ubuntu-24.04`：默认无头快编、可选 `Xvfb` + `openbox` + Mesa Lavapipe 真实图形桌面）与 Windows（`windows-2025`：纯编译或 Lavapipe + VDD 双屏桌面）。
- **随 `rust-ci` 层默认继承的两个高杠杆加速脚本（`templates/rust-ci/scripts/`）**：新建或 `update` 接入 `rust-ci` 层的 Rust 仓库自动同步 `scripts/affected_closure.py`（零硬编码反向依赖闭包增量测试，自动读取 `.pengj-templates/test-partitions.toml` 的 `exclude_from_tests` / `prebuild_packages` / `full_run_paths` 与 `cargo-hakari` 占位包，配套 `just test-affected-closure`）与 `scripts/restore-git-mtime.py`（将主仓及已初始化子模块受控文件 mtime 归一化到各自 `HEAD` 提交时间戳，消除缓存恢复后 `build.rs` 误触级联重编，配套 `just restore-git-mtime` 且已接入各可复用工作流在 checkout 后自动按需执行）。
- **核心默认行为**：会话内强制开启 `CARGO_INCREMENTAL=1` 并停用 `RUSTC_WRAPPER=sccache`，通过租约制状态机（`idle` / `leased` / `draining`）在多任务间复用已预热的本地 `target/`；支持 20 分钟智能空闲自动关机（命令执行期暂停计时）、330 分钟（5.5 小时）软上限优雅轮换（`max_duration_reached`），并在 `if: always()` 退出阶段仅按 `Cargo.lock` 哈希回写第三方依赖缓存（严禁缓存工作区 `incremental` 目录）。
- **传统冷启动 CI（`ci.yml`）裁撤步骤**：
  1. 在下游仓库接入或刷新 `live-desktop.yml`（公开仓）或同步 `ci-worker`（私有仓）并验证热机池 `acquire` → 增量改错/桌面验收 → 原地 `merge_main` 终检 → `release` 闭环。
  2. 保留轻量的 `.github/workflows/gate.yml`（提交信息、格式化、语言守卫、ADR 唯一性与可选 `test-layout` 静态门禁），在 GitHub Ruleset 中移除对重型冷启动 `ci/*` 作业的强依赖。
  3. 归档或删除旧 `.github/workflows/ci.yml`（或仅保留 `workflow_dispatch` 按需触发），同时在 `.pengj-templates/gate.toml` 中按需启用 `test_layout.forbid_scattered_dirs` 防止集成测试根目录再次散落大量独立测试二进制。

## 跨仓依赖迁移与全拓扑级联

- `agent` 层新增受更新黑名单保护的 `.pengj-templates/migrations.toml`（列入 `update_ignore`：顶部双语 `# PENGJ_TEMPLATE_START/END` 受管说明块随模板刷新，下方项目 `[[upstream]]` 表永不被覆盖），原生覆盖 `submodule`、`cargo-git`、`release-pin` 三类上游依赖水位线追踪；配套提供领域无关的 `dependency-migrate` 技能与零依赖纯 ASCII 脚本 `scripts/migration-ledger.mjs`，以及 `go` 的全账号拓扑扫描脚本 `scripts/discover-dependents.mjs`。
- `AGENTS.md` 受管块固化「依赖迁移静默自动升级」与防污染红线：检测到 `current_ref != last_migrated_ref` 即自动调用 `dependency-migrate` 消费区间 `docs/migrations/*.md` 并推进水位线；普通无关功能或修 bug PR 严禁擅自拉取远端 bump 上游。`subrepo-sync`、`go`、`implement-spec`、`code-review`、`pr` 均已联动迁移账本、水位线推进与 DAG 清账表门禁。
- `gate` 层在 `.pengj-templates/gate.toml` 新增可选 `[migration]` 段（`watch_paths`、`doc_dir`），由 `pengj-templates-cli gate check-migration`（已接入本地 `pre-push` 与服务端 `gate.yml` / `gate-reusable.yml`）双向拦截上游遗漏迁移文档（未写账本且无 `[skip-migration: <具体理由>]`）与下游改了已登记依赖指针却未推进 `last_migrated_ref` 的变更；`pengj-templates-cli doctor` 与 `migration check` 同步提供离线/在线水位线体检（详见 `docs/adr/0014-cross-repo-dependency-migration-and-cascade.md`）。
