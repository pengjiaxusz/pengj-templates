# ADR 0011: 免编译受限环境判定、验证路由收编与配置驱动 CI 代理仓

- 状态：已采纳
- 日期：2026-12-03

## 背景

随着 AI 编码代理在 2 GiB–4 GiB 内存的轻量云端沙盒中高频协作，此前分散在个人全局技能（`github-repo-agent`）与定制 Fork 代理仓（`ci-worker-01`）中的做法暴露出三类架构问题：

1. **归属错位与规则冲突**：仓库模板的 `AGENTS.md` 与 `git-workflow` 写死本地跑 `just check` / `just test`，而低内存云端沙盒运行 `cargo check` / `clippy` / `test` 极易 OOM 或爆盘；验证路由与禁编规则写在某个人的全局技能里，导致换一个编码代理进仓就失效。
2. **Fork 定制化失控**：私有仓库借助公开代理仓跑免费 GitHub Actions CI 时，旧版 `ci-worker-01` 将单个项目的作业名（`non-ui-crates` / `shell-and-backend` / `windows-check`）、PostgreSQL 缓存与 Lavapipe 依赖硬编码在 workflow 中，导致每个下游组织的 Fork 都被迫魔改 workflow，无法一键与上游同步。
3. **跨仓事实源分裂**：私有库维护 `.github/workflows/core.yml` 仅供代理仓文本解析，既容易与实际 runner OS 漂移，也无法直接复用 `rust-ci` 层已确立的 `.pengj-templates/test-partitions.toml`。

## 决策

1. **在 `pengj-templates-cli` 补齐内存探测与免编译环境判定**：
   - 在 `SetupEnv` 接缝新增跨平台内存探测（`MemoryInfo`），于 `setup` 与 `doctor` 中自动识别**免编译环境**（非 CI 运行器且总物理内存 `<= 4 GiB` 或可用内存 `< 3 GiB`），给出结构化判定与非阻断告警；不强行拦截人类开发者在终端手动执行的命令。
   - 免编译环境下严格禁止触发 `rustc` 编译的命令（`cargo check/clippy/test/build/nextest`），但保留秒级非编译门禁（`cargo fmt --check`、`gate-check`）在本地执行。
2. **将验证路由收编进 `agent` 层**：
   - 新增 `verify-routing` 技能并联动 `AGENTS.md`、`git-workflow` 托管块：按「仓库可见性 × 硬件能力」统一路由——公开仓库直接走自身 GitHub Actions CI；私有仓库按 `<org>/ci-worker-<repo>` → `<org>/ci-worker` 自动发现同组织公开 **CI 代理仓**；仅当需要 GPU/Vulkan/真机视觉、Benchmark 或用户显式指定时，升级至可选本机 Dagu 远程算力节点。
   - 个人全局技能 `github-repo-agent` 瘦身为纯「云端进场壳」（仅留凭证落盘、工作区定位、Dagu 协议与无模板兜底），进仓后一律服从仓库内 `AGENTS.md` 与 `verify-routing`。
3. **新增独立可选层 `ci-worker` 与配置驱动零差异 Fork 架构**：
   - `ci-worker` 层（`depends = ["common", "ci"]`）向私有仓库下发 `.pengj-templates/ci-worker.toml`（**代理作业清单**，列入 `update_ignore` + 顶部受管说明块），支持通用作业字段（`runs_on`、`suite`、`apt_packages`、`env`、`setup_commands`、`extra_cache`、`commands`）及直接复用 `test-partitions.toml`；并在 `doctor` 中执行纯离线静态校验。
   - 上游 `pengjiaxusz/ci-worker` 通过动态 `strategy.matrix` 读取目标私有仓库的 `.pengj-templates/ci-worker.toml` 执行验证并回写 Commit Status；所有同组织下游 Fork（如 `DuntingProject/ci-worker`、`ChahuProject/ci-worker`）保持与上游 **100% 零代码差异**，仅通过 GitHub Actions Secrets（`TARGET_REPO`、`TARGET_TOKEN`）绑定目标仓库。

## 权衡与备选方案

- **在 `just` 配方中硬阻断低内存机器执行 `cargo`**：会误伤偶尔想在低配终端手动单包调试的人类开发者，且在 `just` 层写跨平台内存脚本违背 ADR-0005「逻辑收编进 CLI 二进制」的原则，故改为 CLI 确定性判定 + `AGENTS.md`/`verify-routing` 规范约束。
- **继续解析 `core.yml` 并用 Fork 的 Actions Variables 覆盖 OS/依赖**：配置散落在网页端无法随代码版本控制，且正则解析 YAML 脆弱，故改为目标仓库内声明 `.pengj-templates/ci-worker.toml`。
- **把 `ci-worker.toml` 直接放进 `ci` 层**：会污染所有公开仓库，故拆为独立可选层 `ci-worker`（与 `rust-ci` 一致）。

## 影响

- 任何进入纳管仓库的 AI 代理在 2–4 GiB 云端沙盒中都会自动跳过本地重型编译，转而通过原生 CI 或同组织 `ci-worker` 闭环验证。
- 上游 `pengjiaxusz/ci-worker` 引擎演进时，所有下游组织 Fork 均可直接 `Sync fork` 零冲突升级；私有仓库只需维护一份 `.pengj-templates/ci-worker.toml` 即可定制任意跨平台作业与缓存。
