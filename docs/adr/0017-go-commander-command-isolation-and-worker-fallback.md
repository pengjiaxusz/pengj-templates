# Go Commander 底层命令硬剥离与执行层回退协议

**Status**: accepted

我们将 `/go` 中所有具体的代码、Git、PR/Issue、热机与构建命令彻底从 `Go Commander` 可见的 `go/SKILL.md` 主文档中剥离至子代理专读文档 `references/worker-playbook.md`，在阶段切换处强制加入工具白名单自检，并确立“宿主 `Local Subagent` 不可写时通过 `bus` 下沉 `Remote Worker`、严禁 `Go Commander` 亲自顶上”的执行层回退协议。

## 背景

在实测运行中，尽管 `go/SKILL.md` 已经以文字声明了“纯统筹指挥官（零亲自动手）”红线，但 `Go Commander` 仍经常在阶段 0 派发 `Local Subagent` 查完一轮资料后，于进入阶段 2/3 动手改代码、提交或合并 PR 时破戒亲自下场。复盘确认两个叠加根因：

1. **主文档命令泄露导致注意力漂移**：`go/SKILL.md` 正文内联了大量具体 CLI 命令（`gh-issue-ops.mjs`、`gh pr view/merge`、`devbox acquire/release`、`cargo metadata --locked`、`git rebase`、`discover-dependents.mjs` 等）。模型在主上下文读完满屏操作指令后，极易在进入动手阶段时顺手直接执行。
2. **宿主子代理权限不对称时缺乏合法回退路径**：部分云端宿主环境的默认 `Local Subagent` 偏只读或拿不到完整仓库写/提交权限；当规范没有给出合法的降级执行通道时，`Go Commander` 会为了推进任务而被迫自己顶上动手。

## 关键决策

1. **主文档底层命令硬剥离（`worker-playbook.md` 专读隔离）**：
   `go/SKILL.md` 只保留 `Go Commander` 所需的决策状态机、工具白名单、阶段切换自检与派单指针，不再出现任何具体的 `git`、`gh`、`devbox`、`cargo` 或脚本命令行。全部底层执行命令与门禁校验细节迁入 `references/worker-playbook.md`，仅由受派执行子代理（`Planner`、`Implementer`、`Integrator / Ops`、`Verifier`、`Visual Verifier` 等）在首步按指针自读。

2. **阶段切换强制白名单自检**：
   `Go Commander` 的工具白名单严格限定为：`invoke_subagent` / `send_message` / `conversations:read`、读写极简指针/检查点文件，以及执行层回退时的 `bus` 派单。每次在阶段 0→1→2→3 切换前，必须先显式规划下一波受派角色清单，杜绝“顺手查一行代码或敲一条命令”。

3. **执行层回退协议（`Local Subagent` → `Remote Worker`）**：
   - 当宿主 `Local Subagent` 具备完整读写与提交权限时，优先并发派发 `Local Subagent`。
   - 一旦检测到宿主 `Local Subagent` 被限制为只读、缺少写工具权限或持续无法完成写码/Git/合并，**严禁 `Go Commander` 亲自顶上动手**；必须通过 `bus`（`pengjiaxusz/agent-bus`）将施工、验证或集成波次下沉派发给具备独立沙盒与完整权限的 `Remote Worker`。

## Considered Options

- **仅在 `go/SKILL.md` 里继续加粗/重复“严禁亲自动手”文案**：已被实测证明无效，主文档里继续保留具体命令仍会诱发模型顺手执行，因此否决。
- **把 `/go` 与 `bus` 合并为单一技能**：会混淆 L0 纯路由总控（`Bus Dispatcher`）与 L1 工程决策官（`Go Commander`）的上下文边界，导致总线主对话被单条业务的架构讨论与 Grill 撑爆，因此否决。
