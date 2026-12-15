//! 仓库卫生巡检脚本契约回归测试：验证 Node 原生单元测试全绿及模板与本仓副本字节一致。

use std::path::{Path, PathBuf};
use std::process::Command;

/// 获取仓库根目录（`crates/core` 的上两级目录）。
fn repo_root() -> PathBuf {
    Path::new(env!("CARGO_MANIFEST_DIR"))
        .parent()
        .and_then(Path::parent)
        .expect("crates/core 应位于仓库根目录下两级")
        .to_path_buf()
}

#[test]
fn repo_hygiene_scan_template_and_managed_copy_are_byte_identical() {
    let root = repo_root();
    let template_path =
        root.join("templates/agent/.agents/skills/repo-hygiene/scripts/repo-hygiene-scan.mjs");
    let managed_path = root.join(".agents/skills/repo-hygiene/scripts/repo-hygiene-scan.mjs");

    let template_bytes =
        std::fs::read(&template_path).expect("读取模板侧 repo-hygiene-scan.mjs 失败");
    let managed_bytes =
        std::fs::read(&managed_path).expect("读取本仓受管 repo-hygiene-scan.mjs 失败");

    assert_eq!(
        template_bytes, managed_bytes,
        "模板侧与本仓受管侧 repo-hygiene-scan.mjs 必须保持字节一致"
    );
}

#[test]
fn repo_hygiene_scan_node_unit_tests_pass() {
    let root = repo_root();
    let test_file = root.join("tools/tests/repo-hygiene-scan.test.mjs");
    assert!(
        test_file.is_file(),
        "缺少仓库卫生巡检脚本单元测试文件: {}",
        test_file.display()
    );

    let output = Command::new("node")
        .arg("--test")
        .arg(&test_file)
        .current_dir(&root)
        .output()
        .expect("执行 `node --test` 失败，请确认环境已安装 Node.js 18+");

    let stdout = String::from_utf8_lossy(&output.stdout);
    let stderr = String::from_utf8_lossy(&output.stderr);
    assert!(
        output.status.success(),
        "repo-hygiene-scan.test.mjs 未通过（退出码 {:?}）:\n--- stdout ---\n{stdout}\n--- stderr ---\n{stderr}",
        output.status.code()
    );
}
