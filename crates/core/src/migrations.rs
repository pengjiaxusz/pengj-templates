#[derive(Debug, Clone, serde::Serialize)]
pub struct MigrationNote {
    pub version: &'static str,
    pub summary: &'static str,
    pub action: &'static str,
}

pub const MIGRATIONS: &[MigrationNote] = &[
    MigrationNote {
        version: "0.67.0",
        summary: "commit.scopes 的语义从「空列表 = 放行所有 scope」反转为「拒绝优先的三态策略」：\
                  缺省或 [] 拒绝所有 scope，[\"*\"] 放行任意 scope，列表则收窄为白名单",
        action: "没有 scope 白名单的项目请在 .gate.toml 设 commit.scopes = [\"*\"] 恢复旧行为；\
                 已经维护白名单的项目无需改动，但请留意 .gate.toml 里的旧说明已过期",
    },
    MigrationNote {
        version: "0.73.0",
        summary: "agent 层的默认工作区链接从 2 条变 3 条（新增 `.workbuddy/skills` → `.agents/skills`），\
                  且 doctor 在 gate/agent 层项目里把「缺 pengj-templates-cli」从警告改判为错误——\
                  存量项目 update 后第一次跑 doctor 会报错，直到链接补齐",
        action: "跑一次 `just doctor --fix`（或 `pengj-templates-cli repo init --dir .`）补出链接；\
                 机器上没有 CLI 时先跑 `just doctor --install-cli`（或其提示里的安装命令），\
                 重开终端后再跑一次 doctor",
    },
    MigrationNote {
        version: "0.74.0",
        summary: "模板产物从项目根收敛到 `.pengj-templates/`：清单 `.pengj-templates.json` → \
                  `.pengj-templates/manifest.json`、门禁配置 `.gate.toml` → `.pengj-templates/gate.toml`、\
                  自检脚本 `scripts/doctor*` → `.pengj-templates/scripts/`、配方模块 `just/*.just` → \
                  `.pengj-templates/just/`。根目录只保留 `justfile` 与 `.githooks/`",
        action: "先 `git mv .pengj-templates.json .pengj-templates/manifest.json`，再跑 update：\
                 新版把其余产物写到新路径并删除根上的旧副本；根 `scripts/` 里项目自有的脚本留在原处。\
                 `.gate.toml` 的配置值要手工搬进 `.pengj-templates/gate.toml`（该文件归项目所有，\
                 update 只刷新说明块、不覆盖值），搬完删掉根上的旧文件再跑一次 update 清账本",
    },
    MigrationNote {
        version: "0.76.0",
        summary: "worktree 层的共享编译目录换了落点：从「平台数据目录下的独立目录」改为**主工作树的 \
                  `target/`**。`worktree target-dir` 的取值随之改变，`worktree check` 的 JSON 字段 \
                  `project_key` 被 `main_worktree` 取代",
        action: "模板侧无需手工改动，跑一次 update 刷新 worktree 配方与技能文案即可；解析 `worktree \
                 check --json` 的脚本要把 `project_key` 换成 `main_worktree`。旧的 \
                 `<平台数据目录>/pengj-templates/shared-target/` 是纯编译产物，确认各仓 `just wt-check` \
                 已指向项目内之后可直接删除。此后在主工作树里 `cargo clean` 会一并清掉所有工作树的\
                 中间产物",
    },
    MigrationNote {
        version: "0.81.0",
        summary: "bque 层不再产出 `.pengj-templates/just/bque.just`：`q-run` / `q-bench` / `queue-*` \
                  配方撤掉，根 justfile 托管块里的 bque import 随 update 一起消失（该包装只能转发命令，\
                  传不进 bque 自己的 `--cwd` / `--observer` / `--priority`）",
        action: "项目专属区里对 `just q-run` / `just q-bench` / `just queue-*` 的调用改成原生 \
                 `bque run -- <cmd>` / `bque bench -- <cmd>` / `bque status|clean|pause|resume`；\
                 环境自检改用 `just doctor`（common 层的 doctor 已含 bque 检测）。update 会删掉未被\
                 改动过的 bque.just，本地改过的会保留并报冲突",
    },
    MigrationNote {
        version: "0.81.0",
        summary: "`issue-sync` 不再是独立技能：它的脚本（`issue-pull.ps1` / `issue-push.ps1` / \
                  `issue-common.ps1`）、导出模板与说明文档并入基线技能 `patch-handoff`\
                  （`.agents/skills/patch-handoff/scripts/` 与 `references/issue-sync.md`），\
                  因此每个项目都拿得到，不必再单独勾选",
        action: "update 会删掉 `.agents/skills/issue-sync/` 整目录并从 manifest 的技能清单里清理该名字；\
                 项目里凡是引用旧路径的说明（`.agents/skills/issue-sync/scripts/issue-push.ps1` 等）\
                 改成 `.agents/skills/patch-handoff/scripts/`，其余调用参数与产物格式不变",
    },
    MigrationNote {
        version: "0.82.0",
        summary: "环境自检与钩子激活收编进 `pengj-templates-cli doctor`：`common` 层不再产出 \
                  `.pengj-templates/scripts/doctor.sh` / `doctor.ps1`，`gate` 层不再产出 \
                  `.githooks/install.sh` 与 `just gate-hooks-local` 配方，`--install-cli` 退役；\
                  根 `justfile` 的 `doctor` 配方合并为单条跨平台直调命令",
        action: "存量项目跑 `update` 会自动清理未改动过的 `doctor.sh` / `doctor.ps1` 与 \
                 `.githooks/install.sh`（本地改过的会保留并报冲突）；此后环境自检与初始化统一跑 \
                 `just doctor [--fix]` 或 `pengj-templates-cli doctor [--fix]`，单独激活钩子用 \
                 `pengj-templates-cli gate hooks install`，项目自定义检查继续放 \
                 `.pengj-templates/scripts/doctor.d/`",
    },
    MigrationNote {
        version: "0.90.0",
        summary: "`rust` / `rust-workspace` 层强制切换为 `cargo-nextest` 执行单元测试与集成测试\
                  （零回退，仅文档测试 `--doc` 保留 `cargo test`），新增 `.config/nextest.toml` 基线；\
                  `doctor` 将 `cargo-nextest` 纳入必查项（缺失即报错），并对根 `justfile`、\
                  `.pengj-templates/just/*.just` 及 `.github/workflows/*.yml` 中的裸 `cargo test` 发出警告",
        action: "运行 `pengj-templates-cli setup` 安装 0.9 系列预编译 `cargo-nextest`（不走 `cargo install` \
                 源码编译），再跑 `just doctor` 按提示将自定义 `justfile` 与 CI 工作流中的裸 `cargo test` \
                 改为 `cargo nextest run`（文档测试保留 `cargo test --doc`）",
    },
];

pub fn current_version() -> &'static str {
    env!("CARGO_PKG_VERSION")
}

fn parse_version(raw: &str) -> Option<(u64, u64, u64)> {
    let trimmed = raw.trim();
    let trimmed = trimmed.strip_prefix('v').unwrap_or(trimmed);
    let core = trimmed
        .split(['-', '+'])
        .next()
        .unwrap_or(trimmed)
        .to_string();
    let mut parts = core.split('.');
    let major = parts.next()?.parse().ok()?;
    let minor = parts.next().unwrap_or("0").parse().ok()?;
    let patch = parts.next().unwrap_or("0").parse().ok()?;
    Some((major, minor, patch))
}

pub fn notes_between(from: &str, to: &str) -> Vec<MigrationNote> {
    let (Some(from), Some(to)) = (parse_version(from), parse_version(to)) else {
        return Vec::new();
    };
    if from == to {
        return Vec::new();
    }
    let to = if to == (0, 1, 0) {
        (0, u64::MAX, u64::MAX)
    } else {
        to
    };
    if from >= to {
        return Vec::new();
    }
    MIGRATIONS
        .iter()
        .filter(|note| match parse_version(note.version) {
            Some(v) => v > from && v <= to,
            None => false,
        })
        .cloned()
        .collect()
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn parses_plain_and_prefixed_versions() {
        assert_eq!(parse_version("0.71.0"), Some((0, 71, 0)));
        assert_eq!(parse_version("v0.71.0"), Some((0, 71, 0)));
        assert_eq!(parse_version("0.18.0-beta.1"), Some((0, 18, 0)));
        assert_eq!(parse_version("1.2"), Some((1, 2, 0)));
        assert_eq!(parse_version("发布版"), None);
        assert_eq!(parse_version(""), None);
    }

    #[test]
    fn returns_notes_inside_the_interval_only() {
        let notes = notes_between("0.66.0", current_version());
        assert!(
            notes.iter().any(|n| n.version == "0.67.0"),
            "0.66 -> 当前 应包含 0.67.0 的破坏性变更: {notes:?}"
        );

        let after = notes_between("0.67.0", current_version());
        assert!(
            after.iter().all(|n| n.version != "0.67.0"),
            "区间是左开右闭，(from, to] 不含 from 本身"
        );
    }

    #[test]
    fn unknown_or_newer_versions_yield_nothing() {
        assert!(notes_between("不是版本号", current_version()).is_empty());
        assert!(notes_between(current_version(), current_version()).is_empty());
        assert!(notes_between("99.0.0", current_version()).is_empty());
    }

    #[test]
    fn table_is_well_formed() {
        let mut last = (0u64, 0u64, 0u64);
        for note in MIGRATIONS {
            let v = parse_version(note.version).unwrap_or_else(|| {
                panic!("迁移表里的版本 {} 不可解析", note.version);
            });
            assert!(v >= last, "迁移表必须按版本升序：{} 乱序", note.version);
            last = v;
            assert!(!note.summary.trim().is_empty());
            assert!(!note.action.trim().is_empty());
        }
    }

    #[test]
    fn includes_0_90_0_mandatory_nextest_migration_note() {
        let notes = notes_between("0.89.0", "0.90.0");
        assert_eq!(notes.len(), 1);
        assert_eq!(notes[0].version, "0.90.0");
        assert!(notes[0].summary.contains("cargo-nextest"));
        assert!(notes[0].summary.contains(".config/nextest.toml"));
        assert!(notes[0].action.contains("pengj-templates-cli setup"));
        assert!(notes[0].action.contains("cargo test"));
    }
}
