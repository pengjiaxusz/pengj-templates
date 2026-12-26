use std::path::Path;

const REQUIRED_HOOKS: [&str; 2] = ["pre-commit", "commit-msg"];

const OPTIONAL_HOOKS: [&str; 1] = ["pre-push"];

const MARKER: &str = "gate hook";

#[derive(Debug, Clone, PartialEq, Eq)]
pub struct HookRivalWarning {
    pub tool: String,
    pub leftovers: Vec<String>,
}

#[derive(Debug, Clone, PartialEq, Eq)]
pub struct HookInstallOutcome {
    pub hooks: Vec<String>,
    pub chmod_recorded: Vec<String>,
    pub rival_warnings: Vec<HookRivalWarning>,
    pub skipped_not_git: bool,
}

#[cfg(unix)]
fn make_executable(path: &Path) -> Result<(), String> {
    use std::os::unix::fs::PermissionsExt;
    let mut permissions = std::fs::metadata(path)
        .map_err(|error| format!("cannot stat {}: {error}", path.display()))?
        .permissions();
    let mode = permissions.mode() | 0o755;
    permissions.set_mode(mode);
    std::fs::set_permissions(path, permissions)
        .map_err(|error| format!("cannot chmod {}: {error}", path.display()))
}

#[cfg(not(unix))]
fn make_executable(_path: &Path) -> Result<(), String> {
    Ok(())
}

const RIVALS: [(&str, &str); 2] = [
    (
        "lefthook",
        "lefthook writes its own hooks into core.hooksPath and will replace the gate hooks",
    ),
    (
        "husky",
        "husky writes its own hooks into core.hooksPath and will replace the gate hooks",
    ),
];

fn foreign_hook_message(path: &Path) -> String {
    format!(
        "{} was not written by the gate.\n  \
         Another tool owns this directory; installing would replace its hooks.\n  \
         Remove the foreign hooks first, then run `just doctor --fix` \
         (or `pengj-templates-cli gate hooks install`) again.",
        path.display()
    )
}

pub fn install_in(dir: &Path) -> Result<HookInstallOutcome, String> {
    if !crate::git::in_work_tree_in(dir) {
        return Ok(HookInstallOutcome {
            hooks: Vec::new(),
            chmod_recorded: Vec::new(),
            rival_warnings: Vec::new(),
            skipped_not_git: true,
        });
    }
    let root = crate::git::repo_root_in(dir)
        .ok_or_else(|| "cannot determine the repository root".to_string())?;

    let mut hooks: Vec<&str> = Vec::new();
    for hook in REQUIRED_HOOKS {
        let path = root.join(".githooks").join(hook);
        if !path.is_file() {
            return Err(format!(
                "{} is missing; the .githooks directory is incomplete",
                path.display()
            ));
        }
        if !std::fs::read_to_string(&path)
            .unwrap_or_default()
            .contains(MARKER)
        {
            return Err(foreign_hook_message(&path));
        }
        hooks.push(hook);
    }
    for hook in OPTIONAL_HOOKS {
        let path = root.join(".githooks").join(hook);
        if !path.is_file() {
            continue;
        }
        if !std::fs::read_to_string(&path)
            .unwrap_or_default()
            .contains(MARKER)
        {
            return Err(foreign_hook_message(&path));
        }
        hooks.push(hook);
    }
    for hook in &hooks {
        make_executable(&root.join(".githooks").join(hook))?;
    }

    crate::git::run_in(&root, &["config", "core.hooksPath", ".githooks"])?;

    let configured =
        crate::git::probe_in(&root, &["config", "--get", "core.hooksPath"]).unwrap_or_default();
    if configured != ".githooks" {
        return Err(format!(
            "core.hooksPath is `{configured}` after installation, expected `.githooks`"
        ));
    }

    let mut chmod_recorded = Vec::new();
    for hook in &hooks {
        let relative = format!(".githooks/{hook}");
        if let Some(mode) = crate::git::hook_mode_in(&root, &relative)
            && !mode.starts_with("1007")
        {
            crate::git::run_in(&root, &["update-index", "--chmod=+x", &relative])?;
            let updated = crate::git::hook_mode_in(&root, &relative).unwrap_or_default();
            if !updated.starts_with("1007") {
                return Err(format!(
                    "{relative} is recorded as {updated}; a Linux clone would skip it.\n  fix with: git update-index --chmod=+x {relative}"
                ));
            }
            chmod_recorded.push(relative);
        }
    }

    let rival_warnings = detect_rivals(&root);
    Ok(HookInstallOutcome {
        hooks: hooks.into_iter().map(str::to_string).collect(),
        chmod_recorded,
        rival_warnings,
        skipped_not_git: false,
    })
}

pub fn install() -> Result<(), String> {
    let outcome = install_in(Path::new("."))?;
    if outcome.skipped_not_git {
        println!("[gate] not a git work tree, skipping hook installation");
        return Ok(());
    }
    for relative in &outcome.chmod_recorded {
        println!("[gate] recorded the executable bit for {relative}");
    }
    println!(
        "[gate] commit gate installed: core.hooksPath=.githooks ({})",
        outcome.hooks.join(", ")
    );
    print_rival_warnings(&outcome.rival_warnings);
    Ok(())
}

pub fn detect_rivals(root: &Path) -> Vec<HookRivalWarning> {
    let hooks_dir = root.join(".githooks");
    let mut warnings = Vec::new();
    for (name, _) in RIVALS {
        let leftovers = ["commit-msg", "pre-commit"]
            .iter()
            .filter(|hook| hooks_dir.join(format!("{hook}.old")).exists())
            .map(|hook| (*hook).to_string())
            .collect::<Vec<_>>();
        if !leftovers.is_empty() {
            warnings.push(HookRivalWarning {
                tool: name.to_string(),
                leftovers,
            });
        }
    }
    warnings
}

fn print_rival_warnings(warnings: &[HookRivalWarning]) {
    for warning in warnings {
        let reason = RIVALS
            .iter()
            .find(|(name, _)| *name == warning.tool)
            .map(|(_, reason)| *reason)
            .unwrap_or("writes its own hooks into core.hooksPath and will replace the gate hooks");
        println!(
            "[gate] warning: {} left hooks behind ({}); {reason}.\n  \
             remove the leftovers and re-run `just doctor --fix`",
            warning.tool,
            warning.leftovers.join(", ")
        );
    }
}

pub fn report_rivals(root: &Path) {
    let warnings = detect_rivals(root);
    print_rival_warnings(&warnings);
}
