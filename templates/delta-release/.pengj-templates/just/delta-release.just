# {% if options["skill_lang"] | default("zh") == "en" %}.pengj-templates/just/delta-release.just — local incremental update manifest packing & verification (managed by the delta-release layer; template updates overwrite this file){% else %}.pengj-templates/just/delta-release.just — 本地增量更新清单打包与校验配方（delta-release 层托管，模板更新整页覆盖）{% endif %}
# {% if options["skill_lang"] | default("zh") == "en" %}Requires `unbound-updater` on PATH. Pass extra flags (e.g. `--prev-manifest`, `--prev-dir`, `--immutable-components`, `--delta-targets`) through `*ARGS`.{% else %}需要 PATH 中已安装 `unbound-updater`。额外参数（如 `--prev-manifest`、`--prev-dir`、`--immutable-components`、`--delta-targets`）直接通过 `*ARGS` 透传。{% endif %}

# {% if options["skill_lang"] | default("zh") == "en" %}Pack a flat app root into update-manifest.json, per-file archives, and optional delta patches{% else %}将扁平应用根目录打包为 update-manifest.json、单文件归档及可选差分补丁{% endif %}
delta-pack root version platform asset_base_url out_dir *ARGS:
    @unbound-updater pack-manifest --root "{% raw %}{{root}}{% endraw %}" --version "{% raw %}{{version}}{% endraw %}" --platform "{% raw %}{{platform}}{% endraw %}" --asset-base-url "{% raw %}{{asset_base_url}}{% endraw %}" --out-dir "{% raw %}{{out_dir}}{% endraw %}" {% raw %}{{ARGS}}{% endraw %}

# {% if options["skill_lang"] | default("zh") == "en" %}Verify an update-manifest.json against packed assets or a local app directory{% else %}离线校验 update-manifest.json（可选核验产物目录或本地应用目录演练更新计划）{% endif %}
delta-verify manifest *ARGS:
    @unbound-updater verify-manifest --manifest "{% raw %}{{manifest}}{% endraw %}" {% raw %}{{ARGS}}{% endraw %}
