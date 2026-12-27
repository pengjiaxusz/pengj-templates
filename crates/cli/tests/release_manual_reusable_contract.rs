use std::path::{Path, PathBuf};
use std::process::Command;

fn repo_root() -> PathBuf {
    Path::new(env!("CARGO_MANIFEST_DIR"))
        .parent()
        .and_then(Path::parent)
        .expect("crates/cli 应位于仓库根目录下两级")
        .to_path_buf()
}

fn extract_input_block(workflow_yaml: &str, input_name: &str) -> String {
    let marker = format!("      {input_name}:");
    let mut lines = workflow_yaml.lines();
    let mut found = false;
    let mut block = Vec::new();
    for line in &mut lines {
        if !found {
            if line == marker {
                found = true;
                block.push(line);
            }
            continue;
        }
        if line.starts_with("      ")
            && !line.starts_with("        ")
            && line.trim_end().ends_with(':')
        {
            break;
        }
        if !line.starts_with("      ") && !line.trim().is_empty() {
            break;
        }
        block.push(line);
    }
    assert!(
        found,
        "release-manual-reusable.yml 缺少输入项 `{input_name}`"
    );
    block.join("\n")
}

#[test]
fn release_manual_reusable_inputs_are_optional_and_backward_compatible() {
    let wf_path = repo_root()
        .join(".github")
        .join("workflows")
        .join("release-manual-reusable.yml");
    let content = std::fs::read_to_string(&wf_path).expect("读取 release-manual-reusable.yml 失败");

    assert!(content.contains("workflow_call:"));
    assert!(
        !content.lines().any(|line| line.trim() == "push:"),
        "release-manual-reusable.yml 仅允许 workflow_call 手动触发，不得绑定 push"
    );

    let expected_defaults = [
        (
            "tag_name",
            "required: false",
            "type: string",
            "default: \"auto\"",
        ),
        (
            "draft",
            "required: false",
            "type: boolean",
            "default: false",
        ),
        (
            "dry_run",
            "required: false",
            "type: boolean",
            "default: false",
        ),
        (
            "package_cmd",
            "required: false",
            "type: string",
            "default: \"\"",
        ),
        (
            "skip_default_archive",
            "required: false",
            "type: boolean",
            "default: false",
        ),
        (
            "extra_asset_globs",
            "required: false",
            "type: string",
            "default: \"\"",
        ),
        (
            "delta_enabled",
            "required: false",
            "type: boolean",
            "default: false",
        ),
        (
            "delta_window",
            "required: false",
            "type: number",
            "default: 3",
        ),
        (
            "delta_patch_threshold",
            "required: false",
            "type: string",
            "default: \"0.70\"",
        ),
        (
            "delta_compression",
            "required: false",
            "type: string",
            "default: \"lz\"",
        ),
        (
            "delta_manifest_prefix",
            "required: false",
            "type: string",
            "default: \"update-manifest\"",
        ),
        (
            "delta_channel",
            "required: false",
            "type: string",
            "default: \"\"",
        ),
        (
            "delta_immutable_components",
            "required: false",
            "type: string",
            "default: \"\"",
        ),
        (
            "delta_targets",
            "required: false",
            "type: string",
            "default: \"\"",
        ),
        (
            "delta_root",
            "required: false",
            "type: string",
            "default: \"\"",
        ),
        (
            "delta_updater_repo",
            "required: false",
            "type: string",
            "default: \"https://github.com/unbound-ui/unbound-updater.git\"",
        ),
        (
            "delta_updater_rev",
            "required: false",
            "type: string",
            "default: \"main\"",
        ),
    ];

    for (name, req, ty, default_val) in expected_defaults {
        let block = extract_input_block(&content, name);
        assert!(
            block.contains(req),
            "输入 `{name}` 必须为可选（{req}），实际:\n{block}"
        );
        assert!(
            block.contains(ty),
            "输入 `{name}` 类型应为 `{ty}`，实际:\n{block}"
        );
        assert!(
            block.contains(default_val),
            "输入 `{name}` 默认值应为 `{default_val}`，实际:\n{block}"
        );
    }
}

#[test]
fn release_manual_reusable_enforces_dry_run_draft_delta_and_packaging_hooks() {
    let root = repo_root();
    let wf_path = root
        .join(".github")
        .join("workflows")
        .join("release-manual-reusable.yml");
    let content = std::fs::read_to_string(&wf_path).expect("读取 release-manual-reusable.yml 失败");

    assert!(content.contains("if: ${{ !inputs.dry_run }}"));
    assert!(content.contains("if: ${{ inputs.dry_run }}"));
    assert!(content.contains("EXTRA_ARGS=(--draft)"));
    assert!(content.contains("CHECKOUT_REF=\"${INPUT_TARGET_REF:-$DEFAULT_SHA}\""));
    assert!(content.contains(
        "gh release edit \"$TAG\" --repo \"$GITHUB_REPOSITORY\" --draft=false --prerelease"
    ));
    assert!(content.contains("gh release edit \"$TAG\" --repo \"$GITHUB_REPOSITORY\" --draft=false --prerelease=false --latest"));
    assert!(content.contains("uses: actions/upload-artifact@v7"));
    assert!(content.contains("uses: actions/download-artifact@v7"));
    assert!(content.contains("release-dry-run-${{ needs.prepare-release.outputs.tag_name }}"));

    assert!(content.contains("matrix.package_cmd || inputs.package_cmd"));
    assert!(content.contains("matrix.extra_asset_globs || inputs.extra_asset_globs"));
    assert!(content.contains("RELEASE_OUT_DIR:"));
    assert!(content.contains("RELEASE_STAGE_DIR:"));
    assert!(content.contains("SHA256SUMS.txt"));

    assert!(content.contains("uses: actions/cache@v6"));
    assert!(content.contains("tools/release_delta.py"));
    assert!(content.contains("--install-only"));
    assert!(content.contains("DELTA_WINDOW: ${{ inputs.delta_window }}"));

    assert!(
        !content.contains("command -v python3 || command -v python"),
        "不得使用易命中 Windows Store 占位符的 `command -v python3 || command -v python`"
    );
    assert!(content.contains("\"$cand\" --version >/dev/null 2>&1"));

    let script_path = root.join("tools").join("release_delta.py");
    let script = std::fs::read_to_string(&script_path).expect("缺少 tools/release_delta.py");
    assert!(script.contains("DEFAULT_DELTA_WINDOW = 3"));
    assert!(script.contains("\"pack-manifest\""));
    assert!(script.contains("\"verify-manifest\""));
    assert!(script.contains("decompress_pjlz1"));
}

#[test]
fn release_delta_python_unit_tests_pass() {
    let root = repo_root();
    let test_file = root
        .join("tools")
        .join("tests")
        .join("test_release_delta.py");
    assert!(
        test_file.is_file(),
        "缺少增量发布脚本单元测试文件: {}",
        test_file.display()
    );

    let candidates = if cfg!(windows) {
        ["python", "python3"]
    } else {
        ["python3", "python"]
    };

    let mut last_err = None;
    let mut output = None;
    for bin in candidates {
        match Command::new(bin)
            .arg("-m")
            .arg("unittest")
            .arg("-v")
            .arg(&test_file)
            .current_dir(&root)
            .output()
        {
            Ok(out) => {
                output = Some(out);
                break;
            }
            Err(err) => last_err = Some(err),
        }
    }

    let out = output.unwrap_or_else(|| {
        panic!("执行 Python unittest 失败（请确认环境已安装 Python 3）: {last_err:?}")
    });
    let stdout = String::from_utf8_lossy(&out.stdout);
    let stderr = String::from_utf8_lossy(&out.stderr);
    assert!(
        out.status.success(),
        "test_release_delta.py 未通过（退出码 {:?}）:\n--- stdout ---\n{stdout}\n--- stderr ---\n{stderr}",
        out.status.code()
    );
}

#[test]
fn release_manual_reusable_emits_ed25519_signing_summary_reminder() {
    let wf_path = repo_root()
        .join(".github")
        .join("workflows")
        .join("release-manual-reusable.yml");
    let content = std::fs::read_to_string(&wf_path).expect("读取 release-manual-reusable.yml 失败");
    assert!(content.contains("汇总 Ed25519 更新清单签名状态"));
    assert!(content.contains("gh secret set RELEASE_ED25519_PRIVATE_KEY_HEX --repo"));
    assert!(content.contains("GITHUB_STEP_SUMMARY"));
}

#[test]
fn release_manual_reusable_uploads_primary_before_delta_and_merges_lightweight_sha256() {
    let wf_path = repo_root()
        .join(".github")
        .join("workflows")
        .join("release-manual-reusable.yml");
    let content = std::fs::read_to_string(&wf_path).expect("读取 release-manual-reusable.yml 失败");

    let primary_upload = content
        .find("name: 即时上传主构建产物到 GitHub Release（delta 与缓存前）")
        .expect("缺少主产物即时上传步骤");
    let delta_pack = content
        .find("name: 生成并校验增量更新清单与滑动窗口差分补丁")
        .expect("缺少增量清单生成步骤");
    let delta_upload = content
        .find("name: 记录并即时上传增量更新产物到 GitHub Release（缓存前）")
        .expect("缺少增量产物即时上传步骤");

    assert!(
        primary_upload < delta_pack && delta_pack < delta_upload,
        "主产物即时上传必须早于 delta 生成，增量产物上传必须紧随 delta 生成"
    );
    assert!(
        !content.contains("gh release download"),
        "finalize-release 应合并轻量 SHA-256 清单，不应全量回下 Release 产物"
    );
    assert!(content.contains("pattern: release-sha256-*"));
    assert!(
        content.contains("git/matching-refs/tags/v"),
        "release-manual-reusable.yml 必须支持 tag_name=auto 自动计算下一个补丁版本"
    );
}

#[test]
fn release_manual_reusable_supports_declarative_manifest_three_modes_and_desktop_capabilities() {
    let root = repo_root();
    let wf_path = root
        .join(".github")
        .join("workflows")
        .join("release-manual-reusable.yml");
    let content = std::fs::read_to_string(&wf_path).expect("读取 release-manual-reusable.yml 失败");

    let new_optional_inputs = [
        (
            "manifest_path",
            "required: false",
            "type: string",
            "default: \".pengj-templates/release.toml\"",
        ),
        ("mode", "required: false", "type: string", "default: \"\""),
        (
            "package_name",
            "required: false",
            "type: string",
            "default: \"\"",
        ),
        (
            "binary_name",
            "required: false",
            "type: string",
            "default: \"\"",
        ),
        (
            "profile",
            "required: false",
            "type: string",
            "default: \"\"",
        ),
        (
            "smoke_cmd",
            "required: false",
            "type: string",
            "default: \"\"",
        ),
        (
            "parallel_package_cmds_json",
            "required: false",
            "type: string",
            "default: \"\"",
        ),
        (
            "symbols_enabled",
            "required: false",
            "type: boolean",
            "default: false",
        ),
        (
            "symbols_globs",
            "required: false",
            "type: string",
            "default: \"\"",
        ),
        (
            "notes_curated_dir",
            "required: false",
            "type: string",
            "default: \"\"",
        ),
        (
            "notes_filename_template",
            "required: false",
            "type: string",
            "default: \"\"",
        ),
        (
            "notes_require_curated",
            "required: false",
            "type: boolean",
            "default: false",
        ),
        (
            "notes_forbidden_patterns_json",
            "required: false",
            "type: string",
            "default: \"\"",
        ),
        (
            "library_publish_crates",
            "required: false",
            "type: boolean",
            "default: false",
        ),
        (
            "library_publish_cmd",
            "required: false",
            "type: string",
            "default: \"\"",
        ),
        (
            "library_crates",
            "required: false",
            "type: string",
            "default: \"\"",
        ),
    ];

    for (name, req, ty, default_val) in new_optional_inputs {
        let block = extract_input_block(&content, name);
        assert!(
            block.contains(req),
            "输入 `{name}` 必须为可选（{req}），实际:\n{block}"
        );
        assert!(
            block.contains(ty),
            "输入 `{name}` 类型应为 `{ty}`，实际:\n{block}"
        );
        assert!(
            block.contains(default_val),
            "输入 `{name}` 默认值应为 `{default_val}`，实际:\n{block}"
        );
    }

    assert!(content.contains("CARGO_REGISTRY_TOKEN:"));
    assert!(content.contains("tools/release_pipeline.py"));
    assert!(content.contains("resolve-config"));
    assert!(content.contains("resolve-notes"));
    assert!(content.contains("audit-notes"));
    assert!(content.contains("run-parallel"));
    assert!(content.contains("verify-no-symbol-leak"));
    assert!(content.contains("archive-symbols"));
    assert!(content.contains("RELEASE_SYMBOLS_DIR:"));
    assert!(content.contains("publish-library:"));
    assert!(content.contains("needs.prepare-release.outputs.release_mode != 'library'"));
    assert!(content.contains("needs.prepare-release.outputs.release_mode == 'library'"));
    assert!(content.contains("cargo publish"));

    let build_bin = content
        .find("name: 构建主二进制产物")
        .expect("缺少构建主二进制产物步骤");
    let smoke_step = content
        .find("name: 执行构建后冒烟校验")
        .expect("缺少构建后冒烟校验步骤");
    let pack_win = content
        .find("name: 打包产物（Windows）")
        .expect("缺少 Windows 打包步骤");
    let parallel_pack = content
        .find("name: 并行执行多模式打包任务")
        .expect("缺少并行打包步骤");
    let symbol_guard = content
        .find("name: 调试符号隔离校验与独立归档")
        .expect("缺少调试符号隔离校验与独立归档步骤");
    let sha_record = content
        .find("name: 校验并记录主构建产物 SHA-256（即时上传前）")
        .expect("缺少主构建产物 SHA-256 记录步骤");

    assert!(
        build_bin < smoke_step && smoke_step < pack_win,
        "构建后冒烟校验必须位于构建之后、打包之前"
    );
    assert!(
        parallel_pack < symbol_guard && symbol_guard < sha_record,
        "调试符号隔离校验与独立归档必须位于打包之后、校验和记录与上传之前"
    );

    let pipeline_script = root.join("tools").join("release_pipeline.py");
    let script_content =
        std::fs::read_to_string(&pipeline_script).expect("缺少 tools/release_pipeline.py");
    assert!(script_content.contains("VALID_MODES = (\"cli\", \"desktop\", \"library\")"));
    assert!(script_content.contains("verify_no_symbol_leak"));
    assert!(script_content.contains("archive_symbols"));
    assert!(script_content.contains("audit_release_notes"));
    assert!(script_content.contains("run_parallel_commands"));
}

#[test]
fn release_pipeline_python_unit_tests_pass() {
    let root = repo_root();
    let test_file = root
        .join("tools")
        .join("tests")
        .join("test_release_pipeline.py");
    assert!(
        test_file.is_file(),
        "缺少发版流水线单元测试文件: {}",
        test_file.display()
    );

    let candidates = if cfg!(windows) {
        ["python", "python3"]
    } else {
        ["python3", "python"]
    };

    let mut last_err = None;
    let mut output = None;
    for bin in candidates {
        match Command::new(bin)
            .arg("-m")
            .arg("unittest")
            .arg("-v")
            .arg(&test_file)
            .current_dir(&root)
            .output()
        {
            Ok(out) => {
                output = Some(out);
                break;
            }
            Err(err) => last_err = Some(err),
        }
    }

    let out = output.unwrap_or_else(|| {
        panic!("执行 Python unittest 失败（请确认环境已安装 Python 3）: {last_err:?}")
    });
    let stdout = String::from_utf8_lossy(&out.stdout);
    let stderr = String::from_utf8_lossy(&out.stderr);
    assert!(
        out.status.success(),
        "test_release_pipeline.py 未通过（退出码 {:?}）:\n--- stdout ---\n{stdout}\n--- stderr ---\n{stderr}",
        out.status.code()
    );
}
