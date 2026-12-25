//! 工作流 Action 版本防退化与可复用工作流契约回归测试。

use std::collections::BTreeMap;
use std::path::{Path, PathBuf};

use pengj_core::i18n_audit::{Lang, audit_generated};
use pengj_core::{Templates, generate};
use serde_json::json;

/// 获取仓库根目录（`crates/core` 的上两级目录）。
fn repo_root() -> PathBuf {
    Path::new(env!("CARGO_MANIFEST_DIR"))
        .parent()
        .and_then(Path::parent)
        .expect("crates/core 应位于仓库根目录下两级")
        .to_path_buf()
}

/// 递归收集目录下所有 `.yml` / `.yaml` 文件。
fn collect_yaml_files(dir: &Path, out: &mut Vec<PathBuf>) {
    if !dir.is_dir() {
        return;
    }
    let mut entries: Vec<_> = std::fs::read_dir(dir)
        .expect("读取工作流目录失败")
        .filter_map(Result::ok)
        .collect();
    entries.sort_by_key(|e| e.file_name());
    for entry in entries {
        let path = entry.path();
        if path.is_dir() {
            collect_yaml_files(&path, out);
        } else if let Some(ext) = path.extension().and_then(|e| e.to_str())
            && matches!(ext, "yml" | "yaml")
        {
            out.push(path);
        }
    }
}

#[test]
fn all_workflow_yamls_avoid_deprecated_actions_and_use_no_install_recommends() {
    let root = repo_root();
    let mut files = Vec::new();
    collect_yaml_files(&root.join(".github").join("workflows"), &mut files);
    collect_yaml_files(&root.join("templates"), &mut files);
    assert!(
        !files.is_empty(),
        "应至少扫描到仓库工作流与模板中的 YAML 文件"
    );

    // 禁止出现触发 Node 20 告警或已过时的旧版 Action 引用
    let forbidden_actions = [
        "actions/checkout@v1",
        "actions/checkout@v2",
        "actions/checkout@v3",
        "actions/checkout@v4",
        "actions/checkout@v5",
        "actions/checkout@v6",
        "actions/cache@v1",
        "actions/cache@v2",
        "actions/cache@v3",
        "actions/cache@v4",
        "actions/cache@v5",
        "actions/upload-artifact@v1",
        "actions/upload-artifact@v2",
        "actions/upload-artifact@v3",
        "actions/upload-artifact@v4",
        "actions/upload-artifact@v5",
        "actions/upload-artifact@v6",
        "actions/download-artifact@v1",
        "actions/download-artifact@v2",
        "actions/download-artifact@v3",
        "actions/download-artifact@v4",
        "actions/download-artifact@v5",
        "actions/download-artifact@v6",
        "dorny/paths-filter@v1",
        "dorny/paths-filter@v2",
        "dorny/paths-filter@v3",
        "taiki-e/install-action@cargo-nextest",
    ];

    let mut violations = Vec::new();
    for path in &files {
        let rel = path
            .strip_prefix(&root)
            .unwrap_or(path)
            .display()
            .to_string();
        let content = std::fs::read_to_string(path).expect("读取 YAML 文件失败");

        for (idx, line) in content.lines().enumerate() {
            let line_no = idx + 1;
            for forbidden in &forbidden_actions {
                if line.contains(forbidden) {
                    violations.push(format!(
                        "{rel}:{line_no} 包含已禁止的旧版 Action `{forbidden}`"
                    ));
                }
            }
            if line.contains("apt-get install -y") && !line.contains("--no-install-recommends") {
                violations.push(format!(
                    "{rel}:{line_no} 的 `apt-get install -y` 缺少 `--no-install-recommends`"
                ));
            }
        }
    }

    assert!(
        violations.is_empty(),
        "发现过时 Action 或不规范 apt-get 用法:\n{}",
        violations.join("\n")
    );
}

#[test]
fn reusable_workflows_exist_and_expose_expected_contracts() {
    let wf_dir = repo_root().join(".github").join("workflows");

    let rust_ci = std::fs::read_to_string(wf_dir.join("rust-ci-reusable.yml"))
        .expect("缺少 rust-ci-reusable.yml");
    assert!(rust_ci.contains("workflow_call:"));
    assert!(rust_ci.contains("test-part plan"));
    assert!(rust_ci.contains("Swatinem/rust-cache@v2"));
    assert!(rust_ci.contains("mozilla-actions/sccache-action@v0.0.11"));
    assert!(rust_ci.contains("jobs:"));
    assert!(rust_ci.contains("test_filter:"));
    assert!(rust_ci.contains("resolved_toolchain:"));
    assert!(rust_ci.contains("windows_commands:"));
    assert!(rust_ci.contains("windows_nextest:"));
    assert!(rust_ci.contains("rust-toolchain.toml"));
    assert!(rust_ci.contains("pr_fast_mode:"));
    assert!(rust_ci.contains("SCCACHE_BUCKET:"));
    assert!(rust_ci.contains("SCCACHE_S3_KEY_PREFIX="));
    assert!(rust_ci.contains("SCCACHE_S3_RW_MODE="));
    assert!(rust_ci.contains("CARGO_PROFILE_DEV_DEBUG:"));
    assert!(rust_ci.contains("CARGO_PROFILE_TEST_DEBUG:"));
    assert!(rust_ci.contains("CARGO_TERM_QUIET:"));
    assert!(rust_ci.contains("CARGO_TERM_PROGRESS_WHEN:"));
    assert!(rust_ci.contains("NEXTEST_STATUS_LEVEL:"));
    assert!(rust_ci.contains("NEXTEST_SHOW_PROGRESS:"));
    assert!(rust_ci.contains("linux-test-${{ matrix.partition || matrix.name }}"));
    assert!(rust_ci.contains("matrix.shard_arg"));
    assert!(rust_ci.contains("scripts/restore-git-mtime.py"));

    let adhoc = std::fs::read_to_string(wf_dir.join("adhoc-run-reusable.yml"))
        .expect("缺少 adhoc-run-reusable.yml");
    assert!(adhoc.contains("workflow_call:"));
    assert!(adhoc.contains("persist-credentials: false"));
    assert!(adhoc.contains("ADHOC_CMD:"));
    assert!(adhoc.contains("save-if: false"));
    assert!(adhoc.contains("actions/upload-artifact@v7"));
    assert!(adhoc.contains("include-hidden-files: false"));
    assert!(adhoc.contains("retention-days: 1"));
    assert!(adhoc.contains("CARGO_TERM_QUIET:"));
    assert!(adhoc.contains("NEXTEST_STATUS_LEVEL:"));

    let gate =
        std::fs::read_to_string(wf_dir.join("gate-reusable.yml")).expect("缺少 gate-reusable.yml");
    assert!(gate.contains("workflow_call:"));
    assert!(gate.contains("gate check-commits"));
    assert!(gate.contains("gate check"));
    assert!(gate.contains("cargo fmt --all -- --check"));
    assert!(gate.contains("prototypes/*"));
    assert!(gate.contains("extra_check_script:"));
    assert!(gate.contains("check_visual_evidence:"));
    assert!(gate.contains(".github/visual-manifest.toml"));
    assert!(gate.contains("user-attachments"));
    assert!(gate.contains("skip-visual"));
    assert!(gate.contains("check_migration:"));
    assert!(gate.contains("gate check-migration"));
    assert!(gate.contains("docs/migrations/"));
    assert!(gate.contains(".pengj-templates/migrations.toml"));
    assert!(gate.contains("skip-migration"));
    assert!(gate.contains("check_cargo_lock:"));
    assert!(gate.contains("cargo metadata --locked"));

    let cleanup = std::fs::read_to_string(wf_dir.join("cache-cleanup-reusable.yml"))
        .expect("缺少 cache-cleanup-reusable.yml");
    assert!(cleanup.contains("workflow_call:"));
    assert!(cleanup.contains("pr_ttl_days:"));
    assert!(cleanup.contains("stale_ttl_days:"));
    assert!(cleanup.contains("is_sccache_key"));
    assert!(cleanup.contains("sccache-stale-ttl"));

    let release = std::fs::read_to_string(wf_dir.join("release-manual-reusable.yml"))
        .expect("缺少 release-manual-reusable.yml");
    assert!(release.contains("workflow_call:"));
    assert!(
        !release.lines().any(|line| line.trim() == "push:"),
        "release-manual-reusable.yml 不得绑定 push 自动触发"
    );
    assert!(release.contains("SHA256SUMS.txt"));
    assert!(release.contains("tools/install.ps1"));
    assert!(release.contains("tools/install.sh"));
    assert!(release.contains("prerelease"));
    assert!(release.contains("tag_name:"));
    assert!(!release.contains("release-please-action"));
    assert!(release.contains("CARGO_TERM_QUIET:"));

    let live_devbox = std::fs::read_to_string(wf_dir.join("live-desktop-reusable.yml"))
        .expect("缺少 live-desktop-reusable.yml");
    assert!(live_devbox.contains("workflow_call:"));
    assert!(live_devbox.contains("os_mode:"));
    assert!(live_devbox.contains("enable_desktop:"));
    assert!(live_devbox.contains("CARGO_INCREMENTAL: 1"));
    assert!(live_devbox.contains("CARGO_TERM_QUIET:"));
    assert!(live_devbox.contains("NEXTEST_STATUS_LEVEL:"));
    assert!(live_devbox.contains("setup_linux_desktop.sh"));
    assert!(live_devbox.contains("setup_win_desktop.ps1"));
    assert!(live_devbox.contains("actions/cache/save@v6"));
    assert!(live_devbox.contains("if: always()"));
    assert!(live_devbox.contains("hashFiles('target/Cargo.lock')"));
    assert!(!live_devbox.contains("Optional one-time startup command"));
    assert!(!live_devbox.contains("  STARTUP_CMD:"));
    assert!(live_devbox.contains("IN_STARTUP_CMD"));

    let sweep = std::fs::read_to_string(wf_dir.join("scheduled-full-sweep-reusable.yml"))
        .expect("缺少 scheduled-full-sweep-reusable.yml");
    assert!(sweep.contains("workflow_call:"));
    assert!(sweep.contains("CI_FULL_GREEN_SHA"));
    assert!(sweep.contains("test-part plan --dir . --force-all --format gha-matrix"));
    assert!(sweep.contains("ci:main-red"));
    assert!(sweep.contains("actions/checkout@v7"));
}

#[test]
fn rust_ci_template_renders_reusable_callers_in_both_languages() {
    let root = repo_root();
    let templates = Templates::new(root.join("templates"));
    let tmp = std::env::temp_dir().join(format!("pengj-rust-ci-reusable-{}", std::process::id()));
    let _ = std::fs::remove_dir_all(&tmp);
    std::fs::create_dir_all(&tmp).expect("创建临时输出目录失败");

    for (lang_str, lang_enum, name) in [("zh", Lang::Zh, "demo_zh"), ("en", Lang::En, "demo_en")] {
        let mut options = BTreeMap::new();
        options.insert("skill_lang".to_string(), json!(lang_str));
        generate(&templates, name, &["rust-ci".to_string()], options, &tmp)
            .expect("渲染 rust-ci 模板失败");

        let proj = tmp.join(name);
        let ci_yml = std::fs::read_to_string(proj.join(".github/workflows/ci.yml"))
            .expect("应生成 .github/workflows/ci.yml");
        assert!(
            ci_yml.contains(
                "pengjiaxusz/pengj-templates/.github/workflows/rust-ci-reusable.yml@main"
            ),
            "rust-ci 模板 ci.yml 应引用上游 rust-ci-reusable.yml"
        );
        assert!(ci_yml.contains("jobs:"));
        assert!(ci_yml.contains("test_filter:"));
        assert!(ci_yml.contains("partition_timeouts:"));
        assert!(ci_yml.contains("workflow_dispatch:"));
        assert!(!ci_yml.contains("\n  push:"));
        assert!(!ci_yml.contains("\n  pull_request:"));
        assert!(ci_yml.contains("rust_toolchain: \"\""));

        let adhoc_yml = std::fs::read_to_string(proj.join(".github/workflows/adhoc.yml"))
            .expect("应生成 .github/workflows/adhoc.yml");
        assert!(
            adhoc_yml.contains(
                "pengjiaxusz/pengj-templates/.github/workflows/adhoc-run-reusable.yml@main"
            ),
            "rust-ci 模板 adhoc.yml 应引用上游 adhoc-run-reusable.yml"
        );
        assert!(adhoc_yml.contains("adhoc-${{ github.run_id }}"));
        assert!(adhoc_yml.contains("cancel-in-progress: false"));

        let sweep_yml =
            std::fs::read_to_string(proj.join(".github/workflows/scheduled-full-sweep.yml"))
                .expect("应生成 .github/workflows/scheduled-full-sweep.yml");
        assert!(
            sweep_yml.contains(
                "pengjiaxusz/pengj-templates/.github/workflows/scheduled-full-sweep-reusable.yml@main"
            ),
            "rust-ci 模板 scheduled-full-sweep.yml 应引用上游可复用工作流"
        );
        assert!(sweep_yml.contains("*/30 * * * *"));

        let warmer_yml = std::fs::read_to_string(proj.join(".github/workflows/cache-warmer.yml"))
            .expect("应生成 .github/workflows/cache-warmer.yml");
        assert!(
            warmer_yml.contains(
                "pengjiaxusz/pengj-templates/.github/workflows/cache-warmer-reusable.yml@main"
            ),
            "rust-ci 模板 cache-warmer.yml 应引用上游可复用工作流"
        );
        assert!(warmer_yml.contains("Cargo.lock"));

        let cleanup_yml = std::fs::read_to_string(proj.join(".github/workflows/cache-cleanup.yml"))
            .expect("应生成 .github/workflows/cache-cleanup.yml");
        assert!(
            cleanup_yml.contains(
                "pengjiaxusz/pengj-templates/.github/workflows/cache-cleanup-reusable.yml@main"
            ),
            "rust-ci 模板 cache-cleanup.yml 应引用上游 cache-cleanup-reusable.yml"
        );

        let live_yml = std::fs::read_to_string(proj.join(".github/workflows/live-desktop.yml"))
            .expect("应生成 .github/workflows/live-desktop.yml");
        assert!(
            live_yml.contains(
                "pengjiaxusz/pengj-templates/.github/workflows/live-desktop-reusable.yml@main"
            ),
            "rust-ci 模板 live-desktop.yml 应引用上游 live-desktop-reusable.yml"
        );
        assert!(live_yml.contains("os_mode:"));
        assert!(live_yml.contains("enable_desktop:"));
        assert!(live_yml.contains("cargo_incremental:"));
        assert!(live_yml.contains("cache_base_repo:"));
        assert!(live_yml.contains("cache_base_tag: cache-base"));
        assert!(!live_yml.contains("startup_cmd"));

        let closure_py = std::fs::read_to_string(proj.join("scripts/affected_closure.py"))
            .expect("应生成 scripts/affected_closure.py");
        assert!(closure_py.contains("--self-test"));
        assert!(closure_py.contains("test-partitions.toml"));
        assert!(!closure_py.contains("{%"));
        assert!(!closure_py.contains("{{"));

        let mtime_py = std::fs::read_to_string(proj.join("scripts/restore-git-mtime.py"))
            .expect("应生成 scripts/restore-git-mtime.py");
        assert!(mtime_py.contains("--self-test"));
        assert!(mtime_py.contains("restore_workspace_mtime"));
        assert!(!mtime_py.contains("{%"));
        assert!(!mtime_py.contains("{{"));

        let rust_ci_just = std::fs::read_to_string(proj.join(".pengj-templates/just/rust-ci.just"))
            .expect("应生成 .pengj-templates/just/rust-ci.just");
        assert!(rust_ci_just.contains("test-affected-closure"));
        assert!(rust_ci_just.contains("restore-git-mtime"));

        let audit = audit_generated(&proj, lang_enum);
        assert!(
            !audit.has_violations(),
            "{lang_str} 渲染结果存在语言门禁违规: {:?}",
            audit.findings
        );
    }

    let _ = std::fs::remove_dir_all(&tmp);
}

#[test]
fn visual_delivery_template_renders_cleanly_in_both_languages() {
    let root = repo_root();
    let templates = Templates::new(root.join("templates"));
    let tmp =
        std::env::temp_dir().join(format!("pengj-visual-delivery-test-{}", std::process::id()));
    let _ = std::fs::remove_dir_all(&tmp);
    std::fs::create_dir_all(&tmp).expect("创建临时输出目录失败");

    for (lang_str, lang_enum, name) in
        [("zh", Lang::Zh, "visual_zh"), ("en", Lang::En, "visual_en")]
    {
        let mut options = BTreeMap::new();
        options.insert("skill_lang".to_string(), json!(lang_str));
        generate(
            &templates,
            name,
            &["agent".to_string(), "visual-delivery".to_string()],
            options,
            &tmp,
        )
        .expect("渲染 visual-delivery 模板失败");

        let proj = tmp.join(name);
        let manifest = std::fs::read_to_string(proj.join(".github/visual-manifest.toml"))
            .expect("应生成 .github/visual-manifest.toml");
        assert!(manifest.contains("schema_version = 2"));
        assert!(manifest.contains("platforms = ["));
        assert!(manifest.contains("ui_paths"));
        assert!(manifest.contains("[capture]"));
        assert!(manifest.contains("coverage_check_cmd"));
        assert!(manifest.contains("[[visual_boards]]"));
        assert!(manifest.contains("[[surfaces]]"));
        assert!(manifest.contains(r#"mode = "hub-and-boards""#));
        assert!(manifest.contains(r#"media = "webp""#));
        assert!(
            !manifest.contains("<details>"),
            "{name} visual-manifest.toml 不应再包含 <details> 折叠刷新规范"
        );

        assert!(
            !proj.join(".github/workflows/visual-preview.yml").exists(),
            "{name} 不应生成 .github/workflows/visual-preview.yml（云端按需预览由 pengj-cloud-agent 承载）"
        );

        let gate_yml = std::fs::read_to_string(proj.join(".github/workflows/gate.yml"))
            .expect("应生成 .github/workflows/gate.yml");
        assert!(gate_yml.contains(".github/visual-manifest.toml"));
        assert!(gate_yml.contains("user-attachments"));
        assert!(gate_yml.contains("skip-visual"));

        assert!(
            proj.join(".agents/skills/qa-accept/SKILL.md").is_file(),
            "{name} 应通过 layer.toml 联动生成 qa-accept 技能"
        );

        let vb_skill = std::fs::read_to_string(proj.join(".agents/skills/visual-boards/SKILL.md"))
            .expect("应通过 layer.toml 联动生成 visual-boards 技能");
        assert!(vb_skill.contains("name: visual-boards"));
        assert!(vb_skill.contains("sync-visual-board.mjs"));
        assert!(vb_skill.contains("--qa-checked"));
        assert!(vb_skill.contains("visual-board-id"));

        let vb_script = std::fs::read_to_string(
            proj.join(".agents/skills/visual-boards/scripts/sync-visual-board.mjs"),
        )
        .expect("应生成 visual-boards 同步脚本 sync-visual-board.mjs");
        assert!(vb_script.contains("--check-file"));
        assert!(vb_script.contains("--qa-checked"));
        assert!(vb_script.contains("--live"));
        assert!(vb_script.contains("--anomaly-reason"));
        assert!(vb_script.contains("--sync-regression-issue"));
        assert!(vb_script.contains("visual-board-id"));
        assert!(
            vb_script.is_ascii(),
            "{name} sync-visual-board.mjs 源码必须为 100% 纯 ASCII"
        );

        let audit = audit_generated(&proj, lang_enum);
        assert!(
            !audit.has_violations(),
            "{lang_str} 渲染结果存在语言门禁违规: {:?}",
            audit.findings
        );
    }

    let _ = std::fs::remove_dir_all(&tmp);
}

#[test]
fn migration_system_templates_render_and_pass_bilingual_audit() {
    let root = repo_root();
    let templates = Templates::new(root.join("templates"));
    let tmp = std::env::temp_dir().join(format!(
        "pengj-migration-system-test-{}",
        std::process::id()
    ));
    let _ = std::fs::remove_dir_all(&tmp);
    std::fs::create_dir_all(&tmp).expect("创建临时输出目录失败");

    for (lang_str, lang_enum, name) in [("zh", Lang::Zh, "mig_zh"), ("en", Lang::En, "mig_en")] {
        let mut options = BTreeMap::new();
        options.insert("skill_lang".to_string(), json!(lang_str));
        // go 为显式勾选的跨仓编排技能，此处显式纳入以一并校验其拓扑脚本与参考文档渲染
        options.insert("skills".to_string(), json!(["go"]));
        if lang_str == "en" {
            options.insert("commit_zh".to_string(), json!(false));
        }
        generate(
            &templates,
            name,
            &[
                "agent".to_string(),
                "gate".to_string(),
                "subrepo".to_string(),
                "rust-workspace".to_string(),
            ],
            options,
            &tmp,
        )
        .expect("渲染跨仓依赖迁移模板失败");

        let proj = tmp.join(name);

        let agents_md = std::fs::read_to_string(proj.join("AGENTS.md")).expect("应生成 AGENTS.md");
        assert!(agents_md.contains("current_ref != last_migrated_ref"));
        assert!(agents_md.contains("dependency-migrate"));
        assert!(agents_md.contains(".pengj-templates/migrations.toml"));

        let migrations_toml =
            std::fs::read_to_string(proj.join(".pengj-templates/migrations.toml"))
                .expect("应生成 .pengj-templates/migrations.toml");
        assert!(migrations_toml.contains("# PENGJ_TEMPLATE_START"));
        assert!(migrations_toml.contains("# PENGJ_TEMPLATE_END"));
        assert!(migrations_toml.contains("last_migrated_ref"));

        let gate_toml = std::fs::read_to_string(proj.join(".pengj-templates/gate.toml"))
            .expect("应生成 .pengj-templates/gate.toml");
        assert!(gate_toml.contains("[migration]"));

        let gate_yml = std::fs::read_to_string(proj.join(".github/workflows/gate.yml"))
            .expect("应生成 .github/workflows/gate.yml");
        assert!(gate_yml.contains("gate check-migration"));
        assert!(gate_yml.contains("skip-migration"));

        let dep_skill =
            std::fs::read_to_string(proj.join(".agents/skills/dependency-migrate/SKILL.md"))
                .expect("应生成 dependency-migrate 技能");
        assert!(dep_skill.contains("name: dependency-migrate"));
        assert!(dep_skill.contains("migration-ledger.mjs"));

        let ledger_script = std::fs::read_to_string(
            proj.join(".agents/skills/dependency-migrate/scripts/migration-ledger.mjs"),
        )
        .expect("应生成 migration-ledger.mjs");
        assert!(
            ledger_script.is_ascii(),
            "{name} migration-ledger.mjs 必须为 100% 纯 ASCII"
        );

        let discover_script =
            std::fs::read_to_string(proj.join(".agents/skills/go/scripts/discover-dependents.mjs"))
                .expect("应生成 discover-dependents.mjs");
        assert!(
            discover_script.is_ascii(),
            "{name} discover-dependents.mjs 必须为 100% 纯 ASCII"
        );

        let subrepo_skill =
            std::fs::read_to_string(proj.join(".agents/skills/subrepo-sync/SKILL.md"))
                .expect("应生成 subrepo-sync 技能");
        assert!(subrepo_skill.contains("dependency-migrate"));
        assert!(subrepo_skill.contains(".pengj-templates/migrations.toml"));

        let go_skill = std::fs::read_to_string(proj.join(".agents/skills/go/SKILL.md"))
            .expect("应生成 go 技能");
        assert!(go_skill.contains("references/cross-repo-topology.md"));

        let topology_ref = std::fs::read_to_string(
            proj.join(".agents/skills/go/references/cross-repo-topology.md"),
        )
        .expect("应生成 cross-repo-topology.md");
        assert!(topology_ref.contains("discover-dependents.mjs --upstream"));
        assert!(topology_ref.contains("dependency-migrate"));

        for skill_name in ["implement-spec", "code-review", "pr"] {
            let content =
                std::fs::read_to_string(proj.join(format!(".agents/skills/{skill_name}/SKILL.md")))
                    .expect("应生成核心工作流技能");
            assert!(
                content.contains("docs/migrations/"),
                "{name} {skill_name} 应包含 docs/migrations/ 迁移账本规则"
            );
            assert!(
                content.contains("[skip-migration:"),
                "{name} {skill_name} 应包含 [skip-migration:] 豁免语法"
            );
        }

        let audit = audit_generated(&proj, lang_enum);
        assert!(
            !audit.has_violations(),
            "{lang_str} 渲染结果存在语言门禁违规: {:?}",
            audit.findings
        );
    }

    let _ = std::fs::remove_dir_all(&tmp);
}
