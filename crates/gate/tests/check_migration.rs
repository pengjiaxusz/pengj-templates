use std::path::{Path, PathBuf};
use std::process::Command;
use std::sync::atomic::{AtomicU64, Ordering};

use pengj_gate::config;
use pengj_gate::migration::{self, CheckOptions, UpstreamKind};
use pengj_gate::prepush::PushRef;

static COUNTER: AtomicU64 = AtomicU64::new(0);

struct TempRepo {
    dir: PathBuf,
}

impl TempRepo {
    fn new(tag: &str) -> Self {
        let seq = COUNTER.fetch_add(1, Ordering::Relaxed);
        let dir = std::env::temp_dir().join(format!(
            "pengj-gate-migration-{tag}-{}-{seq}",
            std::process::id()
        ));
        let _ = std::fs::remove_dir_all(&dir);
        std::fs::create_dir_all(&dir).expect("create temp repo");
        let repo = Self { dir };
        repo.git(&["init", "-q", "-b", "main"]);
        repo.git(&["config", "user.name", "gate tester"]);
        repo.git(&["config", "user.email", "gate@example.com"]);
        repo
    }

    fn git(&self, args: &[&str]) -> String {
        let out = Command::new("git")
            .args(args)
            .current_dir(&self.dir)
            .output()
            .expect("run git");
        assert!(
            out.status.success(),
            "git {:?} failed in {}:\nstdout: {}\nstderr: {}",
            args,
            self.dir.display(),
            String::from_utf8_lossy(&out.stdout),
            String::from_utf8_lossy(&out.stderr)
        );
        String::from_utf8_lossy(&out.stdout).trim().to_string()
    }

    fn write(&self, rel: &str, content: &str) {
        let path = self.dir.join(rel);
        if let Some(parent) = path.parent() {
            std::fs::create_dir_all(parent).expect("create parent dirs");
        }
        std::fs::write(path, content).expect("write file");
    }

    fn commit_all(&self, message: &str) -> String {
        self.git(&["add", "-A"]);
        self.git(&["commit", "-q", "-m", message]);
        self.git(&["rev-parse", "HEAD"])
    }

    fn load_config(&self) -> config::Config {
        config::load(&self.dir).expect("load gate.toml").0
    }
}

impl Drop for TempRepo {
    fn drop(&mut self) {
        let _ = std::fs::remove_dir_all(&self.dir);
    }
}

#[test]
fn unconfigured_repo_skips_with_zero_intrusion() {
    let repo = TempRepo::new("unconfigured");
    repo.write(".pengj-templates/gate.toml", "mode = \"english\"\n");
    repo.write("src/lib.rs", "pub fn a() {}\n");
    let base = repo.commit_all("chore(init): 初始化");

    repo.write("src/lib.rs", "pub fn a() {}\npub fn b() {}\n");
    repo.commit_all("feat(core): 新增接口");

    let cfg = repo.load_config();
    let report = migration::evaluate_in(
        &repo.dir,
        &cfg,
        &CheckOptions {
            base: Some(base),
            head: None,
            pr_body: None,
        },
    )
    .expect("evaluate");
    assert!(report.skipped);
    assert!(!report.has_violations());
}

#[test]
fn disabled_migration_gate_skips_even_when_configured() {
    let repo = TempRepo::new("disabled");
    repo.write(
        ".pengj-templates/gate.toml",
        r#"
mode = "english"

[project]
disabled = ["migration"]

[migration]
watch_paths = ["crates/core/src/**"]
doc_dir = "docs/migrations"
"#,
    );
    repo.write("crates/core/src/lib.rs", "pub fn v1() {}\n");
    let base = repo.commit_all("chore(init): 初始化");

    repo.write("crates/core/src/lib.rs", "pub fn v2() {}\n");
    repo.commit_all("feat(core): 破坏性变更");

    let cfg = repo.load_config();
    assert_eq!(
        migration::check_in(
            &repo.dir,
            &cfg,
            &CheckOptions {
                base: Some(base),
                head: None,
                pr_body: None,
            }
        )
        .expect("check"),
        0
    );
}

#[test]
fn upstream_blocks_watched_change_without_doc_or_exemption() {
    let repo = TempRepo::new("upstream-block");
    repo.write(
        ".pengj-templates/gate.toml",
        r#"
mode = "english"

[migration]
watch_paths = ["crates/core/src/**"]
doc_dir = "docs/migrations"
"#,
    );
    repo.write("crates/core/src/lib.rs", "pub fn v1() {}\n");
    let base = repo.commit_all("chore(init): 初始化");

    repo.write("crates/core/src/lib.rs", "pub fn v2() {}\n");
    repo.commit_all("feat(core): 重构核心接口");

    let cfg = repo.load_config();
    let report = migration::evaluate_in(
        &repo.dir,
        &cfg,
        &CheckOptions {
            base: Some(base.clone()),
            head: None,
            pr_body: Some("[skip-migration:   ]".to_string()),
        },
    )
    .expect("evaluate");
    assert!(!report.skipped);
    assert!(report.has_violations());
    assert_eq!(
        report.upstream_missing_files,
        vec!["crates/core/src/lib.rs".to_string()]
    );
    assert_eq!(migration::report_and_exit_code(&report), 1);

    let repo2 = TempRepo::new("upstream-non-watched");
    repo2.write(
        ".pengj-templates/gate.toml",
        r#"
[migration]
watch_paths = ["crates/core/src/**"]
"#,
    );
    repo2.write("README.md", "v1\n");
    let base2 = repo2.commit_all("chore(init): 初始化");
    repo2.write("README.md", "v2\n");
    repo2.commit_all("docs(readme): 更新说明");
    let cfg2 = repo2.load_config();
    assert_eq!(
        migration::check_in(
            &repo2.dir,
            &cfg2,
            &CheckOptions {
                base: Some(base2),
                head: None,
                pr_body: None,
            }
        )
        .expect("check"),
        0
    );
}

#[test]
fn upstream_passes_with_migration_doc_or_skip_tag_in_pr_or_commit() {
    let repo = TempRepo::new("upstream-pass");
    repo.write(
        ".pengj-templates/gate.toml",
        r#"
[migration]
watch_paths = ["crates/core/src/**"]
doc_dir = "docs/migrations"
"#,
    );
    repo.write("crates/core/src/lib.rs", "pub fn v1() {}\n");
    let base = repo.commit_all("chore(init): 初始化");

    repo.write("crates/core/src/lib.rs", "pub fn v2() {}\n");
    let head_no_doc = repo.commit_all("refactor(core): 内部重构");
    let cfg = repo.load_config();
    let pr_exempt = migration::evaluate_in(
        &repo.dir,
        &cfg,
        &CheckOptions {
            base: Some(base.clone()),
            head: Some(head_no_doc.clone()),
            pr_body: Some("说明\n[skip-migration: 纯内部重构，无公开 API 变动]".to_string()),
        },
    )
    .expect("evaluate pr exempt");
    assert!(!pr_exempt.has_violations());
    assert_eq!(
        pr_exempt.upstream_exempt_reason.as_deref(),
        Some("纯内部重构，无公开 API 变动")
    );

    repo.write("crates/core/src/lib.rs", "pub fn v3() {}\n");
    let head_commit_exempt =
        repo.commit_all("refactor(core): 整理内部模块\n\n[skip-migration: internal only]");
    let commit_exempt = migration::evaluate_in(
        &repo.dir,
        &cfg,
        &CheckOptions {
            base: Some(head_no_doc.clone()),
            head: Some(head_commit_exempt.clone()),
            pr_body: None,
        },
    )
    .expect("evaluate commit exempt");
    assert!(!commit_exempt.has_violations());
    assert_eq!(
        commit_exempt.upstream_exempt_reason.as_deref(),
        Some("internal only")
    );

    repo.write("crates/core/src/lib.rs", "pub fn v4() {}\n");
    repo.write(
        "docs/migrations/2026-12-16-api-v4.md",
        "---\nid: 2026-12-16-api-v4\nkind: breaking\ncrates:\n  - core\nsummary: \"升级公开接口至 v4\"\nverification:\n  - cargo test -p core\n---\n# v4\n",
    );
    let head_with_doc = repo.commit_all("feat(core): 升级公开接口 v4");
    let with_doc = migration::evaluate_in(
        &repo.dir,
        &cfg,
        &CheckOptions {
            base: Some(head_commit_exempt),
            head: Some(head_with_doc),
            pr_body: None,
        },
    )
    .expect("evaluate with doc");
    assert!(!with_doc.has_violations());
    assert!(with_doc.upstream_exempt_reason.is_none());
}

#[test]
fn downstream_cargo_git_requires_advancing_last_migrated_ref() {
    let repo = TempRepo::new("downstream-cargo-git");
    repo.write(".pengj-templates/gate.toml", "mode = \"english\"\n");
    repo.write(
        ".pengj-templates/migrations.toml",
        r#"
[[upstream]]
name = "unbound-ui"
repo = "unbound-ui/unbound-ui"
kind = "cargo-git"
manifest_path = "Cargo.toml"
last_migrated_ref = "1111111"
"#,
    );
    repo.write(
        "Cargo.toml",
        r#"
[package]
name = "demo"
version = "0.1.0"

[dependencies]
unbound-ui = { git = "https://github.com/unbound-ui/unbound-ui", rev = "1111111" }
"#,
    );
    let base = repo.commit_all("chore(init): 初始化");

    repo.write(
        "Cargo.toml",
        r#"
[package]
name = "demo"
version = "0.1.0"

[dependencies]
unbound-ui = { git = "https://github.com/unbound-ui/unbound-ui", rev = "2222222" }
"#,
    );
    let head_stale = repo.commit_all("chore(deps): 升级 unbound-ui 指针");

    let cfg = repo.load_config();
    let stale_report = migration::evaluate_in(
        &repo.dir,
        &cfg,
        &CheckOptions {
            base: Some(base.clone()),
            head: Some(head_stale.clone()),
            pr_body: None,
        },
    )
    .expect("evaluate stale");
    assert!(stale_report.has_violations());
    assert_eq!(stale_report.downstream_stale_upstreams.len(), 1);
    assert_eq!(
        stale_report.downstream_stale_upstreams[0].name,
        "unbound-ui"
    );
    assert_eq!(
        stale_report.downstream_stale_upstreams[0].kind,
        UpstreamKind::CargoGit
    );
    assert_eq!(migration::report_and_exit_code(&stale_report), 1);

    repo.write(
        ".pengj-templates/migrations.toml",
        r#"
[[upstream]]
name = "unbound-ui"
repo = "unbound-ui/unbound-ui"
kind = "cargo-git"
manifest_path = "Cargo.toml"
last_migrated_ref = "2222222"
"#,
    );
    let head_ok = repo.commit_all("chore(deps): 推进迁移水位线");
    let ok_report = migration::evaluate_in(
        &repo.dir,
        &cfg,
        &CheckOptions {
            base: Some(base),
            head: Some(head_ok),
            pr_body: None,
        },
    )
    .expect("evaluate ok");
    assert!(!ok_report.has_violations());
}

#[test]
fn downstream_release_pin_requires_advancing_last_migrated_ref() {
    let repo = TempRepo::new("downstream-release-pin");
    repo.write(".pengj-templates/gate.toml", "mode = \"english\"\n");
    repo.write(
        ".pengj-templates/migrations.toml",
        r#"
[[upstream]]
name = "unbound-installer"
repo = "unbound-ui/unbound-installer"
kind = "release-pin"
path = "packaging/install.ps1"
pattern = "INSTALLER_VERSION="
last_migrated_ref = "v0.2.0"
"#,
    );
    repo.write(
        "packaging/install.ps1",
        "$INSTALLER_VERSION=\"v0.2.0\"\nWrite-Host \"hello\"\n",
    );
    let base = repo.commit_all("chore(init): 初始化");

    repo.write(
        "packaging/install.ps1",
        "$INSTALLER_VERSION=\"v0.2.0\"\nWrite-Host \"hello world\"\n",
    );
    let head_unrelated = repo.commit_all("chore(pkg): 调整提示语");
    let cfg = repo.load_config();
    assert_eq!(
        migration::check_in(
            &repo.dir,
            &cfg,
            &CheckOptions {
                base: Some(base.clone()),
                head: Some(head_unrelated.clone()),
                pr_body: None,
            }
        )
        .expect("check unrelated"),
        0
    );

    repo.write(
        "packaging/install.ps1",
        "$INSTALLER_VERSION=\"v0.3.0\"\nWrite-Host \"hello world\"\n",
    );
    let head_stale = repo.commit_all("chore(pkg): 升级安装器版本");
    let stale = migration::evaluate_in(
        &repo.dir,
        &cfg,
        &CheckOptions {
            base: Some(base.clone()),
            head: Some(head_stale),
            pr_body: None,
        },
    )
    .expect("evaluate stale");
    assert!(stale.has_violations());
    assert_eq!(stale.downstream_stale_upstreams.len(), 1);
    assert_eq!(
        stale.downstream_stale_upstreams[0].name,
        "unbound-installer"
    );
    assert_eq!(
        stale.downstream_stale_upstreams[0].kind,
        UpstreamKind::ReleasePin
    );

    repo.write(
        ".pengj-templates/migrations.toml",
        r#"
[[upstream]]
name = "unbound-installer"
repo = "unbound-ui/unbound-installer"
kind = "release-pin"
path = "packaging/install.ps1"
pattern = "INSTALLER_VERSION="
last_migrated_ref = "v0.3.0"
"#,
    );
    let head_ok = repo.commit_all("chore(pkg): 推进安装器水位线");
    assert_eq!(
        migration::check_in(
            &repo.dir,
            &cfg,
            &CheckOptions {
                base: Some(base),
                head: Some(head_ok),
                pr_body: None,
            }
        )
        .expect("check ok"),
        0
    );
}

#[test]
fn downstream_submodule_pointer_change_requires_advancing_last_migrated_ref() {
    let sub = TempRepo::new("sub-upstream");
    sub.write("lib.rs", "// v1\n");
    let sub_v1 = sub.commit_all("chore(init): 子仓 v1");
    sub.write("lib.rs", "// v2\n");
    let sub_v2 = sub.commit_all("feat(core): 子仓 v2");

    let repo = TempRepo::new("downstream-submodule");
    repo.write(".pengj-templates/gate.toml", "mode = \"english\"\n");
    repo.write(
        ".pengj-templates/migrations.toml",
        &format!(
            r#"
[[upstream]]
name = "unbound-ui"
repo = "unbound-ui/unbound-ui"
kind = "submodule"
path = "submodules/unbound-ui"
last_migrated_ref = "{sub_v1}"
"#
        ),
    );
    repo.git(&[
        "add",
        ".pengj-templates/gate.toml",
        ".pengj-templates/migrations.toml",
    ]);
    repo.git(&[
        "update-index",
        "--add",
        "--cacheinfo",
        &format!("160000,{sub_v1},submodules/unbound-ui"),
    ]);
    repo.git(&["commit", "-q", "-m", "chore(init): 绑定子模块 v1"]);
    let base = repo.git(&["rev-parse", "HEAD"]);

    repo.git(&[
        "update-index",
        "--cacheinfo",
        &format!("160000,{sub_v2},submodules/unbound-ui"),
    ]);
    repo.git(&["commit", "-q", "-m", "chore(subrepo): 升级子模块至 v2"]);
    let head_stale = repo.git(&["rev-parse", "HEAD"]);

    let cfg = repo.load_config();
    let stale = migration::evaluate_in(
        &repo.dir,
        &cfg,
        &CheckOptions {
            base: Some(base.clone()),
            head: Some(head_stale.clone()),
            pr_body: None,
        },
    )
    .expect("evaluate stale submodule");
    assert!(stale.has_violations());
    assert_eq!(stale.downstream_stale_upstreams.len(), 1);
    assert_eq!(stale.downstream_stale_upstreams[0].name, "unbound-ui");
    assert_eq!(
        stale.downstream_stale_upstreams[0].kind,
        UpstreamKind::Submodule
    );

    let push_refs = vec![PushRef {
        local_ref: "refs/heads/main".to_string(),
        local_sha: head_stale,
        remote_ref: "refs/heads/main".to_string(),
        remote_sha: base.clone(),
    }];
    assert_eq!(
        migration::check_for_push_refs(&repo.dir, &cfg, &push_refs).expect("pre-push check"),
        1
    );

    repo.write(
        ".pengj-templates/migrations.toml",
        &format!(
            r#"
[[upstream]]
name = "unbound-ui"
repo = "unbound-ui/unbound-ui"
kind = "submodule"
path = "submodules/unbound-ui"
last_migrated_ref = "{sub_v2}"
"#
        ),
    );
    repo.git(&["add", ".pengj-templates/migrations.toml"]);
    repo.git(&["commit", "-q", "-m", "chore(subrepo): 同步推进水位线"]);
    let head_ok = repo.git(&["rev-parse", "HEAD"]);
    let push_refs_ok = vec![PushRef {
        local_ref: "refs/heads/main".to_string(),
        local_sha: head_ok.clone(),
        remote_ref: "refs/heads/main".to_string(),
        remote_sha: base.clone(),
    }];
    assert_eq!(
        migration::check_for_push_refs(&repo.dir, &cfg, &push_refs_ok).expect("pre-push check ok"),
        0
    );
    assert!(
        Path::new(&repo.dir)
            .join(".pengj-templates/migrations.toml")
            .is_file()
    );
}

#[test]
fn diverged_default_branch_uses_merge_base_to_avoid_false_positive() {
    let repo = TempRepo::new("merge-base-diverged");
    repo.write(
        ".pengj-templates/gate.toml",
        r#"
mode = "english"

[migration]
watch_paths = ["crates/core/src/**"]
"#,
    );
    repo.write(
        "crates/core/src/lib.rs",
        "pub fn v1() {}
",
    );
    repo.write(
        "README.md",
        "# hello
",
    );
    repo.commit_all("chore(init): 初始化");

    repo.git(&["checkout", "-q", "-b", "feat/readme-only"]);
    repo.write(
        "README.md",
        "# hello world
",
    );
    let feat_head = repo.commit_all("docs(readme): 更新说明");

    repo.git(&["checkout", "-q", "main"]);
    repo.write(
        "crates/core/src/lib.rs",
        "pub fn v2() {}
",
    );
    repo.write(
        "docs/migrations/2026-12-16-v2.md",
        "---
id: 2026-12-16-v2
kind: breaking
---
",
    );
    repo.commit_all("feat(core): 主干并行变更");

    repo.git(&["checkout", "-q", "feat/readme-only"]);
    let cfg = repo.load_config();
    let report = migration::evaluate_in(
        &repo.dir,
        &cfg,
        &CheckOptions {
            base: Some("main".to_string()),
            head: Some(feat_head),
            pr_body: None,
        },
    )
    .expect("evaluate diverged branch");
    assert!(
        !report.has_violations(),
        "diverged main commits must not cause false violations: {report:?}"
    );
}

#[test]
fn auto_base_prefers_origin_head_on_non_main_default_branch() {
    let repo = TempRepo::new("origin-head-dev");
    repo.git(&["branch", "-m", "dev"]);
    repo.write(
        ".pengj-templates/gate.toml",
        r#"
mode = "english"

[migration]
watch_paths = ["crates/core/src/**"]
"#,
    );
    repo.write(
        "crates/core/src/lib.rs",
        "pub fn init() {}
",
    );
    let dev_base = repo.commit_all("chore(init): 初始化 dev 默认分支");

    repo.git(&["update-ref", "refs/remotes/origin/dev", &dev_base]);
    repo.git(&[
        "symbolic-ref",
        "refs/remotes/origin/HEAD",
        "refs/remotes/origin/dev",
    ]);

    repo.git(&["checkout", "-q", "-b", "feat/two-commits"]);
    repo.write(
        "crates/core/src/lib.rs",
        "pub fn changed() {}
",
    );
    repo.commit_all("feat(core): 修改监控路径");
    repo.write(
        "README.md",
        "note
",
    );
    repo.commit_all("docs(readme): 补充说明");

    let cfg = repo.load_config();
    let report = migration::evaluate_in(&repo.dir, &cfg, &CheckOptions::default())
        .expect("evaluate origin/HEAD");
    assert!(
        report.has_violations(),
        "must detect watched path change in earlier commit via origin/HEAD"
    );
    assert_eq!(
        report.upstream_missing_files,
        vec!["crates/core/src/lib.rs"]
    );
}
