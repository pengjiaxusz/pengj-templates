# Rust 模板与工具链全线强制切换为 cargo-nextest

将 `rust` 与 `rust-workspace` 模板层、本地任务配方、工具链体检、CI 工作流以及 Agent 技能文档中的 Rust 测试运行器统一强制切换为 `cargo-nextest`（零回退，不保留 `cargo test` 降级分支），仅保留独立的 `test-doc` 配方（`cargo test --doc`）作为文档测试专用出口。

## Status

accepted

## Why

随着下游 Rust 仓库（特别是带 Vulkan/GPU 渲染、全局单例状态与大量集成测试的工作区）规模增长，原生 `cargo test` 暴露出三类难以靠约定兜底的结构性问题：

1. **进程内多线程共享状态污染**：`cargo test` 在同一测试进程内以多线程并发运行用例，任意用例修改环境变量、全局静态状态、图形上下文或触发 `abort`/段错误都会波及同进程内的其他测试，导致难以复现的偶发失败。
2. **缺乏细粒度并发隔离与互斥组**：GPU/Vulkan、端口绑定或独占设备类测试需要声明互斥并发上限，`cargo test` 只能整批 `--test-threads=1` 退化为全量串行，拖慢全部纯 CPU 单测。
3. **缺少统一超时终止与 CI 诊断模型**：挂死用例没有内建分级超时与自动终止机制，CI 失败摘要在大型工作区里信噪比低。

`cargo-nextest` 以「每条用例独立进程」模型原生解决上述问题，并提供 `test-groups`、`slow-timeout`、`profile.ci` 等声明式配置能力。

## Considered Options

- **继续以 `cargo test` 为默认，将 `cargo-nextest` 作为可选层或 opt-in 开关**：迁移成本低，但模板与下游仓库会长期分裂为两套测试语义与两套命令行参数习惯（例如 `-- --nocapture` vs `--no-capture`、`-E` 过滤表达式），Agent 跨仓协作时频繁踩坑，且新项目默认仍缺少进程级隔离与超时保护。
- **在 `just` 配方中做运行时探测与自动回退（有 `cargo-nextest` 则用之，缺失则回退 `cargo test`）**：看似降低装机门槛，但回退会静默丢弃 `.config/nextest.toml` 中的 `test-groups`（如 GPU/Vulkan 互斥组）与 `slow-timeout` 契约，并导致透传参数 `{{ARGS}}` 在两套运行器间语法不兼容，把确定性问题变成隐蔽的环境差异。
- **全线强制切换为 `cargo-nextest`（零回退）+ 独立 `test-doc` 出口（采纳）**：所有常规单元与集成测试统一走 `cargo nextest run`；`cargo-nextest` 尚不支持的 doctest 拆分为显式 `just test-doc`（`cargo test [--workspace] --doc`），且不强绑进默认 `just ci`，避免纯二进制 crate 因缺少 library target 而报错。

## Consequences

- **获得进程级隔离与声明式互斥组**：每条测试独立进程运行，彻底消除全局状态串扰与崩溃连坐；各项目可在 `.config/nextest.toml` 下方自由追加 `[test-groups.*]`（如 GPU/Vulkan 互斥组）与 `overrides`，在不牺牲纯 CPU 单测并发度的前提下保住硬件测试稳定。
- **工具链强前置依赖**：所有开发机、云端沙盒与 CI 必须安装 `cargo-nextest`（通过 `toolchain.toml`、体检/装机流程与 CI 的 `taiki-e/install-action@cargo-nextest` 兜底）；未安装时直接明确失败，不再静默降级。
- **doctest 与 Windows 进程开销权衡**：
  - `cargo-nextest` 不执行 doctest，需要文档测试的库工作区须显式调用 `just test-doc` 并在 CI 中配置独立的 `cargo test --workspace --doc` 步骤；纯二进制 crate 的 `just ci` 保持 `fmt-check check test`，不受影响。
  - Windows 平台单测改为每用例创建独立进程后，含数百条极轻量单测的 crate 会引入可感知的进程创建开销；该开销换取了跨平台一致的隔离语义、可控超时与 GPU 互斥能力，属于可接受权衡。
- **配置演进与 Agent 参数对齐**：`.config/nextest.toml` 列入 `update_ignore` 并采用 `PENGJ_TEMPLATE_START/END` 受管说明块，模板更新只刷新说明、保留项目自定义配置；`AGENTS.md` 与技能文档同步收敛到 `cargo nextest run` 及常用参数差异（`--no-capture`、`--run-ignored only`、`-E`）。
