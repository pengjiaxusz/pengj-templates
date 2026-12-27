use std::path::{Path, PathBuf};
use std::process::Command;

fn repo_root() -> PathBuf {
    Path::new(env!("CARGO_MANIFEST_DIR"))
        .parent()
        .and_then(Path::parent)
        .expect("crates/core 应位于仓库根目录下两级")
        .to_path_buf()
}

#[test]
fn create_repo_script_template_and_managed_copy_are_byte_identical() {
    let root = repo_root();
    let template_path =
        root.join("templates/agent/.agents/skills/repo-create/scripts/create-repo.py");
    let managed_path = root.join(".agents/skills/repo-create/scripts/create-repo.py");

    let template_bytes = std::fs::read(&template_path).expect("读取模板侧 create-repo.py 失败");
    let managed_bytes = std::fs::read(&managed_path).expect("读取本仓受管 create-repo.py 失败");

    assert_eq!(
        template_bytes, managed_bytes,
        "模板侧与本仓受管侧 create-repo.py 必须保持字节一致"
    );
}

#[test]
fn create_repo_python_unit_tests_pass() {
    let root = repo_root();
    let test_file = root.join("tools/tests/test_create_repo.py");
    assert!(
        test_file.is_file(),
        "缺少建仓脚本单元测试文件: {}",
        test_file.display()
    );

    let output = Command::new("python3")
        .args([
            "-m",
            "unittest",
            "discover",
            "-s",
            "tools/tests",
            "-p",
            "test_create_repo.py",
        ])
        .current_dir(&root)
        .output()
        .expect("执行 python3 unittest 失败");

    let stdout = String::from_utf8_lossy(&output.stdout);
    let stderr = String::from_utf8_lossy(&output.stderr);
    assert!(
        output.status.success(),
        "test_create_repo.py 未通过（退出码 {:?}）:\n--- stdout ---\n{stdout}\n--- stderr ---\n{stderr}",
        output.status.code()
    );
}

#[test]
fn repo_create_and_system_docs_use_archetypes_without_legacy_eight_layer_default() {
    let root = repo_root();
    let legacy_eight_layer = "common,just,gate,ci,agent,rust,rust-ci,vscode";
    let targets = [
        "templates/agent/.agents/skills/repo-create/SKILL.md",
        ".agents/skills/repo-create/SKILL.md",
        "templates/agent/.agents/skills/repo-create/scripts/create-repo.py",
        ".agents/skills/repo-create/scripts/create-repo.py",
        "templates/README.md",
        "README.md",
        "README.zh-CN.md",
        "GLOSSARY.md",
    ];

    for rel in targets {
        let content = std::fs::read_to_string(root.join(rel))
            .unwrap_or_else(|e| panic!("读取 {rel} 失败: {e}"));
        assert!(
            !content.contains(legacy_eight_layer),
            "{rel} 不应再包含过时的静态 8 层默认清单 `{legacy_eight_layer}`"
        );
        for archetype in ["rust-cli", "rust-lib-workspace", "rust-desktop-app"] {
            assert!(
                content.contains(archetype),
                "{rel} 必须记录项目原型预设 `{archetype}`"
            );
        }
    }
}
