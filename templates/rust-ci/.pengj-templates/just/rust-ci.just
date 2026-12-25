# {% if options["repo_lang"] | default("zh") == "en" %}.pengj-templates/just/rust-ci.just — local test partition recipes (managed by the rust-ci layer){% else %}.pengj-templates/just/rust-ci.just — 本机声明式测试分区配方（rust-ci 层托管）{% endif %}
{% macro shared_win() %}{% if "worktree" in layers %}$d = if (Get-Command pengj-templates-cli -ErrorAction SilentlyContinue) { pengj-templates-cli worktree target-dir --dir . 2>$null }; $env:CARGO_TARGET_DIR = if ($LASTEXITCODE -eq 0 -and $d) { $d } elseif ($env:CARGO_TARGET_DIR) { $env:CARGO_TARGET_DIR } else { 'target' }; {% endif %}{% endmacro -%}
{% macro shared_sh() %}{% if "worktree" in layers %}CARGO_TARGET_DIR="$(command -v pengj-templates-cli >/dev/null 2>&1 && pengj-templates-cli worktree target-dir --dir . 2>/dev/null || printf '%s' "${CARGO_TARGET_DIR:-target}")" {% endif %}{% endmacro -%}

# {% if options["repo_lang"] | default("zh") == "en" %}List all declarative test partitions and their crates{% else %}列出所有声明式测试分区及其包含的 crate{% endif %}
list-partitions:
    @pengj-templates-cli test-part list --dir .

# {% if options["repo_lang"] | default("zh") == "en" %}Run a single declarative test partition (e.g. just test-part core){% else %}执行单个声明式测试分区（例如 just test-part core）{% endif %}
[windows]
test-part NAME *ARGS:
    @{{ shared_win() }}pengj-templates-cli test-part run --dir . --partition {% raw %}{{NAME}}{% endraw %} --profile default{% if "bque" in layers %} --bque{% endif %} -- {% raw %}{{ARGS}}{% endraw %}
[unix]
test-part NAME *ARGS:
    @{{ shared_sh() }}pengj-templates-cli test-part run --dir . --partition {% raw %}{{NAME}}{% endraw %} --profile default -- {% raw %}{{ARGS}}{% endraw %}

# {% if options["repo_lang"] | default("zh") == "en" %}PR Fast Gate: exact crate/module-level affected tests using [profile.pr] + explicit override for PR-modified tests{% else %}PR 快测门禁：基于精确受影响 crate 与模块映射运行 [profile.pr] 快测，并自动放行本次 PR 新增/修改的测试{% endif %}
[windows]
test-pr *ARGS:
    @{{ shared_win() }}pengj-templates-cli test-part affected --dir . --profile pr{% if "bque" in layers %} --bque{% endif %} {% raw %}{{ARGS}}{% endraw %}
[unix]
test-pr *ARGS:
    @{{ shared_sh() }}pengj-templates-cli test-part affected --dir . --profile pr {% raw %}{{ARGS}}{% endraw %}

# {% if options["repo_lang"] | default("zh") == "en" %}Run only crates affected by local changes (supports --dry-run / --base <ref> / --partition-level / --with-doc){% else %}按需测试：基于 Cargo 反向依赖图精确只跑受本地改动影响的 crate（支持 --dry-run / --base <ref> / --partition-level / --with-doc）{% endif %}
[windows]
test-affected *ARGS:
    @{{ shared_win() }}pengj-templates-cli test-part affected --dir . --profile pr{% if "bque" in layers %} --bque{% endif %} {% raw %}{{ARGS}}{% endraw %}
[unix]
test-affected *ARGS:
    @{{ shared_sh() }}pengj-templates-cli test-part affected --dir . --profile pr {% raw %}{{ARGS}}{% endraw %}

# {% if options["repo_lang"] | default("zh") == "en" %}Run transitive reverse-dependency closure tests via scripts/affected_closure.py (supports --dry-run / --base <ref> / --crates <pkg...> / --profile <name>){% else %}跨 crate 反向依赖闭包增量测试：通过 scripts/affected_closure.py 计算受改动影响的反向依赖闭包并运行精准 nextest（支持 --dry-run / --base <ref> / --crates <pkg...> / --profile <name>）{% endif %}
[windows]
test-affected-closure *ARGS:
    @{{ shared_win() }}python scripts/affected_closure.py{% if "bque" in layers %} --bque{% endif %} {% raw %}{{ARGS}}{% endraw %}
[unix]
test-affected-closure *ARGS:
    @{{ shared_sh() }}python3 scripts/affected_closure.py {% raw %}{{ARGS}}{% endraw %}

# {% if options["repo_lang"] | default("zh") == "en" %}Normalize tracked Git file mtimes (root + initialized submodules) to HEAD commit timestamps to avoid build.rs cache invalidation{% else %}将 Git 主仓库及已初始化子模块的受控文件 mtime 恢复为各自 HEAD 提交时间戳，消除 build.rs 缓存误触重建{% endif %}
[windows]
restore-git-mtime *ARGS:
    @python scripts/restore-git-mtime.py {% raw %}{{ARGS}}{% endraw %}
[unix]
restore-git-mtime *ARGS:
    @python3 scripts/restore-git-mtime.py {% raw %}{{ARGS}}{% endraw %}

# {% if options["repo_lang"] | default("zh") == "en" %}Run clippy (--no-deps) only on exact crates affected by local changes (supports --dry-run / --base <ref>){% else %}按需静态检查：基于 Cargo 反向依赖图仅对精确受本地改动影响的 crate 执行 clippy --no-deps（支持 --dry-run / --base <ref>）{% endif %}
[windows]
clippy-affected *ARGS:
    @{{ shared_win() }}pengj-templates-cli test-part clippy-affected --dir .{% if "bque" in layers %} --bque{% endif %} {% raw %}{{ARGS}}{% endraw %}
[unix]
clippy-affected *ARGS:
    @{{ shared_sh() }}pengj-templates-cli test-part clippy-affected --dir . {% raw %}{{ARGS}}{% endraw %}
