# 调研报告：pengj-templates 现有 16 层拓扑与新开项目漏装根因分析

- **对应工单**：[调研：pengj-templates 现有 16 层拓扑与新开项目漏装根因分析](https://github.com/pengjiaxusz/pengj-templates/issues/476)
- **调研日期**：2026-12-27
- **实证样本**：`pengjiaxusz/pengj-templates` 全部 16 个 `templates/*/layer.toml`、`crates/core/src/toml_merge.rs`、`crates/core/src/engine.rs`、`.agents/skills/repo-create/SKILL.md`，以及 10 个活跃生态仓的 `.pengj-templates/manifest.json`（重点对照 `unbound-ui/unbound-daw`）。

## 1. 为什么用 `pengj-templates` 新开的项目会“漏装一大堆基础能力”？

对照 10 个活跃仓的 `manifest.json` 与 `repo-create/SKILL.md`，定位出 **3 个结构性根因**：

1. **根因一：`repo-create` 默认层清单严重滞后，且缺乏「项目原型预设（Archetype）」**
   - 一手证据：`.agents/skills/repo-create/SKILL.md` 仍把默认 Rust 层写死为 8 层：`common,just,gate,ci,agent,rust,rust-ci,vscode`（多 crate 仅把 `rust` 换成 `rust-workspace`）。
   - 实证后果：2026-12-26 新建的 `unbound-daw` 勾选了 10 层（在默认 8 层基础上仅人工追加了 `visual-delivery` 与 `unbound-ui`），直接漏掉了：
     - **开发提速层**：`worktree`（多工作树共享 `target/`）、`bque`（全局编译排队）；
     - **发版交付层**：`auto-release`、`delta-release`（且被 `ci-worker` 硬依赖挡住）、以及模板尚未提供的开源 `release.yml` 层；
     - **多仓依赖层**：`subrepo`（若接入子模块）。
   - 对比 `dunting`（14 层）与 `pengj-env`（14 层），新仓开箱只拿到了一半的工程基建。
2. **根因二：16 个扁平层职责混杂、且存在错误的跨轨道依赖**
   - 现有 16 层平铺在一起，混合了 5 个正交维度：
     - 底座：`common`, `just`, `gate`, `ci`, `agent`, `vscode`
     - 语言：`rust`, `rust-workspace`
     - 验证与效率：`rust-ci`, `worktree`, `bque`, `subrepo`
     - 发版与托管：`ci-worker`, `auto-release`, `delta-release`
     - UI/视觉：`visual-delivery`, `unbound-ui`
   - 层间依赖存在错配：`delta-release` 强依赖 `ci-worker`；而 `rust`/`rust-workspace` 未将 `worktree` 与 `bque` 纳入默认推荐或标准 Rust 原型。
3. **根因三：TOML 结构化合并与 `Cargo.toml` 升级能力存在硬边界**
   - 一手证据：`crates/core/src/toml_merge.rs` 第 7 行硬编码 `MERGE_TOML_MANAGED_FILES: &[&str] = &[".cargo/config.toml"]`，其余所有 TOML 文件均不支持结构化合并。
   - 一手证据：`templates/rust/layer.toml` 与 `templates/rust-workspace/layer.toml` 将 `Cargo.toml`、`rust-toolchain.toml`、`.config/nextest.toml` 列入 `update_ignore`。
   - 实证后果：
     - 存量项目（如 `unbound-ui`、`unbound-3d`、`unbound-engine`、`dunting`）即使运行 `pengj-templates-cli update`，也**永远收不到** `Cargo.toml` 中 `[profile.*]` 或 `[workspace.lints.*]` 的基线升级，只能靠人工跨仓抄写，导致各仓 Profile 长期漂移（实测 `u3d` 只有 `[profile.test]`、`uengine` 缺 `[profile.release]`/`dist`、`uui` 为 `lto="thin", codegen-units=1`、`dunting` 为四档定制）。
     - `.config/nextest.toml` 虽能刷新顶部注释块，但无法合并新增的 `profile` 或 `test-groups`。

## 2. 存量仓零破坏演进的兼容性约束

- **已有现成别名机制**：`crates/core/src/engine.rs` 第 217 行已实现 `LEGACY_LAYER_ALIASES: &[(&str, &str)] = &[("lefthook", "gate")]`，可用于安全收拢或重命名旧层，不会导致存量 `manifest.json` 报错。
- **单向兼容约束**：
  1. 存量仓 `manifest.json` 中记录的旧 `layers` 数组必须继续被 `update` / `add-layer` 识别；引入「项目原型预设（Archetype）」时，Archetype 应展开为底层 `layers` + 默认 `options`（并可选择性记录 `archetype` 元数据供 `doctor` 审计漂移），而非废弃底层原子层。
  2. 对 `Cargo.toml` 这类高度用户化的文件，严禁暴力覆盖用户自定义表；要么引入「受管块 / 只增不改的保守 TOML 合并」，要么通过 `pengj-templates-cli doctor` / `audit` 做声明式基线漂移检查与一键补齐提示。
