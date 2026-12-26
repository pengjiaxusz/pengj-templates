use std::sync::OnceLock;

use toml::Value;

use crate::block::{BlockStyle, extract_managed_block};

pub(crate) const MERGE_TOML_MANAGED_FILES: &[&str] = &[".cargo/config.toml"];

#[derive(Clone, Copy, PartialEq, Eq, Debug)]
pub(crate) enum DocLang {
    Zh,
    En,
}

impl DocLang {
    pub(crate) fn from_option(value: Option<&str>) -> Self {
        match value {
            Some("en") => DocLang::En,
            _ => DocLang::Zh,
        }
    }
    fn managed_block_note(self) -> &'static str {
        match self {
            DocLang::Zh => "# 由 pengj-templates 托管：update 只替换本块，块外内容归用户所有",
            DocLang::En => {
                "# Managed by pengj-templates: update replaces only this block, content outside is user-owned"
            }
        }
    }

    fn conflict_header(self) -> &'static str {
        match self {
            DocLang::Zh => "TOML 受管合并存在同名键冲突（用户与模板值不同），本次未写入：",
            DocLang::En => {
                "TOML managed merge found conflicting keys (user and template differ); nothing was written:"
            }
        }
    }

    fn conflict_value(self, path: &str, user: &str, tmpl: &str) -> String {
        match self {
            DocLang::Zh => format!("{path}: 用户 {user} / 模板 {tmpl}，请手工对齐后重跑 update"),
            DocLang::En => format!(
                "{path}: user {user} / template {tmpl}; align them manually and re-run update"
            ),
        }
    }

    fn conflict_table(self, path: &str, keys: &str) -> String {
        match self {
            DocLang::Zh => format!(
                "{path}: 模板新键 {keys} 需并入用户已有的同名表（TOML 禁止重复表头），请手工添加后重跑 update"
            ),
            DocLang::En => format!(
                "{path}: template keys {keys} must be merged into the user's existing table \
                 (TOML forbids duplicate headers); add them manually and re-run update"
            ),
        }
    }
}

pub(crate) fn is_toml_managed(rel: &std::path::Path) -> bool {
    let rel_str = rel.to_str().unwrap_or("").replace('\\', "/");
    MERGE_TOML_MANAGED_FILES.contains(&rel_str.as_str())
}

pub(crate) fn doc_lang(options: &std::collections::BTreeMap<String, serde_json::Value>) -> DocLang {
    DocLang::from_option(Some(crate::manifest::resolve_repo_lang(options)))
}

pub(crate) enum TomlMergeOutcome {
    Merged(String),
    Conflict(String),
}

pub(crate) fn merge_toml_managed(
    disk_text: &str,
    incoming_text: &str,
    lang: DocLang,
) -> TomlMergeOutcome {
    let Some(incoming_block) = extract_managed_block(incoming_text) else {
        return TomlMergeOutcome::Merged(incoming_text.to_string());
    };

    let user_part = match extract_managed_block(disk_text) {
        Some(old) => format!("{}{}", &disk_text[..old.start], &disk_text[old.end..]),
        None => disk_text.to_string(),
    };

    let Ok(incoming_val) = toml::from_str::<Value>(incoming_block.body.as_str()) else {
        let rebuilt = rebuild_block(incoming_block.style, incoming_block.body.as_str(), lang);
        return TomlMergeOutcome::Merged(join_user_and_block(&user_part, &rebuilt));
    };
    let empty_table = Value::Table(toml::map::Map::new());
    let user_val = toml::from_str::<Value>(user_part.trim()).unwrap_or(empty_table);

    let mut conflicts: Vec<String> = Vec::new();
    let retained = subtract_covered(
        as_table(&incoming_val),
        as_table(&user_val),
        String::new(),
        &mut conflicts,
        lang,
    );

    let mut user_table_paths = std::collections::BTreeSet::new();
    collect_table_paths(as_table(&user_val), "", &mut user_table_paths);
    push_header_conflicts(&retained, "", &user_table_paths, &mut conflicts, lang);

    if !conflicts.is_empty() {
        let mut msg = String::from(lang.conflict_header());
        for c in &conflicts {
            msg.push_str("\n  - ");
            msg.push_str(c);
        }
        return TomlMergeOutcome::Conflict(msg);
    }

    if retained.is_empty() {
        return TomlMergeOutcome::Merged(normalize_tail(&user_part));
    }

    let Ok(serialized) = toml::to_string_pretty(&retained) else {
        let rebuilt = rebuild_block(incoming_block.style, incoming_block.body.as_str(), lang);
        return TomlMergeOutcome::Merged(join_user_and_block(&user_part, &rebuilt));
    };
    let rebuilt = rebuild_block(incoming_block.style, &serialized, lang);
    TomlMergeOutcome::Merged(join_user_and_block(&user_part, &rebuilt))
}

fn rebuild_block(style: BlockStyle, body: &str, lang: DocLang) -> String {
    format!(
        "{}\n{}\n{}\n{}\n",
        style.start_marker(),
        lang.managed_block_note(),
        body.trim(),
        style.end_marker()
    )
}

fn join_user_and_block(user_part: &str, block: &str) -> String {
    let mut out = normalize_tail(user_part);
    out.push('\n');
    out.push_str(block);
    out
}

fn normalize_tail(text: &str) -> String {
    text.trim_end().to_string() + "\n"
}

fn as_table(v: &Value) -> &toml::map::Map<String, Value> {
    static EMPTY: OnceLock<toml::map::Map<String, Value>> = OnceLock::new();
    v.as_table()
        .unwrap_or_else(|| EMPTY.get_or_init(toml::map::Map::new))
}

fn subtract_covered(
    tmpl: &toml::map::Map<String, Value>,
    user: &toml::map::Map<String, Value>,
    prefix: String,
    conflicts: &mut Vec<String>,
    lang: DocLang,
) -> toml::map::Map<String, Value> {
    let mut retained = toml::map::Map::new();
    for (k, tv) in tmpl {
        let path = path_of(k, &prefix);
        match user.get(k) {
            None => {
                retained.insert(k.clone(), tv.clone());
            }
            Some(uv) => match (tv.as_table(), uv.as_table()) {
                (Some(tt), Some(ut)) => {
                    let sub = subtract_covered(tt, ut, path, conflicts, lang);
                    if !sub.is_empty() {
                        retained.insert(k.clone(), Value::Table(sub));
                    }
                }
                _ => {
                    if tv != uv {
                        conflicts.push(lang.conflict_value(
                            &path,
                            &format!("{:?}", uv),
                            &format!("{:?}", tv),
                        ));
                    }
                }
            },
        }
    }
    retained
}

fn path_of(key: &str, prefix: &str) -> String {
    if prefix.is_empty() {
        key.to_string()
    } else {
        format!("{prefix}.{key}")
    }
}

fn collect_table_paths(
    table: &toml::map::Map<String, Value>,
    prefix: &str,
    out: &mut std::collections::BTreeSet<String>,
) {
    for (k, v) in table {
        if let Some(t) = v.as_table() {
            let path = path_of(k, prefix);
            out.insert(path.clone());
            collect_table_paths(t, &path, out);
        }
    }
}

fn push_header_conflicts(
    retained: &toml::map::Map<String, Value>,
    prefix: &str,
    user_table_paths: &std::collections::BTreeSet<String>,
    conflicts: &mut Vec<String>,
    lang: DocLang,
) {
    for (k, v) in retained {
        let Some(t) = v.as_table() else { continue };
        let path = path_of(k, prefix);
        let direct_leaves: Vec<String> = t
            .iter()
            .filter(|(_, lv)| !lv.is_table())
            .map(|(lk, _)| path_of(lk, &path))
            .collect();
        if !direct_leaves.is_empty() && user_table_paths.contains(&path) {
            conflicts.push(lang.conflict_table(&path, &direct_leaves.join(", ")));
            continue;
        }
        push_header_conflicts(t, &path, user_table_paths, conflicts, lang);
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    const START: &str = "# PENGJ_TEMPLATE_START";
    const END: &str = "# PENGJ_TEMPLATE_END";

    fn wrap(body: &str) -> String {
        format!("{START}\n{body}{END}\n")
    }

    #[test]
    fn dedupes_equal_table_and_keeps_user_extras() {
        let disk = "[target.x86_64-pc-windows-msvc]\nlinker = \"rust-lld\"\nrustflags = [\"-C\", \"target-cpu=x86-64-v3\"]\n";
        let incoming = wrap(
            "# 注释行\n[target.x86_64-pc-windows-msvc]\nlinker = \"rust-lld\"\n\n[target.x86_64-unknown-linux-gnu]\nlinker = \"lld\"\n",
        );

        let merged = match merge_toml_managed(disk, &incoming, DocLang::Zh) {
            TomlMergeOutcome::Merged(t) => t,
            TomlMergeOutcome::Conflict(m) => panic!("不应冲突: {m}"),
        };

        let parsed: Value = toml::from_str(&merged).expect("合并结果必须是合法 TOML");
        assert_eq!(
            parsed["target"]["x86_64-pc-windows-msvc"]["rustflags"]
                .as_array()
                .unwrap()
                .len(),
            2
        );
        assert!(merged.contains("[target.x86_64-unknown-linux-gnu]"));
        assert_eq!(merged.matches("[target.x86_64-pc-windows-msvc]").count(), 1);
        assert_eq!(merged.matches("linker = \"rust-lld\"").count(), 1);
        assert_eq!(merged.matches("PENGJ_TEMPLATE_START").count(), 1);
    }

    #[test]
    fn reports_conflict_on_differing_values() {
        let disk = "[target.x86_64-pc-windows-msvc]\nlinker = \"rust-lld.exe\"\n";
        let incoming = wrap("[target.x86_64-pc-windows-msvc]\nlinker = \"rust-lld\"\n");

        match merge_toml_managed(disk, &incoming, DocLang::Zh) {
            TomlMergeOutcome::Conflict(msg) => {
                assert!(msg.contains("target.x86_64-pc-windows-msvc.linker"));
            }
            TomlMergeOutcome::Merged(_) => panic!("同键不同值必须报冲突"),
        }
    }

    #[test]
    fn reports_conflict_when_template_needs_keys_merged_into_user_table() {
        let disk = "[profile.dev]\nopt-level = 0\n";
        let incoming = wrap("[profile.dev]\nopt-level = 0\nincremental = true\n");

        match merge_toml_managed(disk, &incoming, DocLang::Zh) {
            TomlMergeOutcome::Conflict(msg) => {
                assert!(msg.contains("profile.dev"));
                assert!(msg.contains("incremental"));
            }
            TomlMergeOutcome::Merged(_) => panic!("部分重叠必须报冲突"),
        }
    }

    #[test]
    fn sibling_subtables_under_existing_parent_are_not_conflicts() {
        let disk = "[target.x86_64-pc-windows-msvc]\nlinker = \"rust-lld\"\n";
        let incoming = wrap("[target.x86_64-unknown-linux-gnu]\nlinker = \"lld\"\n");

        let merged = match merge_toml_managed(disk, &incoming, DocLang::Zh) {
            TomlMergeOutcome::Merged(t) => t,
            TomlMergeOutcome::Conflict(m) => panic!("兄弟子表不应冲突: {m}"),
        };
        assert_eq!(merged.matches("[target.").count(), 2);
        assert!(merged.contains(START));
    }

    #[test]
    fn replaces_existing_managed_block_and_is_idempotent() {
        let disk = format!(
            "[alias]\nfoo = \"bar\"\n\n{}\n[target.x86_64-unknown-linux-gnu]\nlinker = \"lld\"\n{}\n",
            START, END
        );
        let incoming = wrap("[target.x86_64-unknown-linux-gnu]\nlinker = \"lld\"\n");

        let first = match merge_toml_managed(&disk, &incoming, DocLang::Zh) {
            TomlMergeOutcome::Merged(t) => t,
            TomlMergeOutcome::Conflict(m) => panic!("不应冲突: {m}"),
        };
        assert!(first.starts_with("[alias]"));
        assert_eq!(
            first.matches("[target.x86_64-unknown-linux-gnu]").count(),
            1
        );
        assert!(first.contains(START));

        let second = match merge_toml_managed(&first, &incoming, DocLang::Zh) {
            TomlMergeOutcome::Merged(t) => t,
            TomlMergeOutcome::Conflict(m) => panic!("不应冲突: {m}"),
        };
        assert_eq!(first, second);
    }

    #[test]
    fn fresh_append_equal_content_drops_block() {
        let disk = "[build]\nrustc-wrapper = \"sccache\"\n";
        let incoming = wrap("[build]\nrustc-wrapper = \"sccache\"\n");

        match merge_toml_managed(disk, &incoming, DocLang::Zh) {
            TomlMergeOutcome::Merged(t) => {
                assert_eq!(t, disk);
            }
            TomlMergeOutcome::Conflict(m) => panic!("不应冲突: {m}"),
        }
    }

    #[test]
    fn fresh_append_new_tables_into_legacy_file_keeps_user_content() {
        let disk = "[alias]\nfoo = \"bar\"\n";
        let incoming = wrap("[target.x86_64-unknown-linux-gnu]\nlinker = \"lld\"\n");

        let merged = match merge_toml_managed(disk, &incoming, DocLang::Zh) {
            TomlMergeOutcome::Merged(t) => t,
            TomlMergeOutcome::Conflict(m) => panic!("不应冲突: {m}"),
        };
        let parsed: Value = toml::from_str(&merged).expect("合法 TOML");
        assert_eq!(parsed["alias"]["foo"].as_str(), Some("bar"));
        assert_eq!(
            parsed["target"]["x86_64-unknown-linux-gnu"]["linker"].as_str(),
            Some("lld")
        );
        assert!(merged.starts_with("[alias]"), "用户区应保持在文件前部");
        assert!(merged.contains(START));
    }

    #[test]
    fn incoming_without_managed_block_passes_through() {
        let disk = "a = 1\n";
        let incoming = "b = 2\n";
        match merge_toml_managed(disk, incoming, DocLang::Zh) {
            TomlMergeOutcome::Merged(t) => assert_eq!(t, incoming),
            TomlMergeOutcome::Conflict(_) => panic!("不应冲突"),
        }
    }

    #[test]
    fn is_toml_managed_matches_normalized_path() {
        use std::path::Path;
        assert!(is_toml_managed(Path::new(".cargo/config.toml")));
        assert!(is_toml_managed(Path::new(".cargo\\config.toml")));
        assert!(!is_toml_managed(Path::new("Cargo.toml")));
        assert!(!is_toml_managed(Path::new("AGENTS.md")));
    }

    #[test]
    fn managed_block_note_follows_language_axis() {
        let disk = "";
        let incoming = wrap("[target.x86_64-unknown-linux-gnu]\nlinker = \"lld\"\n");

        let zh = match merge_toml_managed(disk, &incoming, DocLang::Zh) {
            TomlMergeOutcome::Merged(t) => t,
            TomlMergeOutcome::Conflict(m) => panic!("不应冲突: {m}"),
        };
        assert!(
            zh.contains("# 由 pengj-templates 托管"),
            "中文受管块注释缺失: {zh}"
        );
        assert!(
            !zh.contains("Managed by pengj-templates"),
            "中文受管块注释混入英文: {zh}"
        );

        let en = match merge_toml_managed(disk, &incoming, DocLang::En) {
            TomlMergeOutcome::Merged(t) => t,
            TomlMergeOutcome::Conflict(m) => panic!("不应冲突: {m}"),
        };
        assert!(
            en.contains("# Managed by pengj-templates"),
            "英文受管块注释缺失: {en}"
        );
        assert!(
            !en.contains("由 pengj-templates 托管"),
            "英文受管块注释混入中文: {en}"
        );
    }

    #[test]
    fn conflict_report_follows_language_axis() {
        let disk = "[target.x86_64-pc-windows-msvc]\nlinker = \"rust-lld.exe\"\n";
        let incoming = wrap("[target.x86_64-pc-windows-msvc]\nlinker = \"rust-lld\"\n");

        let zh = match merge_toml_managed(disk, &incoming, DocLang::Zh) {
            TomlMergeOutcome::Conflict(m) => m,
            TomlMergeOutcome::Merged(_) => panic!("同键不同值必须报冲突"),
        };
        assert!(
            zh.contains("请手工对齐后重跑 update"),
            "中文冲突文案缺失: {zh}"
        );

        let en = match merge_toml_managed(disk, &incoming, DocLang::En) {
            TomlMergeOutcome::Conflict(m) => m,
            TomlMergeOutcome::Merged(_) => panic!("同键不同值必须报冲突"),
        };
        assert!(
            en.contains("align them manually and re-run update"),
            "英文冲突文案缺失: {en}"
        );
        assert!(!en.contains("请手工对齐"), "英文冲突文案混入中文: {en}");
    }
}
