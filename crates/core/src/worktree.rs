use std::path::{Path, PathBuf};

use serde::Serialize;

use crate::error::{CoreError, Result};

pub const TARGET_DIR_NAME: &str = "target";

#[derive(Debug, Clone, PartialEq, Eq)]
pub struct SharedTarget {
    pub path: PathBuf,
    pub main_worktree: PathBuf,
}

pub fn shared_target_dir(project_dir: &Path) -> SharedTarget {
    let main_worktree = main_worktree(project_dir).unwrap_or_else(|| project_dir.to_path_buf());
    SharedTarget {
        path: main_worktree.join(TARGET_DIR_NAME),
        main_worktree,
    }
}

#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize)]
#[serde(rename_all = "kebab-case")]
pub enum SharedTargetState {
    Ready,
    Missing,
    NotWritable,
}

impl SharedTargetState {
    pub fn as_str(self) -> &'static str {
        match self {
            SharedTargetState::Ready => "ready",
            SharedTargetState::Missing => "missing",
            SharedTargetState::NotWritable => "not-writable",
        }
    }

    pub fn describe(self) -> &'static str {
        match self {
            SharedTargetState::Ready => "就绪（存在且可写）",
            SharedTargetState::Missing => "不存在（可用修复模式创建）",
            SharedTargetState::NotWritable => "存在但不可写",
        }
    }
}

pub fn check_shared_target(project_dir: &Path) -> (SharedTarget, SharedTargetState) {
    let target = shared_target_dir(project_dir);
    let state = if !target.path.exists() {
        SharedTargetState::Missing
    } else if !is_writable_dir(&target.path) {
        SharedTargetState::NotWritable
    } else {
        SharedTargetState::Ready
    };
    (target, state)
}

pub fn ensure_shared_target(project_dir: &Path) -> Result<(SharedTarget, SharedTargetState)> {
    let (target, state) = check_shared_target(project_dir);
    if state != SharedTargetState::Missing {
        return Ok((target, state));
    }
    std::fs::create_dir_all(&target.path).map_err(|error| {
        CoreError::Git(format!(
            "无法创建共享编译目录 {}: {error}",
            target.path.display()
        ))
    })?;
    Ok((target, SharedTargetState::Ready))
}

pub fn conflicting_override(target: &SharedTarget) -> Option<String> {
    let value = std::env::var_os("CARGO_TARGET_DIR")?;
    let text = value.to_string_lossy().to_string();
    if text.trim().is_empty() {
        return None;
    }
    let given = PathBuf::from(&text);
    if paths_equal(&given, &target.path) {
        None
    } else {
        Some(text)
    }
}

fn paths_equal(a: &Path, b: &Path) -> bool {
    match (a.canonicalize(), b.canonicalize()) {
        (Ok(left), Ok(right)) => left == right,
        _ => same_path(a, b),
    }
}

fn same_path(a: &Path, b: &Path) -> bool {
    let left = a.to_string_lossy().replace('\\', "/");
    let right = b.to_string_lossy().replace('\\', "/");
    left.trim_end_matches('/') == right.trim_end_matches('/')
}

pub fn main_worktree(dir: &Path) -> Option<PathBuf> {
    let git_dirs = git_stdout(
        dir,
        &[
            "rev-parse",
            "--path-format=absolute",
            "--git-dir",
            "--git-common-dir",
        ],
    )?;
    let mut lines = git_dirs.lines().map(str::trim).filter(|l| !l.is_empty());
    let git_dir = PathBuf::from(normalize_git_path(lines.next()?));
    let common_dir = PathBuf::from(normalize_git_path(lines.next()?));

    if paths_equal(&git_dir, &common_dir) {
        return toplevel(dir);
    }
    first_worktree_entry(dir).or_else(|| toplevel(dir))
}

fn toplevel(dir: &Path) -> Option<PathBuf> {
    let text = git_stdout(dir, &["rev-parse", "--show-toplevel"])?;
    let path = text.lines().map(str::trim).find(|l| !l.is_empty())?;
    Some(strip_verbatim(Path::new(&normalize_git_path(path))))
}

fn first_worktree_entry(dir: &Path) -> Option<PathBuf> {
    let text = git_stdout(dir, &["worktree", "list", "--porcelain"])?;
    let path = text
        .lines()
        .find_map(|line| line.strip_prefix("worktree "))
        .map(str::trim)
        .filter(|p| !p.is_empty())?;
    Some(strip_verbatim(Path::new(&normalize_git_path(path))))
}

fn git_stdout(dir: &Path, args: &[&str]) -> Option<String> {
    let output = std::process::Command::new("git")
        .arg("-C")
        .arg(dir)
        .args(args)
        .output()
        .ok()?;
    if !output.status.success() {
        return None;
    }
    let text = String::from_utf8_lossy(&output.stdout).trim().to_string();
    if text.is_empty() { None } else { Some(text) }
}

fn normalize_git_path(path: &str) -> String {
    #[cfg(windows)]
    {
        path.replace('/', "\\")
    }
    #[cfg(not(windows))]
    {
        path.to_string()
    }
}

pub(crate) fn strip_verbatim(path: &Path) -> PathBuf {
    #[cfg(windows)]
    {
        let text = path.to_string_lossy();
        if let Some(rest) = text.strip_prefix(r"\\?\") {
            return PathBuf::from(rest);
        }
    }
    path.to_path_buf()
}

fn is_writable_dir(path: &Path) -> bool {
    if !path.is_dir() {
        return false;
    }
    let probe = path.join(".pengj-write-probe");
    match std::fs::write(&probe, b"") {
        Ok(()) => {
            let _ = std::fs::remove_file(&probe);
            true
        }
        Err(_) => false,
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn temp_dir(tag: &str) -> PathBuf {
        let dir = std::env::temp_dir().join(format!(
            "pengj-shared-target-{}-{}-{}",
            tag,
            std::process::id(),
            line!()
        ));
        let _ = std::fs::remove_dir_all(&dir);
        std::fs::create_dir_all(&dir).unwrap();
        dir
    }

    fn git_ok(dir: &Path, args: &[&str]) {
        let status = std::process::Command::new("git")
            .arg("-C")
            .arg(dir)
            .args(args)
            .status()
            .unwrap();
        assert!(status.success(), "git {args:?} 失败");
    }

    #[test]
    fn 非仓库目录的共享目录就是自身target() {
        let dir = temp_dir("plain");
        let target = shared_target_dir(&dir);
        assert_eq!(target.path, dir.join(TARGET_DIR_NAME));
        assert_eq!(target.main_worktree, dir);
        let _ = std::fs::remove_dir_all(&dir);
    }

    #[test]
    fn 链接工作树与主工作树推出同一个共享目录() {
        let root = temp_dir("wt-main");
        git_ok(&root, &["init", "-q"]);
        git_ok(&root, &["config", "user.email", "test@example.com"]);
        git_ok(&root, &["config", "user.name", "test"]);
        std::fs::write(root.join("README.md"), b"x").unwrap();
        git_ok(&root, &["add", "."]);
        git_ok(&root, &["commit", "-q", "-m", "init"]);

        let linked = root.parent().unwrap().join(format!(
            "pengj-shared-target-wt-linked-{}",
            std::process::id()
        ));
        let _ = std::fs::remove_dir_all(&linked);
        git_ok(
            &root,
            &[
                "worktree",
                "add",
                "-q",
                "-b",
                "probe-wt",
                &linked.to_string_lossy(),
            ],
        );

        let main = shared_target_dir(&root);
        let from_linked = shared_target_dir(&linked);
        std::fs::create_dir_all(&main.path).unwrap();
        assert!(
            paths_equal(&main.path, &from_linked.path),
            "两个工作树必须指向同一个共享目录: {} vs {}",
            main.path.display(),
            from_linked.path.display()
        );
        assert!(
            paths_equal(&main.path, &root.join(TARGET_DIR_NAME)),
            "共享目录应是主工作树的 target: {}",
            main.path.display()
        );

        git_ok(
            &root,
            &["worktree", "remove", "--force", &linked.to_string_lossy()],
        );
        let _ = std::fs::remove_dir_all(&root);
    }

    #[test]
    fn gitdir文件形态取检出目录而不是git目录() {
        let base = temp_dir("gitdir");
        let work = base.join("work");
        let gitdir = base.join("modules").join("sub");
        std::fs::create_dir_all(&work).unwrap();
        std::fs::create_dir_all(&gitdir).unwrap();
        git_ok(
            &base,
            &[
                "init",
                "-q",
                "--separate-git-dir",
                &gitdir.to_string_lossy(),
                &work.to_string_lossy(),
            ],
        );
        let listed = first_worktree_entry(&work).expect("应能取到 worktree list 首条");
        assert!(
            paths_equal(&listed, &gitdir),
            "前提不成立：git 已不再把 gitdir 当主工作树报出来: {}",
            listed.display()
        );

        let target = shared_target_dir(&work);
        std::fs::create_dir_all(&target.path).unwrap();
        assert!(
            paths_equal(&target.path, &work.join(TARGET_DIR_NAME)),
            "共享目录应落在检出目录下: {}",
            target.path.display()
        );
        assert!(
            !target.path.starts_with(&gitdir),
            "共享目录不得落进 git 目录: {}",
            target.path.display()
        );
        let _ = std::fs::remove_dir_all(&base);
    }

    #[test]
    fn 缺失的共享目录被报告为缺失且修复后变为就绪() {
        let dir = temp_dir("missing");
        let target = shared_target_dir(&dir);
        let _ = std::fs::remove_dir_all(&target.path);
        let (_, state) = check_shared_target(&dir);
        assert_eq!(state, SharedTargetState::Missing, "尚未创建时应当是缺失");

        let (target, state) = ensure_shared_target(&dir).expect("应能创建");
        assert_eq!(state, SharedTargetState::Ready, "创建后应当就绪");
        assert!(
            target.path.is_dir(),
            "共享目录应已建好: {}",
            target.path.display()
        );

        let (again, state) = ensure_shared_target(&dir).expect("重复执行应无副作用");
        assert_eq!(state, SharedTargetState::Ready);
        assert_eq!(again.path, target.path);
        let _ = std::fs::remove_dir_all(&dir);
    }

    #[test]
    fn 就绪的共享目录不会被覆盖() {
        let dir = temp_dir("ready");
        let (target, _) = ensure_shared_target(&dir).expect("应能创建");
        let marker = target.path.join("keep-me.txt");
        std::fs::write(&marker, b"mine").unwrap();

        let (_, state) = ensure_shared_target(&dir).expect("重复执行应无副作用");
        assert_eq!(state, SharedTargetState::Ready);
        assert!(marker.is_file(), "已有内容不得被清理: {}", marker.display());
        let _ = std::fs::remove_dir_all(&dir);
    }

    #[test]
    fn 状态字面量与说明一一对应() {
        for state in [
            SharedTargetState::Ready,
            SharedTargetState::Missing,
            SharedTargetState::NotWritable,
        ] {
            assert!(!state.as_str().is_empty());
            assert!(!state.describe().is_empty());
        }
        assert_eq!(SharedTargetState::NotWritable.as_str(), "not-writable");
    }

    #[test]
    fn 路径比较容忍分隔符差异与尾斜杠() {
        let left = PathBuf::from("C:\\work\\shared-target");
        let right = PathBuf::from("C:/work/shared-target/");
        assert!(same_path(&left, &right));
        assert!(!same_path(&left, &PathBuf::from("C:/work/other")));
    }

    #[test]
    fn 同一位置的规范化字面量判为相同() {
        let dir = temp_dir("equal");
        let canonical = dir.canonicalize().expect("临时目录应可规范化");
        assert!(
            paths_equal(&dir, &canonical),
            "同一目录的两种字面量必须判等: {} vs {}",
            dir.display(),
            canonical.display()
        );
        assert!(
            paths_equal(&canonical, &dir),
            "同一目录的两种字面量必须判等（反向）: {} vs {}",
            canonical.display(),
            dir.display()
        );
        assert!(paths_equal(&dir, &dir));

        let other = temp_dir("equal-other");
        assert!(
            !paths_equal(&dir, &other),
            "不同目录不得判等: {} vs {}",
            dir.display(),
            other.display()
        );
        let _ = std::fs::remove_dir_all(&dir);
        let _ = std::fs::remove_dir_all(&other);
    }
}
