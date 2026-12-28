use std::path::{Path, PathBuf};
use std::process::Command;
use std::time::{SystemTime, UNIX_EPOCH};

struct TempRepo(PathBuf);

impl TempRepo {
    fn new(tag: &str) -> Self {
        let nanos = SystemTime::now()
            .duration_since(UNIX_EPOCH)
            .expect("system clock")
            .as_nanos();
        let dir = std::env::temp_dir().join(format!(
            "pengj-templates-empty-gate-{tag}-{}-{nanos}",
            std::process::id()
        ));
        std::fs::create_dir_all(&dir).expect("create temp repo");
        Self(dir)
    }

    fn path(&self) -> &Path {
        &self.0
    }
}

impl Drop for TempRepo {
    fn drop(&mut self) {
        let _ = std::fs::remove_dir_all(&self.0);
    }
}

fn repo_root() -> PathBuf {
    PathBuf::from(env!("CARGO_MANIFEST_DIR"))
        .parent()
        .expect("crates/")
        .parent()
        .expect("repo root")
        .to_path_buf()
}

fn run_ok(cmd: &mut Command, label: &str) -> String {
    let out = cmd
        .output()
        .unwrap_or_else(|e| panic!("{label}: spawn failed: {e}"));
    let stdout = String::from_utf8_lossy(&out.stdout).to_string();
    let stderr = String::from_utf8_lossy(&out.stderr).to_string();
    assert!(
        out.status.success(),
        "{label} failed (status {:?})\nstdout:\n{stdout}\nstderr:\n{stderr}",
        out.status.code()
    );
    stdout
}

#[test]
fn empty_repo_with_rust_workspace_and_visual_delivery_passes_all_static_gates_with_zero_patches() {
    let root = repo_root();
    let cli = env!("CARGO_BIN_EXE_pengj-templates-cli");
    let temp = TempRepo::new("rust-visual");
    let project_dir = temp.path().join("demo-app");

    run_ok(
        Command::new(cli)
            .args([
                "create",
                "--no-update-check",
                "--templates",
                root.join("templates").to_str().expect("utf8 templates"),
                "--archetype",
                "rust-desktop-app",
                "--visibility",
                "public",
                "--repo-lang",
                "zh",
                "-o",
                temp.path().to_str().expect("utf8 path"),
                "demo-app",
            ])
            .current_dir(&root),
        "pengj-templates-cli create",
    );

    run_ok(
        Command::new("git")
            .args(["init", "-b", "main"])
            .current_dir(&project_dir),
        "git init",
    );
    run_ok(
        Command::new("git")
            .args(["config", "user.name", "Test Bot"])
            .current_dir(&project_dir),
        "git config user.name",
    );
    run_ok(
        Command::new("git")
            .args(["config", "user.email", "test@example.com"])
            .current_dir(&project_dir),
        "git config user.email",
    );

    run_ok(
        Command::new("git")
            .args(["add", "-A"])
            .current_dir(&project_dir),
        "git add",
    );
    run_ok(
        Command::new("git")
            .args(["commit", "-m", "chore: 初始化空仓库模板"])
            .current_dir(&project_dir),
        "git commit",
    );

    for sub in [
        "check-commits",
        "check-adr",
        "check-ci-lang",
        "check-comments",
        "check-visual",
    ] {
        run_ok(
            Command::new(cli)
                .args(["gate", sub])
                .current_dir(&project_dir),
            &format!("gate {sub}"),
        );
    }

    run_ok(
        Command::new(cli)
            .args([
                "check-lang",
                "--dir",
                project_dir.to_str().expect("utf8 path"),
            ])
            .current_dir(&root),
        "check-lang",
    );
}

#[test]
fn multimodal_visual_capture_and_windows_unit_test_contracts_hold() {
    let root = repo_root();

    let visual_wf =
        std::fs::read_to_string(root.join(".github/workflows/visual-capture-reusable.yml"))
            .expect("read visual-capture-reusable.yml");
    assert!(visual_wf.contains("VISUAL_AUDIO_FLOWS_JSON"));
    assert!(visual_wf.contains("missing-audio-stream:"));
    assert!(visual_wf.contains("silent-audio-track:"));
    assert!(visual_wf.contains("\"-c:a\", \"aac\""));

    let sync_script = std::fs::read_to_string(root.join(
        "templates/visual-delivery/.agents/skills/visual-boards/scripts/sync-visual-board.mjs",
    ))
    .expect("read sync-visual-board.mjs");
    assert!(
        sync_script.is_ascii(),
        "sync-visual-board.mjs must remain 100% pure ASCII"
    );
    assert!(sync_script.contains("--require-audio"));
    assert!(sync_script.contains("--min-audio-db"));

    let rust_ci = std::fs::read_to_string(root.join(".github/workflows/rust-ci-reusable.yml"))
        .expect("read rust-ci-reusable.yml");
    assert!(rust_ci.contains("windows_run_tests:"));
    assert!(rust_ci.contains("windows_test_args:"));
    assert!(rust_ci.contains("cargo nextest run --profile ci $WINDOWS_TEST_ARGS"));
}
