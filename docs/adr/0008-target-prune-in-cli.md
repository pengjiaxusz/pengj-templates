# 产物修剪（Target Prune）内置进 `pengj-templates-cli`

Rust 项目的 `target/` 会随工具链升级、分支切换、特性组合与增量编译会话持续膨胀至数十 GB；而在本模板的 `worktree` 层下，共享编译目录落在主工作树的 `target/`（见 [ADR 0004](./0004-shared-target-is-main-worktree-target.md)），直接执行 `cargo clean` 会一次性清光所有工作树共享的已编译依赖库。

本决策将**产物修剪（Target Prune）**收编进 `pengj-templates-cli`，提供跨平台（Windows / Linux）的按需修剪、体检预警与低盘压自动触发能力。

## Status

accepted

## Why

- **Cargo 原生 GC 不管项目 `target/`**：Rust 1.88+ 已内置 `~/.cargo/registry/` 与 `~/.cargo/git/` 的全局下载缓存自动 GC，但项目编译产物目录 `target/` 仍无稳态官方 GC。
- **`cargo clean` 与共享编译目录冲突**：主工作树 `target/` 被多个工作树共同复用，全量清空会让所有工作树退回分钟级冷编译。
- **外部工具碎片与维护风险**：`cargo-sweep` 长期缺乏维护且需要每台机器额外安装二进制；本仓库既已通过 [ADR 0005](./0005-doctor-in-cli-binary.md) 将环境治理统一收编进 `pengj-templates-cli`，产物修剪也应复用同一套 `worktree::shared_target_dir` 推导、双语输出与 `--json` 契约。
- **固定字节阈值无法适配大小盘**：大盘（如 1 TB）希望剩余低于 50 GiB 时触发，但 64–128 GiB 的 WSL2 虚拟盘或临时受限环境可能常年低于 50 GiB，必须改用相对与绝对双封顶公式。

## Decision

1. **清理范围聚焦 `target/`**：全局下载缓存交由 Cargo 原生 GC；`pengj-templates-cli target prune` 只作用于当前仓库的 `target/`（启用 `worktree` 层时自动指向主工作树的共享编译目录）。
2. **三层保守保护策略（绝不误伤近期已编译依赖）**：
   - **优先清理过期与被取代的 `incremental/` 会话**：默认保留最近 `3 天`；同一 crate 目录下存在多个 `s-*` 会话时，仅保留最新 1 个并立即回收更早的历史会话（`incremental/` 仅服务本地 crate 增量，不影响第三方已编译依赖）。
   - **兼容新旧 Cargo 布局成组按龄淘汰**：同时识别旧版 `<profile>/.fingerprint/<unit>`（成组移除 `.fingerprint/`、`deps/` 与 `build/<unit>`）与 Cargo 新版 `build-dir` 布局 `<profile>/build/<crate>/<hex_hash>/{fingerprint,out}`（整目录原子淘汰），移除超过保留期（默认 `14 天`）的陈旧单元；近期用过的已编译库 100% 保留。
   - **容量水位线、低盘压分级 LRU 与极端盘压降级**：当单仓 `target/` 超过上限（默认 `20 GiB`）或触发低盘压时，按最久未使用顺序淘汰旧单元直到达标；常规保护窗口为编译单元 `24 小时`、`incremental/` `2 小时`。仅当所在卷处于真实低盘压且常规 LRU 后仍未达标时，二阶段紧急 LRU 将热保护窗收窄至 `2 小时`（卷余量 `< 20 GiB` 时 `1 小时`），避免多工作树在 24 小时内堆出百 GiB 新版 `build/` 单元把磁盘锁死。
3. **跨平台自适应磁盘压力公式**：
   - 卷低余量条件定义为 `available < min(50 GiB, total × 15%)`（Windows 使用 `GetDiskFreeSpaceExW`，Unix 使用 POSIX `df -Pk`），兼顾大容量主力盘与小容量 WSL2/虚拟机盘。
4. **“顺便修剪”时机与并发安全不变式**：
   - `rust.just` / `rust-workspace.just` 在 `build` / `check` / `test` 成功退出后调用 `pengj-templates-cli target prune --auto --dir .`（Windows 与 Linux 配方行为一致）。
   - `--auto` 快路径仅检查上次修剪时间戳（默认 `1 天` 冷却，避免高频多工作树开发下长冷却期屏蔽单仓水位线）与所在卷余量，未命中立即静默退出（毫秒级，零体感开销）；检测到 `CI=true` 或 `PENGJ_TARGET_PRUNE=0` 时直接跳过。
   - 真正执行删除前，先对 `target/.cargo-lock` 执行**非阻塞独占锁探测**（`File::try_lock()`）；若锁被其他 `cargo`、`rust-analyzer` 或并行工作树占用，立即静默跳过，绝不阻塞也不强删。
   - `just clean-stale` 提供按需入口（支持 `--dry-run` / `--keep-days` / `--max-size`）；`just doctor` 在体积超限或低盘压时给出非阻断 `warn`，`just doctor --fix` 顺手执行一次非阻塞修剪。
5. **本机与项目策略通过环境变量/参数覆盖**：支持 `PENGJ_TARGET_PRUNE=0`、`PENGJ_TARGET_KEEP_DAYS`、`PENGJ_TARGET_MAX_GB`、`PENGJ_TARGET_COOLDOWN_DAYS`、`PENGJ_TARGET_HOT_HOURS` 按机调整；项目自建在 `target/` 内的可重建子目录（如 `debug/test-data`）可通过 `--extra-dir` 或 `PENGJ_TARGET_EXTRA_DIRS` 声明式纳入按龄/LRU 回收（严格校验相对路径防穿越），不向模板引擎硬编码具体项目路径。

6. **独立缓存目录修剪、跨仓批量清扫与 OS 级无人值守定时防线（2026-12 演进）**：
   - `just build/check/test` 末尾的 `--auto` 挂点无法覆盖项目自定义配方（如 `just showcase` / `just parity`）、IDE `rust-analyzer`、直接 `cargo` 调用、失败退出的构建、沉睡仓库以及 Dagu 独立共享缓存目录（Windows `.dagu-verify/target/*`、WSL2 `~/dagu-verify/target/*`）。
   - `pengj-templates-cli target prune --target-dir <PATH>` 支持直接修剪任意独立 `target/` 目录；`pengj-templates-cli target sweep --root <DIR>...` 一次自动发现并清扫工作区下全部项目 `target/` 与 `.dagu-verify/target/*`（默认跳过符号链接防跨盘重复）。
   - `pengj-templates-cli target schedule install|status|remove` 通过 OS 原生调度器建立不依赖 Dagu 常驻的兜底防线：Windows 注册当前用户级 `schtasks` 计划任务（通过 `platform_data_dir()` 下的 PowerShell 包装脚本静默运行，绕开 `/TR` 261 字符上限且无需管理员权限）；Linux / WSL2 优先注册 `systemd --user` timer（`Persistent=true` 错过补跑），无用户级 systemd 时回退 `crontab`。

## Considered Options

- **封装 `cargo-sweep`**：需要 `setup` 额外装二进制，且工具本身缺乏维护、无法直接感知本模板的 `worktree` 共享目录与双语/`--json` 契约，否决。
- **按 `Cargo.lock` 白名单精确剔除**：在多工作树共享同一 `target/` 时，兄弟工作树可能处于不同依赖版本，白名单会误杀兄弟工作树的已编译依赖，否决。
- **后台异步子进程清理**：容易与紧随其后的 `cargo` 命令抢锁且用户不可见，不如快路径探测 + 持锁同步修剪并打印单行摘要来得透明可控，否决。

## Consequences

- `crates/core/src/target_prune.rs` 成为产物修剪的唯一实现，`just clean-stale`、`--auto` 挂点与 `doctor` 复用同一核心逻辑。
- Windows 与 Linux 下的自动触发条件、并发避让语义与输出格式保持一致。
- 极端情况下（例如连续 24 小时内构建出超过 20 GiB 的单次热产物），24 小时热保护窗会优先生效，不会为了硬压水位线而删除刚编完的库。
