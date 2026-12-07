# CI 冷启动税、10 GiB 缓存抖动与外部远程 `sccache`（Cloudflare R2）可行性调研

- 关联工单：`pengjiaxusz/pengj-templates#268`
- 调研日期：2026-12-07
- 适用范围：`pengjiaxusz/pengj-templates`（`rust-ci-reusable.yml`、`cache-cleanup-reusable.yml`）、`pengjiaxusz/ci-worker`（`ci-run.yml`、`resolve_worker.py`、`prune_caches.py`）及所有纳管公开/私有 Rust 工作区

## 核心结论

1. **中小纯 Rust 仓不要急于上 GHCR 容器，先砍掉冗余 `apt`**：公开 CI 实测显示，`pengj-templates` 自身作业有 **56%–77%** 的耗时消耗在环境冷启动，其中 `sudo apt-get update && apt-get install lld` 单步就占 **6–9s/作业**。Rust 1.90.0 起已在 `x86_64-unknown-linux-gnu` 默认启用内置 `rust-lld`，移除无额外系统依赖时的 `apt` 安装即可零成本省下 6–9s；在此基线下，中小仓冷启动仅剩 ~11–15s，而 `ubuntu-latest` 无本地 Docker 层缓存，拉取并解压 500 MB–1.2 GB 压缩体积的 GHCR 镜像需 **15–45s**，**中小仓容器化反而净慢**。**GHCR 预构建镜像仅对需安装大量图形/媒体/C++ 系统依赖（冷启动 45–120s）的私有重型桌面工作区有显著净收益（预计净提速 25–85s/作业）**。
2. **立即将 `sccache` 从 GitHub Actions Cache 迁移至 Cloudflare R2 免费档（或关闭 GHA 后端）**：`SCCACHE_GHA_ENABLED=true` 会在每个编译单元写入海量细粒度条目，既撞上 GitHub Actions Cache **200 次上传/分钟/仓库**的 HTTP 429 限流，又通过 LRU 驱逐冲垮 `Swatinem/rust-cache` 的大体积 `target/` 快照，且能绕过 `ci-worker/scripts/prune_caches.py` 的 `v0-rust-` 前缀分组保护逻辑导致无法被软上限修剪。Cloudflare R2 免费档提供 **10 GB-month 存储、100 万次/月 Class A 写操作、1000 万次/月 Class B 读操作、无限零出站流量与免费生命周期过期删除**，配合 `SCCACHE_S3_KEY_PREFIX`、14 天 Lifecycle 自动过期与 **PR 只读 Token / 主分支读写 Token 分权**，可彻底解耦 10 GiB 抖动并覆盖绝大多数工作区月度用量（免费档占用 < 30%）。
3. **Windows Runner 加速与缓存瘦身的关键在于「关闭 CI 调试符号 + 隔离 `shared-key` + R2 分流」**：Windows 上 `rust-lld` 相对 MSVC `link.exe` 可缩短约 **20.4%** 链接耗时并降低 **48.1%** 峰值提交内存，代价是开启调试信息时 PDB 增大约 11.8%；在 `rust-ci-reusable.yml` 的 `windows-check` 补齐 `CARGO_PROFILE_DEV_DEBUG=0` 与 `CARGO_PROFILE_TEST_DEBUG=0` 后即可免费吃满链接加速且消除 PDB 膨胀。同时将 `Swatinem/rust-cache` 的 `shared-key` 按作业隔离，并在接入 R2 `sccache` 后于重型作业试点 `cache-targets: "false"`（仅缓 `~/.cargo/registry/cache`），可将单步缓存恢复从 210s 压降至 **< 15s**。

---

## 一、现状瓶颈的一手源码与实测量化剖析

### 1.1 中小仓冷启动税实测（`pengjiaxusz/pengj-templates` 公开 CI）

提取 `pengjiaxusz/pengj-templates` 2026-12-07 公开 CI 运行 [`#47804781513`](https://github.com/pengjiaxusz/pengj-templates/actions/runs/47804781513) 的精确步骤耗时：

| 作业 | 总耗时 | 环境冷启动与缓存恢复 | 实际编译/检查/测试 | 冷启动占比 | 主要冷启动构成 |
| :--- | ---: | ---: | ---: | ---: | :--- |
| `linux-clippy` | 30.0s | 22.0s | 5.0s | **73.3%** | `apt-get lld` 9s + `rust-toolchain` 9s + 其余 4s |
| `linux-test (core)` | 41.0s | 23.0s | 13.0s | **56.1%** | `apt-get lld` 7s + `rust-toolchain` 9s + `rust-cache` 3s + 其余 4s |
| `linux-test (mcp)` | 32.0s | 22.0s | 6.0s | **68.8%** | `apt-get lld` 6s + `rust-toolchain` 9s + `rust-cache` 3s + 其余 4s |
| `linux-test (gate)` | 31.0s | 24.0s | 2.0s | **77.4%** | `apt-get lld` 8s + `rust-toolchain` 8s + `rust-cache` 2s + 其余 6s |
| `windows-check` | 58.0s | 41.0s | 15.0s | **70.7%** | `rust-toolchain` 15s + `rust-cache` 12s + `checkout` 8s + 其余 6s |

### 1.2 现有工作流与清理脚本的四个源码级结构性缺陷

对照 [`rust-ci-reusable.yml`](https://github.com/pengjiaxusz/pengj-templates/blob/main/.github/workflows/rust-ci-reusable.yml)、[`ci-run.yml`](https://github.com/pengjiaxusz/ci-worker/blob/main/.github/workflows/ci-run.yml)、[`resolve_worker.py`](https://github.com/pengjiaxusz/ci-worker/blob/main/scripts/resolve_worker.py) 与 [`prune_caches.py`](https://github.com/pengjiaxusz/ci-worker/blob/main/scripts/prune_caches.py) 源码，可定位四个直接诱因：

1. **无条件 `apt-get install lld` 冗余税**：`rust-ci-reusable.yml` 第 276–282 行与第 328–334 行在每个 Linux 作业均无条件执行 `sudo apt-get update && sudo apt-get install -y lld $EXTRA_APT`。但自 [Rust 1.90.0（2025-09-18）](https://blog.rust-lang.org/2025/09/18/Rust-1.90.0/) 起，`x86_64-unknown-linux-gnu` 已默认内置并启用 `rust-lld`（[Rust Blog 专项说明](https://blog.rust-lang.org/2025/09/01/rust-lld-on-1.90.0-stable/)）。当 `EXTRA_APT` 为空时，该步骤纯属 6–9s/作业的无效冷启动税。
2. **`SCCACHE_GHA_ENABLED=true` 触发 200 次/分钟限流与 10 GiB LRU 抖动**：`rust-ci-reusable.yml` 第 95 行与 `ci-run.yml` 第 292/398 行启用了 `sccache` 的 GitHub Actions Cache 后端。GitHub Actions Cache 默认配额为 **10 GiB/仓库**（超过后按 LRU 自动驱逐，7 天未访问过期；超过 10 GiB 需在 Pro/Team/Enterprise 付费扩容，见 [GitHub Dependency Caching Docs](https://docs.github.com/en/actions/reference/workflows-and-actions/dependency-caching) 与 [2025-11-20 GitHub Changelog](https://blog.github.com/changelog/2025-11-20-github-actions-cache-size-can-now-exceed-10-gb-per-repository/)）。2026 年 1 月 GitHub 官方团队进一步落地 **200 次缓存条目上传/分钟/仓库** 的硬限流（超限返回 HTTP 429），并在公告中点名 `mozilla/sccache` 与 `sccache-action` 的每产物一条目模式是引发缓存抖动（thrashing）的典型根因（见 [GitHub Staff 公告存档 `nodejs/node#61436`](https://github.com/nodejs/node/issues/61436)）。社区大型 Rust 项目（如 Bevy、rust-analyzer、Deno、StreamKit）均已明确弃用 `sccache` 的 GHA 后端（参考 [`streamer45/streamkit#374`](https://github.com/streamer45/streamkit/issues/374)）。
3. **`prune_caches.py` 存在 `sccache` 键盲区**：`ci-worker/scripts/prune_caches.py` 第 15–20 行的 `prefix_of(key)` 仅正则归并 `^v0-rust-...` 前缀：
   - 非 `v0-rust-` 键（包括 `sccache` 写入的数百上千条独立哈希键）会被原样返回为各自独立的“活跃前缀”（每组仅 1 条）；
   - 第 80–90 行的 8 GiB 软上限修剪逻辑明确规定“每个活跃前缀至少保留最新 1 条”（`items[1:keep_per_prefix]`），导致所有未满 7 天的 `sccache` GHA 条目**完全免疫软上限修剪**，持续侵占 10 GiB 空间并迫使 GitHub 服务端 LRU 驱逐真正的 `Swatinem/rust-cache` 基线快照。
4. **多作业共用 `cache_shared_key` 与 Windows 调试符号遗漏**：
   - `rust-ci-reusable.yml` 第 349 行让所有测试分区共享同一 `shared-key: <slug>-linux-test`；`ci-worker/scripts/resolve_worker.py` 第 346–355 行展开 `use_test_partitions` 时也让全部分区继承同一个 `base_entry["cache_shared_key"]`。当私有重型桌面工作区的多个作业/分区（不同 feature 组合、clippy 与 test 混跑）共用同一 `shared-key` 时，`target/debug/deps/` 会不断累积多套不同编译哈希的产物，单份快照膨胀至 2–4 GiB，导致单步 `rust-cache` 恢复耗时长达 **~210s** 并迅速击穿 10 GiB 限额。
   - `rust-ci-reusable.yml` 仅在 `linux-test-partition`（第 319 行）设置了 `CARGO_PROFILE_TEST_DEBUG: "0"`，而 `windows-check`（第 396–450 行）**遗漏**了 `CARGO_PROFILE_DEV_DEBUG: "0"` 与 `CARGO_PROFILE_TEST_DEBUG: "0"`（对比 `ci-run.yml` 第 56–57 行已全局关闭）。

---

## 二、问题 1：GHCR 预构建 CI 基础容器镜像可行性与净收益评估

### 2.1 GitHub Hosted Linux Runner 容器运行机制与拉取耗时模型

依据 [GitHub-hosted runners reference](https://docs.github.com/en/actions/reference/runners/github-hosted-runners) 与 [Running jobs in a container](https://docs.github.com/actions/using-jobs/running-jobs-in-a-container)：

- **宿主机规格**：公开仓库标准 `ubuntu-latest`（Ubuntu 24.04 x64）为 **4 vCPU / 16 GiB RAM / 14 GiB 可用 SSD**，每个作业均分配**全新一次性虚拟机（ephemeral VM）**，跨作业**不存在**本地 Docker 镜像层缓存。
- **拉取与解压成本**：
  - GHCR 公开镜像无 Docker Hub 式的硬拉取配额限制（见 [Working with the Container registry](https://docs.github.com/en/packages/working-with-a-github-packages-registry/working-with-the-container-registry)），但镜像层通过 CDN（含 Fastly 重定向）下载并在 Runner 上解压落盘到 overlayfs，**每次作业均需完整冷拉取**。
  - 实测与社区基准表明，在 `ubuntu-latest`（4 核）上冷拉取并解压镜像的典型耗时与体积近似线性相关（含镜像 manifest 拉取、并发下载、gzip/zstd 解压与容器启动，但偶发受 GHCR/Fastly 边缘节点抖动影响，参考 [GitHub Community Discussion #27080](https://github.com/orgs/community/discussions/27080) 与 [#173607](https://github.com/orgs/community/discussions/173607)）：
    - **精简纯 Rust 基础镜像**（Ubuntu 24.04 + `rustup`/单通道最小 profile + `lld`/`mold` + `nextest` + `sccache` + `pengj-templates-cli`）：压缩体积约 **450–650 MB**（解压约 1.4–2.0 GB），冷拉取+启动约 **15–25s**。
    - **重型桌面/图形媒体扩展镜像**（在上述基础上叠加 Vulkan/Lavapipe、Wayland/X11、ALSA/PipeWire、FFmpeg、Clang/CMake 等系统开发包）：压缩体积约 **850 MB–1.4 GB**（解压约 2.5–4.0 GB），冷拉取+启动约 **25–45s**。

### 2.2 场景化净提速对比（决策临界点）

| 仓库类型 | 当前冷启动耗时（宿主机） | 去冗余 `apt` 后宿主机冷启动 | GHCR 容器拉取+启动 | 容器化净收益 | 结论 |
| :--- | :--- | :--- | :--- | :--- | :--- |
| **中小纯 Rust 仓**（如 `pengj-templates`，无额外 `apt` 依赖） | 18–24s | **11–15s**（删 `apt-get lld`） | 15–25s | **-4s 至 -10s（更慢）** | **不容器化**；保持宿主机 + 移除冗余 `apt` |
| **中等仓**（含少量 2–5 个 `apt` 包） | 25–35s | 20–30s | 18–28s | -3s 至 +10s（持平） | **按需可选**，收益不显著 |
| **私有重型桌面工作区**（15–40 个图形/媒体/C++ `apt` 依赖 + 工具链） | **55–120s**（且易遇 `apt` 源抖动） | 55–120s | **25–40s**（扩展镜像） | **+25s 至 +85s/作业**（且零 `apt` 抖动） | **强烈推荐容器化** |

### 2.3 分层优化、容器适配坑点与定时维护成本

若为重型工作区建设 GHCR 预构建镜像，应遵循以下工程规范：

1. **两级镜像分层（`zstd` 压缩）**：
   - `ghcr.io/pengjiaxusz/ci-rust-base`：按变动频率从低到高分层——① `ubuntu:24.04` 基础与 `git`/`curl`/`ca-certificates`/`python3`/`zstd`/`pkg-config`/`mold`（月度变动）；② 固定路径 `RUSTUP_HOME=/usr/local/rustup`、`CARGO_HOME=/usr/local/cargo` 安装锁定通道 Rust（含 `rustfmt`/`clippy`）；③ 预编译二进制 `cargo-nextest`、`sccache`、`pengj-templates-cli`（最顶层，小体积快速重建）。使用 Buildx `--output type=registry,compression=zstd,compression-level=9,force-compression=true` 加速 Runner 端解压（zstd 解压速度约为 gzip 的 3–4 倍）。
   - **项目级扩展镜像**（如 `ghcr.io/<org>/ci-desktop-base`）：`FROM ghcr.io/pengjiaxusz/ci-rust-base:<tag>`，仅叠加该工作区所需的图形/媒体 `apt` 包，避免把重型图形库塞进公共基础镜像拖累其他项目。
2. **`jobs.<job_id>.container` 必须规避的 4 个坑点**（依据 [GitHub Container Docs](https://docs.github.com/actions/using-jobs/running-jobs-in-a-container)）：
   - **默认 Shell 为 `sh` 而非 `bash`**：必须在 job 级别显式设置 `defaults.run.shell: bash`，否则 `set -euo pipefail` 与数组语法会报错。
   - **`HOME` 挂载覆盖**：GitHub Actions 会将宿主机的 `/github/home` 挂载为容器内 `$HOME`，因此**严禁**把工具链装在 `/root/.rustup` 或 `/root/.cargo`，必须安装到 `/usr/local/rustup` 与 `/usr/local/cargo` 并通过 `ENV` 导出 `RUSTUP_HOME`、`CARGO_HOME` 与 `PATH`。
   - **Nightly 漂移陷阱**：若仓库 `rust-toolchain.toml` 写浮动 `channel = "nightly"`，而容器每周一构建一次，作业中若仍保留 `dtolnay/rust-toolchain@stable` 步骤，将因镜像内 nightly 与当日最新 nightly 不一致而**重新下载完整工具链**，完全抵消容器收益。解法：容器内直接按镜像内置工具链运行（跳过 `dtolnay/rust-toolchain`），或将 `rust-toolchain.toml` 锁定到与镜像同步的日期标签（如 `nightly-2026-12-07`）。
   - **磁盘空间红线**：`ubuntu-latest` 仅 **14 GiB** 可用 SSD；解压 3–4 GB 容器镜像后，剩余空间仅约 10 GB，必须搭配 `CARGO_PROFILE_DEV_DEBUG=0`、`CARGO_PROFILE_TEST_DEBUG=0` 与瘦身后的 `target/` 策略，防止重型工作区爆盘。
3. **定时构建与维护成本**：在 `pengj-templates` 新增一条每周一（`cron: '0 4 * * 1'`）触发的 `build-ci-image.yml` 工作流，单次构建耗时 ~3–5 分钟（公开仓免费），并通过 `docker/metadata-action` 输出不可变日期 tag 与滚动 `latest` tag，运维成本极低。

---

## 三、问题 2：Cloudflare R2（免费档）作为 `sccache` 远程后端可行性与安全模型

### 3.1 Cloudflare R2 官方免费档配额与 `sccache` 操作成本核算

依据 [Cloudflare R2 Pricing](https://developers.cloudflare.com/r2/pricing/)（2026-10-30 更新）：

| 计费维度 | R2 免费档（每月，Standard 存储） | 超额单价 | `sccache` 对应 S3 API 操作 |
| :--- | :--- | :--- | :--- |
| **存储容量** | **10 GB-month / 月** | \$0.015 / GB-month | 压缩后的 `.rlib`/`.rmeta` 对象（默认 zstd level 3） |
| **Class A 操作（写/列）** | **1,000,000 次 / 月** | \$4.50 / 百万次 | `PutObject`（编译未命中写回；每条产物 1 次，无分片上传） |
| **Class B 操作（读）** | **10,000,000 次 / 月** | \$0.36 / 百万次 | `GetObject` / `HeadObject`（每次 `rustc` 调用查缓存） |
| **出站流量（Egress）** | **永久免费（\$0）** | **\$0** | CI Runner 拉取缓存产物 |
| **删除与生命周期过期** | **永久免费（\$0）** | **\$0** | `DeleteObject` / Object Lifecycle Expiration |

**典型重型工作区月度用量估算**（假设单工作区 500 个可缓存 crate、每次 CI 运行 4 个并行作业、日均 30 次触发 = **900 次/月**）：

- **Class B（读）**：`500 × 4 × 900 = 1,800,000 次/月` → 仅占免费档 **18%**。
- **Class A（写）**：
  - 若所有分支可写且平均命中率 85%：`500 × 0.15 × 4 × 900 = 270,000 次/月` → 占免费档 **27%**。
  - 若采用推荐的 **PR 只读 + 仅默认分支写入**（假设默认分支日均合并 3 次 = 90 次/月）：`500 × 0.15 × 4 × 90 = 27,000 次/月` → 仅占免费档 **2.7%**。
- **存储水位**：搭配 14 天对象生命周期自动过期，1–3 个活跃 Rust 工作区的稳态占用通常在 **2–6 GB**，完全落于 **10 GB 免费档**内；即便偶发超额 5 GB，月费也仅约 **\$0.075**。

### 3.2 吞吐、命中率与 `sccache` Rust 缓存边界

依据 [`mozilla/sccache/docs/S3.md`](https://github.com/mozilla/sccache/blob/main/docs/S3.md)、[`docs/Rust.md`](https://github.com/mozilla/sccache/blob/main/docs/Rust.md) 与 [`docs/Configuration.md`](https://github.com/mozilla/sccache/blob/main/docs/Configuration.md)：

- **最小必需环境变量（R2）**：
  ```yaml
  SCCACHE_BUCKET: ${{ vars.R2_SCCACHE_BUCKET }}
  SCCACHE_ENDPOINT: https://${{ vars.R2_ACCOUNT_ID }}.r2.cloudflarestorage.com
  SCCACHE_REGION: auto
  SCCACHE_S3_KEY_PREFIX: sccache/${{ needs.resolve.outputs.repo_hash }}/
  SCCACHE_CACHE_READ_TIMEOUT_SECS: "15"
  SCCACHE_IGNORE_SERVER_IO_ERROR: "1"
  ```
  > 关键容错项：`SCCACHE_CACHE_READ_TIMEOUT_SECS` 默认 60s，CI 中压低至 15s 配合 `SCCACHE_IGNORE_SERVER_IO_ERROR=1` 可在 R2 偶发抖动时自动降级本地编译而不炸掉 CI。
- **真实命中率与不可缓存项（必须认清边界）**：
  - 跨 PR、跨分支、跨作业（甚至跨 Linux 发行版，只要 `rustc` sysroot 摘要一致）的第三方依赖 `.rlib`/`.rmeta` 命中率通常可达 **80%–95%**；
  - 但 `sccache` **无法缓存**以下四类产物（见 `docs/Rust.md`）：
    1. **调用系统链接器的 crate**：`bin`、`dylib`、`cdylib`、`proc-macro`；
    2. **`build.rs` 构建脚本执行与 `OUT_DIR` 生成物**（除非额外包装 `CC`/`CXX`）；
    3. **增量编译产物**：`CARGO_INCREMENTAL=1` 默认报错或跳过（CI 中必须保持 `CARGO_INCREMENTAL=0`）；
    4. **Cargo Registry 索引与 `.crate` 下载包**。
  - 若不同作业的检出路径不一致（如 `ci-worker` 检出至 `target/` 而原生工作流在仓库根），应配置 `SCCACHE_BASEDIRS` 剥离工作目录前缀，避免含 `env!("CARGO_MANIFEST_DIR")` 的 crate 命中率下降。

### 3.3 对象生命周期自动过期治理（Lifecycle Policy）

依据 [Cloudflare R2 Object Lifecycles](https://developers.cloudflare.com/r2/buckets/object-lifecycles/)：

- 在 R2 桶级配置 **按前缀生效的对象生命周期删除规则**（单个桶最多支持 1000 条规则）：
  - 规则示例：前缀 `sccache/`，**创建满 14 天后自动删除**（重型高频仓可收紧至 **7 天**）；
  - 行为特征：过期对象通常在 24 小时内由 R2 后台清除，**不产生 Class A/B 费用**，删除后立即停止计费；
  - 额外注意：**不要配置转入 Infrequent Access 存储类**——R2 免费档仅适用于 Standard 存储，且转入 IA 会产生 Class A 费用与最小存储时长计费。
- 相比在 GitHub Actions 维护 `prune_caches.py` 每 10 分钟轮询删除，R2 服务端 Lifecycle Policy 是**零维护、零 API 配额消耗、确定性防膨胀**的彻底解法。

### 3.4 安全模型：公开 CI 代理仓运行私有目标仓的凭据边界与防投毒设计

在同组织公开 CI 代理仓 Fork 运行私有目标仓的场景下，存在三类核心安全风险：**① 私有编译产物泄露；② 未合并 PR 投毒主干缓存；③ 公开仓 Fork PR 凭据缺失或越权**。对应纵深防御架构如下：

| 风险维度 | 错误做法（红线） | 推荐安全架构 |
| :--- | :--- | :--- |
| **桶可见性与产物保密** | 开启 `SCCACHE_S3_NO_CREDENTIALS=true` 公开读私有仓缓存 | **私有工作区必须使用独立私有 R2 桶**。`.rlib`/`.rmeta` 内含符号表、字符串字面量与类型元数据，严禁公开暴露。仅纯公开开源仓可考虑独立公开只读桶给 Fork PR 提速（参考 [`maplibre-native-ffi#7`](https://github.com/maplibre/maplibre-native-ffi/issues/7)）。 |
| **PR 缓存投毒防护** | 所有分支共用同一张读写 R2 Token | **Cloudflare R2 桶级分权双 Token**（依据 [R2 API Tokens](https://developers.cloudflare.com/r2/api/tokens/)）：<br>• **PR / 非默认分支 / adhoc 作业**：仅注入 `Object Read only`（限定单桶）的 `R2_RO_*` Secret，并显式设置 `SCCACHE_S3_RW_MODE=READ_ONLY`；<br>• **默认分支（`main`）推送/合并**：才注入 `Object Read & Write`（限定单桶）的 `R2_RW_*` Secret（可进一步绑定 GitHub Environment 的 `main` 分支保护规则）。<br>• 注：R2 的 `Object Read only` 权限同时包含 `GetObject` 与 `ListObjects`，满足 `sccache/docs/S3.md` 关于缺失对象必须返回 `404` 而非 `403` 的要求，不会触发启动读错。 |
| **隐私名称防泄漏** | 用仓库明文名作为 `SCCACHE_S3_KEY_PREFIX` | 复用 `resolve_worker.py` 已有的 8 位 SHA-256 `repo_hash`（`SCCACHE_S3_KEY_PREFIX=sccache/<repo_hash>/`），公开代理仓日志中零私有仓库名暴露。 |
| **公开仓 Fork PR 兼容性** | 无条件强制启用 R2 导致 Fork PR 因拿不到 Secret 硬失败（如 [`nullislabs/shepherd#337`](https://github.com/nullislabs/shepherd/issues/337) 踩坑） | 在 `rust-ci-reusable.yml` 中按 Secret 存在性自动降级：存在 `R2_RW_*`（主分支）走读写，存在 `R2_RO_*` 走只读，均为空时自动跳过 `RUSTC_WRAPPER=sccache`，确保外部 Fork PR 零报错。 |

---

## 四、问题 3：Windows Runner 加速（`lld-link`/`sccache`）与 `Swatinem/rust-cache` 瘦身隔离

### 4.1 Windows `rust-lld` / `lld-link` 实测收益与 PDB 权衡

`pengj-templates` 的 [`templates/rust-workspace/.cargo/config.toml`](https://github.com/pengjiaxusz/pengj-templates/blob/main/templates/rust-workspace/.cargo/config.toml) 第 10–11 行已为 `x86_64-pc-windows-msvc` 配置 `linker = "rust-lld"`（无需额外安装 LLVM，直接使用 Rust 工具链自带的 `rust-lld`）。

根据 2026 年 9 月基于 Rust 1.98.1 + 内置 LLD 22.1.8 与 MSVC `link.exe` 14.51 的配对基准测试（大型桌面 GUI Rust 仓，11 轮配对采样，见 [r/rust 实测报告](https://www.reddit.com/r/rust/comments/1wfwnb2/msvc_vs_rusts_lld_on_windows_20_shorter_links_48/)）：

| 指标（Dev 全量链接，`/INCREMENTAL:NO`） | MSVC `link.exe` | Rust 内置 `rust-lld` | 变化幅度 | 对 `windows-latest`（4 vCPU / 16 GiB RAM）的意义 |
| :--- | ---: | ---: | ---: | :--- |
| 链接墙钟耗时 | 5.683s | **4.508s** | **-20.4%** | 直接缩短测试与二进制链接时间 |
| 峰值提交内存（Peak Committed） | 2,887 MiB | **1,499 MiB** | **-48.1%** | **极大降低重型工作区在 16 GiB Runner 上 OOM 风险** |
| 可执行文件体积（EXE） | 165.32 MiB | 165.32 MiB | 0% | 无差异 |
| 调试符号体积（PDB，开启 `/DEBUG:FULL`） | 742.4 MiB | 830.3 MiB | **+11.8%** | **若 CI 未关 debuginfo，缓存与磁盘体积反而膨胀** |

**关键协同动作**：
- 在 `rust-ci-reusable.yml` 的 `windows-check` 作业（或 workflow 全局 `env:`）补齐：
  ```yaml
  CARGO_PROFILE_DEV_DEBUG: "0"
  CARGO_PROFILE_TEST_DEBUG: "0"
  ```
- 关闭调试符号后，Windows 编译与测试阶段不再生成数百 MiB 的 `.pdb` 文件，既吃满 `rust-lld` **-20% 链接耗时与 -48% 内存峰值**的红利，又彻底消除 PDB 导致的磁盘 I/O 与缓存膨胀。
- 注意：`windows-latest` 已于 2026 年 6 月迁移至 Windows Server 2025 + Visual Studio 2026（见 [2026-05-14 GitHub Changelog](https://blog.github.com/changelog/2026-05-14-github-actions-upcoming-image-migrations/)），内置 `rust-lld` 仍依赖 Windows SDK 导入库，与 VS 2026 工具链完全兼容。

### 4.2 Windows 上 `sccache` 的适配要点

依据 [`mozilla/sccache` README](https://github.com/mozilla/sccache) 与 [Releases (`v0.20.1`)](https://github.com/mozilla/sccache/releases)：

- **纯 Rust 路径**：确保 `CARGO_INCREMENTAL=0` 并固定较新的 `sccache` 版本（`v0.20+` 修复了 Windows 长命令行触发 `os error 206` 的 response file 问题，并支持 MSVC 预处理器缓存）。
- **含 C/C++ `-sys` 依赖路径**：MSVC 默认使用 `/Zi` 将调试信息写入共享 `.pdb`，`sccache` 无法缓存 `/Zi` 调用；若工作区包含大量 C/C++ 编译（如 CMake/cc-rs），可在 Windows 作业注入 `CMAKE_MSVC_DEBUG_INFORMATION_FORMAT=Embedded`（对应 `/Z7`，将调试信息嵌入 `.obj`），即可让 `sccache` 一并缓存 C/C++ 目标文件。

### 4.3 `Swatinem/rust-cache` 缓存瘦身与 `shared-key` 按作业隔离方案

对照 [`Swatinem/rust-cache/action.yml`](https://github.com/Swatinem/rust-cache/blob/master/action.yml) 与清理源码 [`src/cleanup.ts`](https://github.com/Swatinem/rust-cache/blob/master/src/cleanup.ts)：

1. **为什么跨作业共用 `shared-key` 会导致 210s 恢复与 10 GiB 抖动**：
   - `cleanup.ts` 仅剔除工作区自身 crate 与超过 7 天未访问的陈旧文件，但会**保留所有第三方依赖在 `target/debug/deps/`、`build/`、`.fingerprint/` 中的全部变体**；
   - 当 `clippy`（`--all-features` + `clippy-driver`）、多个测试分区（各自独立 feature 组合）共用同一 `shared-key` 时，每次主分支写回都会把多套互斥的编译产物叠加进同一压缩包，导致单包体积膨胀至 2–4 GiB，Windows NTFS 上解压耗时更可达 Linux 的 2–3 倍（单步 150–210s）。
2. **四步瘦身与隔离方案**：
   - **① 严禁跨异构作业共用 `shared-key`**：
     - `rust-ci-reusable.yml` 的 `linux-test-partition` 应从 `shared-key: <slug>-linux-test` 改为按分区隔离 `shared-key: <slug>-linux-test-${{ matrix.name }}`（或接入 R2 后改用 `cache-targets: "false"` 共享轻量 registry 缓存）；
     - `ci-worker/scripts/resolve_worker.py` 在 `use_test_partitions = true` 展开分区时，若未显式声明 `cache_shared_key`，自动将 `e["cache_shared_key"]` 细化为 `f"{repo_hash}-{job_id}-{p_name}"`；同时审计私有重型桌面工作区的 `ci-worker.toml`，拆分共用同一个 `cache_shared_key` 的重型作业。
   - **② 接入 R2 `sccache` 后的双层分工（核心瘦身）**：
     - 对绝大多数依赖可由 R2 `sccache` 命中的作业，将 `Swatinem/rust-cache` 设置为 **`cache-targets: "false"`**——此时仅缓存 `~/.cargo/registry/cache` 与 `git` 依赖（体积仅 **50–150 MiB**），Windows/Linux 恢复耗时降至 **3–12s**，且整个仓库在 GHA 10 GiB 池中的占用从 8–10 GiB 暴跌至 **< 1 GiB**；
     - 仅对包含大量不可被 `sccache` 缓存的重型 `proc-macro` / `build.rs` / C++ `-sys` 代码生成作业，才按作业独立开启 `cache-targets: "true"`。
   - **③ 关闭冗余 `cache-bin` 与统一 `save-if`**：
     - `rust-cache` 默认 `cache-bin: "true"`，在已通过 `install-action` 或容器预装工具的作业中设为 `cache-bin: "false"`，减少无谓扫描与打包；
     - 保持 `save-if` 仅在默认分支写回，防止高频 PR 分支制造大量一次性大缓存。
   - **④ 修复 `prune_caches.py` 的前缀盲区**：
     - 将 `prune_caches.py` 的软上限修剪扩展至所有非 `v0-rust-` 遗留条目（如历史 `sccache` GHA 条目），在超 8 GiB 软上限时优先按 LRU 淘汰非 `v0-rust-` 细粒度条目，再按前缀修剪旧版本 `v0-rust-` 快照。

---

## 五、分阶段演进路线图（P0 → P1 → P2）

| 阶段 | 改造范围 | 核心变更项 | 预期收益 | 风险与前置依赖 |
| :--- | :--- | :--- | :--- | :--- |
| **P0（零新增设施，立即可落）** | `pengj-templates` + `ci-worker` | 1. `rust-ci-reusable.yml` 在 `EXTRA_APT` 为空时跳过 `apt-get install lld`（依赖 Rust ≥ 1.90 内置 `rust-lld`）；<br>2. `rust-ci-reusable.yml` 补齐 `windows-check` 的 `CARGO_PROFILE_DEV_DEBUG=0` / `CARGO_PROFILE_TEST_DEBUG=0`；<br>3. 关闭默认 `SCCACHE_GHA_ENABLED=true`，修复 `prune_caches.py` 清理非 `v0-rust-` 条目；<br>4. 拆分异构作业与分区的 `shared-key`。 | 中小仓 Linux 作业立省 **6–9s/作业**；彻底消除 GHA Cache HTTP 429 与 10 GiB LRU 互踢；Windows 缓存体积显著下降。 | 零外部依赖；需确认下游仓库 Rust 版本均 ≥ 1.90（当前模板默认 `nightly`）。 |
| **P1（核心提速：R2 远程 `sccache`）** | Cloudflare R2 + `ci-worker` + `rust-ci-reusable.yml` | 1. 创建私有 R2 桶 + 14 天 `sccache/` Lifecycle 过期规则 + 分权双 Token（`R2_RO_*` / `R2_RW_*`）；<br>2. 工作流按分支注入 RW/RO 凭据与 `SCCACHE_S3_KEY_PREFIX=sccache/<repo_hash>/`、15s 读超时与 IO 错自动降级；<br>3. 重型作业试点 `cache-targets: "false"`。 | 跨 PR/分支/作业编译命中率 **80%–95%**；重型仓单步缓存恢复从 **210s → < 15s**；零出站费且落在 R2 免费档内。 | 需在 Cloudflare 开通 R2 并在对应仓库/代理仓配置 4 个 Secret + 2 个 Variable。 |
| **P2（重型桌面仓专属：GHCR 基础镜像）** | `pengj-templates`（构建流）+ 重型工作区 | 1. 每周定时构建 `ghcr.io/pengjiaxusz/ci-rust-base`（zstd 分层、`RUSTUP_HOME=/usr/local/rustup`、`CARGO_HOME=/usr/local/cargo`）；<br>2. 私有重型桌面工作区派生含图形/媒体系统依赖的扩展镜像；<br>3. 中小纯 Rust 仓保持宿主机执行。 | 重型桌面工作区 Linux 作业再净提速 **25–85s/作业**，彻底消除 `apt` 镜像源瞬时故障。 | 需同步锁定 `rust-toolchain.toml` 与镜像周更节奏，并在容器 job 显式设置 `defaults.run.shell: bash`。 |

---

## 参考一手来源

1. `pengjiaxusz/pengj-templates` 源码与公开运行实测：
   - [`.github/workflows/rust-ci-reusable.yml`](https://github.com/pengjiaxusz/pengj-templates/blob/main/.github/workflows/rust-ci-reusable.yml)
   - [`.github/workflows/cache-cleanup-reusable.yml`](https://github.com/pengjiaxusz/pengj-templates/blob/main/.github/workflows/cache-cleanup-reusable.yml)
   - [`templates/rust-workspace/.cargo/config.toml`](https://github.com/pengjiaxusz/pengj-templates/blob/main/templates/rust-workspace/.cargo/config.toml)
   - [公开 CI 运行 `#47804781513` 步骤耗时实测](https://github.com/pengjiaxusz/pengj-templates/actions/runs/47804781513)
2. `pengjiaxusz/ci-worker` 源码：
   - [`.github/workflows/ci-run.yml`](https://github.com/pengjiaxusz/ci-worker/blob/main/.github/workflows/ci-run.yml)
   - [`scripts/resolve_worker.py`](https://github.com/pengjiaxusz/ci-worker/blob/main/scripts/resolve_worker.py)
   - [`scripts/prune_caches.py`](https://github.com/pengjiaxusz/ci-worker/blob/main/scripts/prune_caches.py)
3. GitHub Actions 官方文档与公告：
   - [Dependency caching reference (10 GB quota & eviction)](https://docs.github.com/en/actions/reference/workflows-and-actions/dependency-caching)
   - [GitHub Changelog (2025-11-20): Actions cache size can now exceed 10 GB per repository](https://blog.github.com/changelog/2025-11-20-github-actions-cache-size-can-now-exceed-10-gb-per-repository/)
   - [GitHub Staff 公告存档：200 cache entry uploads/min rate limit & sccache thrashing (`nodejs/node#61436`)](https://github.com/nodejs/node/issues/61436)
   - [GitHub Changelog (2026-06-26): Read-only Actions cache for untrusted triggers](https://blog.github.com/changelog/2026-06-26-read-only-actions-cache-for-untrusted-triggers/)
   - [GitHub-hosted runners reference](https://docs.github.com/en/actions/reference/runners/github-hosted-runners)
   - [Running jobs in a container](https://docs.github.com/actions/using-jobs/running-jobs-in-a-container)
   - [Working with the Container registry (GHCR)](https://docs.github.com/en/packages/working-with-a-github-packages-registry/working-with-the-container-registry)
   - [GitHub Changelog (2026-05-14): Windows 2025 Visual Studio 2026 image migration](https://blog.github.com/changelog/2026-05-14-github-actions-upcoming-image-migrations/)
4. `mozilla/sccache` 官方文档与社区实证：
   - [`docs/S3.md`（S3/R2 后端、权限、`SCCACHE_S3_KEY_PREFIX`、`SCCACHE_S3_RW_MODE`）](https://github.com/mozilla/sccache/blob/main/docs/S3.md)
   - [`docs/GHA.md`（GHA 后端与限流行为）](https://github.com/mozilla/sccache/blob/main/docs/GHA.md)
   - [`docs/Rust.md`（Rust 缓存限制与 `SCCACHE_BASEDIRS`）](https://github.com/mozilla/sccache/blob/main/docs/Rust.md)
   - [`docs/Configuration.md`（超时、压缩级别与 R2 端点配置）](https://github.com/mozilla/sccache/blob/main/docs/Configuration.md)
   - [`mozilla/sccache` Releases (`v0.20.1`)](https://github.com/mozilla/sccache/releases)
   - [大型 Rust 项目外部 `sccache` 调研参考 (`streamer45/streamkit#374`)](https://github.com/streamer45/streamkit/issues/374)
   - [Fork PR 缺少 R2 Secret 导致硬失败案例 (`nullislabs/shepherd#337`)](https://github.com/nullislabs/shepherd/issues/337)
   - [公开只读 R2 `sccache` 信任模型案例 (`maplibre/maplibre-native-ffi#7`)](https://github.com/maplibre/maplibre-native-ffi/issues/7)
5. Cloudflare R2 官方文档：
   - [R2 Pricing（免费档与免费操作）](https://developers.cloudflare.com/r2/pricing/)
   - [Object Lifecycles（自动过期规则）](https://developers.cloudflare.com/r2/buckets/object-lifecycles/)
   - [Authentication & API Tokens（桶级只读/读写分权）](https://developers.cloudflare.com/r2/api/tokens/)
6. Rust 链接器与 `Swatinem/rust-cache`：
   - [Announcing Rust 1.90.0（Linux `x86_64` 默认 `rust-lld`）](https://blog.rust-lang.org/2025/09/18/Rust-1.90.0/)
   - [Faster linking times with 1.90.0 stable on Linux using the LLD linker](https://blog.rust-lang.org/2025/09/01/rust-lld-on-1.90.0-stable/)
   - [MSVC `link.exe` vs Rust `rust-lld` Windows 11 配对基准实测](https://www.reddit.com/r/rust/comments/1wfwnb2/msvc_vs_rusts_lld_on_windows_20_shorter_links_48/)
   - [`Swatinem/rust-cache` `action.yml`](https://github.com/Swatinem/rust-cache/blob/master/action.yml) 与 [`src/cleanup.ts`](https://github.com/Swatinem/rust-cache/blob/master/src/cleanup.ts)
