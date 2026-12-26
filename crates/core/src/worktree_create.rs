use std::path::{Path, PathBuf};

use crate::error::{CoreError, Result};
use crate::worktree::{main_worktree, strip_verbatim};

#[derive(Debug, Clone, PartialEq, Eq)]
pub struct WorktreeReport {
    pub path: PathBuf,
    pub branch: String,
    pub shared_target: PathBuf,
    pub submodules: Vec<(String, bool)>,
}

pub fn worktree_dir_name(main_repo_name: &str, worktree_name: &str) -> String {
    format!("{main_repo_name}-{worktree_name}")
}

pub fn create_worktree(main_repo: &Path, name: &str) -> Result<WorktreeReport> {
    let name = name.trim();
    if name.is_empty() {
        return Err(CoreError::Git("工作树名称不能为空".to_string()));
    }
    if name.contains('/') || name.contains('\\') || name.contains("..") {
        return Err(CoreError::Git(format!(
            "工作树名称不能包含路径分隔符或 `..`: {name}"
        )));
    }

    let main_repo = main_repo.canonicalize().map_err(|error| {
        CoreError::Git(format!("无法访问主仓 {}: {error}", main_repo.display()))
    })?;
    let main_repo = strip_verbatim(&main_repo);
    let main_repo = main_worktree(&main_repo).unwrap_or(main_repo);

    let main_name = main_repo
        .file_name()
        .map(|n| n.to_string_lossy().to_string())
        .unwrap_or_else(|| "repo".to_string());
    let dir_name = worktree_dir_name(&main_name, name);
    let target = main_repo
        .parent()
        .ok_or_else(|| CoreError::Git("无法确定主仓的父目录".to_string()))?
        .join(&dir_name);

    if target.exists() {
        return Err(CoreError::Git(format!(
            "工作树目录已存在: {}（请换个名字，或先手动清理它）",
            target.display()
        )));
    }

    let branch_exists = git(
        &main_repo,
        &[
            "show-ref",
            "--verify",
            "--quiet",
            &format!("refs/heads/{name}"),
        ],
    )
    .map(|output| output.status.success())
    .unwrap_or(false);
    if branch_exists {
        return Err(CoreError::Git(format!(
            "分支已存在: {name}（请换个名字，或先手动删除该分支）"
        )));
    }

    git_stdout(
        &main_repo,
        &["worktree", "add", "-b", name, &target.to_string_lossy()],
    )?;

    let shared = crate::worktree::ensure_shared_target(&target)?;

    let submodules = init_submodules(&target);

    Ok(WorktreeReport {
        path: target,
        branch: name.to_string(),
        shared_target: shared.0.path,
        submodules,
    })
}

fn init_submodules(worktree: &Path) -> Vec<(String, bool)> {
    let links = crate::repo::default_links(worktree);
    match crate::repo::repo_init(worktree, &links, true) {
        Ok(report) => report
            .items
            .into_iter()
            .filter(|item| item.name.starts_with("submodule"))
            .map(|item| {
                let ready = !matches!(
                    item.status,
                    crate::repo::RepoStatus::Missing | crate::repo::RepoStatus::Conflict
                );
                (item.name, ready)
            })
            .collect(),
        Err(_) => Vec::new(),
    }
}

fn git(root: &Path, args: &[&str]) -> Result<std::process::Output> {
    std::process::Command::new("git")
        .arg("-C")
        .arg(strip_verbatim(root))
        .args(args)
        .output()
        .map_err(|error| CoreError::Git(format!("无法执行 git: {error}")))
}

fn git_stdout(root: &Path, args: &[&str]) -> Result<String> {
    let output = git(root, args)?;
    if !output.status.success() {
        return Err(CoreError::Git(format!(
            "git {} 失败: {}",
            args.join(" "),
            String::from_utf8_lossy(&output.stderr).trim()
        )));
    }
    Ok(String::from_utf8_lossy(&output.stdout).to_string())
}

#[cfg(test)]
mod tests {
    use super::*;

    fn git_init(dir: &Path) {
        std::fs::create_dir_all(dir).unwrap();
        let ok = |args: &[&str]| {
            let status = std::process::Command::new("git")
                .arg("-C")
                .arg(dir)
                .args(args)
                .status()
                .unwrap();
            assert!(status.success(), "git {args:?} 失败");
        };
        ok(&["init", "-q"]);
        ok(&["config", "user.email", "test@example.com"]);
        ok(&["config", "user.name", "test"]);
        std::fs::write(dir.join("a.txt"), b"hi").unwrap();
        ok(&["add", "."]);
        ok(&["commit", "-qm", "init"]);
    }

    fn temp_dir(tag: &str) -> PathBuf {
        let dir = std::env::temp_dir().join(format!(
            "pengj-worktree-{}-{}-{}",
            tag,
            std::process::id(),
            line!()
        ));
        let _ = std::fs::remove_dir_all(&dir);
        std::fs::create_dir_all(&dir).unwrap();
        dir
    }

    #[test]
    fn 目录命名遵循主仓同级前缀一致的约定() {
        assert_eq!(worktree_dir_name("my-app", "feature-a"), "my-app-feature-a");
        assert_eq!(worktree_dir_name("repo", "x"), "repo-x");
    }

    #[test]
    fn 创建成功时报出路径与分支() {
        let base = temp_dir("create");
        let main = base.join("my-app");
        git_init(&main);

        let report = create_worktree(&main, "feature-a").expect("应能创建工作树");
        assert_eq!(report.branch, "feature-a");
        assert!(
            report.path.is_dir(),
            "工作树目录应存在: {}",
            report.path.display()
        );
        let worktree_parent = report.path.parent().unwrap().canonicalize().unwrap();
        let main_parent = main.parent().unwrap().canonicalize().unwrap();
        assert_eq!(worktree_parent, main_parent, "工作树应与主仓同级");
        assert!(
            report
                .path
                .file_name()
                .unwrap()
                .to_string_lossy()
                .starts_with("my-app-"),
            "工作树目录名应带主仓前缀: {}",
            report.path.display()
        );
        assert!(
            !report.shared_target.to_string_lossy().is_empty(),
            "共享编译目录应已推导"
        );
        let _ = std::fs::remove_dir_all(&base);
    }

    #[test]
    fn 重复创建时明确报错而不是静默跳过() {
        let base = temp_dir("dup");
        let main = base.join("my-app");
        git_init(&main);

        create_worktree(&main, "feature-a").expect("首次应成功");
        let error = create_worktree(&main, "feature-a").expect_err("重复创建必须报错");
        assert!(
            error.to_string().contains("已存在"),
            "报错应点明是已存在: {error}"
        );

        let _ = std::fs::remove_dir_all(&base);
    }

    #[test]
    fn 分支已存在时报错() {
        let base = temp_dir("branch");
        let main = base.join("my-app");
        git_init(&main);
        let status = std::process::Command::new("git")
            .arg("-C")
            .arg(&main)
            .args(["branch", "taken"])
            .status()
            .unwrap();
        assert!(status.success());

        let error = create_worktree(&main, "taken").expect_err("分支已存在必须报错");
        assert!(
            error.to_string().contains("分支已存在"),
            "报错应点明是分支已存在: {error}"
        );
        let _ = std::fs::remove_dir_all(&base);
    }

    #[test]
    fn 非法名称被拒绝() {
        let base = temp_dir("bad");
        let main = base.join("my-app");
        git_init(&main);

        assert!(create_worktree(&main, "").is_err(), "空名必须报错");
        assert!(
            create_worktree(&main, "../escape").is_err(),
            "含路径分隔符的名字必须报错"
        );
        let _ = std::fs::remove_dir_all(&base);
    }

    #[test]
    fn 子模块补齐复用仓库初始化入口() {
        let base = temp_dir("sub");
        let main = base.join("my-app");
        git_init(&main);
        let report = create_worktree(&main, "wt").expect("应能创建工作树");
        assert!(
            report.submodules.iter().all(|(_, ready)| *ready),
            "无子模块时不该报未就绪: {:?}",
            report.submodules
        );
        let _ = std::fs::remove_dir_all(&base);
    }

    #[test]
    fn 从链接工作树新建时仍落在主仓旁边() {
        let base = temp_dir("from-linked");
        let main = base.join("my-app");
        git_init(&main);

        let first = create_worktree(&main, "a").expect("首次应成功");
        let second = create_worktree(&first.path, "b").expect("从链接工作树也应能新建");

        assert_eq!(second.branch, "b");
        assert_eq!(
            second.path.file_name().unwrap().to_string_lossy(),
            "my-app-b",
            "从链接工作树新建时不得把工作树名再叠一层: {}",
            second.path.display()
        );
        let _ = std::fs::remove_dir_all(&base);
    }
}
