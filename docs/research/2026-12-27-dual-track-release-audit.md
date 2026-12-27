# 调研报告：开源仓与私有仓自动发版、打包与增量更新闭环差距横扫

- **对应工单**：[调研：开源仓与私有仓自动发版、打包与增量更新闭环差距横扫](https://github.com/pengjiaxusz/pengj-templates/issues/475)
- **调研日期**：2026-12-27
- **实证样本**：`DuntingProject/dunting`（`.pengj-templates/ci-worker.toml`、`.pengj-templates/delta-release.toml`）、`ChahuProject/chahu-render-debugger`（`.pengj-templates/ci-worker.toml`）、`pengjiaxusz/ci-worker`（`.github/workflows/`）、`pengjiaxusz/pengj-env`、`pengjiaxusz/bque`、`unbound-ui/unbound-installer`、`unbound-ui/unbound-updater`、`unbound-ui/unbound-daw`，对照 `pengjiaxusz/pengj-templates`（`templates/auto-release/`、`templates/delta-release/`、`templates/just/.pengj-templates/just/release.just`、`.github/workflows/release-manual-reusable.yml`）。

## 1. 关键发现与架构撕裂点

1. **阻断性缺陷：`delta-release` 层硬依赖 `ci-worker`**
   - 一手证据：`templates/delta-release/layer.toml` 第 3 行写死 `depends = ["common", "just", "ci-worker"]`。
   - 后果：任何开源仓库（如 `unbound-daw`、`pengj-env`、`unbound-installer`）只要想启用增量更新发布，就会被强行拉入私有仓专用的 `ci-worker` 层与 `.pengj-templates/ci-worker.toml`。
   - 事实矛盾：`pengj-templates/.github/workflows/release-manual-reusable.yml` **已经原生实现了 `delta_enabled`（基于 `pengj-updater` K=3 滑动窗口协议与 `verify-manifest` 校验）**，公开仓完全不需要 `ci-worker` 即可跑增量发布。
2. **开源仓缺失模板化的 `.github/workflows/release.yml` 入口**
   - 一手证据：全仓库 16 个模板层中，**没有任何一层产出 `.github/workflows/release.yml`**。`auto-release` 层只产出 `scheduled-auto-release.yml` 与 `auto-release.toml`，并假设本仓已存在 `release.yml`。
   - 实证现状：`pengj-env`、`bque`、`unbound-installer` 各自手工维护一份结构漂移的 `release.yml`（例如 `bque/release.yml` 缺少 `target_ref`/`draft`/`dry_run`）；而 2026-12-26 新建的 `unbound-daw` 与 `unbound-updater` 压根没有 `release.yml` 与 `auto-release`。
3. **私有仓（`dunting`）已成熟但开源可复用发版流水线缺失的 4 项关键能力**
   - **PDB / 调试符号独立归档**：`dunting` 通过 `[profile.dist]`（`debug = "line-tables-only", strip = false`）产出独立 `.pdb` 并由发版流水线独立归档，严禁打入用户便携包/安装包；开源 `release-manual-reusable.yml` 尚未提供标准化的符号剥离与独立归档通道。
   - **策展更新日志与脱敏门禁（`[release.notes]`）**：`dunting` 在 `ci-worker.toml` 配置了 `curated_dir = "docs/release-notes"`、`strip_authors`/`strip_private_urls`/`strip_full_changelog`/`strip_issue_refs` 与 `forbidden_patterns` 门禁；开源轨目前仅靠 GitHub 自动生成 Release Notes。
   - **构建后冒烟验证与并行打包（`parallel_commands`）**：`dunting` 在发版矩阵内执行 `--headless-smoke` 二进制冒烟校验，随后并行产出便携包与 `unbound-installer` 安装包；开源 `release-manual-reusable.yml` 仅有单条 `package_cmd` 与 `extra_asset_globs`。
   - **双轨配置分裂**：私有仓发版元数据统一在 `.pengj-templates/ci-worker.toml` 的 `[release]` 段，开源仓则分裂在 `.pengj-templates/auto-release.toml` + 手写 `.github/workflows/release.yml` 的 `with:` 入参中。
4. **纯库仓分发缺口**
   - `unbound-ui`、`unbound-3d`、`unbound-engine` 等开源库仓不需要桌面安装包或 `delta-release`，但需要统一的 SemVer Tag / Release Notes（及可选 `crates.io` 发布）轻量轨道。

## 2. 开源轨 vs 私有轨抽象边界

| 能力模块 | 开源原生 Actions 轨 | 私有 `ci-worker` 代理轨 | 统一抽象机会 |
| :--- | :--- | :--- | :--- |
| 本地发版入口 | `just release / release-draft / release-dry` | 同左（自动探测 `<org>/ci-worker`） | **已统一**（`release.just`） |
| 定时自动发版哨兵 | `scheduled-auto-release.yml` (`templates` 模式) | 同左 (`ci-worker` 模式) | **已统一**（`auto-release.toml`） |
| 增量更新（`delta-release`） | `release-manual-reusable.yml` (`delta_enabled=true`) | `ci-worker/release-run.yml` (`[release.delta]`) | **只需解除 `delta-release` 对 `ci-worker` 的硬依赖** |
| 发版声明与产物契约 | 当前散落在手写 `release.yml` | 集中在 `ci-worker.toml` `[release]` | **新增独立 `release` 模板层，收敛声明式配置并按原型生成薄调用壳 `release.yml`** |
| 独立公开镜像仓 & 私有脱敏 | 不需要（直接发本仓） | 必须（`public_release_repo` + `[release.notes]` 硬脱敏） | 保留为私有轨专属能力 |
