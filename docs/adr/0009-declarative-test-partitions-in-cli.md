# ADR 0009: 将声明式测试分区与按需调度收编进 CLI 二进制

- 状态：已采纳
- 日期：2026-12-02

## 背景

随着下游 Rust 工作区体量扩大（数十个 crate、数十万行代码与数千个测试），传统的“单 job 全量 `cargo nextest run --workspace --all-features`”在 GitHub Actions 与本机开发中同时暴露出四类结构性瓶颈：

1. **峰值内存与编译耗时失控**：`[profile.test] opt-level = 1` 下并行编译多个巨型测试二进制会击穿 16 GB CI runner 内存上限（`exit code 143`），导致全量测试长期无法跑完。
2. **改动范围与测试范围脱节**：改动顶层应用 crate 却重跑底层纯 CPU 与 GPU 全部测试；且本机开发与 CI 若各写一套过滤脚本，极易出现逻辑漂移。
3. **系统依赖一刀切**：只有少数分区依赖图形/系统库（如 Mesa Lavapipe），但单 job 模式下所有测试都必须承担对应的 `apt` 安装与网络抖动。
4. **缓存配额失衡**：PR 分支各自写回 `rust-cache` 会迅速吃满 10 GiB 仓库配额，而 `rust-cache` 默认不缓存工作区 crate 编译产物。

## 决策

1. **新增独立 `rust-ci` 模板层**（依赖 `common`、`just`、`ci`）：存量 Rust 项目可通过 `add-layer --layers rust-ci` 按需接入，不污染非 Rust 仓库，也不强行覆盖存量已自定义 `ci.yml` 的项目。
2. **单一事实源 `.pengj-templates/test-partitions.toml`**：遵循本仓产物布局约定，文件归属 `.pengj-templates/` 并列入 `update_ignore`（顶部保留 `PENGJ_TEMPLATE_START/END` 受管说明块）。每个 `[[partition]]` 支持通用的 `packages`、`features`、`prebuild_packages`、`probe`、`apt_packages`、`env`；未声明任何分区时自动退化为包含全部非排除工作区包的单个 `default` 分区（零配置兼容小仓库）。
3. **规划与执行引擎收编进 `pengj-templates-cli`**：在 `crates/core/src/test_partitions.rs` 实现纯 Rust 的 `Cargo.toml` 依赖拓扑解析、传递反向依赖展开、纯二进制包 `--doc` 自动过滤与执行器，通过 `pengj-templates-cli test-part <list|plan|run|affected>` 暴露给本机 `just` 配方（`.pengj-templates/just/rust-ci.just`）与 CI 工作流（`.github/workflows/ci.yml`）。
4. **双层缓存与固定名称聚合门禁**：CI 模板统一采用 `Swatinem/rust-cache@v2`（仅 `main` 写回三方依赖，防止 429 限流与 PR 污染配额）+ `mozilla-actions/sccache-action`（缓存工作区编译单元）双层策略，配套每周清理过期 PR 缓存的 `cache-cleanup.yml`，并以固定名称 `linux-test` 聚合 job 屏蔽动态 matrix 带来的状态检查名称波动。

## 权衡与备选方案

- **在模板里分发 Python 脚本（`.pengj-templates/scripts/test-partitions.py`）**：改动更轻且无需发版 CLI，但会在本机 Windows 引入 Python 3.11+ 运行时依赖，与 ADR-0005（`doctor`）和 ADR-0008（`target-prune`）确立的“单一零依赖二进制”方向相悖，故否决。
- **直接并入现有 `ci` 层**：省去一个层名，但会导致所有已启用 `ci` 层的存量项目在下次 `update` 时被动接入或冲突覆盖 `.github/workflows/ci.yml`，故拆为独立 `rust-ci` 层。
- **纯 `sccache` 取代 `rust-cache`**：单层配置更简单，但 150+ 第三方依赖并发访问 GHA Cache 易触发 429 假未命中，因此保留 `rust-cache` 兜底三方依赖、`sccache` 专注工作区增量。

## 影响

- 下游 Rust 仓库只需维护一份声明式 `.pengj-templates/test-partitions.toml`，即可在本机（`just test-part` / `just test-affected`）与 CI 获得完全一致的分区并发与按需测试能力。
- `templates/rust-workspace/Cargo.toml` 同步补充 `[profile.test]`（工作区 `opt-level = 0`、三方依赖 `opt-level = 3, debug = 0`）推荐基线。
- `GLOSSARY.md`、`README.md`、`README.zh-CN.md` 与 `templates/README.md` 同步更新。
