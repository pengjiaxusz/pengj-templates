use std::io::{IsTerminal, Read};
use std::path::Path;
use std::process::Command;

pub struct PushRef {
    pub local_ref: String,
    pub local_sha: String,
    pub remote_ref: String,
    pub remote_sha: String,
}

pub fn parse_refs(stdin: &str) -> Vec<PushRef> {
    let mut refs = Vec::new();
    for line in stdin.lines() {
        let fields: Vec<&str> = line.split_whitespace().collect();
        if fields.len() < 4 {
            continue;
        }
        let local_sha = fields[1];
        if local_sha.chars().all(|c| c == '0') {
            continue;
        }
        refs.push(PushRef {
            local_ref: fields[0].to_string(),
            local_sha: local_sha.to_string(),
            remote_ref: fields[2].to_string(),
            remote_sha: fields[3].to_string(),
        });
    }
    refs
}

pub fn read_refs() -> Vec<PushRef> {
    if std::io::stdin().is_terminal() {
        return Vec::new();
    }
    let mut buffer = String::new();
    if std::io::stdin().read_to_string(&mut buffer).is_err() {
        return Vec::new();
    }
    parse_refs(&buffer)
}

fn short(sha: &str) -> &str {
    &sha[..sha.len().min(8)]
}

pub fn report_refs(refs: &[PushRef]) {
    for item in refs {
        let remote = if item.remote_sha.chars().all(|c| c == '0') {
            "new".to_string()
        } else {
            short(&item.remote_sha).to_string()
        };
        println!(
            "[gate] pre-push: {} -> {} ({} .. {})",
            item.local_ref,
            item.remote_ref,
            remote,
            short(&item.local_sha)
        );
    }
}

pub fn is_doc_only_path(path: &str) -> bool {
    let normalized = path.replace('\\', "/");
    let p = normalized.trim().trim_start_matches("./");
    if p.is_empty() {
        return true;
    }
    if p.starts_with("docs/")
        || p.starts_with(".agents/")
        || p == ".github/pull_request_template.md"
    {
        return true;
    }
    if !p.contains('/') && (p.ends_with(".md") || p.starts_with("LICENSE")) {
        return true;
    }
    false
}

pub fn has_code_changes(files: &[String]) -> bool {
    files.iter().any(|f| !is_doc_only_path(f))
}

pub fn changed_rust_files(files: &[String]) -> Vec<String> {
    let mut seen = std::collections::BTreeSet::new();
    let mut out = Vec::new();
    for file in files {
        let normalized = file.replace('\\', "/");
        if normalized.ends_with(".rs") && seen.insert(normalized.clone()) {
            out.push(normalized);
        }
    }
    out
}

pub fn changed_files_for_refs(dir: &Path, refs: &[PushRef]) -> Option<Vec<String>> {
    if refs.is_empty() {
        return None;
    }
    let mut files = Vec::new();
    for item in refs {
        let is_new_branch = item.remote_sha.chars().all(|c| c == '0');
        let output = if is_new_branch {
            Command::new("git")
                .current_dir(dir)
                .args([
                    "log",
                    "--format=",
                    "--name-only",
                    &item.local_sha,
                    "--not",
                    "--remotes",
                ])
                .output()
                .ok()?
        } else {
            let range = format!("{}..{}", item.remote_sha, item.local_sha);
            Command::new("git")
                .current_dir(dir)
                .args(["diff", "--name-only", &range])
                .output()
                .ok()?
        };
        if !output.status.success() {
            return None;
        }
        for line in String::from_utf8_lossy(&output.stdout).lines() {
            let trimmed = line.trim();
            if !trimmed.is_empty() {
                files.push(trimmed.to_string());
            }
        }
    }
    Some(files)
}

pub fn check_fmt() -> Result<(), String> {
    check_fmt_with_sandbox(is_cloud_sandbox())
}

fn check_fmt_with_sandbox(cloud_sandbox: bool) -> Result<(), String> {
    if cloud_sandbox {
        eprintln!(
            "[gate] pre-push: PENGJ_CLOUD_SANDBOX=1 detected, skipping local `cargo fmt --check`; verify formatting via `devbox fmt-diff`."
        );
        return Ok(());
    }
    if !Path::new("Cargo.toml").exists() {
        return Ok(());
    }
    println!("[gate] pre-push: cargo fmt --check");
    let output = Command::new("cargo")
        .args(["fmt", "--check"])
        .output()
        .map_err(|error| {
            format!("cannot run `cargo fmt`: {error}\n  install the toolchain with rustup")
        })?;
    if output.status.success() {
        return Ok(());
    }
    let stdout = String::from_utf8_lossy(&output.stdout);
    let stderr = String::from_utf8_lossy(&output.stderr);
    let detail = if stderr.trim().is_empty() {
        stdout.trim().to_string()
    } else {
        stderr.trim().to_string()
    };
    Err(format!(
        "formatting is not clean, and CI's `cargo fmt --check` would fail the same way.\n  \
         run `cargo fmt` (or `just fmt`), review the diff, then push again.\n{detail}"
    ))
}

pub fn check_fmt_files(files: &[String]) -> Result<(), String> {
    check_fmt_files_with_sandbox(files, is_cloud_sandbox())
}

fn check_fmt_files_with_sandbox(files: &[String], cloud_sandbox: bool) -> Result<(), String> {
    if cloud_sandbox {
        eprintln!(
            "[gate] pre-push: PENGJ_CLOUD_SANDBOX=1 detected, skipping local `rustfmt --check`; verify formatting via `devbox fmt-diff`."
        );
        return Ok(());
    }
    if !Path::new("Cargo.toml").exists() {
        return Ok(());
    }
    let existing: Vec<&String> = files
        .iter()
        .filter(|file| {
            let norm = file.replace('\\', "/");
            norm.ends_with(".rs")
                && !norm.starts_with("submodules/")
                && Path::new(file.as_str()).is_file()
        })
        .collect();
    if existing.is_empty() {
        println!("[gate] pre-push: fmt.scope=diff (no changed Rust files, skipping)");
        return Ok(());
    }
    println!(
        "[gate] pre-push: rustfmt --check ({} changed Rust file(s))",
        existing.len()
    );
    let has_rustfmt_toml = Path::new("rustfmt.toml").is_file();
    if has_rustfmt_toml {
        let mut cmd = Command::new("rustfmt");
        cmd.args(["--check", "--config-path", "rustfmt.toml"]);
        for file in &existing {
            cmd.arg(file.as_str());
        }
        let output = cmd.output().map_err(|error| {
            format!("cannot run `rustfmt`: {error}\n  install the component with `rustup component add rustfmt`")
        })?;
        if !output.status.success() {
            let stdout = String::from_utf8_lossy(&output.stdout);
            let stderr = String::from_utf8_lossy(&output.stderr);
            let detail = if stderr.trim().is_empty() {
                stdout.trim().to_string()
            } else {
                stderr.trim().to_string()
            };
            return Err(format!(
                "formatting is not clean for changed Rust file(s), and CI's diff fmt check would fail the same way.\n  \
                 run `just fmt-diff` (or `rustfmt --config-path rustfmt.toml <files>`), review the diff, then push again.\n{detail}"
            ));
        }
        return Ok(());
    }
    for file in &existing {
        let edition = crate::fmt::edition_for(Path::new(file.as_str()));
        let output = Command::new("rustfmt")
            .args(["--check", "--edition", &edition, file.as_str()])
            .output()
            .map_err(|error| {
                format!("cannot run `rustfmt`: {error}\n  install the component with `rustup component add rustfmt`")
            })?;
        if !output.status.success() {
            let stdout = String::from_utf8_lossy(&output.stdout);
            let stderr = String::from_utf8_lossy(&output.stderr);
            let detail = if stderr.trim().is_empty() {
                stdout.trim().to_string()
            } else {
                stderr.trim().to_string()
            };
            return Err(format!(
                "formatting is not clean for changed Rust file `{file}`.\n  \
                 run `rustfmt --edition {edition} {file}`, review the diff, then push again.\n{detail}"
            ));
        }
    }
    Ok(())
}

pub const CLOUD_SANDBOX_ENV: &str = "PENGJ_CLOUD_SANDBOX";

pub fn is_cloud_sandbox_value(raw: &str) -> bool {
    raw.trim() == "1"
}

pub fn is_cloud_sandbox() -> bool {
    std::env::var(CLOUD_SANDBOX_ENV)
        .map(|val| is_cloud_sandbox_value(&val))
        .unwrap_or(false)
}

pub const SKIP_COMMANDS_ENV: &str = "PENGJ_GATE_SKIP_PREPUSH_COMMANDS";

pub fn parse_skip_flag(raw: &str) -> bool {
    matches!(
        raw.trim().to_ascii_lowercase().as_str(),
        "1" | "true" | "yes"
    )
}

pub fn skip_commands_requested() -> bool {
    std::env::var(SKIP_COMMANDS_ENV)
        .map(|val| parse_skip_flag(&val))
        .unwrap_or(false)
}

pub fn check_comments(dir: &Path, config: &crate::config::Config) -> Result<u8, String> {
    if config.is_disabled("comment-guard") {
        return Ok(0);
    }
    println!("[gate] pre-push: comment-guard");
    crate::comment_guard::check(dir, config)
}

pub fn run_commands(commands: &[String]) -> Result<u8, String> {
    for command in commands {
        let mut parts = command.split_whitespace();
        let Some(program) = parts.next() else {
            continue;
        };
        let args: Vec<&str> = parts.collect();
        println!("[gate] pre-push: {command}");
        let status = Command::new(program)
            .args(&args)
            .status()
            .map_err(|error| {
                format!("cannot run `{command}`: {error}\n  check `.pengj-templates/gate.toml`")
            })?;
        if !status.success() {
            eprintln!("[gate] pre-push blocked: `{command}` failed");
            return Ok(1);
        }
    }
    Ok(0)
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn parses_a_new_branch() {
        let refs = parse_refs("refs/heads/main\tabc123\trefs/heads/main\t0000000000000000000\n");
        assert_eq!(refs.len(), 1);
        assert_eq!(refs[0].local_ref, "refs/heads/main");
        assert_eq!(refs[0].local_sha, "abc123");
        assert_eq!(refs[0].remote_ref, "refs/heads/main");
    }

    #[test]
    fn skips_branch_deletion() {
        let refs = parse_refs(
            "(delete)\t0000000000000000000000000000000000000000\trefs/heads/old\tdeadbeef\n",
        );
        assert!(refs.is_empty(), "a deletion carries nothing to check");
    }

    #[test]
    fn skips_malformed_lines() {
        assert!(parse_refs("only-two\tfields\n").is_empty());
        assert!(parse_refs("\n\n").is_empty());
    }

    #[test]
    fn keeps_every_ref_of_a_multi_ref_push() {
        let stdin = "\
refs/heads/a\t1111\trefs/heads/a\t0000
refs/heads/b\t2222\trefs/heads/b\t3333
";
        let refs = parse_refs(stdin);
        assert_eq!(refs.len(), 2);
        assert_eq!(refs[1].remote_sha, "3333");
    }

    #[test]
    fn splits_a_command_into_program_and_args() {
        let mut parts = "just  gate-lang".split_whitespace();
        assert_eq!(parts.next(), Some("just"));
        assert_eq!(parts.collect::<Vec<_>>(), vec!["gate-lang"]);
    }

    #[test]
    fn parses_skip_commands_flag() {
        assert!(parse_skip_flag("1"));
        assert!(parse_skip_flag("true"));
        assert!(parse_skip_flag(" TRUE "));
        assert!(parse_skip_flag("yes"));
        assert!(!parse_skip_flag(""));
        assert!(!parse_skip_flag("0"));
        assert!(!parse_skip_flag("false"));
    }

    #[test]
    fn detects_cloud_sandbox_env_value() {
        assert!(is_cloud_sandbox_value("1"));
        assert!(is_cloud_sandbox_value(" 1 "));
        assert!(!is_cloud_sandbox_value(""));
        assert!(!is_cloud_sandbox_value("0"));
        assert!(!is_cloud_sandbox_value("true"));
        assert!(!is_cloud_sandbox_value("2"));
    }

    #[test]
    fn cloud_sandbox_skips_local_fmt_checks_cleanly() {
        assert!(check_fmt_with_sandbox(true).is_ok());
        assert!(
            check_fmt_files_with_sandbox(&["crates/gate/src/prepush.rs".to_string()], true).is_ok()
        );
    }

    #[test]
    fn classifies_doc_only_and_code_paths() {
        assert!(is_doc_only_path("README.md"));
        assert!(is_doc_only_path("GLOSSARY.md"));
        assert!(is_doc_only_path("docs/adr/0032-linux.md"));
        assert!(is_doc_only_path(".agents/skills/foo/SKILL.md"));
        assert!(is_doc_only_path(".github/pull_request_template.md"));
        assert!(is_doc_only_path("LICENSE-MIT"));
        assert!(!is_doc_only_path("crates/gate/src/prepush.rs"));
        assert!(!is_doc_only_path("Cargo.toml"));
        assert!(!is_doc_only_path("templates/agent/AGENTS.md"));
        assert!(!is_doc_only_path(".github/workflows/ci.yml"));

        assert!(!has_code_changes(&[
            "README.md".to_string(),
            "docs/adr/0001.md".to_string(),
        ]));
        assert!(has_code_changes(&[
            "README.md".to_string(),
            "src/lib.rs".to_string(),
        ]));
        assert_eq!(
            changed_rust_files(&[
                "README.md".to_string(),
                "src/lib.rs".to_string(),
                "src\\lib.rs".to_string(),
                "crates/a/src/main.rs".to_string(),
            ]),
            vec!["src/lib.rs".to_string(), "crates/a/src/main.rs".to_string()]
        );
    }

    #[test]
    fn detects_docs_only_and_mixed_pushes_in_git_repo() {
        let dir =
            std::env::temp_dir().join(format!("pengj-gate-prepush-diff-{}", std::process::id()));
        let _ = std::fs::remove_dir_all(&dir);
        std::fs::create_dir_all(&dir).expect("create temp dir");

        let run_git = |args: &[&str]| {
            let out = Command::new("git")
                .current_dir(&dir)
                .args(args)
                .output()
                .expect("run git");
            assert!(
                out.status.success(),
                "git {:?} failed: {}",
                args,
                String::from_utf8_lossy(&out.stderr)
            );
            String::from_utf8_lossy(&out.stdout).trim().to_string()
        };

        run_git(&["init"]);
        run_git(&["config", "user.name", "tester"]);
        run_git(&["config", "user.email", "tester@example.com"]);
        std::fs::write(
            dir.join("README.md"),
            "init
",
        )
        .expect("write");
        run_git(&["add", "README.md"]);
        run_git(&["commit", "-m", "docs(init): 初始提交"]);
        let base_sha = run_git(&["rev-parse", "HEAD"]);

        std::fs::create_dir_all(dir.join("docs/adr")).expect("mkdir");
        std::fs::write(
            dir.join("docs/adr/0001.md"),
            "# ADR
",
        )
        .expect("write");
        run_git(&["add", "docs/adr/0001.md"]);
        run_git(&["commit", "-m", "docs(adr): 新增文档"]);
        let docs_sha = run_git(&["rev-parse", "HEAD"]);

        let docs_ref = vec![PushRef {
            local_ref: "refs/heads/main".to_string(),
            local_sha: docs_sha.clone(),
            remote_ref: "refs/heads/main".to_string(),
            remote_sha: base_sha.clone(),
        }];
        let files = changed_files_for_refs(&dir, &docs_ref).expect("should detect range");
        assert!(
            !has_code_changes(&files),
            "pure docs push should not have code changes"
        );

        std::fs::create_dir_all(dir.join("src")).expect("mkdir");
        std::fs::write(
            dir.join("src/lib.rs"),
            "pub fn f() {}
",
        )
        .expect("write");
        run_git(&["add", "src/lib.rs"]);
        run_git(&["commit", "-m", "feat(core): 新增函数"]);
        let code_sha = run_git(&["rev-parse", "HEAD"]);

        let code_ref = vec![PushRef {
            local_ref: "refs/heads/main".to_string(),
            local_sha: code_sha,
            remote_ref: "refs/heads/main".to_string(),
            remote_sha: docs_sha,
        }];
        let files = changed_files_for_refs(&dir, &code_ref).expect("should detect range");
        assert!(
            has_code_changes(&files),
            "code push should report code changes"
        );

        assert!(changed_files_for_refs(&dir, &[]).is_none());

        let _ = std::fs::remove_dir_all(&dir);
    }

    #[test]
    fn check_comments_runs_when_enabled_and_skips_when_disabled() {
        let dir = std::env::temp_dir().join(format!(
            "pengj-gate-prepush-comments-{}",
            std::process::id()
        ));
        let _ = std::fs::remove_dir_all(&dir);
        std::fs::create_dir_all(dir.join("src")).expect("mkdir");
        std::fs::write(dir.join("src/lib.rs"), "// forbidden\nfn f() {}\n").expect("write");

        let enabled = crate::config::parse("mode = \"chinese\"\n").expect("parse");
        assert_eq!(check_comments(&dir, &enabled).expect("check"), 1);

        let disabled =
            crate::config::parse("[project]\ndisabled = [\"comment-guard\"]\n").expect("parse");
        assert_eq!(check_comments(&dir, &disabled).expect("check"), 0);

        let _ = std::fs::remove_dir_all(&dir);
    }
}
