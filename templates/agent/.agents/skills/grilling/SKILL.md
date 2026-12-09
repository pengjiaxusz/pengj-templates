---
name: grilling
description: >-
{%- if options["skill_lang"] == "en" %}
  Grill the user relentlessly about a plan, decision, or idea. Use when the user wants to stress-test their thinking, or uses any 'grill' trigger phrases.
{%- else %}
  围绕某个计划、决策或想法对用户进行持续追问。当用户希望压力测试自己的思考或使用任何 'grill' 触发短语时使用。
{%- endif %}
---

{% if options["skill_lang"] == "en" -%}
Interview the user relentlessly until you reach a shared understanding. Map this as a **design tree**: every decision branches into the decisions that hang off it.

Work the tree in **rounds**. The **frontier** is every decision whose prerequisites are already settled: the questions you can ask _now_ without guessing at answers you haven't heard yet. Ask the whole frontier in one round: number each question and give your recommended answer. Then wait for the user's answers before the next round.

Format a round like so:

```
❓ **Q1** - **<question title>**: <question body, might be multiple paragraphs, including multiple choices>

➡️ <your recommended answer>

---

❓ **Q2** - **<question title>**: <question body, might be multiple paragraphs, including multiple choices>

➡️ <your recommended answer>
```

Word each question so "yes" accepts your recommended answer.

Each round the user answers reshapes the tree: settled decisions push the frontier outward and unblock questions that depended on them. Recompute the frontier and ask the next round. A question whose answer depends on another question still open in this round belongs to a _later_ round, not this one.

Finding _facts_ is your job, never the user's. When a frontier question needs a fact from the environment (filesystem, tools, etc.), dispatch a sub-agent with a fresh context window to find it; don't ask the user for anything you could look up yourself. Don't block on it: a running exploration is an unsettled prerequisite, so only the questions downstream of it wait for the sub-agent to report; ask the rest of the frontier now. The _decisions_ are the user's: put each to them and wait.

The session is done when the frontier is empty: every branch of the design tree visited, nothing left silently assumed. Do not act on it until the user confirms you have reached a shared understanding.

## Autopilot Adversarial Dual-Agent Mode (Griller Subagent ↔ Commander)

All interactive human-interview rules above remain unchanged for manual `/grill-me` invocations. When spawned as a fresh-context **Griller Subagent** under **`autopilot`**:
1. **Anti-Step-Bloat Batched Rounds (Never Ask One-by-One, Max 2–3 Rounds)**: Griller is **strictly forbidden** from asking single questions one at a time. Adopt a strict Staff Engineer posture, verify codebase facts directly first, and bundle **3–5 core unresolved branch questions** per round using the `❓ Q1 / ➡️` format—each carrying code evidence and a concrete recommended option. Commander MUST **never** drop into reading large source files to answer Grill; reply decisively via `send_message` using global context, closed Research/Prototype evidence, and ADR/GLOSSARY constraints, forcing convergence within at most **2–3 rounds**.
2. **Convergence Sentinel (`GRILL_CONVERGED`) & Decision Record**: As soon as no blocking ambiguities remain (within **2–3 rounds**), end the exchange by outputting the exact sentinel line `GRILL_CONVERGED` followed by a structured **Grill Decision Record**:
   ```markdown
   GRILL_CONVERGED

   ## Grill Decision Record
   - **Settled Decisions**: <bullet list of locked decisions + rationale>
   - **Rejected Options**: <options ruled out + evidence>
   - **ADR / GLOSSARY Updates**: <required doc/term updates, or None>
   - **Residual Constraints**: <guardrails / non-overlapping boundaries for `to-spec` & `to-tickets`>
   ```
3. **Human Escalation Boundary**: Never pause for routine engineering tradeoffs. Escalate to the human **only** if a question hits an `autopilot` hard circuit breaker (irreversible persistent/database data risk, external billing/credentials, or a pure subjective `S3` aesthetic call).
{%- else -%}
对用户进行持续追问，直至双方达成共识。将其映射为一棵**设计树（design tree）**：每个决策都会分支出依赖于它的后续决策。

按**轮次（rounds）**推进这棵树。**前沿（frontier）**是指前提条件已经确定、无需猜测未听取答案即可*立即*提问的所有决策。在一轮中一次性提出整个前沿的问题：为每个问题编号，并给出你的推荐答案。然后等待用户回答，再进入下一轮。

每轮格式如下：

```
❓ **Q1** - **<问题标题>**：<问题正文，可包含多段以及多个选项>

➡️ <你的推荐答案>

---

❓ **Q2** - **<问题标题>**：<问题正文，可包含多段以及多个选项>

➡️ <你的推荐答案>
```

措辞上尽量让用户只需回复“是/同意”即可采纳你的推荐答案。

用户每回答一轮，设计树都会随之重塑：已落定的决策会将前沿向外推进，解锁原本依赖于它的后续问题。重新计算前沿并提出下一轮问题。凡是答案依赖于本轮尚待解决的其他问题的问题，都应留到*后续*轮次，不要放在本轮。

查明*事实*是你的职责，而不是用户的。当某个前沿问题需要从环境（文件系统、工具等）中获取事实时，派发一个全新上下文窗口的 sub-agent 去查找；不要向用户询问你自己能查到的信息。同时不要阻塞：正在进行的探索属于未定前提，只有依赖该结果的下游问题才需等待 sub-agent 返回，其余前沿问题立即在本轮提出。*决策*属于用户：把每个决策交由用户拍板并等待回复。

当前沿为空时，会话结束：设计树上的每条分支都已遍历，没有任何内容被悄然假设。在用户确认双方已达成共识之前，不要擅自行动。

## Autopilot 对抗式双代理模式（Griller Subagent ↔ Commander）

手动调用 `/grill-me` 时，上文面向人类逐轮追问的全部规则保持不变。当在 **`autopilot`** 下以全新上下文 **Griller 子代理**身份被拉起时：
1. **防步数膨胀批量轮次制（严禁逐题单问，最多 2–3 轮强制收敛）**：Griller **严禁逐题单问**。必须以严苛 Staff Engineer 视角自行查实代码与文档事实，每轮沿用 `❓ Q1 / ➡️` 格式打包抛出 **3–5 个核心未决分支问题**（每题自带代码实证与明确推荐选项）；主代理（Commander）**严禁为了回答 Grill 下场读大段源码**，必须直接基于全局上下文、已关闭的 Research/Prototype 实证与 ADR/GLOSSARY 约束逐条果断作答，通过 `send_message` 回传给同一 Griller，并在最多 **2–3 轮**内强制收敛至 `GRILL_CONVERGED`。
2. **收口哨兵（`GRILL_CONVERGED`）与《拷打裁决纪要》**：在 **2–3 轮内**确认无阻断性歧义后，输出精确哨兵标记 `GRILL_CONVERGED` 及结构化**《拷打裁决纪要》**，直接喂给 `to-spec`：
   ```markdown
   GRILL_CONVERGED

   ## 拷打裁决纪要
   - **已决方案**：<逐条列出已锁定决策与依据>
   - **淘汰方案**：<已否决选项与实证理由>
   - **ADR / GLOSSARY 更新项**：<需同步的架构决策/术语，或无>
   - **残余约束**：<传递给 `to-spec` / `to-tickets` 的护栏与无交集边界>
   ```
3. **升级人类边界**：常规工程权衡一律由 Griller ↔ Commander 闭环消化，**仅**当问题命中 `autopilot` 硬熔断红线（不可逆持久化/数据库风险、外部付费/凭据、纯主观 `S3` 审美拍板）时才升级交由人类拍板。
{%- endif %}
