# {% if options["skill_lang"] | default("zh") == "en" %}.pengj-templates/just/release.just — unified cloud release entry point (managed by the just layer; template updates overwrite this file){% else %}.pengj-templates/just/release.just — 统一云端发版入口（just 层托管，模板更新整页覆盖）{% endif %}
# {% if options["skill_lang"] | default("zh") == "en" %}{% if "ci-worker" in layers %}Track: private repository (ci-worker layer) -> dispatches release-run.yml on the same-org ci-worker proxy repository (override via CI_WORKER_REPO).{% else %}Track: public repository -> dispatches release.yml on the current repository.{% endif %}{% else %}{% if "ci-worker" in layers %}当前轨道：私有仓库（已启用 ci-worker 层）-> 自动路由至同组织 ci-worker 代理仓的 release-run.yml（可用环境变量 CI_WORKER_REPO 覆盖）。{% else %}当前轨道：公开仓库 -> 自动路由至本仓手动发版工作流 release.yml。{% endif %}{% endif %}

# {% if options["skill_lang"] | default("zh") == "en" %}Trigger cloud release (optional VERSION and REF){% else %}触发云端正式发版（可选 VERSION 与 REF）{% endif %}
release VERSION="" REF="": (_release-dispatch VERSION REF "false" "false")

# {% if options["skill_lang"] | default("zh") == "en" %}Trigger cloud draft release for manual review (optional VERSION and REF){% else %}触发云端草稿发版供人工复核（可选 VERSION 与 REF）{% endif %}
release-draft VERSION="" REF="": (_release-dispatch VERSION REF "true" "false")

# {% if options["skill_lang"] | default("zh") == "en" %}Trigger cloud dry-run release (build, package & verify without creating tag or Release){% else %}触发云端试运行发版（完整构建、打包与校验，不创建 Tag 或 Release）{% endif %}
release-dry VERSION="" REF="": (_release-dispatch VERSION REF "false" "true")

{% if "ci-worker" in layers %}
[private]
[windows]
_release-dispatch VERSION REF DRAFT DRY_RUN:
    @$ErrorActionPreference = 'Stop'; \
    if (-not (Get-Command gh -ErrorAction SilentlyContinue)) { Write-Error "{% if options["skill_lang"] | default("zh") == "en" %}GitHub CLI (gh) is required to trigger cloud release.{% else %}触发云端发版需要安装 GitHub CLI（gh）。{% endif %}"; exit 1 }; \
    $ver = '{% raw %}{{VERSION}}{% endraw %}'; \
    $ref = '{% raw %}{{REF}}{% endraw %}'; \
    $draft = '{% raw %}{{DRAFT}}{% endraw %}'; \
    $dryRun = '{% raw %}{{DRY_RUN}}{% endraw %}'; \
    if ([string]::IsNullOrWhiteSpace($ver)) { $ver = 'auto' }; \
    $workerRepo = $env:CI_WORKER_REPO; \
    if ([string]::IsNullOrWhiteSpace($workerRepo)) { \
        $remoteUrl = (& git remote get-url origin 2>$null | Out-String).Trim().TrimEnd('/'); \
        if ($LASTEXITCODE -eq 0 -and $remoteUrl.EndsWith('.git')) { $remoteUrl = $remoteUrl.Substring(0, $remoteUrl.Length - 4) }; \
        if ($LASTEXITCODE -eq 0 -and $remoteUrl -match '[:/]([^/:]+)/([^/]+)$') { \
            $owner = $Matches[1]; $repo = $Matches[2] \
        } else { \
            $owner = (& gh repo view --json owner --jq '.owner.login' 2>$null | Out-String).Trim(); \
            if ($LASTEXITCODE -ne 0 -or -not $owner) { Write-Error "{% if options["skill_lang"] | default("zh") == "en" %}Could not resolve current repository owner/name. Set CI_WORKER_REPO=<org>/<worker> to override.{% else %}未能解析当前仓库 owner/name，可设置环境变量 CI_WORKER_REPO=<org>/<worker> 显式指定。{% endif %}"; exit 1 }; \
            $repo = (& gh repo view --json name --jq '.name' 2>$null | Out-String).Trim(); \
            if ($LASTEXITCODE -ne 0 -or -not $repo) { Write-Error "{% if options["skill_lang"] | default("zh") == "en" %}Could not resolve current repository owner/name. Set CI_WORKER_REPO=<org>/<worker> to override.{% else %}未能解析当前仓库 owner/name，可设置环境变量 CI_WORKER_REPO=<org>/<worker> 显式指定。{% endif %}"; exit 1 } \
        }; \
        & gh api "repos/$owner/ci-worker-$repo" --silent 2>$null | Out-Null; \
        if ($LASTEXITCODE -eq 0) { $workerRepo = "$owner/ci-worker-$repo" } else { \
            & gh api "repos/$owner/ci-worker" --silent 2>$null | Out-Null; \
            if ($LASTEXITCODE -eq 0) { $workerRepo = "$owner/ci-worker" } else { \
                Write-Error "{% if options["skill_lang"] | default("zh") == "en" %}Could not find $owner/ci-worker-$repo or $owner/ci-worker. Set CI_WORKER_REPO=<org>/<worker> to override.{% else %}未找到同组织代理仓 $owner/ci-worker-$repo 或 $owner/ci-worker，可设置环境变量 CI_WORKER_REPO=<org>/<worker> 显式指定。{% endif %}"; exit 1 \
            } \
        } \
    }; \
    $refLabel = if ([string]::IsNullOrWhiteSpace($ref)) { '{% if options["skill_lang"] | default("zh") == "en" %}<default>{% else %}<默认分支>{% endif %}' } else { $ref }; \
    Write-Host "{% if options["skill_lang"] | default("zh") == "en" %}Dispatching release-run.yml on $workerRepo (version=$ver, ref=$refLabel, draft=$draft, dry_run=$dryRun)...{% else %}正在触发代理仓 $workerRepo 的 release-run.yml（version=$ver, ref=$refLabel, draft=$draft, dry_run=$dryRun）...{% endif %}"; \
    $ghArgs = @('workflow', 'run', 'release-run.yml', '--repo', $workerRepo, '-f', "version=$ver", '-f', "draft=$draft", '-f', "dry_run=$dryRun"); \
    if (-not [string]::IsNullOrWhiteSpace($ref)) { $ghArgs += @('-f', "ref=$ref") }; \
    & gh @ghArgs; \
    if ($LASTEXITCODE -ne 0) { exit $LASTEXITCODE }

[private]
[unix]
_release-dispatch VERSION REF DRAFT DRY_RUN:
    @set -e; \
    command -v gh >/dev/null 2>&1 || { printf '%s\n' "{% if options["skill_lang"] | default("zh") == "en" %}Error: GitHub CLI (gh) is required to trigger cloud release.{% else %}错误：触发云端发版需要安装 GitHub CLI（gh）。{% endif %}" >&2; exit 1; }; \
    VER='{% raw %}{{VERSION}}{% endraw %}'; \
    REF='{% raw %}{{REF}}{% endraw %}'; \
    DRAFT='{% raw %}{{DRAFT}}{% endraw %}'; \
    DRY_RUN='{% raw %}{{DRY_RUN}}{% endraw %}'; \
    [ -n "$VER" ] || VER="auto"; \
    WORKER_REPO="${CI_WORKER_REPO:-}"; \
    if [ -z "$WORKER_REPO" ]; then \
        REMOTE_URL="$(git remote get-url origin 2>/dev/null || true)"; \
        REMOTE_URL="${REMOTE_URL%/}"; \
        REMOTE_URL="${REMOTE_URL%.git}"; \
        OWNER="$(printf '%s' "$REMOTE_URL" | sed -n -E 's#^.*[:/]([^/:]+)/[^/]+$#\1#p')"; \
        REPO="$(printf '%s' "$REMOTE_URL" | sed -n -E 's#^.*[:/][^/:]+/([^/]+)$#\1#p')"; \
        if [ -z "$OWNER" ] || [ -z "$REPO" ]; then \
            OWNER="$(gh repo view --json owner --jq '.owner.login')"; \
            REPO="$(gh repo view --json name --jq '.name')"; \
        fi; \
        if gh api "repos/${OWNER}/ci-worker-${REPO}" --silent >/dev/null 2>&1; then \
            WORKER_REPO="${OWNER}/ci-worker-${REPO}"; \
        elif gh api "repos/${OWNER}/ci-worker" --silent >/dev/null 2>&1; then \
            WORKER_REPO="${OWNER}/ci-worker"; \
        else \
            printf '%s\n' "{% if options["skill_lang"] | default("zh") == "en" %}Error: could not find ${OWNER}/ci-worker-${REPO} or ${OWNER}/ci-worker. Set CI_WORKER_REPO=<org>/<worker> to override.{% else %}错误：未找到同组织代理仓 ${OWNER}/ci-worker-${REPO} 或 ${OWNER}/ci-worker，可设置环境变量 CI_WORKER_REPO=<org>/<worker> 显式指定。{% endif %}" >&2; \
            exit 1; \
        fi; \
    fi; \
    printf '%s\n' "{% if options["skill_lang"] | default("zh") == "en" %}Dispatching release-run.yml on ${WORKER_REPO} (version=${VER}, ref=${REF:-<default>}, draft=${DRAFT}, dry_run=${DRY_RUN})...{% else %}正在触发代理仓 ${WORKER_REPO} 的 release-run.yml（version=${VER}, ref=${REF:-<默认分支>}, draft=${DRAFT}, dry_run=${DRY_RUN}）...{% endif %}"; \
    set -- workflow run release-run.yml --repo "$WORKER_REPO" -f "version=$VER" -f "draft=$DRAFT" -f "dry_run=$DRY_RUN"; \
    if [ -n "$REF" ]; then set -- "$@" -f "ref=$REF"; fi; \
    gh "$@"
{% else %}
[private]
[windows]
_release-dispatch VERSION REF DRAFT DRY_RUN:
    @$ErrorActionPreference = 'Stop'; \
    if (-not (Get-Command gh -ErrorAction SilentlyContinue)) { Write-Error "{% if options["skill_lang"] | default("zh") == "en" %}GitHub CLI (gh) is required to trigger cloud release.{% else %}触发云端发版需要安装 GitHub CLI（gh）。{% endif %}"; exit 1 }; \
    $ver = '{% raw %}{{VERSION}}{% endraw %}'; \
    $ref = '{% raw %}{{REF}}{% endraw %}'; \
    $draft = '{% raw %}{{DRAFT}}{% endraw %}'; \
    $dryRun = '{% raw %}{{DRY_RUN}}{% endraw %}'; \
    if ([string]::IsNullOrWhiteSpace($ver) -and (Test-Path 'Cargo.toml')) { \
        $m = Select-String -Path 'Cargo.toml' -Pattern '^\s*version\s*=\s*"([^"]+)"' | Select-Object -First 1; \
        if ($m) { $ver = $m.Matches[0].Groups[1].Value } \
    }; \
    if ([string]::IsNullOrWhiteSpace($ver)) { Write-Error "{% if options["skill_lang"] | default("zh") == "en" %}VERSION is required (could not read version from Cargo.toml). Example: just release v0.1.0{% else %}必须提供 VERSION（未能从 Cargo.toml 自动读取版本号），例如：just release v0.1.0{% endif %}"; exit 1 }; \
    $tag = if ($ver.StartsWith('v')) { $ver } else { "v$ver" }; \
    $refLabel = if ([string]::IsNullOrWhiteSpace($ref)) { '{% if options["skill_lang"] | default("zh") == "en" %}<default>{% else %}<默认分支>{% endif %}' } else { $ref }; \
    Write-Host "{% if options["skill_lang"] | default("zh") == "en" %}Dispatching release.yml on current repository (tag_name=$tag, target_ref=$refLabel, draft=$draft, dry_run=$dryRun)...{% else %}正在触发本仓 release.yml（tag_name=$tag, target_ref=$refLabel, draft=$draft, dry_run=$dryRun）...{% endif %}"; \
    $ghArgs = @('workflow', 'run', 'release.yml', '-f', "tag_name=$tag"); \
    if (-not [string]::IsNullOrWhiteSpace($ref)) { $ghArgs += @('-f', "target_ref=$ref") }; \
    if ($draft -eq 'true') { $ghArgs += @('-f', 'draft=true') }; \
    if ($dryRun -eq 'true') { $ghArgs += @('-f', 'dry_run=true') }; \
    & gh @ghArgs; \
    if ($LASTEXITCODE -ne 0) { exit $LASTEXITCODE }

[private]
[unix]
_release-dispatch VERSION REF DRAFT DRY_RUN:
    @set -e; \
    command -v gh >/dev/null 2>&1 || { printf '%s\n' "{% if options["skill_lang"] | default("zh") == "en" %}Error: GitHub CLI (gh) is required to trigger cloud release.{% else %}错误：触发云端发版需要安装 GitHub CLI（gh）。{% endif %}" >&2; exit 1; }; \
    VER='{% raw %}{{VERSION}}{% endraw %}'; \
    REF='{% raw %}{{REF}}{% endraw %}'; \
    DRAFT='{% raw %}{{DRAFT}}{% endraw %}'; \
    DRY_RUN='{% raw %}{{DRY_RUN}}{% endraw %}'; \
    if [ -z "$VER" ] && [ -f Cargo.toml ]; then \
        VER="$(sed -n -E 's/^[[:space:]]*version[[:space:]]*=[[:space:]]*"([^"]+)".*/\1/p' Cargo.toml | head -n 1)"; \
    fi; \
    if [ -z "$VER" ]; then \
        printf '%s\n' "{% if options["skill_lang"] | default("zh") == "en" %}Error: VERSION is required (could not read version from Cargo.toml). Example: just release v0.1.0{% else %}错误：必须提供 VERSION（未能从 Cargo.toml 自动读取版本号），例如：just release v0.1.0{% endif %}" >&2; \
        exit 1; \
    fi; \
    case "$VER" in v*) TAG="$VER" ;; *) TAG="v$VER" ;; esac; \
    printf '%s\n' "{% if options["skill_lang"] | default("zh") == "en" %}Dispatching release.yml on current repository (tag_name=${TAG}, target_ref=${REF:-<default>}, draft=${DRAFT}, dry_run=${DRY_RUN})...{% else %}正在触发本仓 release.yml（tag_name=${TAG}, target_ref=${REF:-<默认分支>}, draft=${DRAFT}, dry_run=${DRY_RUN}）...{% endif %}"; \
    set -- workflow run release.yml -f "tag_name=$TAG"; \
    if [ -n "$REF" ]; then set -- "$@" -f "target_ref=$REF"; fi; \
    if [ "$DRAFT" = "true" ]; then set -- "$@" -f "draft=true"; fi; \
    if [ "$DRY_RUN" = "true" ]; then set -- "$@" -f "dry_run=true"; fi; \
    gh "$@"
{% endif %}
