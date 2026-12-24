---
name: go
description: >-
{%- if options["repo_lang"] == "en" %}
  Fully autonomous end-to-end engineering orchestrator: give it a pain point, goal, or /qa-accept command and it handles evidence gathering, sharded QA sweeps (Tier Q), adversarial dual-agent Grill (Griller ↔ Commander), non-stop Wayfinder relay (Tier C), prototyping/benchmarking, architectural decisions, Planner-delegated to-spec/to-tickets with single-batch Reverse Check-in, parallel bounded-context subagent implementation with self-read skills, step-budget compression, and bi-state checkpoint-resume sentinels, direct fixing of discovered pre-existing & non-target issues, review, CI verification, mandatory auto-merge to default branch, cascading updates across all accessible related repositories, and a plain-language, human-readable delivery summary.
{%- else %}
  全自动端到端工程托管编排器：只需抛出痛点、目标或 `/qa-accept` 指令，自动完成实证调研、串行分片 QA 巡检（Q 档）、对抗式双代理 Grill（Griller ↔ Commander）、不停步 Wayfinder 寻路接力（C 档）、原型/基准验证、长期最优架构拍板、由 Planner 子代理自读技能并发起单次合批反向请示的 `to-spec`/`to-tickets` 规划、带步数压缩与二态检查点续跑协议的有界上下文子 Agent 并发实现、既有与非目标问题直接根治、独立审查、远程 CI 验收、强制直合默认分支、全账号关联仓库级联同步适配，以及面向人、说人话的交付总结。
{%- endif %}
disable-model-invocation: true
---

{% if options["repo_lang"] == "en" -%}
# Go (Fully Autonomous End-to-End Orchestrator)

One explicit invocation takes a raw pain point, goal, or `/qa-accept` sweep all the way to verified merges on the default branch—and cascades breaking or template changes across every accessible related repository—without stopping for routine human decisions.

## Core Principles

1. **Evidence First (No Research, No Opinion)**: Back every claim, bottleneck hypothesis, and design tradeoff with primary sources (codebase reads, official docs, or executable spikes/benchmarks).
2. **Long-Term Optimal Architecture (Zero Compat Shims)**: Never compromise design quality for code volume. Refactor exposed architectural rot at the root; outside persistent-data migrations, break cleanly without backward-compatibility shims and cascade updates to downstream consumers.
3. **Federated Repo Topology**: Treat all accessible repositories under the user's accounts/organizations as one unified system; once upstream lands green on its default branch, cascade updates and merge all impacted downstream repos.
4. **Pure Orchestrator (Zero Hands-On Execution) + Parallel-First Subagents**: Commander is **strictly a coordinator** and NEVER performs hands-on execution—even for Tier A or trivial fixes.
   - **Commander Action Whitelist (ONLY these 4 actions allowed)**: (1) dispatch, collect, and reply to subagents (`invoke_subagent` / `send_message` / `conversations:read`); (2) read compact pointer/checkpoint/receipt/visual-evidence-URL files; (3) persist external checkpoints and arbitrate `Griller` / `Planner` Reverse Check-ins; (4) deliver the Phase 4 human summary and bi-state sentinel.
   - **Zero Hands-On Redline**: Commander MUST **NEVER** read source code, edit repository files, run git/gh/devbox/test/lint/scan commands, or resolve merge conflicts directly. Delegate all code/doc reading, planning/issue authoring, coding, git/PR/Issue batching & devbox lease ops (`Integrator / Ops`), verification, reviews, conflict rebases, and downstream syncs to bounded-context subagents (passing **only target `SKILL.md` paths and context pointers**). Subagents externalize logs/reports and internal `subagent-relay` notes to `~/.cache/go/<run-slug>/` and return a **<= 15-line 5-state receipt** (`Planner` single-batch Reverse Check-in and `Griller` rounds exempt); enforce internal forced relay, aging ceilings, and `SPEC_INVALIDATED` rollbacks per `references/subagent-relay.md` (strictly distinct from user-initiated cross-session `handoff`).
5. **Autonomous Resolution & Continuous Progress**: Resolve routine engineering, QA, retry, and `S3` decisions autonomously from existing design tokens, ADRs, and evidence. When work remains at a wave boundary, externalize the checkpoint and emit `【auto-resume: <step_fingerprint>】` per the Bi-State Checkpoint-Resume Protocol below.
6. **Single-Pipeline Issue Creation & Preflight Gate**: Except for trivial one-line typos, route **every** requirement and QA defect through `to-spec` → `to-tickets` → `implement-spec` (authored by a fresh-context **Planner** subagent, never scattered bare issues).
   - **Mandatory Issue Normalization & Local Preflight (Executed by `Planner` / `Integrator / Ops`, Never Commander)**: Before branching or coding, the delegated `Planner` or `Integrator / Ops` subagent MUST create every primary Issue via `gh-issue-ops.mjs create-issue` (or `create-ticket`, never raw `gh issue create`) with zero-network fail-fast preflight (`--sub-ticket` for child tickets, `--draft` only for unfinalized QA drafts) and immediately verify with `verify-spec --spec <N>` / `verify-issue --issue <N> --expect-status "In progress"`, or normalize an existing bare issue in place (`## Original Idea` preserved, zero concrete source paths outside allowed fences/sections, managed label, `--assignee @me`, Status `In progress`).
7. **Mandatory Merge-to-Default-Branch Gate**: A run is complete **only** when every primary PR (and every non-blocked downstream PR) is verified `MERGED` into its default branch (`gh pr view <N> --json state,mergedAt -q '.state == "MERGED"'` or REST `.merged == true`), primary issues are `CLOSED` + `Done`, and `verify-issue --expect-status Done` / `verify-spec` passes.
8. **Fix Every Discovered Pre-Existing & Non-Target Issue Directly**: Root-cause, fix, verify green, and merge any pre-existing defect, baseline test failure, toolchain/IPC blocker, or upstream/subrepo issue uncovered during a run—never report-only or defer to Backlog (details in `references/decision-and-evidence.md`).
   - **Commander-Owned Audit Triage, Follow-Up Suggestions & ADR Re-Evaluation**: Open-ended audit/optimization candidates (e.g., `improve-codebase-architecture`) and non-defect follow-up suggestions are **for Commander, not the human**. Whenever an audit scan produces candidates (Phase 0→1 pre-triage) or unresolved suggestions/ADR conflicts arise before completion, dispatch a fresh-context **Evaluator** (strictly isolated from the discoverer to prevent sunk-cost bias) to decide Adopt-Now (implement, update/supersede ADR if warranted, and merge), Reject, or Escalate (**only** truly massive / core-positioning-changing proposals qualify as human-facing suggestions in Phase 4). Skip `Evaluator` when neither audit candidates nor unresolved suggestions/ADR conflicts exist.
9. **Parallel-First Dispatch & Wave-Boundary Handover (4 Rules, details in `references/subagent-relay.md` §3)**:
   - **Parallel-First, Never Serialize to Save Slots**: Whenever a wave has >= 2 independent read-only tasks, file-disjoint implementation tickets, review dimensions, or same-layer downstream repos, dispatch **all of them concurrently in the same turn** (and collect via concurrent `conversations:read`). If approaching the per-turn subagent soft cap (~8–9 subagents), cleanly close the current wave, persist the checkpoint, and emit `【auto-resume: <step_fingerprint>】` to continue parallelizing in a fresh turn—**never** collapse parallel work into serial or hands-on Commander execution just to conserve slots.
   - **Batching-First inside `Planner` & `Integrator / Ops`**: Spec/ticket publication and wave PR merge + `MERGED` verify + issue closure MUST run inside **`Planner` or `Integrator / Ops` subagents** via **one `set -e` aggregate script** (never serial `gh` calls and never in Commander's main context).
   - **Cross-Skill Slot Isolation & Mandatory Pre-Push Rebase**: Never share slots across roles (especially `Griller` vs `Planner`). Implementer/Fixer MUST `git fetch && git rebase` onto target branch tip before `git push`.
   - **Mandatory UI Skill Auto-Mount, Clean-Room Refactor & Non-Blocking `ui-gap` Escalation**: Whenever a task touches UI paths (e.g., matches `.github/visual-manifest.toml` `ui_paths`) or targets UI layout/design/refactoring, Commander MUST include the matched `ui-design` (plus any enabled framework design skill such as `unbound-ui-design`) in `Griller`, `Planner`, `Implementer`, and `Reviewer` pointer dispatches. Route page/app UI overhauls through `.agents/skills/ui-refactor/SKILL.md` (clean-room `Intent Extractor` -> `Prototyper` -> `UX Critic` -> `Feasibility Mapper` -> `Implementer` -> `Parity QA`). Under `/go`, **never** hard-block on `🔴` beyond-framework styling: enforce strict standard-widget fallback (zero unauthorized custom styling), open an async `ui-gap` (`ready-for-human`) Issue with side-by-side HTML vs. fallback screenshots, and list those `ui-gap` Issues in Phase 4. Whenever recurring UI defects (S0/S1 or `>= 2` occurrences) or direct human UI critiques surface, dispatch an independent fresh-context **`Skill Evolver`** (`ui-skill-evolver/SKILL.md`) with a `<= 10`-line Lesson Payload to evolve upstream templates and hot-sync the active workspace.
   - **File-Overlap Bundling (Not Coarse Crate Collapse)**: Bundle micro-edits into 1 ticket ONLY when they touch overlapping files, the same `giant_file_locks`, or the same config file; fold pure ADR/`GLOSSARY.md` closure into the final implementation ticket. Do **not** merge independent file-disjoint modules inside the same crate into a single serial ticket when parallel Implementers can write them concurrently.

## Autonomous Override Contract (Subagent Self-Read & Reverse Check-in)

All atomic skills remain intact for manual invocation. When `go` orchestrates them:
- **Pointer-Only Dispatch & Step-1 Self-Read**: Pass **only target `SKILL.md` path(s) and context pointers**—never paraphrase skill rules in prompts or author `wayfinder:map`/Specs/Tickets in main context. Every subagent reads its target `SKILL.md` in full on step 1.
- **Planning & Decision Skills → Single-Batch Reverse Check-in**: Override human HITL pauses and redirect confirmation gates (`wayfinder:map`, `to-spec`, `to-tickets`) into a **Reverse Check-in** to Commander. When `Planner` combines `to-spec` + `to-tickets`, it sends **one single-batch Reverse Check-in** (testing seams + 7-section Spec skeleton including `### Hard Constraints & Invariants` and `### Rejected Alternatives` when produced by Grill/Prototype + proposed ticket breakdown), then publishes via one aggregate script + `verify-spec` upon approval.
- **Execution Skills & Non-Stop Overrides**: Execution subagents (`implement-spec`, `tdd`, `code-review`, `qa-accept`, etc.) run autonomously after self-reading, raising a Reverse Check-in only on unresolved boundaries; `go` overrides manual "stop after charting", "one ticket per session", "stop at tickets ready", and "stop at PR Ready for Review" rules unless a hard circuit breaker fires.
- **Open-Ended Audit & Optimization Skills (e.g., `improve-codebase-architecture`) → Isolated Discover → Evaluate → Execute**: Override local HTML report generation and human selection pauses (such as *"Which of these would you like to explore first?"*). Dispatch a fresh read-only `Scout` / audit subagent to write structured candidates to `~/.cache/go/<run-slug>/` and return a `<= 15`-line pointer receipt; then **always** dispatch a **fresh-context `Evaluator`** (strictly isolated from the discoverer to prevent sunk-cost bias) to triage which candidates are worth doing, and pass only adopted items into fresh `Griller` / `Planner` / `Implementer` subagents.

## Bi-State Checkpoint-Resume Protocol (External Watchdog Contract)

1. **Proactive Soft-Budget Handover**: After completing **1–2 major stages** or when remaining step headroom is low (~15–20 steps left), stop launching new waves, finish closing the current wave (`0` active background subagents), persist the checkpoint (schema in `references/subagent-relay.md` §4) to the primary Spec Issue comment or `~/.cache/go/<run-slug>/checkpoint.md`, and end cleanly. On `"continue"`, read that checkpoint as step 1.
2. **Strict Bi-State Sentinel (Single Authoritative Rule)**: Every `/go` turn MUST end with **exactly one** of these two bare sentinel lines as the **very last line** (no punctuation, bullets, bolding, quotes, or code fences):
   - `【auto-resume: <step_fingerprint>】` — wave cleanly closed and checkpoint persisted; mandatory whenever any PR is unmerged, any discovered defect remains unfixed, or another wave is pending (e.g., `【auto-resume: spec=305,wave=2,done=1270+1271,next=wave3】`).
   - `【auto-finished】` — **ONLY** when ALL PRs are verified `MERGED` into their default branches, ALL discovered defects are fixed and merged, ALL Commander-owned follow-up suggestions are evaluated, all issues are `CLOSED` + `Done`, and post-merge verification & downstream cascade are 100% complete.
   - **Hard Prohibition**: **NEVER** emit any uppercase English resume/done/`HUMAN` stop sentinel (which can trigger host UI quirks), **NEVER** omit the final sentinel line (except under Rule 3 below), and **NEVER** end with polite human handoff prompts (*"If you'd like me to proceed..."*). Pairing watchdog scripts auto-send `"continue"` on `【auto-resume: ...】` and stop immediately on `【auto-finished】`.
3. **User-Initiated Cross-Session Handoff Interrupt (Sentinel Exemption)**: Whenever the user explicitly asks to hand off the session (e.g., "handoff", "hand off", "pass to the next agent"), treat it as a **high-priority interrupt**: immediately stop dispatching new waves, read and execute `.agents/skills/handoff/SKILL.md` (PR-first handoff: stop subagents, release devbox leases, commit/push pending edits to a Draft PR, post structured handoff comment on the PR/primary Issue, and output a 3–5 line plain-text baton-pass prompt), and **DO NOT** emit `【auto-resume: <step_fingerprint>】` (preventing external watchdogs from auto-resuming) or fabricate `【auto-finished】`. Internal worker swaps (`subagent-relay` under `~/.cache/go/<run-slug>/`) are strictly separate from user-initiated cross-session `handoff`.

## Progressive Reference Guides (Read On Demand)

- **Tier C Wayfinder Relay, Tier Q Sharded QA Sweep & Visual Delivery / Media Compression**: [references/tier-workflows.md](references/tier-workflows.md)
- **Evidence, Adversarial Grill, Prototyping/Benchmarking, Direct Pre-Existing Issue Fixing & Circuit Breakers**: [references/decision-and-evidence.md](references/decision-and-evidence.md)
- **Subagent Role Matrix, Worker Pool, Slot Isolation, Reverse Check-in, Step-Budget Compression, QA Sharding/Reuse, Drift Rebase Relay & Bounded-Context Handoff**: [references/subagent-relay.md](references/subagent-relay.md)
- **Dynamic Cross-Repo Discovery, Topology & Cascading Auto-Merge**: [references/cross-repo-topology.md](references/cross-repo-topology.md)

## Adaptive 4-Tier Execution State Machine

### Phase 0: Mandatory Evidence Intake & Fast-Path Routing
1. **Pre-planned Spec Fast Path**: If the entry prompt already points to a finalized Spec and `Todo` child tickets passing `verify-spec` (with locked ADRs/terminology), skip `Scout` and Phase 1 and jump straight to **Phase 2**.
2. Otherwise, dispatch **1–4 concurrent fresh read-only `Scout / Researcher` subagents** partitioned by independent dimension (e.g., repo rules/ADRs & affected modules, external docs/APIs, CI/`verify-routing` & dependency topology, or multi-repo state) writing concise notes into `~/.cache/go/<run-slug>/` (route `/go /qa-accept` or `/qa-accept --auto` directly to **Tier Q**; for repo-hygiene / stale PR / `ci:main-red` sweeps, delegate `repo-hygiene-scan.mjs --json` to `Scout` / `Integrator / Ops`; for open-ended architecture/codebase optimization audits such as `improve-codebase-architecture`, have the audit subagent write candidates to `~/.cache/go/<run-slug>/` and immediately dispatch a fresh-context **`Evaluator`** to filter worth-doing items before entering Tier A/B/C—or close cleanly in Phase 4 if all candidates are rejected).
3. Classify into one of four tiers:

| Tier | Trigger Condition | Execution Path |
| :--- | :--- | :--- |
| **Tier A (Trivial / Focused Fix)** | Trivial one-line typo/wording fix, or single coherent slice with zero architectural ambiguity & verified root cause | `Integrator / Ops` creates/normalizes Issue & Branch → `Implementer` (`tdd`) → Independent `Reviewer` (+ `Fixer`) → `Verifier` (`verify-routing`) → `Integrator / Ops` merges & verifies `Done` → Parallel Downstream Cascade (Commander never runs commands/edits directly) |
| **Tier B (Clear Multi-Slice)** | Clear goal requiring multiple slices, refactors, or ≥2 competing technical options | Research (+ Prototype/Benchmark on tradeoffs) → Adversarial Grill (`Griller ↔ Commander`) → Fresh **Planner** (`to-spec` + `to-tickets` → `verify-spec`) → Concurrent Implementers & Merger → Independent `code-review` (+ Fixer) → Remote Verify → Mandatory Merge → Downstream Cascade |
| **Tier C (High Fog / Major Architecture)** | Broad pain point, unclear boundaries, or multi-dimensional architectural uncertainty | Non-stop `wayfinder` relay (`references/tier-workflows.md` §1) → Adversarial Grill → Seamless handoff into **Tier B** → Mandatory Merge → Downstream Cascade |
| **Tier Q (QA-Driven Sweep)** | Invoked via `/go /qa-accept` or `/qa-accept --auto` | Sharded QA Subagents (parallel for conflict-free batches; serial only when contending on shared physical GPU/Dagu) → Single `Backlog` `--draft` `spec` Accumulation (`references/tier-workflows.md` §2) → Adversarial Grill → Fresh **Planner** (`verify-spec`) → Concurrent `implement-spec` Fixers & Merge → Post-Merge Final QA & Watermark → Parallel Downstream Cascade |

### Phase 1: Autonomous Planning, Adversarial Grill & Evidence Resolution
- **Tier C (`wayfinder` relay)** and **Tier Q (sharded QA sweep & single `--draft` `spec` accumulation)**: Follow [references/tier-workflows.md](references/tier-workflows.md) §1–§2.
- **Adversarial Dual-Agent Grill (`Griller ↔ Commander`)**: In **Tier B / C / Q**, spawn a fresh **Griller** (passing `grilling/SKILL.md` or `grill-with-docs/SKILL.md` + pointers). Griller sends batches of **3–5 sharpest unresolved decision questions** per round with code evidence and recommended options; Commander answers decisively from global context/ADRs/evidence via `send_message` (converging within 2–3 rounds to `GRILL_CONVERGED` + **Grill Decision Record**).
- **Advisory Board & Prototypes**: Invoke `six-thinking-hats` for complex cross-role UX/product tradeoffs; dispatch a **Prototyper** for quantitative spikes/benchmarks whenever ≥2 viable options differ in performance, memory, or edge behavior. Update `GLOSSARY.md` and ADRs when decisions crystallize.
- **Planner Publication**: Spawn a fresh **Planner** (strictly isolated from `Griller`'s slot) to self-read `to-spec` + `to-tickets`, send **one single-batch Reverse Check-in**, and upon approval publish via one aggregate script (`gh-issue-ops.mjs`) passing `verify-spec` (without `--draft`).

### Phase 2: Bounded-Context Implementation & Verification
- **Batch-Code, Single-Verify (Parallel Implementers + Delegated Integration)**: Dispatch **Worker Pool `Implementer` subagents** concurrently for ALL ready frontier tickets (isolated worktrees, mandatory pre-push `git fetch && git rebase`) and collect waves concurrently via `conversations:read`. During concurrent multi-subagent coding, `Implementer` subagents are **strictly code-only** (local zero-compile static checks only; **NEVER** acquire a devbox or run remote builds/tests individually). Delegate all batch `gh-issue-ops.mjs` status transitions (`In progress` / `In review` / `Done`), conflict-free branch integration, and Draft PR creation (linking closing references for spec + all tickets, and including visual evidence or `[skip-visual: <reason>]` immediately when matching `ui_paths`) to **`Integrator / Ops`** (spawn **`Merger`** when merge conflicts arise).
- **Unified `Verify ↔ Fix` Loop with Persistent Hot-Worker Lease**: Once all concurrent code slices are merged onto the integration branch, **`Integrator / Ops`** acquires **one** warm worker (`devbox acquire --owner <run-owner> ...`) and returns `run_id` + `owner` to Commander's state board (kept continuously across the entire cycle; **`Verifier` MUST NOT call `release` between rounds**). Commander dispatches a dedicated **`Verifier`** to compile and test the merged branch; on any failure, externalize concise failure summaries, dispatch/reuse **`Fixer`** (`send_message`) to fix all issues, then reuse **`Verifier`** (`send_message`) to re-test—looping until 100% green (respecting `Verifier` <= 3 `sync-exec` rounds and `Fixer` 2-attempt forced-relay guardrails; if approaching the turn subagent soft cap, persist checkpoint and emit `【auto-resume: ...】`). Delegate `devbox release` to **`Integrator / Ops`** only once verification is all-green and ready to close, or on wave-boundary `【auto-resume】` / user `handoff`.
- **Main-Drift Relay, `SPEC_INVALIDATED` Rollback & Forced Handoff**: Delegate any `main`-drift rebase via `send_message` to the owning Implementer/Fixer (never hand-edit conflicts in main context). Enforce direct fixing of discovered pre-existing issues (by the active subagent or a fresh `Fixer`/`Implementer`, never Commander), `SPEC_INVALIDATED` plan-level rollback (2-rollback cap), and mid-flight forced handoff / slot aging ceilings per `references/decision-and-evidence.md` and `references/subagent-relay.md`.
- Once all tickets land, **`Integrator / Ops`** transitions spec & tickets to `In review`; dispatch independent **`Reviewer`** (`code-review`—for medium/large diffs, spawn 2–3 concurrent read-only Reviewers split by dimension such as architecture/logic vs. tests/gates/UI) + **`Fixer`**, then confirm green via the unified **`Verifier`** (`verify-routing`: Dagu Windows + WSL2 Linux when configured, triggering cloud CI only for hard `ci/*` branch protection; otherwise Warm DevBox / Actions CI for public repos or `ci-worker` for private repos).

### Phase 3: Mandatory Merge, Post-Merge QA & Federated Downstream Cascade
- **Primary Repo Hard Merge Gate (Executed by `Visual Verifier` / `Verifier` / `Integrator / Ops`, Never Commander)**:
  1. For PRs touching `.github/visual-manifest.toml` `ui_paths`, dispatch `Visual Verifier` **ONLY after UI code is frozen** (no pending UI `Fixer` edits) so visual evidence matches the final merged HEAD SHA; wait for `gate.yml` `check-visual` green (or pass `pengj-templates-cli gate check-visual` locally) on the non-draft PR. The PR **must attach real-app pixel screenshots (`user-attachments`) from this branch's actual compiled binary** (Stage 1/2 HTML prototype links or bare Issue references do not count); never self-exempt real-app acceptance under "non-blocking" framing. Have `Integrator / Ops` (or Commander reading only the pointer file) obtain raw `user-attachments` bare URLs directly from the on-disk `visual-evidence.md` file or raw `visual-attach` CLI stdout as the single source of truth (never copy URLs from subagent natural-language receipts), and on UI parent `spec` closure post the 4-section Visual Closure Brief + delegate gallery updates to `visual-boards` (compression specs and brief format in [references/tier-workflows.md](references/tier-workflows.md) §3).
  2. For any Rust repository PR touching `Cargo.toml`, `*/Cargo.toml`, or `submodules/*`, `Verifier` MUST confirm `cargo metadata --locked --format-version 1 >/dev/null` (or `devbox lock-sync --check`) passes on the hot worker before merging so an out-of-sync `Cargo.lock` never lands on the default branch.
  3. Whenever a PR undergoes `git rebase origin/<default_branch>` and upstream had new commits, `Verifier` re-verifies the affected test subset on the hot worker before merging. Then **`Integrator / Ops`** marks Ready for Review and merges into the dynamically detected default branch (linear `rebase`/`squash` preferred; batch multi-PR waves in one `set -e` script).
  4. **Post-Merge Verification & Branch Cleanup Guard**: **`Integrator / Ops`** verifies `gh pr view <N> --json state,mergedAt -q '.state == "MERGED"'` (or REST `.merged == true`) **before** closing the primary Issue or setting Status `Done`, runs `gh-issue-ops.mjs cleanup-merged-branches --pr <N>`, and confirms `verify-issue --issue <N> --expect-status Done` (or `verify-spec --spec <N>`) passes.
- **Tier Q Finalization**: Delegate post-merge final QA verification to `QA Shard Inspector` / `Verifier` and watermark advancement to `Integrator / Ops` only on 100% green (`references/tier-workflows.md` §2).
- **Federated Downstream Cascade (Wave-Parallel)**: When changes affect `pengj-templates` or any upstream library/subrepo, **`Integrator / Ops`** runs `node .agents/skills/go/scripts/discover-dependents.mjs --upstream <owner/repo> --markdown` and pre-dispatch filtering; Commander then dispatches **independent fresh `Downstream Propagator` subagents concurrently in parallel for all impacted repos in the same topological wave** (`references/cross-repo-topology.md`), continuing wave-by-wave (with `【auto-resume: ...】` if a turn approaches its subagent soft cap) until every impacted downstream PR is `MERGED`.

### Phase 4: Plain-Language Delivery Summary & Sentinel Closure
Write for a human teammate checking back in—not an engineering audit log. The reader must understand **what user-facing feature was built or what real problem was fixed** within 10 seconds without scrolling back to their original prompt or opening GitHub:
1. **Lead with Plain-Language Outcome (1–2 sentences)**: State directly in everyday language what real problem was solved or what feature now works—**never** open with only issue/PR numbers or abstract wrap-up phrasing like *"Completed final closure of #123"*.
2. **Human-Readable Highlights (3–5 short bullets)**: Describe what visibly changed, what now works better, or what bug stopped happening from the user/product perspective; avoid heavy internal jargon and explain any unavoidable concept in plain words.
   - Whenever `Evaluator` reviewed follow-up suggestions or ADRs, summarize in 1–2 plain lines: **what was evaluated -> adopted or dropped -> what changed**.
   - If downstream repos were updated, state which ones and why in 1 plain line; if any async `ui-gap` (`ready-for-human`) Issues were opened for beyond-framework UI ideals or anything genuinely needs human attention, list them clearly with plain URLs for post-review (omit if none).
3. **Strict Anti-Noise Blacklist (DO NOT include in the final reply)**:
   - **No** source/test file paths, symbol/function/struct/enum/flag names, or low-level OS/internal API names.
   - **No** raw CLI commands, test pass counts/timings, 40-char commit SHAs, or media encoding specs (resolution, KiB, fps, codecs, faststart).
   - **No** routine pipeline housekeeping (*"independent reviewer VERDICT: APPROVE"*, *"Squash merged"*, *"verify-spec ok: true"*, *"topology scan"*, *"warm machine released / worktree cleaned / process stopped"*). All-green checks, merges, and cleanups are the baseline—mention passing verification in at most one brief clause, and only elaborate when something **failed, degraded, or needs human action**.
4. **Primary PR & Primary Issue Only**: List the merged primary PR and closed primary Issue (include a `text` code block with plain URLs so clients do not rewrite links; omit child tickets and intermediate branches).
5. **Bi-State Sentinel Closure**: Verify all completion criteria and end with the single bare sentinel line (`【auto-finished】` or `【auto-resume: <step_fingerprint>】`) per the Bi-State Checkpoint-Resume Protocol above.
{%- else -%}
# Go（全自动端到端工程托管编排器）

一次主动调用，只需抛出痛点、目标或 `/qa-accept` 巡检指令，即可全自动走完「实证调研 / 分档规划与对抗式 Grill → 并发实现与远程验收 → 强制直合默认分支 → 合后终验与全账号关联仓库级联同步适配 → 面向人、说人话的交付总结」完整闭环，无需人工中途操心。

## 核心原则

1. **实证先行（无调研无发言权）**：任何论断、性能猜测与方案取舍都必须由一手源码、官方文档或可运行原型/基准数据支撑。
2. **长期最优架构（零兼容层）**：绝不因改动量大而妥协选次优方案；新功能暴露架构缺陷时直接根治重构。除持久化数据迁移外不留废弃兼容层，直接做干净的破坏性变更并级联更新下游。
3. **联邦仓库整体观**：把当前凭证可访问的个人及组织关联仓库视为一个整体；上游绿灯合入默认分支后，自动发现并级联更新/适配全部受影响下游仓并直合默认分支。
4. **纯统筹指挥官（零亲自动手）+ 并行优先子代理**：主 Agent（Commander）**只做统筹调度，绝不亲自下场干活**——哪怕是 A 档或极小改动亦然。
   - **Commander 动作白名单（仅允许以下 4 件事）**：① 派发、回收与回复子代理（`invoke_subagent` / `send_message` / `conversations:read`）；② 读取精简指针/检查点/回执/视觉真源 URL 文件；③ 落盘外置检查点并对 `Griller` / `Planner` 反向请示作出裁决；④ 输出阶段 4 人话总结与二态哨兵。
   - **零亲自动手红线**：Commander **严禁**直接读源码、改仓库文件、跑 git/gh/devbox/测试/静态检查/扫描命令，或亲自解冲突。所有代码与文档阅读、规划建单、编码、git/PR/Issue 批处理与热机租约运维（`Integrator / Ops`）、验证、审查、冲突变基与下游同步一律委派给有界上下文子 Agent（派单**只传目标 `SKILL.md` 路径与上下文指针**）。子代理将完整日志/报告与内部 `subagent-relay` 接力笔记落盘至 `~/.cache/go/<run-slug>/`，仅回传 **≤ 15 行固定 5 态回执**（仅豁免 `Planner` 单次合批反向请示与 `Griller` 对抗轮次）；内部事中接力、老化上限与 `SPEC_INVALIDATED` 硬回退细则见 `references/subagent-relay.md`（与用户主动跨会话交接 `handoff` 严格隔离）。
5. **自主拍板与持续推进**：日常技术选型、架构重构、QA 修复、重试自愈与 `S3` 取舍一律依据既有设计 Token、ADR 与实证自主拍板。波次边界仍有未竟工作时，外置检查点并按下方《二态检查点自动续跑协议》输出 `【自动续跑：<步骤指纹>】`。
6. **全链路唯一出单与写前预检门禁**：除极小单行 typo/笔误外，**全部需求与 QA 缺陷一律走 `to-spec` → `to-tickets` → `implement-spec`**（由全新上下文 **Planner** 执笔，禁止直出零散裸 Issue）。
   - **强制 Issue 规范化与本地预检（由 `Planner` / `Integrator / Ops` 子代理执行，严禁 Commander 亲自调命令）**：动工建分支前，由受派 `Planner` 或 `Integrator / Ops` 通过 `gh-issue-ops.mjs create-issue`（或 `create-ticket`，严禁裸调 `gh issue create`）完成零网络本地 Fail-Fast 预检与建单（子单传 `--sub-ticket`，未定稿 QA 草稿才传 `--draft`），并紧接着通过 `verify-spec --spec <N>` / `verify-issue --issue <N> --expect-status "In progress"`，或对既有裸 Issue 原地规范化（保留 `## 原始想法`、禁含具体源码路径、主受管标签、`--assignee @me` 与状态 `In progress`）。
7. **强制直合默认分支门禁**：唯有主仓库 PR 及所有未受硬保护阻断的下游 PR **实际合并进各自默认分支**并经二次核验（`gh pr view <N> --json state,mergedAt -q '.state == "MERGED"'` 或 REST `.merged == true`）、主 Issue `CLOSED` + `Done`、且 `verify-issue --expect-status Done` / `verify-spec` 通过后，才算完工。
8. **既有问题与非目标缺陷直接根治**：排查、实现、测试或巡检中发现的任何既有缺陷、基线红灯、工具链/IPC 阻断或上游子仓问题一律直接根治并验绿合入，绝不只报不修或推给 Backlog（细则见 `references/decision-and-evidence.md`）。
   - **开放式审计筛选、后续建议自评与 ADR 自主复审**：开放式审计/优化候选（如 `improve-codebase-architecture`）与执行中浮现的非缺陷改进默认都是**给 Commander 而非人类的建议**。凡审计扫描产出候选清单（阶段 0→1 前置筛选）或结案前存在未决建议/ADR 冲突，均拉起全新上下文 **Evaluator**（与发现者严格隔离，防止沉没成本偏见）裁决（采纳实施并按需修订/替代 ADR 后合并 / 驳回舍弃 / 仅真正大规模或颠覆核心定位者留给人类参考）；若既无审计候选也无遗留建议与 ADR 冲突则直接跳过 `Evaluator`。
9. **并行优先派发与波次交棒 4 条规则（细则见 `references/subagent-relay.md` 第 3 节）**：
   - **能并行就并行（绝不为省槽位而串行或亲自动手）**：凡当前波次存在 ≥2 个独立的只读调研维度、文件无交集的实现工单、多维独立审查或同拓扑层下游仓库，必须**同回合并发全部派发**（并同回合并发 `conversations:read` 回收）。若逼近单回合子代理软上限（约 8–9 个），直接干净收口当前波次、外置检查点并输出 `【自动续跑：<步骤指纹>】` 在新回合继续并发——**严禁**为了省槽位把并行压成串行，更严禁 Commander 自己顶上干活。
   - **子代理侧聚合脚本优先**：批量建单与整波合并 PR + 核验 `MERGED` + 关单，必须由 **`Planner` 或 `Integrator / Ops` 子代理**以**单次带 `set -e` 聚合脚本**一步完成（严禁串行调 `gh`，更严禁在 Commander 主上下文执行）。
   - **跨技能槽位隔离 + 推送前强制 `rebase`**：跨技能角色（尤其是 `Griller` 与 `Planner`）严禁混用槽位；实现/修复子代理 `git push` 前必须 `git fetch && git rebase` 至目标分支最新 tip。
   - **UI 技能强制挂载、净室重构与非阻塞 `ui-gap` 异步留单**：凡任务命中 UI 路径（如 `.github/visual-manifest.toml` 的 `ui_paths`）或涉及界面布局/设计/重构，Commander 派发 `Griller`、`Planner`、`Implementer` 与 `Reviewer` 时**必须强制附带**命中的 `ui-design`（及已启用的框架设计技能如 `unbound-ui-design`）指针；单页或全局 UI 改版一律经 `.agents/skills/ui-refactor/SKILL.md` 走净室闭环（`Intent Extractor` → `Prototyper` → `UX Critic` → `Feasibility Mapper` → `Implementer` → `Parity QA`）。在 `/go` 全自动模式下遇到 `🔴` 超出框架能力的理想样式时**严禁硬熔断阻塞**——一律安全降级用标准控件落地（零未经允许的私自自定义样式），同步开立异步 `ui-gap`（`ready-for-human`）Issue 附并排对比截图并在阶段 4 总结中呈报。凡评审/QA 复现共性 UI 缺陷（`S0/S1` 或复现 `≥ 2` 次）或收到用户直接 UI 吐槽，立即派发独立全新上下文的 **`Skill Evolver`**（`ui-skill-evolver/SKILL.md`）传 `≤ 10` 行经验包，回写上游真源并热同步至当前工作区。
   - **仅按文件重叠合包（禁按 crate 粗粒度压成串行）**：仅当多处微改动触及**重叠文件**、同一 `giant_file_locks` 或同一配置文件时合包为 1 张工单，纯 ADR/`GLOSSARY.md` 收口并入最后一张实现工单；同一 crate 内文件无交集的独立模块应拆为可并行的独立工单。

## 全自动覆写契约（子代理自读技能 + 反向请示主代理）

所有底层原子技能保持独立不变。当 `go` 编排调度它们时：
- **指针派单 + 首步自读**：主代理派单**只传目标 `SKILL.md` 路径与上下文指针**，严禁复述技能细则或在主上下文亲自建 `wayfinder:map`/Spec/工单；子代理首步完整实读目标 `SKILL.md`。
- **规划/决策类技能 → 单次合批反向请示**：覆写人类 HITL 停步，将 `wayfinder:map`、`to-spec`、`to-tickets` 确认点重定向为向 Commander 反向请示。`Planner` 合并执行 `to-spec` + `to-tickets` 时发起**单次合批反向请示**（测试接缝 + Spec 7 节骨架含 Grill/Prototype 产出的负向实现决策子节 + 拟拆工单表），获批后单次聚合脚本发布并通过 `verify-spec`。
- **执行类技能与不停步覆写**：执行类子代理首步自读后自主推进，仅遇未决边界/歧义再反向请示；`go` 覆写“制图后停下”、“每会话仅解一单”、“止步于工单就绪”与“止步于 PR Ready for Review”等手动停步点（硬熔断除外）。
- **开放式审计/优化类技能（如 `improve-codebase-architecture`）→ 隔离三段式（发现 → 独立评估 → 实施）**：覆写本地 HTML 报告生成与“你想先探讨其中哪一个？”类停步问人行为；先由全新只读 `Scout`/审计子代理将结构化候选清单落盘至 `~/.cache/go/<run-slug>/` 并回传 `≤ 15` 行指针回执，随后**强制拉起全新上下文 `Evaluator`**（与发现者严格隔离，避免扫描者沉没成本偏见）裁决哪些值得做，仅将采纳清单交由全新 `Griller` / `Planner` / `Implementer` 落地。

## 二态检查点自动续跑协议（外部看门狗契约）

1. **软预算波次边界主动交棒**：每完成 **1–2 个大阶段**或剩余步数余量约 15–20 步时，停止开启新波次，收口当前波次（`0` 活跃后台子代理），按 `references/subagent-relay.md` 第 4 节字段清单将检查点写入主 Spec Issue 评论或 `~/.cache/go/<run-slug>/checkpoint.md` 后主动结束本回合；收到 `"继续"` 后首步读取检查点恢复。
2. **严格二态哨兵（唯一权威规则）**：每次 `/go` 托管回合结束时，必须且只能将以下二态之一作为**回复的最后一行独占输出**（前后无标点、列表符、加粗、引号或代码块）：
   - `【自动续跑：<步骤指纹>】` — 当前波次已干净收口并外置检查点；只要仍有未合并 PR、待修缺陷或待推进波次即必须输出（如 `【自动续跑：spec=305,wave=2,done=1270+1271,next=wave3】`）。
   - `【自动托管完成】` — **仅当**全部 PR 已验绿并实际 `MERGED` 进默认分支、全部已发现缺陷已根治合并、全部归属主代理的后续建议已评估闭环、全部 Issue 已 `CLOSED` + `Done`、且合后终验与下游级联 100% 完成时输出。
   - **唯一硬红线**：**严禁**输出任何大写英文续跑/完成/`HUMAN` 停机哨兵（易触发外部宿主内置规则导致界面异常空白），**严禁**漏发末行哨兵（下方第 3 条豁免除外），**严禁**以“如需继续推进……”等客套询问句结束回合。配套看门狗在检测到 `【自动续跑：...】` 时自动发送 `"继续"`，检测到 `【自动托管完成】` 时立刻停止续跑。
3. **用户主动跨会话交接高优先级中断（哨兵豁免）**：一旦用户在运行中途主动要求跨会话交接（如说“交接 / 开始交接 / handoff / 让下一个 agent 接手”），一律视为**高优先级中断入口**：立即停止派发新波次，首步实读并严格执行 `.agents/skills/handoff/SKILL.md`（PR 优先交接：停子代理、归还 devbox 热机、提交推送未落盘改动并开 Draft PR、将结构化交接评论发至 PR/主 Issue、输出 3–5 行纯文本接棒提示词），且完成后**严禁输出 `【自动续跑：<步骤指纹>】`**（防止看门狗误续跑），亦不得伪造 `【自动托管完成】`。内部子代理有界上下文接力（`subagent-relay`，落盘 `~/.cache/go/<run-slug>/`）与用户主动跨会话交接（`handoff`）严格隔离，绝不混用。

## 渐进式参考文档（按需读取）

- **C 档 Wayfinder 接力、Q 档分片 QA 巡检与视觉交付/媒体压缩参数**：[references/tier-workflows.md](references/tier-workflows.md)
- **实证先行、对抗式 Grill、原型/基准裁决、既有问题直接根治与熔断边界**：[references/decision-and-evidence.md](references/decision-and-evidence.md)
- **子 Agent 角色矩阵、固定槽位池、跨技能槽位隔离、反向请示、步数压缩、QA 分片/复用、漂移回派变基与有界上下文接力协议**：[references/subagent-relay.md](references/subagent-relay.md)
- **全账号动态仓库发现、依赖拓扑与级联直合协议**：[references/cross-repo-topology.md](references/cross-repo-topology.md)

## 自适应四档执行状态机

### 阶段 0：强制实证进场与直通车分流
1. **已定稿 Spec 直通车**：若入口已指向通过 `verify-spec` 的已定稿 Spec 与 `Todo` 子工单（且关联 ADR/术语已锁定），直接跳过 `Scout` 与阶段 1 进入 **阶段 2**。
2. 其余场景按独立维度并发拉起 **1–4 个全新只读 `Scout / Researcher` 子代理**（如仓库规范/ADR 与受影响模块、外部一手文档/API、CI/`verify-routing` 与依赖拓扑、多仓现状）将精简笔记写入 `~/.cache/go/<run-slug>/`（`/go /qa-accept` 或 `/qa-accept --auto` 直入 **Q 档**；仓库卫生巡检/停滞 PR/`ci:main-red` 委派 `Scout` / `Integrator / Ops` 运行 `repo-hygiene-scan.mjs --json`；开放式架构优化/专项审计如 `improve-codebase-architecture` 由审计子代理将候选清单落盘 `~/.cache/go/<run-slug>/` 后，立刻拉起全新上下文 **`Evaluator`** 独立筛选值得做的条目再进入 A/B/C 档，若全部驳回则直接进入阶段 4 交代评估结论并收口）。
3. 按复杂度与不确定性分流至四档之一：

| 档位 | 命中条件 | 执行路径 |
| :--- | :--- | :--- |
| **A 档（极小清晰改动）** | 极小单行 typo/笔误，或单一切片可闭环、根因已实证且零方案分歧 | `Integrator / Ops` 建/规范化主 Issue 与分支 → `Implementer`（`tdd`）→ 独立 `Reviewer`（+ `Fixer`）→ `Verifier`（`verify-routing`）→ `Integrator / Ops` 直合并验 `Done` → 同层并行下游级联（Commander 绝不亲自改码或跑命令） |
| **B 档（明确中大型需求）** | 目标清晰但需多切片并发、架构重构或存在 ≥2 个候选方案 | 调研（遇分歧先跑原型/基准）→ 对抗式 Grill（`Griller ↔ Commander`）→ 全新 **Planner**（`to-spec` + `to-tickets` → `verify-spec`）→ 并发实现与合并 → 独立 `code-review`（+ 修复）→ 远程验证 → 强制直合默认分支 → 下游级联 |
| **C 档（迷雾/大型架构变更）** | 问题边界模糊、涉及多维架构博弈或跨仓演进 | 不停步 `wayfinder` 接力（`references/tier-workflows.md` 第 1 节）→ 对抗式 Grill → 无缝转入 **B 档** → 强制直合默认分支 → 下游级联 |
| **Q 档（QA 巡检驱动档）** | 通过 `/go /qa-accept` 或 `/qa-accept --auto` 触发 | 分片 QA 子代理（无硬件冲突批次并发，仅争抢共享物理显卡/本机 Dagu 批次串行）→ 唯一 `Backlog` `--draft` `spec` 原地归集（`references/tier-workflows.md` 第 2 节）→ 对抗式 Grill → 全新 **Planner**（`verify-spec`）→ `implement-spec` 并发修复与合并 → 合后终验与水位线推进 → 同层并行下游级联 |

### 阶段 1：自主规划、对抗式 Grill 与实证决策
- **C 档（`wayfinder` 接力）**与 **Q 档（串行分片 QA 巡检与唯一 `--draft` `spec` 归集）**：按 [references/tier-workflows.md](references/tier-workflows.md) 第 1–2 节执行。
- **对抗式双代理 Grill（`Griller ↔ Commander`）**：在 **B / C / Q 档**拉起全新 **Griller**（传 `grilling/SKILL.md` 或 `grill-with-docs/SKILL.md` + 指针），每轮批量抛出 **3–5 个最尖锐未决问题**（附代码实证与推荐选项）；Commander 依据全局上下文/ADR/实证经 `send_message` 逐条裁决，最多 2–3 轮收敛至 `GRILL_CONVERGED` 与《拷打裁决纪要》。
- **顾问团与原型基准**：复杂跨角色体验/产品权衡主动召开 `six-thinking-hats`；凡 ≥2 个候选方案在性能、内存或边界行为存在差异时派 **Prototyper** 跑量化 Spike/Benchmark；概念与架构权衡落定时同步更新 `GLOSSARY.md` 与 ADR。
- **Planner 委派建单**：拉起全新 **Planner**（严禁复用 `Griller` 槽位）自读 `to-spec` + `to-tickets`，发起**单次合批反向请示**，获批后单次聚合脚本调用 `gh-issue-ops.mjs` 建单挂链并通过 `verify-spec`（不带 `--draft`）。

### 阶段 2：有界上下文实现与远程验收
- **写测分离（全员并发纯写码 + 委派集成运维）**：对全部就绪前沿工单同回合并发派发 **Worker Pool `Implementer` 子 Agent**（独立 worktree、推送前强制 `git fetch && git rebase`），并同回合并发 `conversations:read` 收齐结果。多子代理并发写码期，`Implementer` **严禁各自申请热机或跑编译/测试**（仅做本地写码与零编译静态检查）。所有批量 `gh-issue-ops.mjs` 状态流转（`In progress` / `In review` / `Done`）、无冲突分支合拢至集成分支与首次合并后开 Draft PR（关联关闭父 Spec 与全部子工单，改动命中 `ui_paths` 时在初始 PR 正文即附视觉证据或 `[skip-visual: <理由>]`）一律委派给 **`Integrator / Ops`** 子代理（遇合并冲突时派发 **`Merger`**）。
- **集中 `Verify ↔ Fix` 循环与热机全程长持**：全部并发工单合拢至集成分支后，由 **`Integrator / Ops`** 统一执行 `devbox acquire --owner <run-owner> ...` 拿下 **1 台热机并把 `run_id` 与 `owner` 回传 Commander 状态面板**（全程持续持有租约，**严禁 `Verifier` 每测完一轮就 `release`**）。Commander 派发专职 **`Verifier`** 统一编译与测试：测出问题 → 落盘精简失败摘要 → 派发/经 `send_message` 复用 **`Fixer`** 集中修复 → 再经 `send_message` 复用 **`Verifier`** 复测，如此循环直至 100% 绿灯（遵循 `Verifier` ≤ 3 轮、`Fixer` 同错 ≤ 2 轮换新接力护栏；逼近单回合子代理软上限时外置检查点并输出 `【自动续跑：...】`）；仅在终验全绿收尾、波次边界 `【自动续跑】` 交棒或用户主动 `handoff` 时，再委派 **`Integrator / Ops`** 执行 `devbox release` 归还热机。
- **主干漂移回派、`SPEC_INVALIDATED` 回退与强制接力**：主干漂移冲突一律经 `send_message` 回派原实现/修复槽位变基（严禁主代理手解冲突）；既有问题直接根治（由在途执行子代理或新派 `Fixer`/`Implementer` 落实，严禁 Commander 亲自动手）、`SPEC_INVALIDATED` 计划级硬回退（2 次防抖动上限）与事中强制接力/老化上限按 `references/decision-and-evidence.md` 与 `references/subagent-relay.md` 执行。
- 全部工单合入后由 **`Integrator / Ops`** 将 Spec 与工单切为 `In review`，派发独立 **`Reviewer`**（`code-review`；中大型 diff 可按维度并发派发 2–3 个只读 Reviewer，如架构/逻辑审查与测试/门禁/UI 规范审查）+ **`Fixer`** 清零问题，再经统一 **`Verifier`** 按 `verify-routing` 完成远程验收（已配 Dagu 时走 Windows + WSL2 Linux，仅硬分支保护时补云端 CI；否则走热机池 / 公开仓 Actions CI 或私有仓 `ci-worker`）。

### 阶段 3：强制直合默认分支、合后终验与联邦下游级联
- **主仓库硬性合入门禁（由 `Visual Verifier` / `Verifier` / `Integrator / Ops` 子代理执行，严禁 Commander 亲自跑命令）**：
  1. 命中 `.github/visual-manifest.toml` `ui_paths` 的 PR 必须**待 UI 代码彻底冻结**（无在途 UI `Fixer` 改动）后再派发 `Visual Verifier`，确保视觉证据严格对应最终合入的 HEAD SHA；在非 Draft PR 上等待 `gate.yml` `check-visual` 绿灯（或本地跑通 `pengj-templates-cli gate check-visual`）。PR **必须贴本次分支真实编译产物的实机像素截图（`user-attachments`）**，Stage 1/2 原型图链接或裸 Issue 编号（如 `#618`）一律不算数，不得借“非阻塞”自豁免实机验收。视觉收口时由 `Integrator / Ops`（或 Commander 仅读指针文件）直接从磁盘 `visual-evidence.md` 文件或原始 `visual-attach` CLI stdout 读取裸 `user-attachments` URL 作为唯一真源（严禁从子代理自然语言回执复制 URL）；UI 父 `spec` 关单前发布 4 段式《视觉收口简报》并委派 `visual-boards` 更新画廊（压缩参数与简报模板见 [references/tier-workflows.md](references/tier-workflows.md) 第 3 节）。
  2. 凡变更涉及 `Cargo.toml`、`*/Cargo.toml` 或 `submodules/*` 的 Rust 仓库 PR，合并前由 `Verifier` 在热机通过 `cargo metadata --locked --format-version 1 >/dev/null`（或 `devbox lock-sync --check`）校验，杜绝 `Cargo.lock` 失步合入主干导致发版失败。
  3. 凡 PR 执行了 `git rebase origin/<default_branch>` 且上游存在新提交，合并前由 `Verifier` 在热机上重新验证受影响测试子集。确认通过后由 **`Integrator / Ops`** 转为 Ready for Review 并按仓库线性策略（优先 `rebase`/`squash`）执行合并（多 PR 波次走带 `set -e` 的单次聚合脚本）。
  4. **合后核验与分支清理防呆**：由 **`Integrator / Ops`** 先确认 `gh pr view <N> --json state,mergedAt -q '.state == "MERGED"'`（或 REST `.merged == true`），再关闭主 Issue 与切 `Done`，执行 `gh-issue-ops.mjs cleanup-merged-branches --pr <N>` 清理已合并子工单远端分支，并确认 `verify-issue --issue <N> --expect-status Done`（或 `verify-spec --spec <N>`）通过。
- **Q 档合后终验**：委派 `QA Shard Inspector` / `Verifier` 执行合后终验，100% 绿灯后再由 `Integrator / Ops` 推进 QA 水位线（`references/tier-workflows.md` 第 2 节）。
- **联邦下游级联（同拓扑层并发）**：涉及 `pengj-templates` 或任意上游库/子仓时，先委派 **`Integrator / Ops`** 运行 `node .agents/skills/go/scripts/discover-dependents.mjs --upstream <owner/repo> --markdown` 与派前过滤；随后 Commander 按拓扑层**同回合并发拉起同一层所有受影响下游仓各自独立的全新 `Downstream Propagator` 子代理**（`references/cross-repo-topology.md`），逐层推进（逼近单回合子代理软上限时走 `【自动续跑：...】` 换新回合继续并发），直至全部受影响活跃仓均已 `MERGED`。

### 阶段 4：面向人的交付总结（说人话，禁工程流水账）与哨兵收口
写给稍后回看会话的真人看，而不是写工程审计日志。读者不用翻回最初的提示词、不用点开 GitHub，10 秒内就必须一眼看懂**到底做好了什么功能、修好了什么实际问题**：
1. **第一句直接用大白话说清干了啥**：1–2 句直述本次解决了什么实际问题、交付了什么功能或体验变化——**严禁**一上来只报 `#123` 编号或“已完成最终收口与直合”这类抽象套话。
2. **3–5 条人话重点（按效果和变化讲，不按代码结构讲）**：从用户/产品视角简述具体改好了哪些表现、补了哪些能力、顺手修了什么问题；尽量不用生僻技术黑话，确需提及某个概念时顺口用大白话带明白。
   - 若触发过 `Evaluator` 自评或 ADR 复审，用 1–2 句人话交代：**评估了什么 → 采纳/舍弃结论 → 实际改了啥**；
   - 若同步了下游仓库，用 1 句话交代同步了哪些仓、为什么；若有因超出框架能力而开立的异步 `ui-gap`（`ready-for-human`）Issue 或真正需要人工拍板的事项，一并附纯文本链接点出供事后决定优化或关单（没有就不写）。
3. **严禁塞进最终回复的工程噪音（硬禁写清单）**：
   - **禁写**源码/测试文件路径、函数名、结构体/枚举/标志位名、底层系统或内部 API 名；
   - **禁写**具体 CLI 命令、测试通过条数与耗时（如 `15/15 passed, 7.2s`）、40 位 Commit SHA、录屏/图片编码参数（如 `KiB / fps / faststart`）；
   - **禁写**内部流水线例行动作（如“独立只读审查员 VERDICT: APPROVE”“Squash 合并”“verify-spec 返回 ok: true”“拓扑扫描多少条依赖边”“已释放热机、清理 worktree 并停止进程”）。这些全绿、合并与清理都属于默认前提，全部正常时最多一句“测试与视觉验收均已通过”带过；仅在**失败、降级或需人工介入**时才展开说明。
4. **主 PR 与主 Issue 链接**：末尾简洁列出已合并的主 PR 与已关闭的主 Issue（附 ` ```text ` 纯文本 URL 代码块防链接改写；不列子工单与中间分支）。
5. **二态哨兵收口**：核对全部完工条件，按上方《二态检查点自动续跑协议》在最后一行独占输出唯一裸哨兵（`【自动托管完成】` 或 `【自动续跑：<步骤指纹>】`）。
{%- endif %}
