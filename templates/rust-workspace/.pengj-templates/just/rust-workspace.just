# {% if options["repo_lang"] == "en" %}.pengj-templates/just/rust-workspace.just — common tasks for a multi-crate Rust workspace (managed by the rust-workspace layer){% else %}.pengj-templates/just/rust-workspace.just — Rust 多 crate 工作区常用任务（rust-workspace 层托管）{% endif %}
# {% if options["repo_lang"] == "en" %}Imported by the root justfile based on the selected layers. If the project has its own{% else %}由 justfile 主入口按层条件 import；项目若有自己的编排，请在 manifest 里设{% endif %}
# {% if options["repo_lang"] == "en" %}orchestration, set options["just_recipes"] = "none" and keep these recipes in the project-owned area.{% else %}options["just_recipes"] = "none"，把这些配方留给项目专属区。{% endif %}
{% macro shared_win() %}{% if "worktree" in layers %}$d = if (Get-Command pengj-templates-cli -ErrorAction SilentlyContinue) { pengj-templates-cli worktree target-dir --dir . 2>$null }; $env:CARGO_TARGET_DIR = if ($LASTEXITCODE -eq 0 -and $d) { $d } elseif ($env:CARGO_TARGET_DIR) { $env:CARGO_TARGET_DIR } else { 'target' }; {% endif %}{% endmacro -%}
{% macro shared_sh() %}{% if "worktree" in layers %}CARGO_TARGET_DIR="$(command -v pengj-templates-cli >/dev/null 2>&1 && pengj-templates-cli worktree target-dir --dir . 2>/dev/null || printf '%s' "${CARGO_TARGET_DIR:-target}")" {% endif %}{% endmacro -%}
{% if "bque" in layers %}
# {% if options["repo_lang"] == "en" %}Build the whole workspace (Windows: global queue + Idle priority){% else %}全工作区构建（Windows 走全局排队 + Idle 优先级）{% endif %}
[windows]
build *ARGS:
    @{{ shared_win() }}bque run -- cargo build --workspace {% raw %}{{ARGS}}{% endraw %}
    @if (Get-Command pengj-templates-cli -ErrorAction SilentlyContinue) { pengj-templates-cli target prune --auto --dir . }
[unix]
build *ARGS:
    {{ shared_sh() }}cargo build --workspace {% raw %}{{ARGS}}{% endraw %}
    @command -v pengj-templates-cli >/dev/null 2>&1 && pengj-templates-cli target prune --auto --dir . || true

# {% if options["repo_lang"] == "en" %}Check the whole workspace (clippy warnings are errors){% else %}全工作区检查（clippy 警告视为错误）{% endif %}
[windows]
check *ARGS:
    @{{ shared_win() }}bque run -- cargo clippy --no-deps --workspace --all-targets --all-features -- -D warnings {% raw %}{{ARGS}}{% endraw %}
    @if (Get-Command pengj-templates-cli -ErrorAction SilentlyContinue) { pengj-templates-cli target prune --auto --dir . }
[unix]
check *ARGS:
    {{ shared_sh() }}cargo clippy --no-deps --workspace --all-targets --all-features -- -D warnings {% raw %}{{ARGS}}{% endraw %}
    @command -v pengj-templates-cli >/dev/null 2>&1 && pengj-templates-cli target prune --auto --dir . || true

# {% if options["repo_lang"] == "en" %}Test the whole workspace (cargo-nextest){% else %}全工作区测试（cargo-nextest）{% endif %}
[windows]
test *ARGS:
    @{{ shared_win() }}bque run -- cargo nextest run --workspace --all-features {% raw %}{{ARGS}}{% endraw %}
    @if (Get-Command pengj-templates-cli -ErrorAction SilentlyContinue) { pengj-templates-cli target prune --auto --dir . }
[unix]
test *ARGS:
    {{ shared_sh() }}cargo nextest run --workspace --all-features {% raw %}{{ARGS}}{% endraw %}
    @command -v pengj-templates-cli >/dev/null 2>&1 && pengj-templates-cli target prune --auto --dir . || true

# {% if options["repo_lang"] == "en" %}Workspace doctests only (cargo-nextest does not run doctests){% else %}全工作区文档测试（仅用于 doctest；cargo-nextest 不执行文档测试）{% endif %}
[windows]
test-doc *ARGS:
    @{{ shared_win() }}bque run -- cargo test --workspace --doc --all-features {% raw %}{{ARGS}}{% endraw %}
[unix]
test-doc *ARGS:
    {{ shared_sh() }}cargo test --workspace --doc --all-features {% raw %}{{ARGS}}{% endraw %}

# {% if options["repo_lang"] == "en" %}Benchmark (suspends background builds for a clean CPU environment){% else %}专项基准测试（自动挂起后台编译，提供纯净 CPU 环境）{% endif %}
[windows]
bench *ARGS:
    @{{ shared_win() }}bque bench -- cargo bench --workspace {% raw %}{{ARGS}}{% endraw %}
[unix]
bench *ARGS:
    {{ shared_sh() }}cargo bench --workspace {% raw %}{{ARGS}}{% endraw %}
{% else %}
{% if "worktree" in layers %}
# {% if options["repo_lang"] == "en" %}Build the whole workspace (shared build directory injected per machine){% else %}全工作区构建（共享编译目录按机器推导后注入）{% endif %}
[windows]
build *ARGS:
    @{{ shared_win() }}cargo build --workspace {% raw %}{{ARGS}}{% endraw %}
    @if (Get-Command pengj-templates-cli -ErrorAction SilentlyContinue) { pengj-templates-cli target prune --auto --dir . }
[unix]
build *ARGS:
    {{ shared_sh() }}cargo build --workspace {% raw %}{{ARGS}}{% endraw %}
    @command -v pengj-templates-cli >/dev/null 2>&1 && pengj-templates-cli target prune --auto --dir . || true

# {% if options["repo_lang"] == "en" %}Check the whole workspace{% else %}全工作区检查{% endif %}
[windows]
check *ARGS:
    @{{ shared_win() }}cargo clippy --no-deps --workspace --all-targets --all-features -- -D warnings {% raw %}{{ARGS}}{% endraw %}
    @if (Get-Command pengj-templates-cli -ErrorAction SilentlyContinue) { pengj-templates-cli target prune --auto --dir . }
[unix]
check *ARGS:
    {{ shared_sh() }}cargo clippy --no-deps --workspace --all-targets --all-features -- -D warnings {% raw %}{{ARGS}}{% endraw %}
    @command -v pengj-templates-cli >/dev/null 2>&1 && pengj-templates-cli target prune --auto --dir . || true

# {% if options["repo_lang"] == "en" %}Test the whole workspace (cargo-nextest){% else %}全工作区测试（cargo-nextest）{% endif %}
[windows]
test *ARGS:
    @{{ shared_win() }}cargo nextest run --workspace --all-features {% raw %}{{ARGS}}{% endraw %}
    @if (Get-Command pengj-templates-cli -ErrorAction SilentlyContinue) { pengj-templates-cli target prune --auto --dir . }
[unix]
test *ARGS:
    {{ shared_sh() }}cargo nextest run --workspace --all-features {% raw %}{{ARGS}}{% endraw %}
    @command -v pengj-templates-cli >/dev/null 2>&1 && pengj-templates-cli target prune --auto --dir . || true

# {% if options["repo_lang"] == "en" %}Workspace doctests only (cargo-nextest does not run doctests){% else %}全工作区文档测试（仅用于 doctest；cargo-nextest 不执行文档测试）{% endif %}
[windows]
test-doc *ARGS:
    @{{ shared_win() }}cargo test --workspace --doc --all-features {% raw %}{{ARGS}}{% endraw %}
[unix]
test-doc *ARGS:
    {{ shared_sh() }}cargo test --workspace --doc --all-features {% raw %}{{ARGS}}{% endraw %}

# {% if options["repo_lang"] == "en" %}Benchmark{% else %}专项基准测试{% endif %}
[windows]
bench *ARGS:
    @{{ shared_win() }}cargo bench --workspace {% raw %}{{ARGS}}{% endraw %}
[unix]
bench *ARGS:
    {{ shared_sh() }}cargo bench --workspace {% raw %}{{ARGS}}{% endraw %}
{% else %}
# {% if options["repo_lang"] == "en" %}Build the whole workspace{% else %}全工作区构建{% endif %}
build *ARGS:
    cargo build --workspace {% raw %}{{ARGS}}{% endraw %}

# {% if options["repo_lang"] == "en" %}Check the whole workspace{% else %}全工作区检查{% endif %}
check *ARGS:
    cargo clippy --no-deps --workspace --all-targets --all-features -- -D warnings {% raw %}{{ARGS}}{% endraw %}

# {% if options["repo_lang"] == "en" %}Test the whole workspace (cargo-nextest){% else %}全工作区测试（cargo-nextest）{% endif %}
test *ARGS:
    cargo nextest run --workspace --all-features {% raw %}{{ARGS}}{% endraw %}

# {% if options["repo_lang"] == "en" %}Workspace doctests only (cargo-nextest does not run doctests){% else %}全工作区文档测试（仅用于 doctest；cargo-nextest 不执行文档测试）{% endif %}
test-doc *ARGS:
    cargo test --workspace --doc --all-features {% raw %}{{ARGS}}{% endraw %}

# {% if options["repo_lang"] == "en" %}Benchmark{% else %}专项基准测试{% endif %}
bench *ARGS:
    cargo bench --workspace {% raw %}{{ARGS}}{% endraw %}
{% endif %}
{% endif %}

# {% if options["repo_lang"] == "en" %}Format code (lightweight, no queue){% else %}代码就地格式化（轻量，不排队）{% endif %}
fmt:
    cargo fmt

# {% if options["repo_lang"] == "en" %}Format check (CI only){% else %}格式化检查（CI 校验用，不修改文件）{% endif %}
fmt-check:
    cargo fmt --check

# {% if options["repo_lang"] == "en" %}Format only Rust files changed since origin/main (uses rustfmt.toml when present){% else %}仅格式化相对 origin/main 变动的 Rust 文件（存在 rustfmt.toml 时显式指定）{% endif %}
[windows]
fmt-diff:
    @$files = @(git diff --name-only --diff-filter=ACMR origin/main..HEAD -- '*.rs' | Where-Object { $_ -and (Test-Path $_) }); if ($files.Count -eq 0) { exit 0 }; if (Test-Path rustfmt.toml) { rustfmt --config-path rustfmt.toml @files } else { rustfmt @files }
[unix]
fmt-diff:
    @files=$(git diff --name-only --diff-filter=ACMR origin/main..HEAD -- '*.rs'); if [ -z "$files" ]; then exit 0; fi; if [ -f rustfmt.toml ]; then printf '%s\n' "$files" | xargs rustfmt --config-path rustfmt.toml; else printf '%s\n' "$files" | xargs rustfmt; fi

# {% if options["repo_lang"] == "en" %}Check formatting of Rust files changed since origin/main (uses rustfmt.toml when present){% else %}仅校验相对 origin/main 变动 Rust 文件的格式（存在 rustfmt.toml 时显式指定）{% endif %}
[windows]
fmt-diff-check:
    @$files = @(git diff --name-only --diff-filter=ACMR origin/main..HEAD -- '*.rs' | Where-Object { $_ -and (Test-Path $_) }); if ($files.Count -eq 0) { exit 0 }; if (Test-Path rustfmt.toml) { rustfmt --check --config-path rustfmt.toml @files } else { rustfmt --check @files }
[unix]
fmt-diff-check:
    @files=$(git diff --name-only --diff-filter=ACMR origin/main..HEAD -- '*.rs'); if [ -z "$files" ]; then exit 0; fi; if [ -f rustfmt.toml ]; then printf '%s\n' "$files" | xargs rustfmt --check --config-path rustfmt.toml; else printf '%s\n' "$files" | xargs rustfmt --check; fi

# {% if options["repo_lang"] == "en" %}Regenerate and sync cargo-hakari workspace-hack when .config/hakari.toml exists{% else %}同步 cargo-hakari workspace-hack 依赖特性（存在 .config/hakari.toml 时生效）{% endif %}
[windows]
hakari:
    @if (-not (Test-Path .config/hakari.toml)) { Write-Host 'No .config/hakari.toml found; skipping hakari.'; exit 0 }; cargo hakari generate; if ($LASTEXITCODE -ne 0) { exit $LASTEXITCODE }; cargo hakari manage-deps -y; if ($LASTEXITCODE -ne 0) { exit $LASTEXITCODE }; cargo hakari verify
[unix]
hakari:
    @if [ ! -f .config/hakari.toml ]; then echo 'No .config/hakari.toml found; skipping hakari.'; exit 0; fi; cargo hakari generate && cargo hakari manage-deps -y && cargo hakari verify

# {% if options["repo_lang"] == "en" %}Check whether cargo-hakari workspace-hack is in sync (read-only){% else %}只读校验 cargo-hakari workspace-hack 是否同步{% endif %}
[windows]
hakari-check:
    @if (-not (Test-Path .config/hakari.toml)) { Write-Host 'No .config/hakari.toml found; skipping hakari-check.'; exit 0 }; cargo hakari generate --diff; if ($LASTEXITCODE -ne 0) { exit $LASTEXITCODE }; cargo hakari manage-deps --dry-run; if ($LASTEXITCODE -ne 0) { exit $LASTEXITCODE }; cargo hakari verify
[unix]
hakari-check:
    @if [ ! -f .config/hakari.toml ]; then echo 'No .config/hakari.toml found; skipping hakari-check.'; exit 0; fi; cargo hakari generate --diff && cargo hakari manage-deps --dry-run && cargo hakari verify

# {% if options["repo_lang"] == "en" %}Verify cargo-hakari workspace-hack consistency (alias for hakari-check){% else %}校验 cargo-hakari workspace-hack 一致性（hakari-check 别名）{% endif %}
hakari-verify: hakari-check

# {% if options["repo_lang"] == "en" %}Prune stale target/ artifacts (keeps recent compiled deps; supports --dry-run / --keep-days / --max-size){% else %}修剪陈旧的 target/ 编译产物（保留近期已编译依赖；支持 --dry-run / --keep-days / --max-size）{% endif %}
clean-stale *ARGS:
    pengj-templates-cli target prune --dir . {% raw %}{{ARGS}}{% endraw %}

# {% if options["repo_lang"] == "en" %}Full CI check (each sub-command takes the lock separately; bque handles re-entrancy){% else %}一键全检查（CI 用；各子命令各自取锁，bque 原生防重入穿透）{% endif %}
ci: fmt-check check test
