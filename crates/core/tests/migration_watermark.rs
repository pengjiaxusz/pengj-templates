//! 下游迁移水位线端到端集成测试：
//! 1. 验证 agent 层双语生成 `.pengj-templates/migrations.toml` 并通过双向语言审计；
//! 2. 验证模板 `update` 仅刷新受管说明块，逐字节保留用户 `[[upstream]]` 条目；
//! 3. 验证同一项目内 `submodule` / `cargo-git` / `release-pin` 三类依赖联合探测与 `doctor` 集成。

use std::collections::BTreeMap;
use std::path::{Path, PathBuf};
use std::process::Command;
use std::sync::atomic::{AtomicU64, Ordering};

use pengj_core::{
    CheckLevel, DoctorLevel, DoctorOptions, Lang, MIGRATION_WATERMARK_REL, Templates,
    audit_generated, check_migration_watermarks, generate, run_doctor, update_project,
};

static COUNTER: AtomicU64 = AtomicU64::new(0);

fn temp_dir(label: &str) -> PathBuf {
    let id = COUNTER.fetch_add(1, Ordering::Relaxed);
    let dir = std::env::temp_dir().join(format!(
        "pg-migration-e2e-{label}-{}-{id}",
        std::process::id()
    ));
    let _ = std::fs::remove_dir_all(&dir);
    std::fs::create_dir_all(&dir).expect("创建临时目录应成功");
    dir
}

fn repo_templates() -> Templates {
    let manifest_dir = PathBuf::from(env!("CARGO_MANIFEST_DIR"));
    let root = manifest_dir
        .parent()
        .and_then(Path::parent)
        .expect("应能定位仓库根");
    Templates::new(root.join("templates"))
}

fn git(dir: &Path, args: &[&str]) -> String {
    let out = Command::new("git")
        .arg("-C")
        .arg(dir)
        .args(args)
        .output()
        .expect("执行 git 应成功");
    assert!(
        out.status.success(),
        "git {:?} 失败: {}",
        args,
        String::from_utf8_lossy(&out.stderr)
    );
    String::from_utf8_lossy(&out.stdout).trim().to_string()
}

fn init_git_repo(dir: &Path) {
    git(dir, &["init", "-b", "main"]);
    git(dir, &["config", "user.name", "Test"]);
    git(dir, &["config", "user.email", "test@example.com"]);
}

#[test]
fn agent_layer_generates_bilingual_migrations_toml_and_passes_lang_audit() {
    let templates = repo_templates();

    for (lang_str, lang) in [("zh", Lang::Zh), ("en", Lang::En)] {
        let out_root = temp_dir(&format!("lang-{lang_str}"));
        let mut options = BTreeMap::new();
        options.insert(
            "skill_lang".to_string(),
            serde_json::Value::String(lang_str.to_string()),
        );
        options.insert("skills".to_string(), serde_json::Value::Array(Vec::new()));
        generate(
            &templates,
            &format!("demo-{lang_str}"),
            &["agent".to_string()],
            options,
            &out_root,
        )
        .expect("生成 agent 层项目应成功");

        let proj = out_root.join(format!("demo-{lang_str}"));
        let wm_path = proj.join(MIGRATION_WATERMARK_REL);
        assert!(wm_path.is_file(), "应生成 {MIGRATION_WATERMARK_REL}");

        let audit = audit_generated(&proj, lang);
        assert!(
            !audit.has_violations(),
            "{lang_str} 双语审计不应有违规: {:?}",
            audit.findings
        );

        let _ = std::fs::remove_dir_all(&out_root);
    }
}

#[test]
fn update_preserves_user_upstream_entries_and_refreshes_managed_block() {
    let templates = repo_templates();
    let out_root = temp_dir("update-preserve");

    let mut options = BTreeMap::new();
    options.insert(
        "skill_lang".to_string(),
        serde_json::Value::String("zh".to_string()),
    );
    options.insert("skills".to_string(), serde_json::Value::Array(Vec::new()));
    generate(
        &templates,
        "demo-preserve",
        &["agent".to_string()],
        options,
        &out_root,
    )
    .expect("生成项目应成功");

    let proj = out_root.join("demo-preserve");
    let wm_path = proj.join(MIGRATION_WATERMARK_REL);

    let user_block = r#"[[upstream]]
name = "unbound-ui"
repo = "unbound-ui/unbound-ui"
kind = "submodule"
path = "submodules/unbound-ui"
last_migrated_ref = "97f406cb"
applied_ids = ["2026-12-16-motion-policy"]
dismissed_ids = []

[[upstream]]
name = "unbound-updater"
repo = "unbound-ui/unbound-updater"
kind = "cargo-git"
manifest_path = "Cargo.toml"
last_migrated_ref = "19b83ae576640fa7be99b897aaf58cd42ea5c5ca"
"#;

    // 篡改受管说明块内容并追加用户 [[upstream]] 条目
    let stale =
        format!("# PENGJ_TEMPLATE_START\n# 旧版过时说明\n# PENGJ_TEMPLATE_END\n\n{user_block}");
    std::fs::write(&wm_path, &stale).expect("写入用户配置应成功");

    let report = update_project(&templates, &proj).expect("update_project 应成功");
    assert!(
        report.conflicted.is_empty(),
        "update_ignore 文件不应产生冲突: {:?}",
        report.conflicted
    );

    let updated = std::fs::read_to_string(&wm_path).expect("读取更新后的文件应成功");
    assert!(
        !updated.contains("旧版过时说明"),
        "受管说明块应已被刷新为最新模板"
    );
    assert!(
        updated.contains("下游依赖迁移水位线配置"),
        "受管说明块应包含最新中文说明"
    );
    assert!(
        updated.ends_with(user_block),
        "用户 [[upstream]] 条目必须逐字节完整保留，实际内容:\n{updated}"
    );

    let _ = std::fs::remove_dir_all(&out_root);
}

#[test]
fn end_to_end_three_dependency_kinds_with_doctor_and_watermark_check() {
    let templates = repo_templates();
    let out_root = temp_dir("three-kinds");

    let mut options = BTreeMap::new();
    options.insert(
        "skill_lang".to_string(),
        serde_json::Value::String("zh".to_string()),
    );
    options.insert("skills".to_string(), serde_json::Value::Array(Vec::new()));
    generate(
        &templates,
        "demo-e2e",
        &["agent".to_string()],
        options,
        &out_root,
    )
    .expect("生成项目应成功");

    let proj = out_root.join("demo-e2e");

    // 1. submodule：构造本地 git 子模块并推进 1 个含迁移文档的提交
    let sub = proj.join("submodules/unbound-ui");
    std::fs::create_dir_all(sub.join("docs/migrations")).unwrap();
    init_git_repo(&sub);
    std::fs::write(sub.join("lib.rs"), "// v1\n").unwrap();
    git(&sub, &["add", "."]);
    git(&sub, &["commit", "-m", "v1"]);
    let sub_old = git(&sub, &["rev-parse", "HEAD"]);
    std::fs::write(
        sub.join("docs/migrations/2026-12-16-api-change.md"),
        "---\nid: 2026-12-16-api-change\n---\n",
    )
    .unwrap();
    git(&sub, &["add", "."]);
    git(&sub, &["commit", "-m", "v2"]);
    let sub_new = git(&sub, &["rev-parse", "HEAD"]);

    // 2. cargo-git：Cargo.toml 锁定 rev（与水位线对齐）
    std::fs::write(
        proj.join("Cargo.toml"),
        r#"
[package]
name = "demo-e2e"
version = "0.1.0"

[dependencies]
unbound-updater-core = { git = "https://github.com/unbound-ui/unbound-updater.git", rev = "19b83ae576640fa7be99b897aaf58cd42ea5c5ca" }
"#,
    )
    .unwrap();

    // 3. release-pin：工作流里锁定 v0.3.0（水位线仍停在 v0.2.0）
    std::fs::create_dir_all(proj.join(".github/workflows")).unwrap();
    std::fs::write(
        proj.join(".github/workflows/release.yml"),
        "env:\n  INSTALLER_TAG: v0.3.0\n",
    )
    .unwrap();

    std::fs::write(
        proj.join(MIGRATION_WATERMARK_REL),
        format!(
            r#"
[[upstream]]
name = "unbound-ui"
repo = "unbound-ui/unbound-ui"
kind = "submodule"
path = "submodules/unbound-ui"
last_migrated_ref = "{sub_old}"

[[upstream]]
name = "unbound-updater"
repo = "unbound-ui/unbound-updater"
kind = "cargo-git"
manifest_path = "Cargo.toml"
last_migrated_ref = "19b83ae5"

[[upstream]]
name = "unbound-installer"
repo = "unbound-ui/unbound-installer"
kind = "release-pin"
path = ".github/workflows/release.yml"
pattern = 'INSTALLER_TAG:\s*(v[0-9]+\.[0-9]+\.[0-9]+)'
last_migrated_ref = "v0.2.0"
"#
        ),
    )
    .unwrap();

    let report = check_migration_watermarks(&proj).expect("联合检查应成功");
    assert_eq!(report.exit_code(), 2);
    assert_eq!(report.items.len(), 3);
    assert_eq!(report.items[0].level, CheckLevel::Warn);
    assert_eq!(
        report.items[0].current_ref.as_deref(),
        Some(sub_new.as_str())
    );
    assert_eq!(
        report.items[0].pending_migrations,
        vec!["docs/migrations/2026-12-16-api-change.md"]
    );
    assert_eq!(report.items[1].level, CheckLevel::Pass);
    assert_eq!(report.items[2].level, CheckLevel::Warn);
    assert_eq!(report.items[2].current_ref.as_deref(), Some("v0.3.0"));

    // 同步验证 doctor 集成输出 Warn 项
    let doctor_report = run_doctor(&proj, &DoctorOptions::default()).expect("doctor 应成功");
    let wm_item = doctor_report
        .items
        .iter()
        .find(|i| i.id == "migration-watermark")
        .expect("doctor 应包含 migration-watermark 项");
    assert_eq!(wm_item.level, DoctorLevel::Warn);

    let _ = std::fs::remove_dir_all(&out_root);
}
