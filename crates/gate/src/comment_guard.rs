use std::path::{Path, PathBuf};

use crate::config::Config;

pub const SKIP_DIRS: &[&str] = &["submodules", "target", ".git", "node_modules"];

pub const SAFETY_PREFIX: &str = "// SAFETY:";

pub const ALLOWED_PREFIXES: &[&str] = &[
    SAFETY_PREFIX,
    "// ui-copy-ok:",
    "// PENGJ_TEMPLATE_START",
    "// PENGJ_TEMPLATE_END",
    "// SPDX-License-Identifier:",
];

#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Violation {
    pub file: String,
    pub line: usize,
    pub col: usize,
    pub snippet: String,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
enum CommentKind {
    Line,
    Block,
}

#[derive(Debug, Clone, PartialEq, Eq)]
struct CommentToken {
    kind: CommentKind,
    line: usize,
    col: usize,
    text: String,
    whole_line: bool,
    indent: String,
}

fn is_ident_start(c: char) -> bool {
    c.is_ascii_alphabetic() || c == '_' || (c as u32) >= 0x80
}

fn is_ident_char(c: char) -> bool {
    c.is_ascii_alphanumeric() || c == '_' || (c as u32) >= 0x80
}

fn match_raw_string(chars: &[char], i: usize) -> Option<(usize, usize)> {
    if i > 0 && is_ident_char(chars[i - 1]) {
        return None;
    }
    let mut j = i;
    if matches!(chars.get(j), Some(&'b') | Some(&'c')) {
        j += 1;
    }
    if chars.get(j) != Some(&'r') {
        return None;
    }
    j += 1;
    let mut hashes = 0usize;
    while chars.get(j) == Some(&'#') {
        hashes += 1;
        j += 1;
    }
    if chars.get(j) != Some(&'"') {
        return None;
    }
    Some((j + 1, hashes + 1))
}

fn match_raw_ident(chars: &[char], i: usize) -> Option<usize> {
    if i > 0 && is_ident_char(chars[i - 1]) {
        return None;
    }
    if chars.get(i) != Some(&'r') || chars.get(i + 1) != Some(&'#') {
        return None;
    }
    let start = *chars.get(i + 2)?;
    if !is_ident_start(start) {
        return None;
    }
    let mut j = i + 3;
    while j < chars.len() && is_ident_char(chars[j]) {
        j += 1;
    }
    Some(j - i)
}

fn match_char_literal(chars: &[char], i: usize) -> Option<usize> {
    if chars.get(i) != Some(&'\'') {
        return None;
    }
    let next = *chars.get(i + 1)?;
    if next == '\\' {
        let esc = *chars.get(i + 2)?;
        match esc {
            'x' => {
                if chars.get(i + 3).is_some_and(char::is_ascii_hexdigit)
                    && chars.get(i + 4).is_some_and(char::is_ascii_hexdigit)
                    && chars.get(i + 5) == Some(&'\'')
                {
                    return Some(6);
                }
                return None;
            }
            'u' => {
                if chars.get(i + 3) != Some(&'{') {
                    return None;
                }
                let mut j = i + 4;
                let mut hex_count = 0usize;
                while let Some(&ch) = chars.get(j) {
                    if ch.is_ascii_hexdigit() {
                        hex_count += 1;
                        j += 1;
                    } else if ch == '_' {
                        j += 1;
                    } else {
                        break;
                    }
                }
                if (1..=6).contains(&hex_count)
                    && chars.get(j) == Some(&'}')
                    && chars.get(j + 1) == Some(&'\'')
                {
                    return Some(j + 2 - i);
                }
                return None;
            }
            '\\' | '\'' | '"' | 'n' | 'r' | 't' | '0' => {
                if chars.get(i + 3) == Some(&'\'') {
                    return Some(4);
                }
                return None;
            }
            _ => return None,
        }
    }
    if next == '\'' || next == '\n' || next == '\r' {
        return None;
    }
    if chars.get(i + 2) == Some(&'\'') {
        return Some(3);
    }
    None
}

fn scan_comments(source: &str) -> Vec<CommentToken> {
    let chars: Vec<char> = source.chars().collect();
    let n = chars.len();
    let mut out = Vec::new();
    let mut line = 1usize;
    let mut col = 1usize;
    let mut line_start_idx = 0usize;
    let mut line_has_code = false;
    let mut i = 0usize;

    while i < n {
        let c = chars[i];
        let next = if i + 1 < n { chars[i + 1] } else { '\0' };

        if c == '\n' {
            line += 1;
            col = 1;
            i += 1;
            line_start_idx = i;
            line_has_code = false;
            continue;
        }

        if c == ' ' || c == '\t' || c == '\r' {
            col += 1;
            i += 1;
            continue;
        }

        if c == '/' && next == '/' {
            let start_line = line;
            let start_col = col;
            let whole_line = !line_has_code;
            let indent = if whole_line {
                chars[line_start_idx..i].iter().collect()
            } else {
                String::new()
            };
            let mut j = i + 2;
            while j < n && chars[j] != '\n' {
                j += 1;
            }
            let text = chars[i..j]
                .iter()
                .collect::<String>()
                .trim_end_matches('\r')
                .to_string();
            out.push(CommentToken {
                kind: CommentKind::Line,
                line: start_line,
                col: start_col,
                text,
                whole_line,
                indent,
            });
            col += j - i;
            i = j;
            continue;
        }

        if c == '/' && next == '*' {
            let start_line = line;
            let start_col = col;
            let start = i;
            line_has_code = true;
            let mut depth = 1usize;
            i += 2;
            col += 2;
            while i < n && depth > 0 {
                if chars[i] == '\n' {
                    line += 1;
                    col = 1;
                    i += 1;
                    line_start_idx = i;
                    continue;
                }
                if chars[i] == '/' && chars.get(i + 1) == Some(&'*') {
                    depth += 1;
                    i += 2;
                    col += 2;
                    continue;
                }
                if chars[i] == '*' && chars.get(i + 1) == Some(&'/') {
                    depth -= 1;
                    i += 2;
                    col += 2;
                    continue;
                }
                i += 1;
                col += 1;
            }
            let text: String = chars[start..i].iter().collect();
            out.push(CommentToken {
                kind: CommentKind::Block,
                line: start_line,
                col: start_col,
                text,
                whole_line: false,
                indent: String::new(),
            });
            continue;
        }

        if let Some((body_start, closer_len)) = match_raw_string(&chars, i) {
            line_has_code = true;
            let hashes = closer_len - 1;
            col += body_start - i;
            i = body_start;
            while i < n {
                if chars[i] == '\n' {
                    line += 1;
                    col = 1;
                    i += 1;
                    line_start_idx = i;
                    line_has_code = true;
                    continue;
                }
                if chars[i] == '"' && (0..hashes).all(|h| chars.get(i + 1 + h) == Some(&'#')) {
                    i += closer_len;
                    col += closer_len;
                    break;
                }
                i += 1;
                col += 1;
            }
            continue;
        }

        if let Some(len) = match_raw_ident(&chars, i) {
            line_has_code = true;
            i += len;
            col += len;
            continue;
        }

        if (i == 0 || !is_ident_char(chars[i - 1])) && matches!(c, 'b' | 'c') && next == '"' {
            line_has_code = true;
            i += 1;
            col += 1;
            continue;
        }

        if c == '"' {
            line_has_code = true;
            i += 1;
            col += 1;
            while i < n {
                if chars[i] == '\\' {
                    i += 1;
                    col += 1;
                    if i < n {
                        if chars[i] == '\n' {
                            line += 1;
                            col = 1;
                            i += 1;
                            line_start_idx = i;
                            line_has_code = true;
                        } else {
                            i += 1;
                            col += 1;
                        }
                    }
                    continue;
                }
                if chars[i] == '\n' {
                    line += 1;
                    col = 1;
                    i += 1;
                    line_start_idx = i;
                    line_has_code = true;
                    continue;
                }
                if chars[i] == '"' {
                    i += 1;
                    col += 1;
                    break;
                }
                i += 1;
                col += 1;
            }
            continue;
        }

        if (i == 0 || !is_ident_char(chars[i - 1]))
            && c == 'b'
            && next == '\''
            && let Some(len) = match_char_literal(&chars, i + 1)
        {
            line_has_code = true;
            i += 1 + len;
            col += 1 + len;
            continue;
        }

        if c == '\'' {
            line_has_code = true;
            if let Some(len) = match_char_literal(&chars, i) {
                i += len;
                col += len;
            } else {
                i += 1;
                col += 1;
            }
            continue;
        }

        if is_ident_start(c) {
            line_has_code = true;
            let start = i;
            while i < n && is_ident_char(chars[i]) {
                i += 1;
            }
            col += i - start;
            continue;
        }

        line_has_code = true;
        i += 1;
        col += 1;
    }

    out
}

fn summarize_snippet(raw: &str) -> String {
    let first_line = raw.lines().next().unwrap_or("").trim();
    let max_chars = 80usize;
    let count = first_line.chars().count();
    if count <= max_chars {
        first_line.to_string()
    } else {
        let truncated: String = first_line.chars().take(max_chars).collect();
        format!("{truncated}...")
    }
}

pub fn scan_content(rel_path: &str, content: &str) -> Vec<Violation> {
    let tokens = scan_comments(content);
    let mut violations = Vec::new();
    let mut safety_ctx: Option<(usize, String)> = None;

    for tok in tokens {
        match tok.kind {
            CommentKind::Block => {
                safety_ctx = None;
                violations.push(Violation {
                    file: rel_path.to_string(),
                    line: tok.line,
                    col: tok.col,
                    snippet: summarize_snippet(&tok.text),
                });
            }
            CommentKind::Line => {
                let trimmed = tok.text.trim_start();
                if trimmed.starts_with("///") || trimmed.starts_with("//!") {
                    safety_ctx = None;
                    violations.push(Violation {
                        file: rel_path.to_string(),
                        line: tok.line,
                        col: tok.col,
                        snippet: summarize_snippet(&tok.text),
                    });
                    continue;
                }
                if trimmed.starts_with(SAFETY_PREFIX) {
                    if tok.whole_line {
                        safety_ctx = Some((tok.line, tok.indent));
                    } else {
                        safety_ctx = None;
                    }
                    continue;
                }
                if ALLOWED_PREFIXES
                    .iter()
                    .any(|prefix| trimmed.starts_with(prefix))
                {
                    safety_ctx = None;
                    continue;
                }
                if tok.whole_line
                    && matches!(
                        &safety_ctx,
                        Some((prev_line, prev_indent))
                            if tok.line == prev_line + 1 && tok.indent == *prev_indent
                    )
                {
                    safety_ctx = Some((tok.line, tok.indent));
                    continue;
                }
                safety_ctx = None;
                violations.push(Violation {
                    file: rel_path.to_string(),
                    line: tok.line,
                    col: tok.col,
                    snippet: summarize_snippet(&tok.text),
                });
            }
        }
    }

    violations
}

fn is_allowed_file(rel_path: &str, allow_files: &[String]) -> bool {
    let norm = rel_path.replace('\\', "/");
    allow_files.iter().any(|entry| {
        let needle = entry.trim().replace('\\', "/");
        if needle.is_empty() {
            return false;
        }
        norm.starts_with(&needle) || norm.contains(&needle)
    })
}

fn collect_rust_files(dir: &Path, out: &mut Vec<PathBuf>) -> Result<(), String> {
    if !dir.is_dir() {
        return Ok(());
    }
    let entries =
        std::fs::read_dir(dir).map_err(|err| format!("failed to read {}: {err}", dir.display()))?;
    for entry in entries {
        let entry =
            entry.map_err(|err| format!("failed to read entry in {}: {err}", dir.display()))?;
        let path = entry.path();
        let file_type = entry
            .file_type()
            .map_err(|err| format!("failed to inspect {}: {err}", path.display()))?;
        if file_type.is_dir() {
            let name = entry.file_name();
            if name
                .to_str()
                .is_some_and(|segment| SKIP_DIRS.contains(&segment))
            {
                continue;
            }
            collect_rust_files(&path, out)?;
        } else if file_type.is_file() && path.extension().and_then(|ext| ext.to_str()) == Some("rs")
        {
            out.push(path);
        }
    }
    Ok(())
}

pub fn find_violations(repo_root: &Path, config: &Config) -> Result<Vec<Violation>, String> {
    if config.is_disabled("comment-guard") {
        return Ok(Vec::new());
    }
    let allow_files = config.list("comment.allow_files").unwrap_or(&[]);
    let mut files = Vec::new();
    collect_rust_files(repo_root, &mut files)?;
    files.sort();

    let mut violations = Vec::new();
    for abs_path in files {
        let rel_path = abs_path
            .strip_prefix(repo_root)
            .unwrap_or(&abs_path)
            .to_string_lossy()
            .replace('\\', "/");
        if is_allowed_file(&rel_path, allow_files) {
            continue;
        }
        let content = std::fs::read_to_string(&abs_path)
            .map_err(|err| format!("failed to read {}: {err}", abs_path.display()))?;
        violations.extend(scan_content(&rel_path, &content));
    }

    violations.sort_by(|a, b| {
        a.file
            .cmp(&b.file)
            .then_with(|| a.line.cmp(&b.line))
            .then_with(|| a.col.cmp(&b.col))
    });
    Ok(violations)
}

pub fn check(repo_root: &Path, config: &Config) -> Result<u8, String> {
    if config.is_disabled("comment-guard") {
        return Ok(0);
    }
    let violations = find_violations(repo_root, config)?;
    if violations.is_empty() {
        return Ok(0);
    }

    eprintln!("[gate] forbidden code comment(s) detected:");
    for v in &violations {
        eprintln!("  - {}:{}:{} {}", v.file, v.line, v.col, v.snippet);
    }
    eprintln!(
        "[gate] {} forbidden comment(s) found; remove explanatory/doc comments and rely on clear naming/types.",
        violations.len()
    );
    eprintln!(
        "[gate] allowed whitelist prefixes: {}",
        ALLOWED_PREFIXES.join(", ")
    );
    eprintln!(
        "[gate] to exempt generated/fixture files, configure `comment.allow_files` or `[project] disabled = [\"comment-guard\"]` in `.pengj-templates/gate.toml`."
    );
    Ok(1)
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::config::parse;

    fn temp_repo(tag: &str) -> PathBuf {
        let dir = std::env::temp_dir().join(format!(
            "pengj-gate-comment-guard-{tag}-{}-{}",
            std::process::id(),
            std::time::SystemTime::now()
                .duration_since(std::time::UNIX_EPOCH)
                .map(|d| d.as_nanos())
                .unwrap_or(0)
        ));
        let _ = std::fs::remove_dir_all(&dir);
        std::fs::create_dir_all(&dir).expect("create temp repo dir");
        dir
    }

    #[test]
    fn ignores_strings_bytes_cstrings_raw_strings_chars_lifetimes_and_raw_idents() {
        let src = r###"
fn demo<'a, 'static_like>(x: &'a str) -> (&'a str, char, u8) {
    let normal = "http://example.com // not a comment /* also not */";
    let escaped = "quote \" // still string \\\" /* nope */";
    let byte_str = b"b://not // comment /* nope */";
    let c_str = c"c://not // comment /* nope */";
    let raw0 = r"raw // not comment /* nope */";
    let raw1 = r#"raw1 "//" /* nope */"#;
    let raw2 = r##"raw2 "# // not comment /* nope */"##;
    let braw = br##"braw "# // not comment"##;
    let craw = cr#"craw // not comment"#;
    let c_backslash = '\\';
    let c_quote = '\'';
    let c_dquote = '"';
    let b_backslash = b'\\';
    let c_hex = '\x7f';
    let c_unicode = '\u{1F600}';
    let r#type = "// inside string after raw ident";
    let r#match = r#"/* inside raw string after raw ident */"#;
    let _ = (
        normal, escaped, byte_str, c_str, raw0, raw1, raw2, braw, craw,
        c_backslash, c_quote, c_dquote, b_backslash, c_hex, c_unicode,
        r#type, r#match,
    );
    (x, c_dquote, b_backslash)
}
"###;
        let hits = scan_content("src/lib.rs", src);
        assert!(hits.is_empty(), "expected no violations, got: {hits:?}");
    }

    #[test]
    fn detects_nested_block_comments_and_doc_comments() {
        let src = "\
/* outer /* inner */ still comment */
/// outer doc
//! inner doc
/** block doc */
/*! inner block doc */
fn f() {}
";
        let hits = scan_content("src/lib.rs", src);
        assert_eq!(hits.len(), 5, "got: {hits:?}");
        assert_eq!((hits[0].line, hits[0].col), (1, 1));
        assert_eq!((hits[1].line, hits[1].col), (2, 1));
        assert_eq!((hits[2].line, hits[2].col), (3, 1));
        assert_eq!((hits[3].line, hits[3].col), (4, 1));
        assert_eq!((hits[4].line, hits[4].col), (5, 1));
    }

    #[test]
    fn allows_safety_same_indent_continuation_and_breaks_on_indent_blank_code_or_doc() {
        let src = "\
fn f(ptr: *const u8) -> u8 {
    // SAFETY: ptr is non-null
    // and aligned for reads
    //
    // across multiple lines.
    unsafe { *ptr }
}
fn g() {
    // SAFETY: ok
  // different indent breaks continuation
    let x = 1;
    // SAFETY: ok

    // blank line breaks continuation
    // SAFETY: ok
    /// doc comment breaks continuation
    let _ = x;
}
";
        let hits = scan_content("src/lib.rs", src);
        assert_eq!(hits.len(), 3, "got: {hits:?}");
        assert_eq!((hits[0].line, hits[0].col), (10, 3));
        assert_eq!((hits[1].line, hits[1].col), (14, 5));
        assert_eq!((hits[2].line, hits[2].col), (16, 5));
    }

    #[test]
    fn allows_all_whitelisted_markers_whole_line_and_trailing_but_rejects_others() {
        let src = "\
// SPDX-License-Identifier: MIT
// PENGJ_TEMPLATE_START
// PENGJ_TEMPLATE_END
// ui-copy-ok: whole-line exemption
// lang-allow: fixture
fn demo() {
    let a = \"ok\"; // lang-ok: token
    let b = \"ok\"; // ui-copy-ok: dba dialog
    let c = 1; // SAFETY: invariant
    let d = 2; // SPDX-License-Identifier: MIT
    let e = 3; // PENGJ_TEMPLATE_START
    let f = 4; // PENGJ_TEMPLATE_END
    let g = 5; // forbidden trailing comment
    let _ = (a, b, c, d, e, f, g);
}
/// SAFETY: doc comments are never allowed
//! ui-copy-ok: inner doc comments are never allowed
/* SAFETY: block comments are never allowed */
";
        let hits = scan_content("src/lib.rs", src);
        assert_eq!(hits.len(), 6, "got: {hits:?}");
        assert_eq!(hits[0].line, 5);
        assert_eq!(hits[1].line, 7);
        assert_eq!(hits[2].line, 13);
        assert_eq!(hits[3].line, 16);
        assert_eq!(hits[4].line, 17);
        assert_eq!(hits[5].line, 18);
    }

    #[test]
    fn rejects_retired_lang_ok_and_lang_allow_markers() {
        let src = "\
// lang-allow: legacy file exemption
// lang-ok: legacy whole-line exemption
fn f() {
    let x = \"hi\"; // lang-ok: legacy trailing exemption
    let y = \"hi\"; // lang-allow: legacy trailing file marker
    let _ = (x, y);
}
";
        let hits = scan_content("src/lib.rs", src);
        assert_eq!(hits.len(), 4, "got: {hits:?}");
        assert_eq!(hits[0].line, 1);
        assert_eq!(hits[1].line, 2);
        assert_eq!(hits[2].line, 4);
        assert_eq!(hits[3].line, 5);
    }

    #[test]
    fn respects_disabled_allow_files_and_skips_submodules() {
        let root = temp_repo("config");
        std::fs::create_dir_all(root.join("src")).unwrap();
        std::fs::create_dir_all(root.join("generated")).unwrap();
        std::fs::create_dir_all(root.join("submodules/ext/src")).unwrap();
        std::fs::create_dir_all(root.join("target/debug")).unwrap();

        std::fs::write(root.join("src/lib.rs"), "// forbidden\nfn a() {}\n").unwrap();
        std::fs::write(root.join("generated/gen.rs"), "// generated\nfn b() {}\n").unwrap();
        std::fs::write(
            root.join("submodules/ext/src/lib.rs"),
            "// submodule comment\nfn c() {}\n",
        )
        .unwrap();
        std::fs::write(
            root.join("target/debug/build.rs"),
            "// target comment\nfn d() {}\n",
        )
        .unwrap();

        let default_cfg = parse("repo_lang = \"zh\"\n").unwrap();
        let found = find_violations(&root, &default_cfg).unwrap();
        assert_eq!(found.len(), 2, "got: {found:?}");
        assert_eq!(found[0].file, "generated/gen.rs");
        assert_eq!(found[1].file, "src/lib.rs");
        assert_eq!(check(&root, &default_cfg).unwrap(), 1);

        let allow_cfg = parse("[comment]\nallow_files = [\"generated/\"]\n").unwrap();
        let found_allow = find_violations(&root, &allow_cfg).unwrap();
        assert_eq!(found_allow.len(), 1, "got: {found_allow:?}");
        assert_eq!(found_allow[0].file, "src/lib.rs");

        let disabled_cfg = parse("[project]\ndisabled = [\"comment-guard\"]\n").unwrap();
        assert!(find_violations(&root, &disabled_cfg).unwrap().is_empty());
        assert_eq!(check(&root, &disabled_cfg).unwrap(), 0);

        let _ = std::fs::remove_dir_all(&root);
    }
}
