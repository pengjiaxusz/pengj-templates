# 调研报告：全生态 Rust 编译提速、内存/PDB 防护与测试提速实践横扫

- **对应工单**：[调研：全生态 Rust 编译提速、内存/PDB 防护与测试提速实践横扫](https://github.com/pengjiaxusz/pengj-templates/issues/474)
- **调研日期**：2026-12-27
- **实证样本**：`DuntingProject/dunting`、`ChahuProject/chahu-render-debugger`、`unbound-ui/unbound-ui`、`unbound-ui/unbound-3d`、`unbound-ui/unbound-engine`、反例基准 `unbound-ui/unbound-daw`（2026-12-26 基于 `pengj-templates v0.100.0` 新建），对照 `pengjiaxusz/pengj-templates` 现有模板层。

## 1. 现状对照矩阵（已回流 vs 未回流/退化）

| 能力维度 | `dunting` / `crd` 生产实践 | `pengj-templates` 现有模板与 `unbound-daw` 现状 | 差距判定 |
| :--- | :--- | :--- | :--- |
| **链接器与并行前端** | `rust-lld` / `-fuse-ld=lld`、`-Z threads=4`、`/pdbpagesize:16384`、`[unstable] embed-metadata = false`（`dunting/.cargo/config.toml`、`uui/.cargo/config.toml`） | 已全部内置于 `templates/rust*/.cargo/config.toml` 受管块，`unbound-daw` 已继承 | **已回流** |
| **Windows 8 MiB 主线程栈** | `dunting/.cargo/config.toml` 与 `crd/.cargo/config.toml` 均配置 `-C link-arg=/STACK:8388608` 对齐 Unix 栈上限，防 `dev (opt-level=0)` 爆栈 | 模板缺失，`unbound-daw` 缺失 | **未回流（通用必补）** |
| **dev/test 依赖复用** | `[profile.dev.package."*"]` 与 `[profile.test.package."*"]` 对齐 `opt-level = 2, debug = 0`（`dunting/Cargo.toml`、`crd/Cargo.toml`、`uui/Cargo.toml`） | 已内置于 `templates/rust*/Cargo.toml`，`unbound-daw` 已继承；但 `Cargo.toml` 在 `update_ignore`，老仓无法通过 `update` 自动补齐 | **首生成已回流，存量缺巡检/合并** |
| **`[profile.test]` PDB 4 GiB 防护** | `dunting/Cargo.toml` 踩过 Windows MSVC + `rust-lld` 大型单二进制测试目标 PDB 超 4 GiB 硬上限，已改为 `[profile.test] debug = 0` | 模板与 `unbound-daw` 仍为 `debug = "line-tables-only"` | **存在大仓退化风险** |
| **`[profile.release]` 本地快编优化** | `dunting/Cargo.toml` 采用 `opt-level = 1, lto = "off", codegen-units = 32, incremental = true, debug = 0` 叠加 `[profile.release.package."*"] opt-level = 3`，仅第三方与重计算核心走 O3，业务 UI 胶水走 O1 | 模板与 `unbound-daw` 为 `lto = "off", codegen-units = 16, incremental = true, debug = 0`（但未显式降工作区默认 `opt-level = 1` + `package."*".opt-level = 3`） | **可按原型进一步提速** |
| **`[profile.dist]` 正式发包符号化** | `dunting` 与 `crd` 均在正式发包档保留 `debug = "line-tables-only", strip = false`（Windows 自动独立输出 `.pdb`，由发版流水线单独归档且不打入用户包），保障线上 Minidump 源码行号还原 | 模板与 `unbound-daw` 为 `debug = 0, strip = true`，直接丢失线上崩溃行号还原能力 | **关键断层** |
| **`cargo-hakari`（workspace-hack）** | `dunting/.config/hakari.toml` 与 `crd/.config/hakari.toml` 均已落地，并踩出关键 `[traversal-excludes]`（排除本地子模块 UI/3D crate、`proc-macro` 及 `ash`/`sdl3-sys` 等原生 C 绑定） | `templates/rust-workspace/Cargo.toml` 虽已写注释放行 `unused_dependencies = "allow"`、`AGENTS.md` 也写了 `just hakari` 规范，但模板**未产出** `.config/hakari.toml`、脚手架与 `just hakari` 配方 | **半接入断层** |
| **`nextest` 档位与互斥组** | `dunting/.config/nextest.toml` 在 4 档基线外沉淀了 `[test-groups.gpu-timing]`（`max-threads = 1, threads-required = "num-cpus"`）、DB 互斥组及 `[profile.headless-linux]` 跨平台过滤档 | 模板已产出 `default/fast/pr/ci` 4 档，但缺少 GPU/DB 互斥组模板骨架与 `headless-linux` 档位示例 | **基础已有，桌面/GPU 缺骨架** |
| **增量闭包与 mtime 归一** | `scripts/affected_closure.py`、`scripts/restore-git-mtime.py`、`test-partitions.toml` | 已随 `rust-ci` 层下发，`unbound-daw` 已继承 | **已回流** |
| **多工作树共享缓存与全局编译排队** | `dunting`、`crd`、`unbound-ui`、`pengj-env` 均勾选 `worktree` + `bque` | `unbound-daw`、`unbound-engine`、`unbound-3d`、`unbound-updater` 等新仓全部漏选 | **因默认未装导致普遍缺失** |

## 2. 通用公约数 vs 原型专属划分建议

- **所有 Rust 仓库通用公约数（默认必带）**：
  1. `.cargo/config.toml` 受管块：`rust-lld` / `-fuse-ld=lld`、`-Z threads=4`、`/pdbpagesize:16384`、Windows `/STACK:8388608`、`[unstable] embed-metadata = false`。
  2. `Cargo.toml` 基线 Profile：对齐 `dev`/`test` 外部依赖（`opt-level = 2, debug = 0`）、本地快编 `release` + `rel-diag` + `dist`。
  3. `nextest.toml` 4 档基线（`default`/`fast`/`pr`/`ci`）+ `worktree` + `bque` + `restore-git-mtime.py` + `affected_closure.py` + `test_layout` 单二进制门禁。
- **大型多 Crate Workspace 专属**：
  1. `cargo-hakari`（`.config/hakari.toml` + `just hakari` + 子模块/原生 C 绑定 `[traversal-excludes]` 模板注释）。
  2. `default-members` 隔离与 `test-partitions.toml` 分区。
  3. `[profile.test] debug = 0`（防单二进制 PDB 超 4 GiB）与 `[profile.release]` `opt-level = 1` + `package."*".opt-level = 3`。
- **桌面 / GPU 应用专属**：
  1. `[profile.dist]` 保留 `debug = "line-tables-only", strip = false`（配合发版流水线独立归档 `.pdb`）。
  2. `nextest.toml` 预置 `gpu-timing` 互斥组与 `headless-linux` 跨平台过滤档模板。
