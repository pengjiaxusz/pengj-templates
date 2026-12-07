# CI 测试分区粒度、反向依赖图剪枝与编译/链接极速参数调研

- **关联工单**：`pengjiaxusz/pengj-templates#269`
- **调研日期**：2026-12-07
- **源码基线**：`pengjiaxusz/pengj-templates@2da1d10`、`pengjiaxusz/ci-worker@c7450ec`
- **适用范围**：私有重型桌面工作区、重型 UI 工作区、公开 UI 框架仓及中小 Rust 工作区

---

## 核心结论（TL;DR）

1. **统一反向依赖图按需测试**：`pengj-templates` 的 [`test_partitions.rs`](https://github.com/pengjiaxusz/pengj-templates/blob/2da1d10/crates/core/src/test_partitions.rs) 已具备**零编译、纯 TOML 静态解析**的传递反向依赖展开能力；但 [`ci-worker/scripts/resolve_worker.py`](https://github.com/pengjiaxusz/ci-worker/blob/c7450ec/scripts/resolve_worker.py) 目前虽支持 `use_test_partitions = true`，却仅静态展开分区列表并依赖手写 `job.paths` 做整组跳过。最轻量的统一路径是在 `resolve` 阶段通过 GitHub Git Trees / GraphQL API 批量拉取工作区 `Cargo.toml`（无需 `cargo metadata` 或完整克隆），复刻同构反向依赖图算法（或为 `test-part plan` 增加 `--changed-files-file` 由 CLI 统一计算），并与 `full_run_paths` 取并集兜底。
2. **长尾测试分区拆分与指纹隔离**：针对 5–12 分钟的长尾分区，应先**拆开 `clippy` 与 `nextest`**、并将串行多 feature-set 拆分为并行分区（避免同一 `target/` 下因 feature unification 或 `RUSTFLAGS` 漂移导致依赖重复编译与缓存裂变）。对于纯测试执行耗时 > 2–3 分钟的重型分区，可结合 `cargo nextest archive`（一次构建、多机复用）+ **`--partition slice:m/n`**（注意：`cargo-nextest` 官方已明确废弃 `count:m/n`，推荐跨二进制更均衡的 `slice:m/n` 或确定性的 `hash:m/n`）。
3. **编译/链接极速参数与 PR/主干分层**：Rust 1.90+ 在 Linux `x86_64-unknown-linux-gnu` 已默认内置 `rust-lld`；重型工作区在多核 Linux runner 上引入 `mold` 可进一步压缩链接耗时（官方基准中位数快于 `lld` 4.9×），Windows 侧继续复用 sysroot 内置 `rust-lld`/`lld-link`。CI 已通过 `CARGO_PROFILE_TEST_DEBUG=0` 关闭调试段（此时 `split-debuginfo` 无额外收益），但需重点关注 **`CARGO_INCREMENTAL=0` 会使 `codegen-units` 从 256 自动降回 16**，大 crate 工作区可实测调优 `32`/`64`。同时将 `--all-features`、双 feature-set 矩阵与 `doctest` 剥离至合并队列（`merge_group`）或主干完整层，配合 `full_run_paths` 升级与只读 PR 缓存守住质量底线。

---

## 一、`ci-worker` 原生复用 `test-partitions.toml` 反向依赖图剪枝

### 1.1 现状对比与核心缺口

| 维度 | `pengj-templates`（`rust-ci-reusable.yml` + `test-part` CLI） | `pengjiaxusz/ci-worker`（`resolve_worker.py` + `ci-run.yml`） |
| :--- | :--- | :--- |
| **配置来源** | `.pengj-templates/test-partitions.toml`（[源码](https://github.com/pengjiaxusz/pengj-templates/blob/2da1d10/crates/core/src/test_partitions.rs)） | `.pengj-templates/ci-worker.toml` + 可选 `use_test_partitions = true`（[源码](https://github.com/pengjiaxusz/ci-worker/blob/c7450ec/scripts/resolve_worker.py)） |
| **依赖图构建** | 纯静态解析根与成员 `Cargo.toml`（含 `dependencies` / `dev-dependencies` / `build-dependencies` / `target.<cfg>` 及重命名 `package`），零编译 | **缺失**：仅读取 `test-partitions.toml` 的 `[[partition]]` 名称与 `apt_packages` 展开矩阵（L342–355） |
| **PR 剪枝粒度** | **分区级**：基于 `git diff` + 传递反向依赖展开，仅调度受影响分区（[rust-ci-reusable.yml L145–146](https://github.com/pengjiaxusz/pengj-templates/blob/2da1d10/.github/workflows/rust-ci-reusable.yml)） | **作业级手写 `paths`**：仅支持 `should_skip_job_for_paths()` 整 job 跳过或全跑（L166–173、L364–367），易漏配跨 crate 依赖或误触全量 |
| **新增 crate 兜底** | 未登记 crate 自动归入 `fallback_partition` 并告警（L367–387） | **缺失**：未扫描工作区 `Cargo.toml`，无法发现未登记的新 crate |
| **跳过态状态回写** | 固定聚合 job `linux-test` 屏蔽动态 matrix 波动（L372–394） | 跳过作业显式回写 `success`（`Skipped (no matching path changes)`，L479–480） |

### 1.2 在 `resolve` 阶段无需完整编译计算受影响分区的两条技术路径

`ci-worker` 的 `resolve` job（[ci-run.yml L62–105](https://github.com/pengjiaxusz/ci-worker/blob/c7450ec/.github/workflows/ci-run.yml)）目前**不克隆目标私有仓库**，而是通过 GitHub REST API 读取 `.pengj-templates/ci-worker.toml` 与 `/compare/{base_sha}...{head_sha}` 的 `changed_files` 列表（≥300 文件或 compare 失败时返回 `None` 安全退回全量，见 [resolve_worker.py L91–105](https://github.com/pengjiaxusz/ci-worker/blob/c7450ec/scripts/resolve_worker.py)）。要在此阶段接入反向依赖图，有两条无编译路径：

| 方案 | 实现机制 | `resolve` 耗时增量 | 一致性与维护成本 | 推荐度 |
| :--- | :--- | :--- | :--- | :--- |
| **方案 A：纯 API 批量拉取 `Cargo.toml` + Python 同构剪枝** | 1 次 `GET /repos/{repo}/git/trees/{sha}?recursive=1` 发现全部 `Cargo.toml`；用 GitHub GraphQL `object(expression: "sha:path")` 批量单请求读取各成员 `Cargo.toml`；Python 标准库 `tomllib` 复刻 `discover_workspace` + `compute_plan_from_files` | **+1–2 秒**（零 clone、零安装 CLI） | 需与 `test_partitions.rs` 用共享黄金测试夹具保持算法一致 | **短期首选**（契合 `ci-worker` 轻量零 clone 架构） |
| **方案 B：Blobless 稀疏检出 + CLI 直接计算** | 为 `pengj-templates-cli test-part plan` 增加 `--changed-files-file <json>`；`resolve` 做 `--filter=blob:none --sparse` 仅检出 `**/Cargo.toml` 与 `.pengj-templates/`，直接调用 CLI 输出分区计划 | **+5–12 秒**（下载 CLI + 浅克隆） | **100% 单一事实源**，零算法漂移 | **中长期终态**（待 CLI 支持 `--changed-files-file` 后切换） |

> **关键设计细节**：无论采用方案 A 还是方案 B，都不应调用 `cargo metadata`——在免编译或轻量 `resolve` runner 中，`cargo metadata` 可能需要解析 crates.io 索引或拉取 git 依赖，而 `test_partitions.rs` 的静态 TOML 解析（仅依赖工作区内部 `Cargo.toml`）已经过 [ADR-0009](https://github.com/pengjiaxusz/pengj-templates/blob/2da1d10/docs/adr/0009-declarative-test-partitions-in-cli.md) 验证，且能正确处理 `workspace.dependencies`（成员 `Cargo.toml` 中保留 `dep = { workspace = true }` 键名即可被 `workspace_names` 命中）。

### 1.3 与 `full_run_paths`、手写 `job.paths` 及 Commit Status 的交互规则

1. **`full_run_paths` 取并集**：`ci-worker.toml`（默认 6 项，见 [resolve_worker.py L45–52](https://github.com/pengjiaxusz/ci-worker/blob/c7450ec/scripts/resolve_worker.py)）与 `test-partitions.toml`（默认 6 项，见 [test_partitions.rs L76–85](https://github.com/pengjiaxusz/pengj-templates/blob/2da1d10/crates/core/src/test_partitions.rs)）各自维护一份 `full_run_paths`。当 `use_test_partitions = true` 时，两者必须**取并集**；任一命中即置 `force_full = true`，跳过剪枝并执行全部分区。
2. **`use_test_partitions = true` 与 `job.paths` / 非 Rust 资产的交互**：
   - 启用反向依赖图剪枝后，应**废弃**在 `[[job]]` 上手写 Rust 源码目录的 `paths` 列表（避免漏配跨层依赖）。
   - 对于 `build.rs`、`include_str!`、SQL 迁移或着色器等位于 crate 目录之外的共享资源，应在 `[[partition]]` 上扩展可选 `extra_paths = ["migrations/", "shaders/"]`（或将其加入 `full_run_paths`）：只要 `changed_files` 命中 `extra_paths`，直接将该分区加入受影响集合。
3. **被剪枝分区的 Commit Status 与 Branch Ruleset 兼容**：
   - 根据 GitHub 官方文档（[Troubleshooting required status checks](https://docs.github.com/en/pull-requests/how-tos/merge-and-close-pull-requests/troubleshooting-required-status-checks)），若 Required Status Checks 绑定了具体上下文名但该检查从未上报状态，PR 将永久卡在 `Expected`。
   - 因此 `ci-worker` 对被依赖图剪枝的分区，必须沿用现有机制将其 `ci/<job_id>-<partition>` 显式回写为 `state="success"`（描述注明 `Skipped (no affected crates via dependency graph)`）；同时建议新增一个固定聚合上下文（如 `ci/<job_id>` 或 `ci/summary`）供 Ruleset 绑定，避免增删分区时反复修改仓库保护规则。
4. **未登记新 crate 的防漏测闭环**：`resolve_worker.py` 在加载工作区 `Cargo.toml` 后，必须复现 `resolve_partitions()` 的 `fallback_partition` 逻辑——若 PR 新增了一个未写入 `test-partitions.toml` 的 crate，自动将其归入 `fallback_partition`（缺省为首个分区），确保新 crate 立刻受测且在日志中输出告警。

---

## 二、不均衡长尾测试分区的拆分与并发模式

在重型桌面/UI 工作区中，单个测试分区耗时 5–12 分钟通常由三类叠加瓶颈导致：**同 job 串行执行 `clippy` + `nextest` + smoke**、**同 job 切换多组 feature-set 触发 Cargo 指纹失效**、以及**单个重型分区用例过多或单测偏慢**。

### 2.1 解耦 `clippy` 与 `nextest`，根除 `target/` 指纹漂移

- **为何不能同 job 串行跑 `clippy` + `nextest`**（对比当前 `ci-worker.toml` 默认模板 [L162–165](https://github.com/pengjiaxusz/pengj-templates/blob/2da1d10/templates/ci-worker/.pengj-templates/ci-worker.toml) 与 [rust-ci-reusable.yml L266–369](https://github.com/pengjiaxusz/pengj-templates/blob/2da1d10/.github/workflows/rust-ci-reusable.yml)）：
  1. **编译产物不可复用且双倍耗时**：`cargo clippy` 调用 `clippy-driver` 仅生成 `.rmeta` 元数据与 lint 诊断，而 `cargo nextest run` 调用 `rustc` 编译完整 `.rlib` 与测试二进制；两者串行既拉长关键路径，又在 `sccache` 中命中不同的编译器包装键。
  2. **Feature Unification 导致依赖重编与缓存膨胀**：Cargo 根据参与构建的 crate 与特性集合进行特性统一（[The Cargo Book — Features](https://doc.rust-lang.org/cargo/reference/features.html)）。当同一 job 先跑 `cargo clippy --all-features` 再跑默认特性的 `cargo nextest run` 时，底层公共依赖（如 `serde`、`tokio`、`wgpu`）会因启用特性集合不同而生成多套 `-C metadata` 指纹，在 `target/debug/deps/` 中编译两份并撑爆 `Swatinem/rust-cache`。
  3. **环境变量差异拆裂共享缓存**：`Swatinem/rust-cache` 默认将所有匹配 `CARGO CC CFLAGS CXX CMAKE RUST` 前缀的环境变量纳入缓存键哈希（[Swatinem/rust-cache README](https://github.com/Swatinem/rust-cache/blob/master/README.md)）。若多个 job 共用 `cache_shared_key` 却在部分 job 中设置了额外的 `RUSTFLAGS` 或 `CARGO_PROFILE_*`，缓存将直接失效并分裂为孤立条目。
- **标准改造模式**：
  - 将 `clippy` 与 `nextest` 拆分为**并行 job**，分别绑定独立 `cache_shared_key`（如 `<slug>-linux-clippy` 与 `<slug>-linux-test`）；
  - 若同一工作区存在双 feature-set（如默认特性 vs 扩展特性），**严禁在同一 job 内串行切换 `--features`**，应拆为两个独立 `[[partition]]` 或 `[[job]]` 并行执行，各自保持恒定的特性集合与环境变量；
  - 对于依赖独立外部服务或重型 UI 环境初始化的 smoke 测试，从常规单元测试分区剥离为独立 `smoke` 分区，避免拖累所有单元测试的反馈时长。

### 2.2 `cargo-nextest` 分片（Sharding）与 Archive 一次构建多机复用

针对拆分 crate 后依然耗时的单个巨型分区（例如包含数百个集成测试或软件渲染用例），`cargo-nextest` 原生提供分片与构建归档复用能力：

1. **分片模式选型（官方文档重要纠偏）**：
   根据 `cargo-nextest` 官方文档（[Partitioning and sharding runs](https://nexte.st/docs/ci-features/partitioning/)），**`--partition count:m/n` 已被官方标记为废弃（deprecated）**：
   - `count:m/n` 仅在每个测试二进制**内部**轮询计数，当分区内存在多个规模悬殊的集成测试二进制时，各 shard 负载不均，且增删测试会引起漂移；
   - **`--partition slice:m/n`（官方推荐默认）**：跨所有测试二进制全局收集测试用例后统一 round-robin 切片，确保每个 shard 的用例数最均衡，最适合拆分长尾分区；
   - **`--partition hash:m/n`**：基于 `binary_id + test_name` 的确定性 xxhash64 哈希分桶，增删测试不会导致其他用例跨桶，适合超大规模测试集。
2. **Archive 构建/执行分离（避免 N 个 shard 重复编译）**：
   - 若直接让 N 个 runner 各自运行 `cargo nextest run --partition slice:i/N`，**每个 runner 都会完整编译一遍测试二进制**，当编译占比高时总机器时长膨胀 N 倍且壁钟提速有限。
   - 官方标准做法是利用 [Archiving and reusing builds](https://nexte.st/docs/ci-features/archiving/)：
     1. **Build Job（1 台）**：`cargo nextest archive -p ... --archive-file part-tests.tar.zst`（生成 Zstandard 压缩归档；若测试依赖外部 fixture 或 `cdylib`，可在 `.config/nextest.toml` 通过 `[[profile.ci.archive.include]]` 一并打包），上传为 GitHub Actions Artifact；
     2. **Test Shards（N 台并行）**：下载归档并执行 `cargo nextest run --archive-file part-tests.tar.zst --partition slice:${{ matrix.shard }}/N --profile ci`（无需重新编译，也不必下载完整 `rust-cache`）。
3. **收益拐点与适用边界**：

| 长尾瓶颈类型 | 典型耗时分布（编译 vs 执行） | 推荐拆分策略 | 原因 |
| :--- | :--- | :--- | :--- |
| **执行密集型长尾**（软件渲染/GPU/DB 集成测试） | 编译 1–2 min + 执行 5–10 min | **`archive` + `slice:i/N`（N=2–4）** | `tar.zst` 上传/下载仅约 15–30s，执行耗时线性缩短至 1/N，且避免重复编译 |
| **编译密集型长尾**（单分区含过多 crate 或巨型宏 crate） | 编译 5–8 min + 执行 10–30 s | **按 crate 边界细拆 `[[partition]]` + 优化编译/链接参数** | `archive + slice` 无法加速单次编译；细拆分区可将不相关 crate 的编译从 PR 关键路径剪掉 |
| **混合型长尾**（同 job 跑 clippy + 双 feature + smoke） | 串行叠加 6–12 min | **横向解耦为并行 job / 分区** | 消除串行等待与 `target/` 指纹互相踩踏，零额外 I/O 成本 |

> **对 `pengj-templates` / `ci-worker` 的演进接口**：可在 `.pengj-templates/test-partitions.toml` 的 `[[partition]]` 中新增可选字段 `shards = 1`（>1 时展开 `1/N..N/N` 并透传 `--partition slice:i/N`）与 `archive = false`（为 `true` 时拆为 build-archive + shard-run 两阶段），并在 `test-part` CLI 中补齐 `test-part archive` 子命令。

---

## 三、编译与链接极速参数实证空间

### 3.1 参数矩阵与平台基线

| 优化维度 | 推荐配置 | 一手文档依据与实测收益空间 | 风险与注意事项 |
| :--- | :--- | :--- | :--- |
| **Linux 链接器：`rust-lld`（内置）** | Rust 1.90+ 默认启用，无需额外配置（若需回退用 `-C linker-features=-lld`） | Rust 官方博客（[Rust 1.90.0 默认 LLD](https://blog.rust-lang.org/2025/09/01/rust-lld-on-1.90.0-stable/)）：相比 GNU `ld`，`ripgrep` 增量重建链接快 **7×**、总耗时降 **40%**，冷调试构建链接降 **20%** | 零安装耗时；现有模板在 Rust 1.90+ 上 `apt-get install lld` 已逐步冗余（仅在低于 1.90 或显式指定 `-fuse-ld=lld` 时需要） |
| **Linux 链接器：`mold`** | `apt-get install -y mold` + `RUSTFLAGS="-C link-arg=-fuse-ld=mold"`（仅重型工作区按需启用） | `mold` 官方 2026-08 基准（[rui314/mold](https://github.com/rui314/mold)）：多核环境下链接大型程序比 LLVM `lld` 中位数快 **4.9×** | `ubuntu-24.04` 安装约 3–5s；并行链接峰值内存较高，需配合 `debug=0` 避免 16 GiB runner OOM；仅在测试二进制数量多、链接占比 >15% 的重型工作区收益显著 |
| **Windows 链接器：`rust-lld` / `lld-link`** | `.cargo/config.toml` 配置 `[target.x86_64-pc-windows-msvc] linker = "rust-lld"`（[模板已内置](https://github.com/pengjiaxusz/pengj-templates/blob/2da1d10/templates/rust-workspace/.cargo/config.toml)） | 直接复用 rustup sysroot 自带 `rust-lld`（以 `lld-link` 兼容模式运行，见 [`rustc_target`](https://doc.rust-lang.org/beta/nightly-rustc/src/rustc_target/spec/mod.rs.html)），免装额外 LLVM，显著快于 MSVC `link.exe` | 极少数依赖特殊 MSVC 链接特性或旧 C++ 静态库的仓库需按需回退 `link.exe` |
| **`debuginfo` 级别** | CI 全局 `CARGO_PROFILE_DEV_DEBUG=0`、`CARGO_PROFILE_TEST_DEBUG=0`；本机保留 `debug = "line-tables-only"`（[模板已内置](https://github.com/pengjiaxusz/pengj-templates/blob/2da1d10/templates/rust-workspace/Cargo.toml)） | [Cargo Profiles](https://doc.rust-lang.org/cargo/reference/profiles.html)：关闭 DWARF/PDB 调试段生成，大幅削减链接 I/O、峰值内存与 `rust-cache` 体积，同时保留函数名级 `RUST_BACKTRACE=1` | CI 环境变量会覆写 `Cargo.toml` 里的 `line-tables-only`；切勿混用导致同一缓存键下部分 job 有 debuginfo、部分没有 |
| **`split-debuginfo`** | **CI 设 `debug=0` 时保持默认**；仅本机 Linux 开发（保留 debuginfo 时）可设 `unpacked` | [rustc Codegen Options](https://doc.rust-lang.org/rustc/codegen-options/index.html) & [Cargo Profiles](https://doc.rust-lang.org/cargo/reference/profiles.html)：macOS 默认已是 `unpacked`；Windows MSVC 默认 `packed`（独立 `.pdb`）且不支持 `off`；Linux ELF 默认 `off` | **常见误区**：在 CI 已启用 `debug=0` 的前提下设置 `split-debuginfo=unpacked` 无实际加速意义，反而可能改变缓存哈希 |
| **`codegen-units`（CGU）** | CI 配合 `CARGO_INCREMENTAL=0` 时，大 crate 工作区可压测 `CARGO_PROFILE_TEST_CODEGEN_UNITS=32` 或 `64` | [Cargo Profiles](https://doc.rust-lang.org/cargo/reference/profiles.html) & [rustc Codegen Options](https://doc.rust-lang.org/rustc/codegen-options/index.html)：增量开启时默认 **256**，但 **非增量（`CARGO_INCREMENTAL=0`）时自动降为 16**！ | `sccache` 强制要求 `CARGO_INCREMENTAL=0`（[mozilla/sccache](https://github.com/mozilla/sccache)），导致大单 crate 在 4–8 核 runner 上并行度受限于 16 CGU；但盲目设 256 会增加 LLVM 初始化与内存开销，建议实测 `16 vs 32 vs 64` |
| **三方依赖 profile 优化** | `[profile.test.package."*"] opt-level = 3, debug = 0`（工作区保持 `opt-level = 0`） | [ADR-0009](https://github.com/pengjiaxusz/pengj-templates/blob/2da1d10/docs/adr/0009-declarative-test-partitions-in-cli.md) 与 [Rust Performance Book](https://nnethercote.github.io/perf-book/build-configuration.html)：重型图形/解析/加密依赖以优化态运行，避免测试执行期慢 5–10×，且三方依赖由 `rust-cache` 跨 PR 复用 | 首次冷构建（主干刷新缓存）略慢，但 PR 热缓存命中后零额外编译成本、测试运行显著变快 |
| **Edition 2024 合并 Doctest** | 工作区升级至 `edition = "2024"`（`pengj-templates` 默认已启用） | [The Rust Edition Guide — Rustdoc combined tests](https://doc.rust-lang.org/edition-guide/rust-2024/rustdoc-doctests.html)（Rust 1.85+ 稳定）：同一 crate 的 doctest 合并为单个测试二进制编译执行，大幅消除逐条调用 `rustc` + 链接器的开销 | 依赖 `std::panic::Location` 行号或 `std::any::type_name` 模块路径的极少数示例需标注 ```` ```standalone_crate ```` |

### 3.2 缓存与编译参数的协同铁律

- **同一 `cache_shared_key` 下环境变量必须 100% 对齐**：包括 `CARGO_INCREMENTAL`、`CARGO_PROFILE_*`、`RUSTFLAGS`、`RUSTUP_TOOLCHAIN`。只要一端加了 `-C link-arg=-fuse-ld=mold` 而另一端未加，`Swatinem/rust-cache` 就会因 `env-vars` 哈希不同而无法共享缓存（[Swatinem/rust-cache README](https://github.com/Swatinem/rust-cache/blob/master/README.md)）。
- **PR 只读、主干写回**：参照 `ZcashFoundation/zebra`（[CI Caching 文档](https://github.com/ZcashFoundation/zebra/blob/main/.github/workflows/README.md)）与 [ADR-0009](https://github.com/pengjiaxusz/pengj-templates/blob/2da1d10/docs/adr/0009-declarative-test-partitions-in-cli.md)，GitHub Actions 单仓默认仅 10 GiB 缓存配额且按 LRU 驱逐；`ci-worker` 与 `rust-ci-reusable.yml` 已落实 `save-if: default_branch`，切勿在 PR 侧开启全量写回。

---

## 四、PR 极速层与主干/合并前完整层的切分实践

大型 Rust 工作区（如 [ZcashFoundation/zebra](https://github.com/ZcashFoundation/zebra/blob/main/.github/workflows/README.md)、[unlit3d](https://github.com/beicause/unlit3d/blob/main/README.zh-CN.md)）普遍采用**两层甚至三层流水线**，将低频高成本检查从 PR 每次 push 的热路径剥离，同时通过合并队列与自动升级规则守住主干质量底线。

### 4.1 分层职责对照表

| 检查项 | PR 极速层（`pull_request`，目标 2–5 min） | 合并前层（`merge_group`） / 主干层（`push: main` + 夜间 `schedule`） | 剥离依据与风险评估 |
| :--- | :--- | :--- | :--- |
| **`gate`（`fmt` / `gate check` / `dep-guard`）** | **必跑**（秒级） | **必跑** | 极快且直接决定代码规范与架构红线 |
| **受影响测试分区（`nextest`，默认 features）** | **按反向依赖图剪枝** | **全量分区（`--force-all`）** | PR 阶段跳过无关子树；合并前/主干全量兜底间接边界 |
| **`cargo clippy`** | **默认 features**（或仅受影响包，`--all-targets`） | **`--workspace --all-targets --all-features -- -D warnings`** | PR 避免 `--all-features` 触发全套可选依赖重编；主干守住全特性零告警 |
| **双 feature-set / `--no-default-features` 矩阵** | **跳过**（除非改动命中 `Cargo.toml` / `full_run_paths`） | **必跑**（拆为并行 job，各自独立缓存键） | 特性组合冲突频率低但编译代价翻倍，适合移至合并队列/主干 |
| **`cargo test --doc`（doctest）** | **跳过**（`with_doc = false`） | **必跑**（`with_doc = true`，结合 Edition 2024 合并 doctest 提速） | 文档示例破坏多源于公开 API 签名变更，合并前拦截足够安全 |
| **跨平台检查（Windows / 重型图形渲染）** | 仅轻量 `cargo check` 或按 `paths`/依赖图按需触发 | 完整编译 + 跨平台测试 / 快照回归 | 避免每笔纯逻辑小改动都等待 Windows runner 排队 |
| **`Swatinem/rust-cache` 写回** | **只读（`save_cache = false`）** | **写回刷新（`save_cache = true`）** | 保护 10 GiB 配额不被 PR 驱逐 |

### 4.2 守住主干底线的四道安全兜底

1. **GitHub Merge Queue（`merge_group`）前置拦截**：启用 Merge Queue 并让工作流同时监听 `merge_group`（[GitHub Docs — Managing a merge queue](https://docs.github.com/en/repositories/configuring-branches-and-merges-in-your-repository/configuring-pull-request-merges/managing-a-merge-queue)）。PR 阶段跑极速层快速迭代，点击“加入合并队列”后自动在临时合并提交上运行完整层（全分区 + `--all-features` + 双 feature-set + `doctest`），失败则自动弹回 PR，主干永远保持绿灯。
2. **`full_run_paths` 变更自动升级**：任何修改 `Cargo.toml`、`Cargo.lock`、`.cargo/`、`rust-toolchain.toml`、`test-partitions.toml`、`ci-worker.toml` 的 PR 自动升级为完整层（`force_full = true`），防止依赖升级或 feature 定义改动绕过全量矩阵。
3. **高风险 PR 手动一键升级**：通过 `ci-worker` 的 `suite = "all"` 显式触发或 PR 标签（如 `ci:full`），允许开发者在大型重构合并前主动在 PR 上跑完完整层。
4. **私有仓无 Merge Queue 时的等价兜底**：若私有仓库受限于套餐未启用 Merge Queue，可采用“**PR 极速层 + `push: main` 自动触发完整层 + 失败即时告警/自动回滚约束**”，并在 `ci-worker.toml` 顶层支持 `pr_fast_mode` / `suite = ["fast"]` vs `suite = ["all"]` 切分，让代理仓无缝承接两层调度。

---

## 五、面向 `pengj-templates` 与 `ci-worker` 的可执行落地建议

按投入产出比（ROI）排序，建议拆分为以下后续实施任务（由主地图统一排期）：

1. **P0 — `ci-worker` 原生接入 `test-partitions.toml` 反向依赖图剪枝**：
   - 在 `pengjiaxusz/ci-worker` 的 `resolve_worker.py` 中接入 Git Trees + GraphQL 批量读取目标仓 `Cargo.toml`，实现与 `test_partitions.rs` 同构的传递反向依赖展开、`fallback_partition` 归属、`full_run_paths` 并集判定与被剪枝分区的 `success` 状态回写；
   - 同步在 `test-partitions.toml` 规范中补充可选 `extra_paths`，替代 `ci-worker.toml` 中易漏的手写 `job.paths`。
2. **P1 — 拆解长尾分区与模板默认配置升级**：
   - 修正 `templates/ci-worker/.pengj-templates/ci-worker.toml` 默认示例，将 `clippy` 与 `nextest` 拆为并行 job，并明确标注多 feature-set 严禁同 job 串行；
   - 在 `test-partitions.toml` 与 `test-part` CLI 中预留 `shards`（基于 `--partition slice:i/N`，而非已废弃的 `count:i/N`）与 `archive` 扩展点，专治 5–12 分钟执行密集型长尾分区。
3. **P1 — 编译/链接参数与 PR/主干双层模板化**：
   - 在 `rust-ci-reusable.yml` 与 `ci-worker` 中支持按事件区分 PR 极速层（跳过 `doctest` 与 `--all-features`）与 `merge_group`/`push: main` 完整层；
   - 针对重型工作区提供可选 `mold` 开关与 `CARGO_PROFILE_TEST_CODEGEN_UNITS`（32/64）基准压测指引，并在 Rust 1.90+ 基线下清理不必要的 `lld` apt 冗余安装。

---

## 参考一手来源

1. `pengjiaxusz/pengj-templates` — [`crates/core/src/test_partitions.rs`](https://github.com/pengjiaxusz/pengj-templates/blob/2da1d10/crates/core/src/test_partitions.rs)（声明式测试分区与反向依赖图引擎）
2. `pengjiaxusz/pengj-templates` — [`.github/workflows/rust-ci-reusable.yml`](https://github.com/pengjiaxusz/pengj-templates/blob/2da1d10/.github/workflows/rust-ci-reusable.yml)（可复用 Rust 分区 CI 工作流）
3. `pengjiaxusz/pengj-templates` — [`docs/adr/0009-declarative-test-partitions-in-cli.md`](https://github.com/pengjiaxusz/pengj-templates/blob/2da1d10/docs/adr/0009-declarative-test-partitions-in-cli.md) & [`docs/adr/0011-no-build-env-and-config-driven-ci-worker.md`](https://github.com/pengjiaxusz/pengj-templates/blob/2da1d10/docs/adr/0011-no-build-env-and-config-driven-ci-worker.md)
4. `pengjiaxusz/pengj-templates` — [`templates/rust-workspace/.cargo/config.toml`](https://github.com/pengjiaxusz/pengj-templates/blob/2da1d10/templates/rust-workspace/.cargo/config.toml) & [`templates/rust-workspace/Cargo.toml`](https://github.com/pengjiaxusz/pengj-templates/blob/2da1d10/templates/rust-workspace/Cargo.toml)
5. `pengjiaxusz/ci-worker` — [`scripts/resolve_worker.py`](https://github.com/pengjiaxusz/ci-worker/blob/c7450ec/scripts/resolve_worker.py)、[`scripts/run_worker_job.py`](https://github.com/pengjiaxusz/ci-worker/blob/c7450ec/scripts/run_worker_job.py) & [`.github/workflows/ci-run.yml`](https://github.com/pengjiaxusz/ci-worker/blob/c7450ec/.github/workflows/ci-run.yml)
6. `cargo-nextest` 官方文档 — [Partitioning and sharding runs](https://nexte.st/docs/ci-features/partitioning/) & [Archiving and reusing builds](https://nexte.st/docs/ci-features/archiving/)
7. Rust 官方博客 — [Faster linking times with 1.90.0 stable on Linux using the LLD linker](https://blog.rust-lang.org/2025/09/01/rust-lld-on-1.90.0-stable/)
8. `mold` 官方仓库与基准测试 — [rui314/mold](https://github.com/rui314/mold)
9. The Cargo Book — [Profiles](https://doc.rust-lang.org/cargo/reference/profiles.html) & [Features](https://doc.rust-lang.org/cargo/reference/features.html)
10. The rustc Book — [Codegen Options (`debuginfo` / `split-debuginfo` / `codegen-units`)](https://doc.rust-lang.org/rustc/codegen-options/index.html)
11. The Rust Edition Guide — [Rustdoc combined tests (Edition 2024)](https://doc.rust-lang.org/edition-guide/rust-2024/rustdoc-doctests.html)
12. `Swatinem/rust-cache` — [README.md (`shared-key` 与 `env-vars` 机制)](https://github.com/Swatinem/rust-cache/blob/master/README.md)
13. `mozilla/sccache` — [README (`CARGO_INCREMENTAL` 约束)](https://github.com/mozilla/sccache)
14. GitHub Docs — [Managing a merge queue](https://docs.github.com/en/repositories/configuring-branches-and-merges-in-your-repository/configuring-pull-request-merges/managing-a-merge-queue) & [Troubleshooting required status checks](https://docs.github.com/en/pull-requests/how-tos/merge-and-close-pull-requests/troubleshooting-required-status-checks)
15. 大型 Rust 工作区 CI 实践参考 — [`ZcashFoundation/zebra` CI README](https://github.com/ZcashFoundation/zebra/blob/main/.github/workflows/README.md) & [`beicause/unlit3d` CI 分层说明](https://github.com/beicause/unlit3d/blob/main/README.zh-CN.md)
