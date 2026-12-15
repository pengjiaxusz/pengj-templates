# PR 快测门禁与高频定时全量巡检解耦架构

为适配多 Agent 高频并发迭代节奏，将「PR 合并前验证」与「主分支全量回归」彻底解耦：PR 侧改为精确 Crate/模块级按需快测（`[profile.pr]` 跳过 `slow_` / `gui_` / `e2e_` 用例，并自动显式放行本次 PR 新增或修改的测试），主分支侧由 30 分钟一次的定时全量巡检（受单一绿灯水位线 `CI_FULL_GREEN_SHA` 门控，无新提交 5 秒退出）在充足的联邦云端热机池上并行跑完含无头、GUI 与 E2E 在内的全部测试；同时将 `cache-warmer` 升级为 `Cargo.lock` / `rust-toolchain.toml` 变动即异步触发预热，为跨组织热机提供免费 `.tar.zst` 依赖基线。

## Status

accepted

## Considered Options

- **每次 PR 合并前跑全量测试或整分区全套（含慢测/GUI）**：多 Agent 高频迭代时单次 PR 等待过长，且 `non-ui`（19 crate）或 `unbound-widgets`（200+ 组件）等大分区存在严重的同区连坐与慢测阻塞。
- **使用 Rust `#[ignore = "slow"]` 标记慢测**：会与真正暂时禁用的忽略用例语义混杂，且破坏 IDE 单点调试体验；故改用命名约定（`slow_` / `gui_` / `e2e_`）+ `.config/nextest.toml` 的 `[profile.pr]` 声明式过滤，并由 CLI 自动放行本次 PR 修改的测试文件。
- **将无头全量与真桌面 GUI 拆分为“白天高频 + 凌晨夜间”两套水位线，并限制单仓热机数**：在拥有 ~60 台联邦热机（空闲 30+ 台）的前提下，拆双水位线与凌晨错峰反而增加复杂度；统一为单水位线 `CI_FULL_GREEN_SHA` + 30 分钟并行全量巡检更简洁，也能在 Agent 高频合入期把故障排查半径锁在 1～5 个 PR 以内。

## Consequences

- **Agent 三拍验证节奏**：内循环（5～15s 定向 `nextest -E`）→ PR 合并前门禁（`just test-pr` + `clippy-affected` + `fmt` + `gate`）→ 主分支后台每 30 分钟并行全量巡检（零开发等待）。
- **精确裁剪与零漏测兜底**：`pengj-templates-cli test-part affected` 默认按精确受影响 crate 集合裁剪，支持 `[[module_filter]]` 路径前缀到 `nextest -E` 的模块级映射（存在未命中规则的文件或传递反向依赖时自动安全回退到整包快测），并自动提取 PR 修改的测试文件以 `--profile default` 显式放行。
- **红灯自动闭环**：定时全量巡检失败时自动创建或原地更新带 `ci:main-red` 标签的唯一回归追踪 Issue（附 `CI_FULL_GREEN_SHA..HEAD` 嫌疑提交列表与失败链接），后续全量转绿后自动更新水位线并关闭 Issue。
- **跨组织热机缓存供血**：所有 Rust 下游仓统一接入 `cache-warmer.yml`（默认分支 `Cargo.lock` / `rust-toolchain.toml` 变动即触发），打通 `live-desktop` 既有的 `cache_base_repo` 只读 `.tar.zst` 预热消费端。
