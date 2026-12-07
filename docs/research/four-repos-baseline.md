# 四仓现状基线盘点（pengj-templates / pengj-updater / ci-worker / dunting）

- **调研日期**：2026-12-07
- **关联工单**：`pengjiaxusz/pengj-templates#257`
- **调研范围与源码基线**：全部事实均基于 2026-12-07 一手源码与 GitHub Releases 实测数据核验，精确到仓库、commit、文件路径与行号。

| 仓库 | 角色定位 | 核验 Commit | 核验路径 |
| :--- | :--- | :--- | :--- |
| `pengjiaxusz/pengj-templates` | 分层模板引擎、CLI、提交门禁与环境自检 | `94715157`（2026-12-05） | 本地主仓 / `research-wt-257` |
| `pengjiaxusz/pengj-updater` | 零第三方依赖跨平台 Rust 自更新核心库 | `b16e16e2`（2026-12-07） | `/tmp/research-257/pengj-updater` |
| `pengjiaxusz/ci-worker` | 私有仓公开代理 CI / Ad-hoc / Cloud Release Runner | `8bb9ac35`（2026-12-07） | `/tmp/research-257/ci-worker` |
| `DuntingProject/dunting` | 纯 Rust 桌面端代表业务仓（重运行时 + 双平台打包 + 独立更新器） | `9fc5d737`（2026-12-07） | 本地主仓 |

---

## 1. `pengjiaxusz/pengj-templates`（commit `94715157`）

### 1.1 现有模板层清单与依赖图

模板目录位于 `templates/<layer>/`，通过目录 + `layer.toml` 自动发现、无需注册（`AGENTS.md:65`）。当前共有 **13 个模板层**：

| 层 ID | 依赖（`depends`） | 声明式联动技能（`skills`） | 更新黑名单（`update_ignore`） | 来源 |
| :--- | :--- | :--- | :--- | :--- |
| `common` | 无 | 无 | 无 | `templates/common/layer.toml:1-2` |
| `agent` | `["common"]` | 无（自身承载通用技能模板） | 无 | `templates/agent/layer.toml:1-3` |
| `bque` | `["common"]` | `["bque"]` | 无 | `templates/bque/layer.toml:1-6` |
| `gate` | `["common"]`（引擎联动补入 `ci`） | 无 | `[".pengj-templates/gate.toml"]` | `templates/gate/layer.toml:1-10` |
| `ci` | `["common", "gate"]` | 无 | 无 | `templates/ci/layer.toml:1-3` |
| `ci-worker` | `["common", "ci"]` | 无 | `[".pengj-templates/ci-worker.toml"]` | `templates/ci-worker/layer.toml:1-8` |
| `just` | `["common"]` | `["write-just"]` | 无 | `templates/just/layer.toml:1-6` |
| `rust` | `["common", "just"]` | 无 | `["src/main.rs", "Cargo.toml", ".config/nextest.toml"]` | `templates/rust/layer.toml:1-7` |
| `rust-workspace` | `["common", "just"]` | 无 | `["Cargo.toml", "rust-toolchain.toml", ".config/nextest.toml"]` | `templates/rust-workspace/layer.toml:1-4` |
| `rust-ci` | `["common", "just", "ci"]` | 无 | `[".pengj-templates/test-partitions.toml"]` | `templates/rust-ci/layer.toml:1-8` |
| `subrepo` | `["common", "just"]` | `["subrepo-sync"]` | `[".pengj-templates/subrepo.toml"]` | `templates/subrepo/layer.toml:1-12` |
| `vscode` | `["common"]` | 无 | `[".vscode/extensions.json"]` | `templates/vscode/layer.toml:1-4` |
| `worktree` | `["common", "just"]` | `["worktree"]` | 无 | `templates/worktree/layer.toml:1-6` |

硬布局约定（`AGENTS.md:66`）：模板产物统一收口在 `.pengj-templates/` 下（`manifest.json`、`gate.toml`、`ci-worker.toml`、`subrepo.toml`、`test-partitions.toml`、`scripts/`、`just/`）；项目根目录仅允许 `justfile`（受管块原位更新）与 `.githooks/` 例外。

### 1.2 `layer.toml` 元数据与声明式技能 / 层联动机制

- **元数据结构**：`crates/core/src/layer.rs:5-21` 定义 `LayerMeta`，包含 `name`、`description`、`depends: Vec<String>`、`skills: Vec<String>`、`update_ignore: Vec<String>` 五个字段。
- **声明式层→技能联动**：`crates/core/src/engine.rs:227-235` 与 `449-488` 实现 `ensure_layer_skills`，在 `generate` / `adopt` / `update` / `add-layer` 四个入口统一注入：
  - 若 `options["skills"]` 缺失，默认全选（向后兼容）；若为**显式空数组 `[]`**，视为用户明确不要技能，任何层都不注入（`engine.rs:455-460`）。
  - 遍历已解析排序的 `ordered` 层，把 `meta.skills` 中存在且存在于 `available` 集合的技能并入 `options["skills"]`；模板已删技能静默跳过（`engine.rs:466-480`）。
  - 层专属技能可直接放在该层目录 `templates/<layer>/.agents/skills/<name>/`，不选该层则零影响（`AGENTS.md:82`）。
- **特殊层联动与历史别名**：
  - `resolve_layers_with_linkage`（`crates/core/src/engine.rs:213-222`）：选中 `gate` 时自动补入 `ci`（因 `ci` 依赖 `gate`，不能靠 `depends` 表达）；`audit` 刻意不走联动以免误报存量项目。
  - `LEGACY_LAYER_ALIASES`（`crates/core/src/engine.rs:244`）：将旧层名 `"lefthook"` 自动映射为 `"gate"`。

### 1.3 托管块与 `update_ignore` 规则

- **三种注释风格受管块**：`crates/core/src/block.rs:6-28` 支持 `Html`（`<!-- PENGJ_TEMPLATE_START -->`）、`Hash`（`# PENGJ_TEMPLATE_START`）、`Slash`（`// PENGJ_TEMPLATE_START`）。
- **普通受管文件原位合并**：`merge_managed_block`（`crates/core/src/engine.rs:865-912`）在模板与磁盘均为文本且模板含受管块时，仅替换同风格受管块区间，保留块外用户内容；对 `.agents/skills/*/SKILL.md` 额外拆分 YAML frontmatter，保留模板 frontmatter 并只合并正文受管块（`engine.rs:899-910`）。
- **`update_ignore`「冻结值、不冻结说明」**：`refresh_ignored_doc_block`（`crates/core/src/engine.rs:935-970`）处理列入 `update_ignore` 的文件：
  1. 模板侧无受管块或磁盘非文本 → `IgnoredDocRefresh::Frozen`，整文件一个字节不动（`engine.rs:937-946`）。
  2. 磁盘已有同风格受管块 → 仅原位替换受管块，块外配置值与用户注释逐字节保留（`engine.rs:949-958`）。
  3. 磁盘无受管块（旧版产物/自建文件）→ 置顶（`BlockPlacement::Prepend`）插入受管说明块并上报 `needs_review`（`engine.rs:959-968`）。

### 1.4 `ci-worker` 层当前产出与 Schema 漂移现状

- **模板产出**：`templates/ci-worker/` 仅包含 `layer.toml` 与 `templates/ci-worker/.pengj-templates/ci-worker.toml`（116 行，双语顶部受管说明块 + 最小 `[[job]]` 种子配置）。
- **离线校验**：`crates/core/src/ci_worker.rs:212-580` 实现 `validate_ci_worker_file`，在 `doctor` 中对 `.pengj-templates/ci-worker.toml` 做纯离线结构校验（`version == 1`、`submodules` 枚举、`job` 非空与 ID/runner/suite/timeout/extra_cache 校验、`[release]` 下 `target` 非空与 ID/runs_on/timeout/commands/assets 校验）。
- **已识别的 Schema 漂移（`pengj-templates` 落后于 `ci-worker` 与 `dunting`）**：
  - `CiWorkerRelease`（`crates/core/src/ci_worker.rs:151-167`）与 `templates/ci-worker/.pengj-templates/ci-worker.toml:41-48, 86-93` 尚未声明/文档化 `public_release_repo` 字段（`ci-worker` 已在 `8bb9ac35` 实现，`dunting` 已在 `.pengj-templates/ci-worker.toml:190` 启用）。
  - `CiWorkerConfig` / `CiWorkerJob`（`crates/core/src/ci_worker.rs:23-45, 94-135`）尚未收录 `default_branch`、`save_cache_branches`、`full_run_paths`、`job.paths`、`job.cache_shared_key` 与 `adhoc-run.yml` 说明（因未设 `deny_unknown_fields`，当前 `doctor` 静默忽略这些字段而不报错，但受管说明块与校验逻辑均已滞后）。

### 1.5 `doctor` 扩展点与 `i18n_audit` 双语门禁约定

- **`doctor` 内置流水线与扩展点**：`crates/core/src/doctor.rs:114-230` 以 `.pengj-templates/manifest.json` 为唯一事实源，依次执行 11 类检查（`cli`、`git`、`just`/`pwsh`、`rust`/`rust-workspace` 工具链+裸 `cargo test` 扫描+`target_prune`+免编译内存探测、`bque`、`node`、`gate`、`agent` 仓库链接、`subrepo`、`worktree`、`ci` 工作流告警、`ci-worker` 离线校验）。
  - **项目自定义扩展**：`run_custom_scripts`（`crates/core/src/doctor.rs:1676-1760`）扫描 `.pengj-templates/scripts/doctor.d/`（Unix 跑 `*.sh`，Windows 跑 `*.ps1`），按文件名排序执行，注入 `DOCTOR_ROOT` 与 `DOCTOR_FIX=1`（`--fix` 模式），按退出码 `0` → `Ok` / 非 `0` → `Error` 汇总。
  - **退出码与联网红线**：有 `Error` 退出码 `1`，仅 `Warn` 退出码 `0`（`doctor.rs:106-108`）；`--fix` 永不联网（`AGENTS.md:77`）。
- **`i18n_audit` 双向语言门禁**：`crates/core/src/i18n_audit.rs:110-235` 实现 `audit_generated`（回归测试全目录扫）与 `audit_project_lang`（CLI `check-lang` 按 manifest 扫托管文件）：
  - `Lang::En`：全部文本文件**零汉字**（`U+4E00..=U+9FFF`），机器产物也不例外（`i18n_audit.rs:125-130, 174-175`）。
  - `Lang::Zh`：非白名单文本文件**必须含至少一个汉字**，防漏写双语分支（`i18n_audit.rs:129`）。
  - **窄白名单 `is_machine_owned`**（`i18n_audit.rs:110-122`）：仅放行 `*.json`、`.agents/skills/*/scripts/*`（或 `.agents/skills/` 下 `*.sh`）、`Cargo.toml`、`rust-toolchain.toml`、`src/main.rs`。**任何新增模板层或脚本（如 `.pengj-templates/` 下的配置/文档/just 配方）都必须满足此双向门禁**；代码类变体文件应走 `<stem>.<lang>.<ext>`（`AGENTS.md:106-109`）。

---

## 2. `pengjiaxusz/pengj-updater`（commit `b16e16e2`）

### 2.1 Crate 架构与模块清单

单 crate 仓库（`Cargo.toml:1-12`，`edition = "2024"`，版本 `0.1.0`），源码共 8 个模块 + 1 个离线集成测试文件，总计 2,794 行：

| 文件 | 行数 | 职责 |
| :--- | ---: | :--- |
| `src/lib.rs` | 51 | 模块组织与公共 API re-export |
| `src/error.rs` | 104 | 统一错误枚举 `UpdateError`（12 个变体）与 `UpdateResult<T>` |
| `src/version.rs` | 263 | `SemVer`（SemVer 2.0 含预发布比较、忽略 `+build`）、`ReleaseChannel`、`VersionPolicy`、`normalize_tag` |
| `src/checksum.rs` | 186 | 纯 Rust FIPS 180-4 `sha256_hex`、`parse_sha256sums`、`verify_sha256`、`ChecksumVerifier` |
| `src/source.rs` | 422 | `ReleaseMetadata`、`ReleaseSource` trait、`GitHubReleaseSource`、`MemoryReleaseSource`、纯 std JSON 扫描器 |
| `src/archive.rs` | 228 | `ArchiveFormat`、`is_safe_relative_path`、`sanitize_relative_path`、`ArchiveExtractor`、`SystemArchiveExtractor`、`MemoryArchiveExtractor` |
| `src/layout.rs` | 462 | `PlatformTarget`、`InstallLayout`（4 种）、`ExternalUpdaterSpec/Handoff`、`apply_swaps_transactionally`、`cleanup_old_backups` |
| `src/engine.rs` | 467 | `UpdateConfig`、`UpdateCheckReport`、`UpdateReport`、`UpdaterEngine<S, E>` 端到端编排 |
| `tests/offline_updater_tests.rs` | 611 | 100% 离线确定性集成测试 |

### 2.2 依赖策略（零第三方依赖红线）

- `Cargo.toml:12` 中 `[dependencies]` **完全为空**，纯 Rust 标准库（`std`），无 `tokio`、`reqwest`、`serde`、`zip`、`flate2`、`ring` 等任何第三方依赖。
- 网络传输依赖外部系统工具 `curl` / `curl.exe`（`src/source.rs:141, 207`）：稳定版通道先走 `curl -fsSLI https://github.com/<repo>/releases/latest` 读取最终重定向 URL 提取 Tag 以规避 GitHub 未认证 API 速率限制（`src/source.rs:139-169`）；预发布或回退路径走 `/repos/{repo}/releases?per_page=20` 并用纯 std 手写 JSON 对象分割器提取 `tag_name` / `prerelease` / `draft`（`src/source.rs:173-184, 241-250`）。
- 归档解压依赖系统工具：`tar -xzf`（`.tar.gz`/`.tgz`）、Windows PowerShell `Expand-Archive`、Unix `unzip -oq` 回退 `tar -xf`（`src/archive.rs:112-155`）。

### 2.3 已有抽象清单

1. **校验与清单**：仅支持 `SHA256SUMS.txt`（`CHECKSUM_MANIFEST_NAME = "SHA256SUMS.txt"`，`src/checksum.rs:13`），兼容 `sha256sum` 双空格、`*filename`、`./filename` 与 `#` 注释（`src/checksum.rs:110-130`）。**无任何加密验签（Ed25519 / minisign / GPG / Sigstore）抽象**。
2. **安装布局**：`InstallLayout`（`src/layout.rs:149-187`）覆盖 4 种形态：
   - `SingleBinary`（支持压缩包或 `raw_binary_asset` 裸二进制）
   - `DualBinary`（主副双二进制预检后成对替换）
   - `BinaryWithAssets`（二进制 + 单个随附资源目录同版本原子切换）
   - `ExternalUpdater(ExternalUpdaterSpec)`（校验落盘后产出 `ExternalUpdaterHandoff`，标准参数：`--wait-pid` / `--package` / `--target-dir` / `--relaunch` / `--expected-sha256` + `extra_args`，`src/layout.rs:108-130`）
3. **原子替换与回滚**：`apply_swaps_transactionally`（`src/layout.rs:215-260+`）先在目标同目录准备 staged 副本确保同卷原子 `rename`，将旧目标移至唯一 `.old` 备份路径，再移入新文件/目录；任意条目失败即逆序回滚全部已提交条目，并在 `UpdateError::InstallFailed { message, rolled_back }` 显式报告回滚结果。

### 2.4 当前缺失的增量更新与大包能力

对照重型桌面端（如 `dunting`）与增量更新需求，`pengj-updater` 目前明确缺失：
1. **无文件级 / 组件级 / 分块级清单（Manifest）模型与生成 API**：仅能消费整包 `SHA256SUMS.txt`，无法表达安装目录内各文件/组件的哈希、版本、归属组件（如 `app` vs `runtime/ffmpeg-lgpl` vs `runtime/pdfium`）及删除清单，也无构建期清单生成能力。
2. **无二进制差分 / 增量补丁（Delta Patch）能力**：既无差分算法/补丁应用器（如 bsdiff / zstd-patch / VCDIFF / CDC 分块同步），也无增量失败自动回退整包（fallback to full）的状态机契约。
3. **无多资产 / 拆包按需下载编排**：`UpdateConfig`（`src/engine.rs:24-45`）仅接受单个 `asset_name: String`，不支持一次更新按需拉取多个组件包或仅下载变更文件。
4. **整包读入内存，无流式落盘与断点续传**：`ReleaseSource::download_bytes`（`src/source.rs:90, 206-235`）与 `UpdaterEngine::update`（`src/engine.rs:209, 230`）通过 `curl` stdout 将整个资产读入 `Vec<u8>` 后再校验写盘，面对 80–100 MiB 以上桌面包内存峰值高，且不支持 `HTTP Range` 断点续传、多线程分片或镜像路由容灾。
5. **无加密签名校验**：仅有 SHA-256 哈希防损坏，缺少 Ed25519 / 公钥验签接口（在引入第三方下载镜像时，仅靠同一镜像提供的 `SHA256SUMS.txt` 或直连获取清单仍需更清晰的信任锚设计）。
6. **无进度回调与取消句柄**：`UpdaterEngine::update` 为同步阻塞调用，缺少 `on_progress` 与 `cancel` 钩子，GUI 应用无法直接驱动下载进度条与取消操作。

---

## 3. `pengjiaxusz/ci-worker`（commit `8bb9ac35`）

### 3.1 `release-run.yml` 触发方式与执行拓扑

`.github/workflows/release-run.yml`（236 行）支持 `workflow_dispatch` 与 `repository_dispatch`（`types: [run-release]`），并发组为 `release-run-${{ inputs.version || ... }}` 且 `cancel-in-progress: false`（`release-run.yml:3-47`）。执行拓扑为 4 个 Job：

1. **`resolve`（`ubuntu-latest`，5 分钟）**：拉取 `scripts/`，运行 `scripts/resolve_release.py`（`release-run.yml:53-91`），通过 GitHub API 读取目标仓指定 `ref`（默认分支 HEAD）的 `.pengj-templates/ci-worker.toml` 与 `Cargo.toml`（仅 `version=auto` 时），展开 `linux_matrix` 与 `windows_matrix`。
2. **`build-linux`（动态矩阵，`fail-fast: false`）**：检出目标仓（带 `TARGET_TOKEN` 与 `submodules`）→ 可选 `apt-get` → `dtolnay/rust-toolchain` → 可选 `sccache` / `Swatinem/rust-cache@v2` / 单条 `actions/cache@v6` → 执行 `scripts/run_release_target.py "<target.id>"` → `actions/upload-artifact@v4` 上传 `release-assets-<target.id>`（保留 7 天）（`release-run.yml:93-155`）。
   - **注意**：`resolve_release.py:158-161` 仅按 `runs_on.lower().startswith("windows")` 二分矩阵，非 Windows（含未来 macOS）均落入 `build-linux`。
3. **`build-windows`（动态矩阵，`fail-fast: false`）**：与 `build-linux` 对称，使用 `shell: pwsh`，不跑 `apt-get`（`release-run.yml:157-212`）。
   - **关键约束**：`build-linux` 与 `build-windows` 的 `Build & package release target` 步骤**未向子命令注入 `TARGET_TOKEN` 或 `PUBLIC_RELEASE_REPO`**（`release-run.yml:133-144, 193-204`），仅 `actions/checkout` 使用 `TARGET_TOKEN`。
4. **`publish`（`ubuntu-latest`，15 分钟）**：待 `resolve` 及两个构建矩阵成功或跳过后执行；通过 `actions/download-artifact@v4`（`pattern: release-assets-*`, `merge-multiple: true`）汇聚所有平台产物至 `release-assets/`，再运行 `scripts/publish_release.py`（`release-run.yml:214-236`）。

### 3.2 `[release]` Schema 解析（`scripts/resolve_release.py`）

- **`[release]` 顶层字段**（`scripts/resolve_release.py:85-98`）：
  - `tag_prefix`（默认 `"v"`）
  - `name_template`（默认 `"{tag}"`，支持 `{version}` / `{tag}` 替换）
  - `stamp_cargo_version`（默认 `true`，构建前覆写根 `Cargo.toml` 的 `[package].version`，见 `run_release_target.py:14-45`）
  - `public_release_repo`（默认 `""`，可选公开镜像发布仓）
  - `env`（发版级全局环境变量表，见 `run_release_target.py:115-116`）
- **`[[release.target]]` 字段**（`scripts/resolve_release.py:116-157`）：
  - `id`（必填且唯一）、`name`（默认同 `id`）、`runs_on`（默认 `ubuntu-latest`）、`timeout_minutes`（默认 `45`）、`apt_packages`、`rust_cache`（默认 `true`）、`sccache`（默认 `true`）、`cache_shared_key`（默认 `release-{id}`，经 `resolve_cache_shared_key` 拼接 `repo_hash`）、`extra_cache`（**当前仅读取 `extra_caches[0]` 首条**，`resolve_release.py:136-144`）、`setup_commands`、`commands`、`assets`、`env`。
- **版本号与预发布判定**：支持显式版本或 `auto`（读根 `Cargo.toml`），`prerelease="auto"` 时按版本串含 `"-"` 自动判定为预发布（`resolve_release.py:22-57`）。

### 3.3 多平台产物收集与 `SHA256SUMS.txt` 生成

- **单平台收集**：`run_release_target.py::collect_assets`（`scripts/run_release_target.py:48-75`）按 `target.assets` glob 匹配（支持 `recursive=True`），展平文件名复制到 `RELEASE_OUT_DIR`；匹配 0 文件抛 `FileNotFoundError`，跨 glob 同名文件抛 `ValueError`。
- **全平台汇总与校验和生成**：`publish_release.py::generate_sha256sums`（`scripts/publish_release.py:24-47`）遍历合并后的 `release-assets/`（跳过 `SHA256SUMS.txt` 与 `*.sha256`），按文件名字典序以 1 MiB 流式计算 SHA-256，写出标准 GNU 格式 `<digest>  <name>\n` 至 `SHA256SUMS.txt`。

### 3.4 向 `public_release_repo` 发布与读取历史 Release 现状

- **双仓发布逻辑**（`scripts/publish_release.py:190-246`）：
  1. 先在私有 `TARGET_REPO` 创建 GitHub Release（携带 `target_commitish = sha`；`release_notes` 为空时启用 `generate_release_notes = true`），并逐个上传 `release-assets/` 下全部文件（含 `SHA256SUMS.txt`）。
  2. 若配置了 `public_release_repo` 且与 `TARGET_REPO` 不同（大小写不敏感），使用**同一把 `TARGET_TOKEN`** 在 `public_release_repo` 创建镜像 Release（`sha=None` 不传 `target_commitish`，复用主 Release 的 `body` 作为说明），再逐个重新上传全部资产。
  3. 上传函数 `upload_asset_with_retry`（`publish_release.py:64-92`）带 3 次线性退避重试，但以 `payload = f.read()` 将整文件读入内存（第 69 行）。
- **历史 Release 读取能力现状（关键缺口）**：
  - `resolve_release.py:257-269` 仅在非 `dry_run` 时调用 `GET /repos/{TARGET_REPO}/releases/tags/{tag}` 检查**当前目标 Tag** 是否已存在非草稿 Release 以快速失败；且**未检查 `public_release_repo` 的同 Tag 冲突**。
  - 整个 `ci-worker` 仓库**目前没有任何读取历史 Release（如上一稳定版/上一预发布版、下载历史清单或历史产物包以生成差分补丁/增量清单）的代码或步骤**。

---

## 4. `DuntingProject/dunting`（commit `9fc5d737`）

### 4.1 与 `pengj-updater` 的真实集成现状

- **依赖锁定**：`Cargo.toml:195` 通过 Git rev 锁定 `pengj-updater`（`rev = "597c813a16a483843f040a59c7568f39fb0b8e4d"`），由根包（`Cargo.toml:262`，供 `src/bin/dunting-updater.rs`）与 `crates/dunting-sessions`（`crates/dunting-sessions/Cargo.toml:36`）共同依赖。
- **实际复用粒度（仅用底层原语，未使用 `UpdaterEngine`）**：
  - `crates/dunting-sessions/src/安全更新器.rs:21-25`（2,029 行）仅导入 `ChecksumVerifier`、`ExternalUpdaterHandoff`、`SemVer`、`VersionPolicy`、`cleanup_old_backups`、`is_safe_relative_path`、`parse_sha256sums`、`sha256_hex`；并通过 `build_updater_spawn_args` / `解析校验清单` / `按清单校验更新包` / `清理历史更新备份` / `is_safe_relative_path` 做薄封装（`安全更新器.rs:1245-1301`）。
  - `crates/dunting-sessions/src/并发下载与镜像.rs:22`（1,638 行）仅导入 `SemVer`、`VersionPolicy`、`parse_sha256sums`、`sha256_hex`。
- **Dunting 在上层自建的重型能力**（恰好映射 `pengj-updater` 的缺失项）：
  1. **状态机与增强清单**：`UpdaterState`（9 态，含实时速率/活跃线程/当前线路）与 `SignedUpdateManifest`（含可选 `signature_ed25519_hex`，用 `ring::signature::ED25519` 验签）（`安全更新器.rs:39-154`）。
  2. **异步 HTTP 传输、镜像加速与多线程 Range 并发下载**：基于 `reqwest` + `tokio`，默认面向公开只发包仓 `DuntingProject/dunting-releases`（`并发下载与镜像.rs:31`），内置 3 个 GitHub 加速镜像（`gh-proxy.com`、`ghfast.top`、`ghproxy.net`）及 `auto/direct/preset/custom` 路由测速容灾（`并发下载与镜像.rs:34-182`），支持 HTTP `Range` 工作窃取分片下载、`.part` 断点续传、单流回退与中途取消（`并发下载与镜像.rs:655-1050`）。
  3. **在线包解压转多文件清单**：`select_platform_asset`（`并发下载与镜像.rs:263-329`）在 Windows 优先选 `portable + win + .zip`，Linux 优先选 `portable + linux + .tar.gz`；下载完成后由 `prepare_online_package_for_updater`（`并发下载与镜像.rs:1055-1135`）解压整个便携包、自动剥离单层顶层目录、递归计算全部文件的 SHA-256 写出暂存 `manifest.json`，再交由 `dunting-updater --manifest` 执行多文件原子替换。

### 4.2 独立更新器 `src/bin/dunting-updater.rs`（668 行）

- 依赖 `pengj_updater::{ChecksumVerifier, UpdateError, cleanup_old_backups, is_safe_relative_path}` + `serde`/`serde_json`（`src/bin/dunting-updater.rs:19-23`）。
- 命令行协议兼容两种模式（`dunting-updater.rs:4, 71-177, 184-197`）：
  1. **单文件模式**：`--wait-pid <pid> --package <pkg> --target-dir <dir> --relaunch <exe> --expected-sha256 <hex> [--wait-timeout-ms <ms>] [--no-relaunch]`（与 `pengj_updater::ExternalUpdaterHandoff::build_spawn_args` 对齐）。
  2. **多文件清单模式**：传入 `--manifest <manifest.json>`（JSON 结构 `{ entries: [{ relative_path, sha256 }] }`，`dunting-updater.rs:41-50`），先对全部条目执行路径穿越拦截与源目录 SHA-256 全量预检，再逐项 `.new` 暂存 / `.bak` 备份 / 原子 `rename` / 替换后复检，任一步骤失败触发 `回滚多文件` 全组回滚（`dunting-updater.rs:200-291`）。
- **局限**：多文件清单模式目前仅表达**新增/覆盖文件**，尚无**删除已废弃文件（`removed`）**语义，也不支持对旧文件应用二进制补丁。

### 4.3 `packaging/` 打包脚本与 `scripts/stage-runtimes.py`

- **核心运行时预置（`scripts/stage-runtimes.py`，916 行，纯 Python 3 标准库）**：
  - 锁定两个跨平台不可变预编译组件（`stage-runtimes.py:65-119`）：
    - `ffmpeg-lgpl`（`8.1.4`，BtbN LGPL shared builds，Windows `.zip` / Linux `.tar.xz`，精确锁定 SHA-256）
    - `pdfium`（`chromium/8193`，bblanchon pdfium-binaries，Windows/Linux `.tgz`，精确锁定 SHA-256）
  - 仅提取必要共享库（Windows `avcodec/avformat/avutil/swscale/swresample-*.dll` + `pdfium.dll`；Linux `libav*.so*`/`libsw*.so*` + `libpdfium.so`，保留相对 symlink）与许可文件至 `target/<profile>/runtime/{ffmpeg-lgpl,pdfium}/`，写入 `.staged-manifest.json` 实现 0 耗时幂等跳过（`stage-runtimes.py:1-10, 121-134, 496-567`）。
- **四套打包产物布局**：

| 打包脚本 | 产物格式 | 安装布局与运行时位置 | 关键约束 |
| :--- | :--- | :--- | :--- |
| `packaging/build-portable.ps1`（123 行） | `Dunting-Portable-<ver>-win64.zip` | 扁平目录：`dunting.exe`、`dunting-updater.exe`、`THIRD_PARTY_NOTICES.md`、`runtime/{ffmpeg-lgpl,pdfium}`、`.portable`、`data/` | 调用 `Compress-Archive` + `.sha256`（第 85-118 行） |
| `packaging/build-installer.ps1`（252 行）+ `dunting.wxs`（137 行） | `Dunting-Setup-<ver>-win64.msi` | WiX v5 `perMachine` 安装到 `Program Files\Dunting\`，条件纳入 `runtime/`（`dunting.wxs:54-56, 131-133`）；禁止写入 `.portable` 与 `data/` | MSI 四段版本归一化 + OLE 魔数与 COM `Property` 校验（`build-installer.ps1:36-50, 108-158`） |
| `packaging/build-linux-portable.sh`（135 行） | `Dunting-Portable-<ver>-linux-x86_64.tar.gz` | 顶层目录 `Dunting-Portable-<ver>-linux-x86_64/` 含双二进制、`runtime/`（`cp -a` 保 symlink）、`.desktop`、图标、`install-desktop-entry.sh`、`.portable`、`data/` | ADR-0041 硬门禁：存在 `postgres/` 目录立即失败（第 120-124 行） |
| `packaging/build-linux-deb.sh`（165 行） | `Dunting-<ver>-linux-amd64.deb` | FHS 布局：真实二进制与 `runtime/` 在 `/usr/lib/dunting/`，`/usr/bin/dunting*` 软链指向之；预发布 `-` 转 `~`（第 5-13, 55-57, 94-106 行） | `dpkg-deb --root-owner-group`；依赖 `libc6, libvulkan1, libasound2, libssl3` |

### 4.4 `.pengj-templates/ci-worker.toml` 发版配置与真实体积构成约束

- **发版配置**（`.pengj-templates/ci-worker.toml:186-247`）：
  - `[release]` 启用 `tag_prefix = "v"`、`name_template = "Dunting v{version}"`、`stamp_cargo_version = true`、`public_release_repo = "DuntingProject/dunting-releases"`。
  - 定义 `windows-x64`（`windows-latest`，装 WiX 5.0.2 + `WixToolset.UI.wixext`）与 `linux-x64`（`ubuntu-24.04`）两个发布目标；统一启用 `CARGO_PROFILE_RELEASE_LTO=thin`、`CODEGEN_UNITS=16`、`INCREMENTAL=false`、`STRIP=true`（对齐 ADR-0065）。
  - 构建步骤均执行 `cargo build --release --bin dunting --bin dunting-updater` → `stage-runtimes.py --profile release` → 二进制无头冒烟验证（`verify-*-binary.py --headless-smoke`）→ 便携包 + 安装包构建。
- **实测发布体积构成（`DuntingProject/dunting-releases` 真实最新 Release `v0.3.2`，2026-12-07）**：
  - `Dunting-Portable-0.3.2-linux-x86_64.tar.gz`：**91,809,727 bytes（87.56 MiB）**
  - `Dunting-Portable-0.3.2-win64.zip`：**89,248,825 bytes（85.11 MiB）**
  - `Dunting-0.3.2-linux-amd64.deb`：**72,789,108 bytes（69.42 MiB）**
  - `Dunting-Setup-0.3.2-win64.msi`：**71,516,160 bytes（68.20 MiB）**
  - `SHA256SUMS.txt`：400 bytes
- **核心体积与更新痛点**：
  1. **重运行时静态稳定但每次全量重下**：`runtime/ffmpeg-lgpl`（FFmpeg 8.1.4 共享库）与 `runtime/pdfium`（Chromium 8193）在相邻小版本间几乎不变，却与 `dunting` 主程序一起打包进 85–88 MiB 便携包；在线更新目前每次都必须下载整份便携包、全量解压并生成全量 `manifest.json` 覆盖替换全部文件。
  2. **安装模式与更新器权限/布局耦合**：Windows MSI 安装在 `Program Files\Dunting`（`Scope="perMachine"`）、Linux DEB 安装在 `/usr/lib/dunting/`，普通用户态 `dunting-updater` 原位替换受目录写权限限制，目前在线更新主要适配用户可写目录的便携版。

---

## 5. 四仓职责边界与可复用沉淀基线（摘要）

| 维度 | `pengj-templates` | `pengj-updater` | `ci-worker` | `dunting`（及业务仓） |
| :--- | :--- | :--- | :--- | :--- |
| **当前定位** | 模板层、受管块同步、`doctor` 离线校验、双语门禁 | 零重依赖核心更新原语（SemVer / SHA-256 / 4 种布局 / 原子替换回滚） | 私有仓公开代理 CI / Ad-hoc / Cloud Release Runner | 业务打包、运行时预置、桌面端 GUI 异步更新与独立更新器 |
| **当前可复用基础** | 声明式 `layer.toml` + `skills` 联动；`update_ignore` 受管说明块刷新；`doctor` 内置校验 + `doctor.d/` | 纯 `std` 无依赖契约、`SHA256SUMS.txt` 校验、`ExternalUpdaterHandoff`、事务性回滚 | 声明式 `[release]` 矩阵、统一 `SHA256SUMS.txt`、`public_release_repo` 公开镜像免鉴权发包 | 已验证的多文件 `--manifest` 原子替换协议、`stage-runtimes.py` 不可变组件清单、镜像加速 + Range 并发下载实践 |
| **已暴露的边界缺口 / 漂移** | `ci_worker.rs` 与模板说明块滞后于 `ci-worker`（缺 `public_release_repo` 等字段）；尚无专门的打包/更新模板层 | 缺文件/组件级清单协议与生成 API、缺增量差分/拆包更新、缺流式/Range 传输、缺签名与进度回调 | 无历史 Release 查询与旧资产读取、无增量清单/差分产物生成、`build-*` 无读取历史 Release 凭证、`extra_cache` 仅支持首条 | 85–88 MiB 便携包每次全量更新（未将不变的 `runtime/` 与主程序解耦）、`--manifest` 缺少删除文件语义、自建 3,600+ 行更新代码尚未反哺公共库 |
