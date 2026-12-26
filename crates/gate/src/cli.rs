use crate::{
    adr, cargo_lock, ci_lang, comment_guard, commit, config, fmt, git, hooks, migration, prepush,
    release_workflow, test_layout, ui_copy_leak, visual,
};

pub const HELP: &str = "\
pengj-templates-cli gate - commit gate for Rust repositories

USAGE
  pengj-templates-cli gate [audit|check]                run whole-repository gate checks
  pengj-templates-cli gate fmt [FILES...]               rustfmt the given files and re-stage them
  pengj-templates-cli gate commit-msg FILE              validate a commit message
  pengj-templates-cli gate hook pre-commit              staged rustfmt + repository gate checks
  pengj-templates-cli gate hook pre-push                fmt --check + comment guard + prepush.commands
  pengj-templates-cli gate hook commit-msg FILE         commit message validation
  pengj-templates-cli gate hooks install                point core.hooksPath at .githooks
  pengj-templates-cli gate check-commits [--base REF]   validate the commit messages in a range
  pengj-templates-cli gate check-adr                    verify docs/adr/ 4-digit prefix uniqueness
  pengj-templates-cli gate check-cargo-lock             verify Cargo.lock matches Cargo.toml offline
  pengj-templates-cli gate check-ci-lang                verify .github/workflows/ language matches repo_lang
  pengj-templates-cli gate check-comments               verify Rust source files contain no forbidden comments
  pengj-templates-cli gate check-test-layout            verify configured crate tests/ have no scattered top-level files
  pengj-templates-cli gate check-migration [FLAGS]      verify upstream migration docs and downstream watermarks
  pengj-templates-cli gate check-ui-copy                verify user-facing UI copy does not leak internal dev info
  pengj-templates-cli gate check-visual [FLAGS]         verify visual manifest scripts, coverage hook and PR ui_paths linkage
  pengj-templates-cli gate selftest                     run the built-in rule self-test
";

struct AuditArgs {
    staged: bool,
}

fn parse_audit_args(args: &[String]) -> Result<AuditArgs, String> {
    let mut parsed = AuditArgs { staged: false };
    for arg in args {
        if arg == "--staged" {
            parsed.staged = true;
        } else if arg.starts_with("--") {
            return Err(format!("unknown flag: {arg}"));
        }
    }
    Ok(parsed)
}

fn audit_command(args: &[String]) -> Result<u8, String> {
    let parsed = parse_audit_args(args)?;
    let cwd = std::env::current_dir().unwrap_or_default();
    let (config, _) = config::load(&cwd)?;
    if parsed.staged {
        return run_pre_commit_repo_checks(&cwd, &config);
    }
    if !config.is_disabled("adr") {
        let adr_code = adr::check(&cwd)?;
        if adr_code != 0 {
            return Ok(adr_code);
        }
    }
    if !config.is_disabled("cargo-lock") {
        let lock_code = cargo_lock::check(&cwd)?;
        if lock_code != 0 {
            return Ok(lock_code);
        }
    }
    if !config.is_disabled("release-workflow") {
        let release_wf_code = release_workflow::check(&cwd)?;
        if release_wf_code != 0 {
            return Ok(release_wf_code);
        }
    }
    if !config.is_disabled("ci-lang") {
        let ci_lang_code = ci_lang::check(&cwd, &config)?;
        if ci_lang_code != 0 {
            return Ok(ci_lang_code);
        }
    }
    let layout_code = test_layout::check(&cwd, &config)?;
    if layout_code != 0 {
        return Ok(layout_code);
    }
    if !config.is_disabled("migration") {
        let migration_code = migration::check_default(&cwd, &config)?;
        if migration_code != 0 {
            return Ok(migration_code);
        }
    }
    if !config.is_disabled("ui-copy-leak") {
        let ui_copy_code = ui_copy_leak::check(&cwd, &config)?;
        if ui_copy_code != 0 {
            return Ok(ui_copy_code);
        }
    }
    if !config.is_disabled("comment-guard") {
        let comment_code = comment_guard::check(&cwd, &config)?;
        if comment_code != 0 {
            return Ok(comment_code);
        }
    }
    if !config.is_disabled("visual") {
        let visual_code = visual::check_static(&cwd, &config)?;
        if visual_code != 0 {
            return Ok(visual_code);
        }
    }
    Ok(0)
}

fn run_pre_commit_repo_checks(
    cwd: &std::path::Path,
    config: &config::Config,
) -> Result<u8, String> {
    if !config.is_disabled("adr") {
        let adr_code = adr::check(cwd)?;
        if adr_code != 0 {
            return Ok(adr_code);
        }
    }
    if !config.is_disabled("release-workflow") {
        let release_wf_code = release_workflow::check(cwd)?;
        if release_wf_code != 0 {
            return Ok(release_wf_code);
        }
    }
    if !config.is_disabled("ci-lang") {
        let ci_lang_code = ci_lang::check(cwd, config)?;
        if ci_lang_code != 0 {
            return Ok(ci_lang_code);
        }
    }
    let layout_code = test_layout::check(cwd, config)?;
    if layout_code != 0 {
        return Ok(layout_code);
    }
    if !config.is_disabled("visual") {
        let visual_code = visual::check_static(cwd, config)?;
        if visual_code != 0 {
            return Ok(visual_code);
        }
    }
    if !config.is_disabled("cargo-lock") {
        let staged_all = git::staged_all_files()?;
        if cargo_lock::touches_cargo_files(&staged_all) {
            let lock_code = cargo_lock::check(cwd)?;
            if lock_code != 0 {
                return Ok(lock_code);
            }
        }
    }
    Ok(0)
}

fn maybe_run_pre_commit_fmt(
    config: &config::Config,
    files: &[String],
    cloud_sandbox: bool,
) -> Result<bool, String> {
    if config.is_disabled("fmt") {
        return Ok(false);
    }
    if cloud_sandbox {
        eprintln!(
            "[gate] pre-commit: PENGJ_CLOUD_SANDBOX=1 detected, skipping local `rustfmt`; verify formatting via `devbox fmt-diff`."
        );
        return Ok(false);
    }
    fmt::run(files)?;
    Ok(true)
}

fn hook_pre_commit() -> Result<u8, String> {
    let cwd = std::env::current_dir().unwrap_or_default();
    let (config, _) = config::load(&cwd)?;

    let repo_code = run_pre_commit_repo_checks(&cwd, &config)?;
    if repo_code != 0 {
        return Ok(repo_code);
    }

    let files = git::staged_rust_files()?;
    if files.is_empty() {
        return Ok(0);
    }

    maybe_run_pre_commit_fmt(&config, &files, prepush::is_cloud_sandbox())?;
    Ok(0)
}

fn hook_pre_push() -> Result<u8, String> {
    let refs = prepush::read_refs();
    prepush::report_refs(&refs);

    let cwd = std::env::current_dir().unwrap_or_default();
    let (config, _) = config::load(&cwd)?;

    if !config.is_disabled("adr") {
        let adr_code = adr::check(&cwd)?;
        if adr_code != 0 {
            return Ok(adr_code);
        }
    }
    if !config.is_disabled("release-workflow") {
        let release_wf_code = release_workflow::check(&cwd)?;
        if release_wf_code != 0 {
            return Ok(release_wf_code);
        }
    }
    if !config.is_disabled("ci-lang") {
        let ci_lang_code = ci_lang::check(&cwd, &config)?;
        if ci_lang_code != 0 {
            return Ok(ci_lang_code);
        }
    }
    let layout_code = test_layout::check(&cwd, &config)?;
    if layout_code != 0 {
        return Ok(layout_code);
    }
    if !config.is_disabled("visual") {
        let visual_code = visual::check_static(&cwd, &config)?;
        if visual_code != 0 {
            return Ok(visual_code);
        }
    }
    if !config.is_disabled("migration") {
        let migration_code = migration::check_for_push_refs(&cwd, &config, &refs)?;
        if migration_code != 0 {
            return Ok(migration_code);
        }
    }

    let changed_files = if !refs.is_empty() {
        prepush::changed_files_for_refs(&cwd, &refs)
    } else {
        None
    };
    if let Some(files) = &changed_files
        && !prepush::has_code_changes(files)
    {
        println!(
            "[gate] pre-push: docs-only changes ({} file(s)), skipping fmt, comment-guard and custom commands",
            files.len()
        );
        return Ok(0);
    }

    if !config.is_disabled("cargo-lock")
        && changed_files
            .as_deref()
            .map(cargo_lock::touches_cargo_files)
            .unwrap_or(true)
    {
        let lock_code = cargo_lock::check(&cwd)?;
        if lock_code != 0 {
            return Ok(lock_code);
        }
    }

    let mut fmt_err: Option<String> = None;
    if !config.is_disabled("fmt") {
        let fmt_result = match config.fmt_scope()? {
            config::FmtScope::All => prepush::check_fmt(),
            config::FmtScope::Diff => {
                match changed_files.as_deref().map(prepush::changed_rust_files) {
                    Some(rs_files) => prepush::check_fmt_files(&rs_files),
                    None => {
                        println!(
                            "[gate] pre-push: fmt.scope=diff (no push range provided, skipping whole-tree fmt check)"
                        );
                        Ok(())
                    }
                }
            }
        };
        if let Err(err) = fmt_result {
            fmt_err = Some(err);
        }
    }
    let mut comment_failed = false;
    if !config.is_disabled("comment-guard") && prepush::check_comments(&cwd, &config)? != 0 {
        comment_failed = true;
    }
    if let Some(err) = fmt_err {
        return Err(err);
    }
    if comment_failed {
        return Ok(1);
    }

    let commands = config
        .list("prepush.commands")
        .map(<[String]>::to_vec)
        .unwrap_or_default();
    if !commands.is_empty() && prepush::skip_commands_requested() {
        println!(
            "[gate] pre-push: skipping {} custom command(s) ({} is set)",
            commands.len(),
            prepush::SKIP_COMMANDS_ENV
        );
    } else {
        let code = prepush::run_commands(&commands)?;
        if code != 0 {
            return Ok(code);
        }
    }

    println!("[gate] pre-push passed");
    Ok(0)
}

fn self_test() -> u8 {
    let legacy_cfg = config::parse(
        "mode = \"chinese\"\n[lang]\nmax_ratio = 0.01\n[project]\ndisabled = [\"lang-guard\"]\n",
    );
    let zh_rules = commit::Rules::from_config(&config::parse("repo_lang = \"zh\"\n").unwrap());
    let comment_whitelist_ok = comment_guard::scan_content(
        "sample.rs",
        "// SPDX-License-Identifier: MIT\n// PENGJ_TEMPLATE_START\n// PENGJ_TEMPLATE_END\n// SAFETY: ok\n// continuation\nlet x = 1; // ui-copy-ok: label\n",
    )
    .is_empty();
    let comment_blocks_retired = comment_guard::scan_content(
        "sample.rs",
        "// lang-allow: old\nlet x = 1; // lang-ok: old\n",
    )
    .len()
        == 2;
    let cases = [
        (
            "config tolerates legacy mode/lang/disabled",
            legacy_cfg.is_ok(),
        ),
        (
            "commit accepts Chinese subject when repo_lang=zh",
            commit::validate("feat: 新增门禁自检用例", &zh_rules).is_empty(),
        ),
        (
            "comment-guard allows 4 whitelisted marker classes",
            comment_whitelist_ok,
        ),
        (
            "comment-guard rejects retired lang-ok and lang-allow",
            comment_blocks_retired,
        ),
    ];
    let mut failed = 0;
    for (name, ok) in &cases {
        println!("{} {name}", if *ok { "ok  " } else { "FAIL" });
        if !ok {
            failed += 1;
        }
    }
    if failed > 0 {
        eprintln!("[gate] self-test failed: {failed}/{}", cases.len());
        1
    } else {
        println!("[gate] self-test passed: {} cases", cases.len());
        0
    }
}

fn check_commits(rest: &[String]) -> Result<u8, String> {
    let mut base: Option<String> = None;
    let mut head: Option<String> = None;
    let mut index = 0;
    while index < rest.len() {
        let flag = rest[index].as_str();
        let value = rest.get(index + 1).ok_or_else(|| {
            format!("{flag} needs a value; expected a git ref, e.g. --base origin/main")
        })?;
        match flag {
            "--base" => base = Some(value.clone()),
            "--head" => head = Some(value.clone()),
            other => {
                return Err(format!(
                    "unknown flag for check-commits: {other}; expected --base or --head"
                ));
            }
        }
        index += 2;
    }

    let report = commit::check_commits(base.as_deref(), head.as_deref())?;

    if report.range.is_empty() {
        println!(
            "[gate] the commit gate is disabled in .pengj-templates/gate.toml; nothing to check"
        );
        return Ok(0);
    }
    if report.checked == 0 {
        println!("[gate] no commits in {}; nothing to check", report.range);
        return Ok(0);
    }

    for rejected in &report.rejected {
        let short = &rejected.sha[..rejected.sha.len().min(8)];
        eprintln!("[gate] commit {short} was rejected: {}", rejected.subject);
        for issue in &rejected.issues {
            eprintln!("  - {issue}");
        }
    }

    if !report.rejected.is_empty() {
        eprintln!(
            "[gate] {}/{} commit(s) in {} were rejected",
            report.rejected.len(),
            report.checked,
            report.range
        );
        Ok(1)
    } else {
        println!(
            "[gate] commit messages passed: {} commit(s) checked in {}",
            report.checked, report.range
        );
        Ok(0)
    }
}

fn check_test_layout_command(rest: &[String]) -> Result<u8, String> {
    if let Some(extra) = rest.first() {
        return Err(format!("unknown argument for check-test-layout: {extra}"));
    }
    let cwd = std::env::current_dir().unwrap_or_default();
    let (config, _) = config::load(&cwd)?;
    if config.is_disabled("test-layout") {
        println!(
            "[gate] test-layout check is disabled in .pengj-templates/gate.toml; nothing to check"
        );
        return Ok(0);
    }
    let code = test_layout::check(&cwd, &config)?;
    if code == 0 {
        println!("[gate] test-layout check passed");
    }
    Ok(code)
}

fn check_ci_lang_command(rest: &[String]) -> Result<u8, String> {
    if let Some(extra) = rest.first() {
        return Err(format!("unknown argument for check-ci-lang: {extra}"));
    }
    let cwd = std::env::current_dir().unwrap_or_default();
    let (config, _) = config::load(&cwd)?;
    if config.is_disabled("ci-lang") {
        println!(
            "[gate] ci-lang check is disabled in .pengj-templates/gate.toml; nothing to check"
        );
        return Ok(0);
    }
    let code = ci_lang::check(&cwd, &config)?;
    if code == 0 {
        println!("[gate] CI workflow language check passed");
    }
    Ok(code)
}

fn check_cargo_lock_command(rest: &[String]) -> Result<u8, String> {
    if let Some(extra) = rest.first() {
        return Err(format!("unknown argument for check-cargo-lock: {extra}"));
    }
    let cwd = std::env::current_dir().unwrap_or_default();
    let (config, _) = config::load(&cwd)?;
    if config.is_disabled("cargo-lock") {
        println!(
            "[gate] cargo-lock check is disabled in .pengj-templates/gate.toml; nothing to check"
        );
        return Ok(0);
    }
    let code = cargo_lock::check(&cwd)?;
    if code == 0 {
        println!("[gate] Cargo.lock consistency check passed");
    }
    Ok(code)
}

fn check_adr_command(rest: &[String]) -> Result<u8, String> {
    if let Some(extra) = rest.first() {
        return Err(format!("unknown argument for check-adr: {extra}"));
    }
    let cwd = std::env::current_dir().unwrap_or_default();
    let (config, _) = config::load(&cwd)?;
    if config.is_disabled("adr") {
        println!("[gate] adr check is disabled in .pengj-templates/gate.toml; nothing to check");
        return Ok(0);
    }
    let code = adr::check(&cwd)?;
    if code == 0 {
        println!("[gate] adr prefix uniqueness check passed");
    }
    Ok(code)
}

fn check_migration_command(rest: &[String]) -> Result<u8, String> {
    let mut base: Option<String> = None;
    let mut head: Option<String> = None;
    let mut pr_body: Option<String> = None;
    let mut index = 0;
    while index < rest.len() {
        let flag = rest[index].as_str();
        let value = rest.get(index + 1).ok_or_else(|| {
            format!(
                "{flag} needs a value; expected --base REF, --head REF, --pr-body TEXT or --pr-body-file FILE"
            )
        })?;
        match flag {
            "--base" => base = Some(value.clone()),
            "--head" => head = Some(value.clone()),
            "--pr-body" => pr_body = Some(value.clone()),
            "--pr-body-file" => {
                let text = std::fs::read_to_string(value)
                    .map_err(|err| format!("cannot read --pr-body-file `{value}`: {err}"))?;
                pr_body = Some(text);
            }
            other => {
                return Err(format!(
                    "unknown flag for check-migration: {other}; expected --base, --head, --pr-body or --pr-body-file"
                ));
            }
        }
        index += 2;
    }

    let cwd = std::env::current_dir().unwrap_or_default();
    let (config, _) = config::load(&cwd)?;
    if config.is_disabled("migration") {
        println!(
            "[gate] migration check is disabled in .pengj-templates/gate.toml; nothing to check"
        );
        return Ok(0);
    }
    let options = migration::CheckOptions {
        base,
        head,
        pr_body,
    };
    let report = migration::evaluate_in(&cwd, &config, &options)?;
    if report.skipped {
        println!("[gate] migration check skipped (not configured or no comparison range)");
        return Ok(0);
    }
    let code = migration::report_and_exit_code(&report);
    if code == 0 {
        println!("[gate] migration check passed in {}", report.range);
    }
    Ok(code)
}

fn check_comments_command(rest: &[String]) -> Result<u8, String> {
    if let Some(extra) = rest.first() {
        return Err(format!("unknown argument for check-comments: {extra}"));
    }
    let cwd = std::env::current_dir().unwrap_or_default();
    let (config, _) = config::load(&cwd)?;
    if config.is_disabled("comment-guard") {
        println!(
            "[gate] comment-guard check is disabled in .pengj-templates/gate.toml; nothing to check"
        );
        return Ok(0);
    }
    let code = comment_guard::check(&cwd, &config)?;
    if code == 0 {
        println!("[gate] comment check passed");
    }
    Ok(code)
}

fn check_ui_copy_command(rest: &[String]) -> Result<u8, String> {
    if let Some(extra) = rest.first() {
        return Err(format!("unknown argument for check-ui-copy: {extra}"));
    }
    let cwd = std::env::current_dir().unwrap_or_default();
    let (config, _) = config::load(&cwd)?;
    if config.is_disabled("ui-copy-leak") {
        println!(
            "[gate] ui-copy-leak check is disabled in .pengj-templates/gate.toml; nothing to check"
        );
        return Ok(0);
    }
    let code = ui_copy_leak::check(&cwd, &config)?;
    if code == 0 {
        println!("[gate] UI copy leak check passed");
    }
    Ok(code)
}

fn check_visual_command(rest: &[String]) -> Result<u8, String> {
    let mut base: Option<String> = None;
    let mut head: Option<String> = None;
    let mut pr_body: Option<String> = None;
    let mut index = 0;
    while index < rest.len() {
        let flag = rest[index].as_str();
        let value = rest.get(index + 1).ok_or_else(|| {
            format!(
                "{flag} needs a value; expected --base REF, --head REF, --pr-body TEXT or --pr-body-file FILE"
            )
        })?;
        match flag {
            "--base" => base = Some(value.clone()),
            "--head" => head = Some(value.clone()),
            "--pr-body" => pr_body = Some(value.clone()),
            "--pr-body-file" => {
                let text = std::fs::read_to_string(value)
                    .map_err(|err| format!("cannot read --pr-body-file `{value}`: {err}"))?;
                pr_body = Some(text);
            }
            other => {
                return Err(format!(
                    "unknown flag for check-visual: {other}; expected --base, --head, --pr-body or --pr-body-file"
                ));
            }
        }
        index += 2;
    }

    let cwd = std::env::current_dir().unwrap_or_default();
    let (config, _) = config::load(&cwd)?;
    if config.is_disabled("visual") {
        println!("[gate] visual check is disabled in .pengj-templates/gate.toml; nothing to check");
        return Ok(0);
    }
    let options = visual::CheckOptions {
        base,
        head,
        pr_body,
    };
    let report = visual::evaluate_in(&cwd, &config, &options)?;
    if report.skipped {
        println!("[gate] visual check skipped (no .github/visual-manifest.toml)");
        return Ok(0);
    }
    let code = visual::report_and_exit_code(&report);
    if code == 0 {
        println!("[gate] visual anti-omission check passed");
    }
    Ok(code)
}

pub fn run(args: &[String]) -> Result<u8, String> {
    let Some(first) = args.first() else {
        return audit_command(&[]);
    };
    let rest = &args[1..];

    match first.as_str() {
        "-h" | "--help" | "help" => {
            println!("{HELP}");
            Ok(0)
        }
        "audit" | "check" => audit_command(rest),
        "selftest" | "--self-test" => Ok(self_test()),
        "check-commits" => check_commits(rest),
        "check-adr" => check_adr_command(rest),
        "check-cargo-lock" => check_cargo_lock_command(rest),
        "check-ci-lang" => check_ci_lang_command(rest),
        "check-comments" => check_comments_command(rest),
        "check-test-layout" => check_test_layout_command(rest),
        "check-migration" => check_migration_command(rest),
        "check-ui-copy" => check_ui_copy_command(rest),
        "check-visual" => check_visual_command(rest),
        "fmt" => {
            let files = if rest.is_empty() {
                git::staged_rust_files()?
            } else {
                rest.to_vec()
            };
            fmt::run(&files)?;
            Ok(0)
        }
        "commit-msg" => {
            let path = rest
                .first()
                .ok_or_else(|| "commit-msg needs a message file".to_string())?;
            commit::validate_file(path)
        }
        "hook" => match rest.first().map(String::as_str) {
            Some("pre-commit") => hook_pre_commit(),
            Some("pre-push") => hook_pre_push(),
            Some("commit-msg") => {
                let path = rest
                    .get(1)
                    .ok_or_else(|| "hook commit-msg needs a message file".to_string())?;
                commit::validate_file(path)
            }
            _ => Err("unknown hook; expected pre-commit, pre-push or commit-msg".to_string()),
        },
        "hooks" => match rest.first().map(String::as_str) {
            Some("install") => {
                if let Some(extra) = rest.get(1) {
                    return Err(format!("unknown hooks argument: {extra}"));
                }
                hooks::install()?;
                Ok(0)
            }
            _ => Err("unknown hooks command; expected `hooks install`".to_string()),
        },
        other if other.starts_with('-') => audit_command(args),
        _ => audit_command(args),
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn pre_commit_skips_rustfmt_in_cloud_sandbox_while_keeping_hook_alive() {
        let cfg = config::parse("repo_lang = \"zh\"\n").expect("parse config");
        let files = vec!["src/lib.rs".to_string()];
        let ran_fmt = maybe_run_pre_commit_fmt(&cfg, &files, true)
            .expect("cloud sandbox should skip rustfmt without error");
        assert!(
            !ran_fmt,
            "rustfmt must be skipped when PENGJ_CLOUD_SANDBOX=1"
        );
    }

    #[test]
    fn pre_commit_skips_rustfmt_when_disabled_in_config() {
        let cfg = config::parse("[project]\ndisabled = [\"fmt\"]\n").expect("parse config");
        let files = vec!["src/lib.rs".to_string()];
        let ran_fmt = maybe_run_pre_commit_fmt(&cfg, &files, false)
            .expect("disabled fmt should return cleanly");
        assert!(!ran_fmt);
    }

    #[test]
    fn parse_audit_args_supports_staged_flag() {
        let parsed = parse_audit_args(&["--staged".to_string()]).expect("parse --staged");
        assert!(parsed.staged);
    }

    #[test]
    fn self_test_passes() {
        assert_eq!(self_test(), 0);
    }
}
