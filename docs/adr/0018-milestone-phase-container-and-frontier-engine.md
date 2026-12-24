# 引入 GitHub Milestone 作为横向阶段/波次容器与确定性 Frontier 引擎

**Status**: accepted

我们在 ADR-0010 统一 Issue 跟踪体系的基础上，正式引入 **GitHub Milestone** 作为第四个正交维度（横向阶段 / 并行波次容器），并采用**零配置“存在即启用（Convention over Configuration）”**机制，通过 `gh-issue-ops.mjs` 的自动继承、硬门禁校验与确定性 `frontier` 查询引擎，以及 `repo-hygiene-scan.mjs` 的僵尸 Milestone 巡检，形成长期零维护债的大中型项目多阶段协同闭环。

## 背景

随着 `unbound-ui/unbound-engine` 等体量较大的仓库进入 `/wayfinder`（架构定调）→ `/to-tickets`（Wave 1 / Wave 2 / Wave 3 多波次并行拆单）→ `/go`（多子代理并发施工）长周期研发，仅依靠纵向 `Sub-issues` + `blocked_by` + 17 个受管 Labels 在跨阶段治理上暴露出三个痛点：

1. **缺乏横向阶段/波次边界与燃尽进度视图**：架构定调期（`M0`）与多个并行施工波次（`M1` / `M2`）混在同一 Open Issues 列表中，人类难以一眼按阶段过滤或查看当前波次燃尽率。
2. **缺少确定性的可领活前沿查询入口**：`/wayfinder`、`/to-tickets` 与 `/go` 需要手动拼装多次 `gh api` 查询才能筛出 `blocked_by == 0`、非人类独占（`ready-for-human`/`needs-info`）且排除父容器（`wayfinder:map`/`spec`）的可开工前沿工单。
3. **跨仓库模板同步需要兼顾小仓库零负担**：`pengj-templates` 面向大小不一的二十余个仓库；如果强制所有仓库配置静态开关或必填 Milestone，会给中小型单特性仓库制造不必要的仪式感与维护债。

## 关键决策

1. **四维正交模型（严禁用 Label 表达阶段/波次）**：
   - **纵向父子层级**：原生 `Sub-issues`（`wayfinder:map → wayfinder:*`、`spec → ticket:*`）。
   - **执行拓扑依赖（DAG）**：原生 `blocked_by`（`blocked_by == 0` 即前沿可领）。
   - **单 Issue 生命周期状态**：原生 `Issue Status`（`Backlog → Todo → In progress → In review → Done`）。
   - **横向阶段 / 并行波次容器**：原生 `Milestone`（如 `M0: 架构定调`、`M1: Wave 1`、`M2: Wave 2`）。
   - **Labels 保持冻结**：严格维持 ADR-0010 定义的 17 个受管标签，禁止新增任何 `phase:*` / `wave:*` 标签。

2. **零配置“存在即启用”（Zero-Config Convention）**：
   - 不在 `manifest.json` 或 `gate.toml` 中引入任何静态布尔开关。
   - 当仓库或父级 `wayfinder:map` / `spec` 未挂载 Milestone 时，所有工具与门禁自动跳过 Milestone 校验，中小型仓库保持零额外负担。
   - 一旦父级 `wayfinder:map` / `spec` 挂载了 Milestone，全链路自动激活继承、校验与按波次前沿过滤。

3. **`gh-issue-ops.mjs` 升级为 Milestone + Frontier 确定性引擎**：
   - 新增 4 个一等命令：`ensure-milestone`（幂等创建/更新）、`set-milestone`（批量挂载/清除 + 读回校验）、`close-milestone`（阶段收口关闭）、`frontier`（支持 `--milestone` / `--map` / `--spec`，返回总体/叶子燃尽进度及 `ready` / `blocked` / `waiting_human` / `containers` 分桶）。
   - `create-issue` / `create-ticket` 支持 `--milestone` 与 `--parent`，且与 `link-sub-issue` 一致：当父单有 Milestone 且子单未显式指定时自动继承（提供 `--no-inherit-milestone` 显式豁免）。
   - `verify-spec`（`validateSpecBundle`）在父 `spec` 挂有 Milestone 时，将子单漏挂 Milestone 判定为硬违规并给出精确修复命令。

4. **`repo-hygiene-scan.mjs` 僵尸 Milestone 巡检**：
   - 在 `P1_auto_clean` 桶中自动检出所有 Issue 已关闭（`open=0, closed>0`）且超过停滞阈值的僵尸 Open Milestone，提示执行 `close-milestone` 收口。

## Considered Options

- **继续仅用 `Sub-issues` + Labels（不引入 Milestone）**：虽然不增加新概念，但在跨阶段（`M0` → `Wave 1/2/3`）并行施工时缺乏原生燃尽进度条与横向波次容器，且容易诱发维护者私建 `wave:*` 噪音标签，因此否决。
- **在 `.pengj-templates/manifest.json` 中增加 `use_milestones: true/false` 静态开关**：增加配置面与跨仓同步心智负担，且同一仓库在不同生命周期阶段可能从单特性演进为多波次大项目；改为“父单挂载 Milestone 即自动激活”的零配置约定更简洁且无迁移成本，因此采纳后者。
