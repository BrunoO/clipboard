use eframe::egui;

/// Supported programming and data languages for detection and syntax highlighting.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub(crate) enum CodeLanguage {
    Rust,
    Cpp,
    Python,
    JavaScript,
    TypeScript,
    Json,
    Html,
    Sql,
    Dax,
    PowerQuery,
    Shell,
    Toml,
    Yaml,
}

impl CodeLanguage {
    pub(crate) const fn name(self) -> &'static str {
        match self {
            Self::Rust => "Rust",
            Self::Cpp => "C++",
            Self::Python => "Python",
            Self::JavaScript => "JavaScript",
            Self::TypeScript => "TypeScript",
            Self::Json => "JSON",
            Self::Html => "HTML",
            Self::Sql => "SQL",
            Self::Dax => "DAX",
            Self::PowerQuery => "Power Query",
            Self::Shell => "Shell",
            Self::Toml => "TOML",
            Self::Yaml => "YAML",
        }
    }

    pub(crate) const fn icon(self) -> &'static str {
        match self {
            Self::Rust
            | Self::Cpp
            | Self::Python
            | Self::JavaScript
            | Self::TypeScript
            | Self::Html => crate::icons::CODE,
            Self::Json => crate::icons::BRACKETS_CURLY,
            Self::Sql | Self::Dax | Self::PowerQuery => crate::icons::DATABASE,
            Self::Shell => crate::icons::TERMINAL,
            Self::Toml | Self::Yaml => crate::icons::FILE_TEXT,
        }
    }

    /// Preferred file extension (without leading dot) when exporting or dragging a snippet.
    #[must_use]
    pub(crate) const fn file_extension(self) -> &'static str {
        match self {
            Self::Rust => "rs",
            Self::Cpp => "cpp",
            Self::Python => "py",
            Self::JavaScript => "js",
            Self::TypeScript => "ts",
            Self::Json => "json",
            Self::Html => "html",
            Self::Sql => "sql",
            Self::Dax => "dax",
            Self::PowerQuery => "pq",
            Self::Shell => "sh",
            Self::Toml => "toml",
            Self::Yaml => "yaml",
        }
    }

    const fn syntect_name(self) -> &'static str {
        match self {
            Self::Rust => "rs",
            Self::Cpp => "cpp",
            Self::Python => "py",
            Self::JavaScript | Self::PowerQuery => "js",
            Self::TypeScript => "ts",
            Self::Json => "json",
            Self::Html => "html",
            Self::Sql | Self::Dax => "sql",
            Self::Shell => "sh",
            Self::Toml => "toml",
            Self::Yaml => "yaml",
        }
    }

    #[must_use]
    pub(crate) const fn markdown_fence_tag(self) -> &'static str {
        match self {
            Self::Rust => "rust",
            Self::Cpp => "cpp",
            Self::Python => "python",
            Self::JavaScript => "javascript",
            Self::TypeScript => "typescript",
            Self::Json => "json",
            Self::Html => "html",
            Self::Sql => "sql",
            Self::Dax => "dax",
            Self::PowerQuery => "powerquery",
            Self::Shell => "bash",
            Self::Toml => "toml",
            Self::Yaml => "yaml",
        }
    }
}

/// Detects if the given text represents a recognized code snippet or structured data format.
pub(crate) fn detect_code_language(text: &str) -> Option<CodeLanguage> {
    let trimmed = text.trim();
    if trimmed.len() < 4 {
        return None;
    }

    if is_json_snippet(trimmed) {
        return Some(CodeLanguage::Json);
    }
    if is_html_snippet(trimmed) {
        return Some(CodeLanguage::Html);
    }
    if is_explicit_shell_command(trimmed) {
        return Some(CodeLanguage::Shell);
    }
    if is_sql_snippet(trimmed) {
        return Some(CodeLanguage::Sql);
    }
    if is_toml_snippet(trimmed) {
        return Some(CodeLanguage::Toml);
    }
    if is_power_query_snippet(trimmed) {
        return Some(CodeLanguage::PowerQuery);
    }
    if is_dax_snippet(trimmed) {
        return Some(CodeLanguage::Dax);
    }
    if is_python_snippet(trimmed) {
        return Some(CodeLanguage::Python);
    }
    if is_rust_snippet(trimmed) {
        return Some(CodeLanguage::Rust);
    }
    if is_cpp_or_objc_snippet(trimmed) {
        return Some(CodeLanguage::Cpp);
    }
    if let Some(lang) = detect_js_or_ts(trimmed) {
        return Some(lang);
    }
    if is_yaml_snippet(trimmed) {
        return Some(CodeLanguage::Yaml);
    }
    if is_shell_operator_snippet(trimmed) {
        return Some(CodeLanguage::Shell);
    }

    None
}

fn is_json_snippet(trimmed: &str) -> bool {
    let is_bracketed = (trimmed.starts_with('{') && trimmed.ends_with('}'))
        || (trimmed.starts_with('[') && trimmed.ends_with(']'));
    is_bracketed && serde_json::from_str::<serde_json::Value>(trimmed).is_ok()
}

fn is_html_snippet(trimmed: &str) -> bool {
    trimmed.starts_with('<')
        && (trimmed.contains("</") || trimmed.ends_with("/>") || trimmed.contains("<!DOCTYPE"))
}

fn is_sql_snippet(trimmed: &str) -> bool {
    const UNAMBIGUOUS_SQL_PREFIXES: &[&str] = &[
        "INSERT INTO ",
        "DELETE FROM ",
        "CREATE TABLE ",
        "ALTER TABLE ",
        "DROP TABLE ",
    ];
    if UNAMBIGUOUS_SQL_PREFIXES.iter().any(|p| {
        trimmed
            .get(..p.len())
            .is_some_and(|head| head.eq_ignore_ascii_case(p))
    }) {
        return true;
    }
    if trimmed
        .get(..7)
        .is_some_and(|head| head.eq_ignore_ascii_case("SELECT "))
    {
        let rest = trimmed[7..].trim_start();
        return contains_word_ci(rest, "FROM")
            || rest.starts_with('*')
            || rest.as_bytes().first().is_some_and(u8::is_ascii_digit)
            || rest
                .get(..9)
                .is_some_and(|h| h.eq_ignore_ascii_case("DISTINCT "))
            || is_sql_select_expr_call(rest);
    }
    trimmed
        .get(..7)
        .is_some_and(|head| head.eq_ignore_ascii_case("UPDATE "))
        && contains_word_ci(&trimmed[7..], "SET")
}

fn is_sql_select_expr_call(rest: &str) -> bool {
    let bytes = rest.as_bytes();
    let mut i = 0;
    while i < bytes.len() && is_ascii_ident_byte(bytes[i]) {
        i += 1;
    }
    i > 0 && bytes.get(i) == Some(&b'(')
}

fn is_toml_snippet(trimmed: &str) -> bool {
    trimmed.starts_with('[')
        && trimmed.contains(']')
        && trimmed.contains('=')
        && (trimmed.contains("[package]")
            || trimmed.contains("[dependencies]")
            || trimmed.contains("[lints"))
}

fn is_python_module_token(tok: &str) -> bool {
    let bytes = tok.as_bytes();
    !bytes.is_empty()
        && (bytes[0].is_ascii_alphabetic() || bytes[0] == b'_' || bytes[0] == b'.')
        && bytes.iter().all(|&b| is_ascii_ident_byte(b) || b == b'.')
}

fn is_python_line(raw_line: &str) -> bool {
    let line = raw_line.trim_start();
    let after_async = line.strip_prefix("async ").map_or(line, str::trim_start);
    if let Some(rest) = after_async.strip_prefix("def ") {
        return starts_with_ident_then(rest.trim_start(), |a| a.starts_with('('));
    }
    if let Some(rest) = line.strip_prefix("class ") {
        return starts_with_ident_then(rest.trim_start(), |a| {
            a.starts_with(':') || a.starts_with('(')
        });
    }
    if let Some(rest) = line.strip_prefix("elif ") {
        return rest.contains(':');
    }
    if line.starts_with("if __name__ == '__main__':")
        || line.starts_with("if __name__ == \"__main__\":")
    {
        return true;
    }
    if let Some(rest) = line.strip_prefix("from ") {
        let mut parts = rest.split_whitespace();
        let module = parts.next().unwrap_or("");
        let kw = parts.next().unwrap_or("");
        return is_python_module_token(module) && kw == "import";
    }
    if let Some(rest) = line.strip_prefix("import ") {
        let code = rest.split('#').next().unwrap_or("").trim();
        return !code.is_empty()
            && code.split(',').all(|part| {
                let mut words = part.split_whitespace();
                let mod_name = words.next().unwrap_or("");
                if !is_python_module_token(mod_name) {
                    return false;
                }
                match (words.next(), words.next(), words.next()) {
                    (None, _, _) => true,
                    (Some("as"), Some(alias), None) => is_python_module_token(alias),
                    _ => false,
                }
            });
    }
    false
}

fn is_python_snippet(trimmed: &str) -> bool {
    !trimmed.contains("fn ") && !trimmed.contains("pub ") && trimmed.lines().any(is_python_line)
}

/// Checks if `s` starts with an ASCII identifier (`[A-Za-z_][A-Za-z0-9_]*`) and `pred` holds
/// on the trimmed remainder after the identifier.
fn starts_with_ident_then<F>(s: &str, pred: F) -> bool
where
    F: FnOnce(&str) -> bool,
{
    let bytes = s.as_bytes();
    if !bytes
        .first()
        .is_some_and(|b| b.is_ascii_alphabetic() || *b == b'_')
    {
        return false;
    }
    let mut i = 1;
    while i < bytes.len() && is_ascii_ident_byte(bytes[i]) {
        i += 1;
    }
    pred(s[i..].trim_start())
}

/// Matches C/C++ member-pointer dereference `ident->ident` without spaces around `->`,
/// avoiding prose arrows (`Settings -> General`) and Rust return types (`fn foo() -> Bar`).
fn has_cpp_member_arrow(s: &str) -> bool {
    let bytes = s.as_bytes();
    bytes.len() >= 4
        && (1..bytes.len() - 2).any(|i| {
            bytes[i] == b'-'
                && bytes[i + 1] == b'>'
                && is_ascii_ident_byte(bytes[i - 1])
                && (bytes[i + 2].is_ascii_alphabetic() || bytes[i + 2] == b'_')
        })
}

fn is_cpp_or_objc_snippet(trimmed: &str) -> bool {
    const CPP_TOKENS: &[&str] = &[
        "#include <",
        "#include \"",
        "std::",
        "using namespace ",
        "cout <<",
        "cin >>",
        "nullptr",
        "constexpr ",
        "template<",
        "template <",
        "NSString",
        "NSData",
        "NSDictionary",
        "NSArray",
        "NSError",
        "NSObject",
        "alloc]",
        "initWith",
        "UTF8String",
        "@interface",
        "@implementation",
        "@autoreleasepool",
        "static_cast<",
        "dynamic_cast<",
        "reinterpret_cast<",
        "const char*",
        "for (int ",
        "for (auto ",
        "printf(",
    ];

    let has_cpp_token = CPP_TOKENS.iter().any(|t| trimmed.contains(t))
        || has_cpp_member_arrow(trimmed)
        || ((trimmed.contains("public:") || trimmed.contains("private:"))
            && trimmed.contains("class "))
        || (trimmed.contains("void ") && trimmed.contains('(') && trimmed.contains(')'));

    has_cpp_token
        && !trimmed.contains("fn ")
        && !trimmed.contains("pub fn ")
        && !trimmed.contains("let mut ")
}

fn is_rust_declaration_line(raw_line: &str) -> bool {
    let mut line = raw_line.trim_start();
    if let Some(after_pub) = line.strip_prefix("pub") {
        if let Some(rest) = after_pub.strip_prefix(' ') {
            line = rest.trim_start();
        } else if let Some(close) = after_pub
            .strip_prefix('(')
            .and_then(|s| s.find(')').map(|idx| &s[idx + 1..]))
        {
            line = close.trim_start();
        }
    }
    for prefix in ["async ", "const ", "unsafe "] {
        if let Some(stripped) = line.strip_prefix(prefix) {
            line = stripped.trim_start();
        }
    }
    if let Some(rest) = line.strip_prefix("fn ") {
        return starts_with_ident_then(rest.trim_start(), |a| {
            a.starts_with('(') || a.starts_with('<')
        });
    }
    if line.starts_with("impl ") || line.starts_with("impl<") {
        return true;
    }
    if let Some(rest) = line
        .strip_prefix("struct ")
        .or_else(|| line.strip_prefix("enum "))
    {
        return starts_with_ident_then(rest.trim_start(), |a| {
            a.starts_with('{') || a.starts_with('(') || a.starts_with('<') || a.starts_with(';')
        });
    }
    false
}

fn is_rust_snippet(trimmed: &str) -> bool {
    const RUST_TOKENS: &[&str] = &[
        "pub fn ",
        "let mut ",
        "-> Result<",
        "println!(",
        "#[derive(",
        "pub struct ",
        "pub enum ",
        "pub trait ",
    ];
    if trimmed.contains("#include") || trimmed.contains("std::") || trimmed.contains("typedef ") {
        return false;
    }
    if RUST_TOKENS.iter().any(|t| trimmed.contains(t)) {
        return true;
    }
    trimmed.lines().any(is_rust_declaration_line) && trimmed.contains('{')
}

const fn is_js_ident_start(b: u8) -> bool {
    b.is_ascii_alphabetic() || b == b'_' || b == b'$'
}

const fn is_js_ident_continue(b: u8) -> bool {
    b.is_ascii_alphanumeric() || b == b'_' || b == b'$'
}

fn is_js_var_decl(rest: &str) -> bool {
    let rest = rest.trim_start();
    if rest.starts_with('{') || rest.starts_with('[') {
        return rest.contains('=');
    }
    let bytes = rest.as_bytes();
    if !bytes.first().copied().is_some_and(is_js_ident_start) {
        return false;
    }
    let mut i = 1;
    while i < bytes.len() && is_js_ident_continue(bytes[i]) {
        i += 1;
    }
    let after = rest[i..].trim_start();
    after.starts_with('=')
        || after.starts_with(':')
        || after.starts_with(';')
        || after.starts_with("of ")
        || after.starts_with("in ")
}

fn is_js_function_decl(rest: &str) -> bool {
    let rest = rest.trim_start();
    let rest = rest.strip_prefix('*').map_or(rest, str::trim_start);
    if rest.starts_with('(') {
        return true;
    }
    let bytes = rest.as_bytes();
    if !bytes.first().copied().is_some_and(is_js_ident_start) {
        return false;
    }
    let mut i = 1;
    while i < bytes.len() && is_js_ident_continue(bytes[i]) {
        i += 1;
    }
    let after = rest[i..].trim_start();
    after.starts_with('(') || after.starts_with('<')
}

fn is_js_declaration_line(raw_line: &str) -> bool {
    let mut line = raw_line.trim_start();
    for prefix in ["export ", "default ", "async "] {
        if let Some(stripped) = line.strip_prefix(prefix) {
            line = stripped.trim_start();
        }
    }
    if let Some(rest) = line.strip_prefix("const ") {
        return is_js_var_decl(rest);
    }
    if let Some(rest) = line.strip_prefix("let ") {
        return is_js_var_decl(rest);
    }
    if let Some(rest) = line.strip_prefix("function") {
        let valid_sep =
            rest.starts_with('(') || rest.starts_with('*') || rest.starts_with(char::is_whitespace);
        return valid_sep && is_js_function_decl(rest);
    }
    if let Some(rest) = line.strip_prefix("for") {
        let after_for = rest.trim_start();
        if let Some(inner) = after_for.strip_prefix('(') {
            let inner = inner.trim_start();
            return inner.strip_prefix("const ").is_some_and(is_js_var_decl)
                || inner.strip_prefix("let ").is_some_and(is_js_var_decl);
        }
    }
    false
}

fn is_ts_declaration_line(raw_line: &str) -> bool {
    let mut line = raw_line.trim_start();
    for prefix in ["export ", "declare "] {
        if let Some(stripped) = line.strip_prefix(prefix) {
            line = stripped.trim_start();
        }
    }
    if let Some(rest) = line.strip_prefix("interface ") {
        return starts_with_ident_then(rest.trim_start(), |a| {
            a.starts_with('{') || a.starts_with('<') || a.starts_with("extends ")
        });
    }
    if let Some(rest) = line.strip_prefix("type ") {
        return starts_with_ident_then(rest.trim_start(), |a| {
            a.starts_with('=') || a.starts_with('<')
        });
    }
    false
}

fn detect_js_or_ts(trimmed: &str) -> Option<CodeLanguage> {
    const UNAMBIGUOUS_JS_TOKENS: &[&str] = &["console.log(", "export default ", "=> {"];
    const TS_TYPE_ANNOTATIONS: &[&str] = &[
        ": string",
        ": number",
        ": boolean",
        ": any",
        ": unknown",
        ": void",
        ": never",
    ];

    let has_ts_decl = trimmed.lines().any(is_ts_declaration_line);
    if has_ts_decl {
        return Some(CodeLanguage::TypeScript);
    }

    let is_js = UNAMBIGUOUS_JS_TOKENS.iter().any(|t| trimmed.contains(t))
        || trimmed.lines().any(is_js_declaration_line);
    if !is_js {
        return None;
    }
    if TS_TYPE_ANNOTATIONS.iter().any(|t| trimmed.contains(t)) {
        Some(CodeLanguage::TypeScript)
    } else {
        Some(CodeLanguage::JavaScript)
    }
}

fn is_yaml_kv_line(raw_line: &str) -> bool {
    let trimmed = raw_line.trim_start();
    if trimmed.is_empty() || trimmed.starts_with('#') {
        return false;
    }
    let body = trimmed.strip_prefix("- ").unwrap_or(trimmed);
    let Some((key, rest)) = body.split_once(':') else {
        return false;
    };
    if key.is_empty()
        || !key
            .as_bytes()
            .first()
            .is_some_and(|b| b.is_ascii_alphanumeric() || *b == b'_')
        || !key
            .bytes()
            .all(|b| b.is_ascii_alphanumeric() || matches!(b, b'_' | b'-' | b'.'))
    {
        return false;
    }
    rest.is_empty() || rest.starts_with(' ') || rest.starts_with('\t')
}

fn is_yaml_snippet(trimmed: &str) -> bool {
    let mut kv_count = 0_usize;
    let mut has_indented_kv = false;
    let mut has_list_item = false;
    let mut first_non_empty = "";

    for line in trimmed.lines() {
        let stripped = line.trim_start();
        if first_non_empty.is_empty() && !stripped.is_empty() {
            first_non_empty = stripped;
        }
        if stripped.starts_with("- ") {
            has_list_item = true;
        }
        if is_yaml_kv_line(line) {
            kv_count += 1;
            if line.len() > stripped.len() {
                has_indented_kv = true;
            }
        }
    }

    if first_non_empty == "---" && kv_count >= 1 {
        return true;
    }
    kv_count >= 2 && (has_list_item || has_indented_kv)
}

const UNAMBIGUOUS_SHELL_COMMANDS: &[&str] = &[
    // Version control & GitHub CLI
    "git",
    "gh",
    "glab",
    "svn",
    "hg",
    // Package managers & language toolchains
    "cargo",
    "rustc",
    "rustup",
    "npm",
    "npx",
    "yarn",
    "pnpm",
    "bun",
    "deno",
    "node",
    "pip",
    "pip3",
    "python",
    "python3",
    "ruby",
    "gem",
    "bundle",
    "composer",
    "php",
    "mvn",
    "gradle",
    // Containers, orchestration & cloud
    "docker",
    "docker-compose",
    "podman",
    "kubectl",
    "helm",
    "aws",
    "az",
    "gcloud",
    "terraform",
    // System & package management
    "sudo",
    "brew",
    "apt",
    "apt-get",
    "dnf",
    "yum",
    "pacman",
    "apk",
    "systemctl",
    "journalctl",
    // Network & transfer
    "curl",
    "wget",
    "ssh",
    "scp",
    "rsync",
    // Scripting & common utilities
    "chmod",
    "chown",
    "grep",
    "awk",
    "sed",
    "cmake",
    "pkill",
];

const AMBIGUOUS_SHELL_COMMANDS: &[&str] = &[
    "go", "http", "export", "source", "cat", "find", "make", "echo", "kill",
];

fn has_general_shell_arg_syntax(rest: &str) -> bool {
    rest.contains(" -")
        || rest.starts_with('-')
        || rest.contains('/')
        || rest.contains('~')
        || rest.contains('$')
        || rest.contains('=')
        || rest.contains('|')
        || rest.contains('>')
        || rest.contains("&&")
        || rest.contains("||")
        || rest.contains('"')
        || rest.contains('\'')
}

fn has_ambiguous_shell_syntax(cmd: &str, rest: &str) -> bool {
    let rest = rest.trim();
    if rest.is_empty() {
        return false;
    }
    let first_arg = rest.split_whitespace().next().unwrap_or("");
    match cmd {
        "export" => {
            !matches!(
                first_arg,
                "default"
                    | "async"
                    | "function"
                    | "const"
                    | "let"
                    | "var"
                    | "class"
                    | "interface"
                    | "type"
                    | "enum"
            ) && !first_arg.starts_with('{')
                && !first_arg.starts_with('*')
                && (rest.contains('=') || rest.starts_with('-'))
        }
        "go" => matches!(
            first_arg,
            "build"
                | "test"
                | "run"
                | "mod"
                | "get"
                | "fmt"
                | "vet"
                | "install"
                | "env"
                | "version"
                | "generate"
                | "work"
                | "doc"
                | "clean"
                | "list"
                | "tool"
        ),
        "kill" => first_arg.starts_with('-') || first_arg.bytes().all(|b| b.is_ascii_digit()),
        "make" => {
            has_general_shell_arg_syntax(rest)
                || (!rest.contains(' ')
                    && rest.bytes().all(|b| is_ascii_ident_byte(b) || b == b'-'))
        }
        "http" => has_general_shell_arg_syntax(rest) || rest.starts_with(':'),
        _ => has_general_shell_arg_syntax(rest),
    }
}

fn strip_shell_wrappers(text: &str) -> &str {
    let mut s = text.trim();

    // Strip terminal prompt prefixes: '$ ', '% ', '> '
    if let Some(stripped) = s
        .strip_prefix("$ ")
        .or_else(|| s.strip_prefix("% "))
        .or_else(|| s.strip_prefix("> "))
    {
        s = stripped.trim();
    }

    // Strip outer enclosing quotes or backticks (e.g. "cmd" or 'cmd' or `cmd`)
    if (s.starts_with('"') && s.ends_with('"') && s.len() >= 2)
        || (s.starts_with('\'') && s.ends_with('\'') && s.len() >= 2)
        || (s.starts_with('`') && s.ends_with('`') && s.len() >= 2)
    {
        s = s[1..s.len() - 1].trim();
    }

    s
}

/// Strips leading POSIX inline environment variable assignments (`NAME=value ...`)
/// so the actual command token can be evaluated.
fn strip_leading_env_assignments(mut s: &str) -> &str {
    loop {
        s = s.trim_start();
        let Some(token) = s.split_whitespace().next() else {
            return "";
        };
        let Some((name, _val)) = token.split_once('=') else {
            return s;
        };
        let valid_env_name = !name.is_empty()
            && name
                .as_bytes()
                .first()
                .is_some_and(|b| b.is_ascii_alphabetic() || *b == b'_')
            && name.bytes().all(is_ascii_ident_byte);
        if !valid_env_name {
            return s;
        }
        s = &s[token.len()..];
    }
}

/// High-confidence shell detection: shebangs and invocations starting with known CLI tools.
fn is_explicit_shell_command(text: &str) -> bool {
    let trimmed = text.trim();
    if trimmed.starts_with("#!/bin/") || trimmed.starts_with("#!/usr/bin/env") {
        return true;
    }

    let s = strip_shell_wrappers(trimmed);
    let after_env = strip_leading_env_assignments(s);
    let base_cmd =
        strip_leading_env_assignments(after_env.strip_prefix("sudo ").unwrap_or(after_env));
    let first_word = base_cmd.split_whitespace().next().unwrap_or("");
    let rest = &base_cmd[first_word.len()..];

    if UNAMBIGUOUS_SHELL_COMMANDS.contains(&first_word) {
        return base_cmd.contains(' ') || base_cmd.contains('-') || base_cmd.contains('/');
    }
    AMBIGUOUS_SHELL_COMMANDS.contains(&first_word) && has_ambiguous_shell_syntax(first_word, rest)
}

fn is_plausible_shell_command_token(word: &str) -> bool {
    let Some(first) = word.bytes().next() else {
        return false;
    };
    // Shell commands/paths start with lowercase ASCII or path/var sigils (not capitalized prose or dates like "07/09").
    let starts_ok = first.is_ascii_lowercase() || matches!(first, b'.' | b'/' | b'~' | b'$');
    starts_ok
        && word.bytes().all(|b| {
            b.is_ascii_lowercase()
                || b.is_ascii_digit()
                || matches!(b, b'_' | b'-' | b'.' | b'/' | b'~' | b'$' | b'=')
        })
}

/// Returns true if `line` contains a plausible shell output redirection (`cmd > file.txt`),
/// rejecting prose or UI menu paths like `Format > Mise en forme conditionnelle`.
fn has_valid_shell_redirect(line: &str) -> bool {
    let Some((_, rhs)) = line.split_once(" > ") else {
        return false;
    };
    let target = rhs.trim();
    if target.is_empty() {
        return false;
    }
    if target.starts_with('"') || target.starts_with('\'') {
        return true;
    }
    let mut parts = target.split_whitespace();
    let Some(first) = parts.next() else {
        return false;
    };
    let rest_ok = parts.all(|p| p == "&" || p.starts_with("2>") || p.starts_with('&'));
    rest_ok && !first.ends_with('.')
}

/// Lower-confidence shell fallback for pipelines, redirections, and `$VAR --flag` invocations.
/// Runs after programming language detectors so `&&`, `||`, and `>` in DAX/Power Query/etc. are not hijacked.
fn is_shell_operator_snippet(text: &str) -> bool {
    let s = strip_shell_wrappers(text);

    // Tab-separated tables (Excel / Google Sheets / SQL exports) are never shell one-liners.
    if s.contains('\t') || s.contains("class ") || s.contains("fn ") || s.contains(';') {
        return false;
    }

    for line in s.lines() {
        let trimmed = line.trim();
        if trimmed.is_empty() || trimmed.starts_with('#') {
            continue;
        }
        let after_env = strip_leading_env_assignments(trimmed);
        let cmd_line =
            strip_leading_env_assignments(after_env.strip_prefix("sudo ").unwrap_or(after_env));
        let first_word = cmd_line.split_whitespace().next().unwrap_or("");
        if !is_plausible_shell_command_token(first_word) {
            continue;
        }
        if trimmed.contains(" | ")
            || trimmed.contains(" && ")
            || trimmed.contains(" || ")
            || trimmed.contains(" 2>&1")
            || has_valid_shell_redirect(trimmed)
        {
            return true;
        }
    }

    if (s.contains('$') || s.contains("${"))
        && (s.contains(" --") || s.contains(" -") || s.contains('/'))
    {
        let word = strip_leading_env_assignments(s)
            .split_whitespace()
            .next()
            .unwrap_or("");
        if is_plausible_shell_command_token(word) {
            return true;
        }
    }

    false
}

const fn is_ascii_ident_byte(b: u8) -> bool {
    b.is_ascii_alphanumeric() || b == b'_'
}

/// Skips leading whitespace and `//`, `/* */`, and (optionally) `--` comments.
fn skip_leading_comments(mut s: &str, allow_dash_comment: bool) -> &str {
    loop {
        s = s.trim_start();
        if let Some(rest) = s.strip_prefix("//") {
            s = rest.find('\n').map_or("", |nl| &rest[nl + 1..]);
        } else if allow_dash_comment && s.starts_with("--") {
            let rest = &s[2..];
            s = rest.find('\n').map_or("", |nl| &rest[nl + 1..]);
        } else if let Some(rest) = s.strip_prefix("/*") {
            let Some(end) = rest.find("*/") else {
                break;
            };
            s = &rest[end + 2..];
        } else {
            break;
        }
    }
    s
}

fn starts_with_word_cs(s: &str, word: &str) -> bool {
    s.strip_prefix(word).is_some_and(|rest| {
        rest.as_bytes()
            .first()
            .is_none_or(|&b| !is_ascii_ident_byte(b))
    })
}

fn starts_with_word_ci(s: &str, word_upper: &str) -> bool {
    let bytes = s.as_bytes();
    let wlen = word_upper.len();
    bytes.len() >= wlen
        && bytes[..wlen].eq_ignore_ascii_case(word_upper.as_bytes())
        && bytes.get(wlen).is_none_or(|&b| !is_ascii_ident_byte(b))
}

fn contains_word_cs(haystack: &str, word: &str) -> bool {
    let hb = haystack.as_bytes();
    let wb = word.as_bytes();
    if wb.is_empty() || hb.len() < wb.len() {
        return false;
    }
    let mut i = 0;
    while i + wb.len() <= hb.len() {
        if &hb[i..i + wb.len()] == wb {
            let before_ok = i == 0 || !is_ascii_ident_byte(hb[i - 1]);
            let after_ok = i + wb.len() == hb.len() || !is_ascii_ident_byte(hb[i + wb.len()]);
            if before_ok && after_ok {
                return true;
            }
        }
        i += 1;
    }
    false
}

fn contains_word_ci(haystack: &str, word_upper: &str) -> bool {
    let hb = haystack.as_bytes();
    let wb = word_upper.as_bytes();
    if wb.is_empty() || hb.len() < wb.len() {
        return false;
    }
    let mut i = 0;
    while i + wb.len() <= hb.len() {
        if hb[i..i + wb.len()].eq_ignore_ascii_case(wb) {
            let before_ok = i == 0 || !is_ascii_ident_byte(hb[i - 1]);
            let after_ok = i + wb.len() == hb.len() || !is_ascii_ident_byte(hb[i + wb.len()]);
            if before_ok && after_ok {
                return true;
            }
        }
        i += 1;
    }
    false
}

/// Returns true if `func_upper` appears as a standalone call `FUNC(` (case-insensitive),
/// not preceded by `.` (to avoid method calls like `obj.calculate(`).
fn contains_func_call_ci(haystack: &str, func_upper: &str) -> bool {
    let hb = haystack.as_bytes();
    let fb = func_upper.as_bytes();
    if fb.is_empty() || hb.len() <= fb.len() {
        return false;
    }
    let mut i = 0;
    while i + fb.len() < hb.len() {
        if hb[i..i + fb.len()].eq_ignore_ascii_case(fb) {
            let before_ok = i == 0 || (!is_ascii_ident_byte(hb[i - 1]) && hb[i - 1] != b'.');
            if before_ok {
                let mut j = i + fb.len();
                while j < hb.len() && matches!(hb[j], b' ' | b'\t') {
                    j += 1;
                }
                if hb.get(j) == Some(&b'(') {
                    return true;
                }
            }
        }
        i += 1;
    }
    false
}

/// Returns true if `func_upper` appears as a non-all-lowercase call (e.g., `SUM(`, `Sum(`)
/// to avoid matching lowercase Python/JS builtins like `sum(`, `min(`, `max(`, `len(`.
fn contains_non_lowercase_func_call(haystack: &str, func_upper: &str) -> bool {
    let hb = haystack.as_bytes();
    let fb = func_upper.as_bytes();
    if fb.is_empty() || hb.len() <= fb.len() {
        return false;
    }
    let mut i = 0;
    while i + fb.len() < hb.len() {
        let slice = &hb[i..i + fb.len()];
        if slice.eq_ignore_ascii_case(fb) && slice.iter().any(u8::is_ascii_uppercase) {
            let before_ok = i == 0 || (!is_ascii_ident_byte(hb[i - 1]) && hb[i - 1] != b'.');
            if before_ok {
                let mut j = i + fb.len();
                while j < hb.len() && matches!(hb[j], b' ' | b'\t') {
                    j += 1;
                }
                if hb.get(j) == Some(&b'(') {
                    return true;
                }
            }
        }
        i += 1;
    }
    false
}

/// Known Power Query (M) standard-library namespaces.
const PQ_NAMESPACES: &[&str] = &[
    "Table.",
    "List.",
    "Record.",
    "Text.",
    "Date.",
    "DateTime.",
    "DateTimeZone.",
    "Duration.",
    "Time.",
    "Number.",
    "Binary.",
    "Splitter.",
    "Combiner.",
    "Replacer.",
    "Comparer.",
    "Value.",
    "Excel.",
    "Sql.",
    "Web.",
    "SharePoint.",
    "Csv.",
    "Json.",
    "Xml.",
    "Pdf.",
    "OData.",
    "Folder.",
    "File.",
    "PowerBI.",
    "AnalysisServices.",
    "Lakehouse.",
    "Snowflake.",
    "Databricks.",
    "GoogleBigQuery.",
    "AzureStorage.",
    "PostgreSQL.",
    "MySQL.",
    "Oracle.",
    "Expression.",
    "Type.",
    "Lines.",
    "Uri.",
    "Diagnostics.",
    "Error.",
    "Function.",
];

fn matches_pq_stdlib_call_at(bytes: &[u8], i: usize, nsb: &[u8]) -> bool {
    if &bytes[i..i + nsb.len()] != nsb {
        return false;
    }
    let before_ok = i == 0 || (!is_ascii_ident_byte(bytes[i - 1]) && bytes[i - 1] != b'.');
    let start = i + nsb.len();
    if !before_ok || !bytes.get(start).is_some_and(u8::is_ascii_uppercase) {
        return false;
    }
    let mut j = start + 1;
    while j < bytes.len() && is_ascii_ident_byte(bytes[j]) && j - start < 48 {
        j += 1;
    }
    bytes.get(j) == Some(&b'(')
}

/// Matches Power Query standard library calls like `Table.SelectRows(`, `Date.AddDays(`, etc.
/// Requiring an uppercase letter after `.` avoids JS calls like `Date.now(` or `Number.isNaN(`.
fn has_power_query_stdlib_call(s: &str) -> bool {
    let bytes = s.as_bytes();
    for ns in PQ_NAMESPACES {
        let nsb = ns.as_bytes();
        if bytes.len() <= nsb.len() + 1 {
            continue;
        }
        if (0..bytes.len() - nsb.len()).any(|i| matches_pq_stdlib_call_at(bytes, i, nsb)) {
            return true;
        }
    }
    false
}

/// Matches Power Query intrinsic literals such as `#date(`, `#duration(`, `#table(`, `#shared`.
fn has_power_query_intrinsic(s: &str) -> bool {
    const INTRINSICS: &[&str] = &[
        "#date(",
        "#datetime(",
        "#datetimezone(",
        "#time(",
        "#duration(",
        "#table(",
        "#binary(",
        "#shared",
        "#sections",
    ];
    let bytes = s.as_bytes();
    for tok in INTRINSICS {
        let tb = tok.as_bytes();
        let mut i = 0;
        while i + tb.len() <= bytes.len() {
            if &bytes[i..i + tb.len()] == tb {
                let before_ok = i == 0 || !is_ascii_ident_byte(bytes[i - 1]);
                let after_ok = tb.ends_with(b"(")
                    || i + tb.len() == bytes.len()
                    || !is_ascii_ident_byte(bytes[i + tb.len()]);
                if before_ok && after_ok {
                    return true;
                }
            }
            i += 1;
        }
    }
    false
}

fn is_pq_quoted_ident_at(bytes: &[u8], i: usize) -> bool {
    if bytes[i] != b'#' || bytes[i + 1] != b'"' {
        return false;
    }
    if i > 0 && matches!(bytes[i - 1], b'r' | b'b' | b'c') {
        return false;
    }
    let mut j = i + 2;
    while j < bytes.len() && bytes[j] != b'\n' {
        if bytes[j] == b'"' {
            if bytes.get(j + 1) == Some(&b'"') {
                j += 2;
                continue;
            }
            // Ensure there is at least one char inside and not Rust raw string terminator `"#`
            return j > i + 2 && bytes.get(j + 1) != Some(&b'#');
        }
        j += 1;
    }
    false
}

/// Matches Power Query quoted step identifiers like `#"Changed Type"` while excluding Rust `r#"..."#`.
fn has_power_query_quoted_ident(s: &str) -> bool {
    let bytes = s.as_bytes();
    bytes.len() > 2 && (0..bytes.len() - 2).any(|i| is_pq_quoted_ident_at(bytes, i))
}

fn has_power_query_let_in(expr: &str) -> bool {
    let starts_with_let = starts_with_word_cs(expr, "let")
        || (expr.starts_with('(')
            && expr.find("=>").is_some_and(|arrow| {
                let after = skip_leading_comments(&expr[arrow + 2..], false);
                starts_with_word_cs(after, "let")
            }));

    if !starts_with_let || !expr.contains('=') || expr.contains("let mut ") {
        return false;
    }

    // Power Query `let ... in ...` blocks separate bindings with commas, not statement-ending semicolons.
    let has_stmt_semicolon = expr.lines().any(|l| {
        let t = l.trim_end();
        t.ends_with(';')
    });
    if has_stmt_semicolon {
        return false;
    }

    // Multi-line: a non-comment line starting with standalone `in`.
    let has_in_line = expr.lines().any(|line| {
        let t = line.trim_start();
        !t.starts_with("//") && starts_with_word_cs(t, "in")
    });
    if has_in_line {
        return true;
    }

    // Single-line: `let x = 1 in x + 1` (no braces or line comments before `in`).
    let code_only = expr.split("//").next().unwrap_or(expr);
    !code_only.contains('{') && contains_word_cs(code_only, "in")
}

fn is_power_query_snippet(trimmed: &str) -> bool {
    const PQ_TYPE_TOKENS: &[&str] = &[
        "type text",
        "type number",
        "type date",
        "type datetime",
        "type logical",
        "type table",
        "type record",
        "type list",
        "type any",
        "Int64.Type",
        "Currency.Type",
        "Percentage.Type",
        " as table",
        " as list",
        " as record",
        " as date",
        " as number",
        " as text",
        " as nullable ",
    ];

    let body = skip_leading_comments(trimmed, false);
    if body.is_empty() {
        return false;
    }
    let expr = body.strip_prefix('=').map_or(body, str::trim_start);

    // Tier 1: unambiguous Power Query (M) signatures
    if has_power_query_stdlib_call(trimmed)
        || has_power_query_intrinsic(trimmed)
        || has_power_query_quoted_ident(trimmed)
        || (starts_with_word_cs(body, "section") && contains_word_cs(body, "shared"))
        || has_power_query_let_in(expr)
    {
        return true;
    }

    // Tier 2: short formula-bar / custom-column snippets
    if trimmed.contains("fn ")
        || trimmed.contains("def ")
        || trimmed.contains("function ")
        || trimmed.contains("const ")
        || trimmed.contains("#include")
    {
        return false;
    }

    let has_bracket_ref = has_bracketed_field(expr);
    if contains_word_cs(expr, "each") && (has_bracket_ref || contains_word_cs(expr, "_")) {
        return true;
    }
    if contains_word_cs(expr, "try") && contains_word_cs(expr, "otherwise") {
        return true;
    }

    let mut score = 0_u8;
    if contains_word_cs(expr, "if")
        && contains_word_cs(expr, "then")
        && contains_word_cs(expr, "else")
    {
        score += 1;
    }
    if has_bracket_ref {
        score += 1;
    }
    if PQ_TYPE_TOKENS.iter().any(|t| expr.contains(t)) {
        score += 1;
    }
    score >= 2
}

/// Returns true if `s` has a single-line `[...]` group starting at `open_idx`
/// whose inner text contains at least one alphabetic character and no `;`.
fn is_alpha_bracket_group_at(s: &str, open_idx: usize) -> bool {
    let bytes = s.as_bytes();
    if bytes.get(open_idx) != Some(&b'[') {
        return false;
    }
    let mut j = open_idx + 1;
    while j < bytes.len() && !matches!(bytes[j], b']' | b'\n' | b'[') {
        j += 1;
    }
    if j <= open_idx + 1 || bytes.get(j) != Some(&b']') {
        return false;
    }
    let inner = &s[open_idx + 1..j];
    inner.chars().any(char::is_alphabetic) && !inner.contains(';')
}

fn has_bracketed_field(s: &str) -> bool {
    let bytes = s.as_bytes();
    bytes.len() > 2 && (0..bytes.len() - 2).any(|i| is_alpha_bracket_group_at(s, i))
}

/// DAX-exclusive functions (virtually never appear as standalone calls in other languages).
const DAX_EXCLUSIVE_FUNCTIONS: &[&str] = &[
    // Filter & evaluation context
    "CALCULATE",
    "CALCULATETABLE",
    "KEEPFILTERS",
    "REMOVEFILTERS",
    "ALLEXCEPT",
    "ALLSELECTED",
    "ALLNOBLANKROW",
    "USERELATIONSHIP",
    "CROSSFILTER",
    "TREATAS",
    "SELECTEDVALUE",
    "SELECTEDMEASURE",
    "SELECTEDMEASUREFORMATSTRING",
    "ISSELECTEDMEASURE",
    "HASONEVALUE",
    "HASONEFILTER",
    "ISFILTERED",
    "ISCROSSFILTERED",
    // Iterators
    "SUMX",
    "AVERAGEX",
    "COUNTX",
    "COUNTAX",
    "MINX",
    "MAXX",
    "RANKX",
    "PRODUCTX",
    "CONCATENATEX",
    "MEDIANX",
    "PERCENTILEX.INC",
    "PERCENTILEX.EXC",
    "STDEVX.P",
    "STDEVX.S",
    "VARX.P",
    "VARX.S",
    // Table, relationship & hierarchy
    "SUMMARIZECOLUMNS",
    "SUMMARIZE",
    "ADDCOLUMNS",
    "SELECTCOLUMNS",
    "CROSSJOIN",
    "GENERATESERIES",
    "GENERATEALL",
    "NATURALINNERJOIN",
    "NATURALLEFTOUTERJOIN",
    "DATATABLE",
    "RELATED",
    "RELATEDTABLE",
    "LOOKUPVALUE",
    "EARLIER",
    "EARLIEST",
    "NAMEOF",
    "PATHCONTAINS",
    "PATHITEM",
    "PATHLENGTH",
    // Time intelligence
    "SAMEPERIODLASTYEAR",
    "DATESYTD",
    "DATESQTD",
    "DATESMTD",
    "TOTALYTD",
    "TOTALQTD",
    "TOTALMTD",
    "DATESINPERIOD",
    "DATESBETWEEN",
    "PARALLELPERIOD",
    "PREVIOUSYEAR",
    "PREVIOUSQUARTER",
    "PREVIOUSMONTH",
    "PREVIOUSDAY",
    "NEXTYEAR",
    "NEXTQUARTER",
    "NEXTMONTH",
    "ENDOFMONTH",
    "STARTOFMONTH",
    "CALENDARAUTO",
];

/// High-signal DAX functions that are shared with Excel/SQL so they require a bracket/column ref or VAR/RETURN.
const DAX_STRONG_SHARED_FUNCTIONS: &[&str] = &[
    "DIVIDE",
    "COUNTROWS",
    "DISTINCTCOUNT",
    "DISTINCTCOUNTNOBLANK",
    "ISBLANK",
    "BLANK",
    "SWITCH",
    "COALESCE",
    "IFERROR",
    "CONTAINSSTRING",
    "CONTAINSSTRINGEXACT",
    "TOPN",
    "FILTER",
    "ALL",
    "VALUES",
    "DATEDIFF",
];

/// Common aggregation/logic functions that also exist as lowercase builtins in Python/JS.
const DAX_GENERIC_FUNCTIONS: &[&str] = &[
    "SUM",
    "AVERAGE",
    "COUNT",
    "COUNTA",
    "COUNTBLANK",
    "MIN",
    "MAX",
    "IF",
    "FORMAT",
    "DATE",
    "YEAR",
    "MONTH",
    "DAY",
    "TODAY",
    "NOW",
    "LEFT",
    "RIGHT",
    "MID",
    "LEN",
];

fn has_nonempty_bracket_at(bytes: &[u8], open_idx: usize) -> bool {
    if bytes.get(open_idx) != Some(&b'[') {
        return false;
    }
    let mut k = open_idx + 1;
    while k < bytes.len() && bytes[k] != b']' && bytes[k] != b'\n' {
        k += 1;
    }
    k > open_idx + 1 && bytes.get(k) == Some(&b']')
}

fn is_quoted_dax_col_ref_at(bytes: &[u8], i: usize) -> bool {
    if bytes[i] != b'\'' {
        return false;
    }
    let mut j = i + 1;
    while j < bytes.len() && bytes[j] != b'\n' {
        if bytes[j] == b'\'' {
            if bytes.get(j + 1) == Some(&b'\'') {
                j += 2;
                continue;
            }
            return j > i + 1 && has_nonempty_bracket_at(bytes, j + 1);
        }
        j += 1;
    }
    false
}

/// Matches `'Table Name'[Column]` single-quoted table references unique to DAX.
fn has_quoted_dax_col_ref(s: &str) -> bool {
    let bytes = s.as_bytes();
    bytes.len() > 4 && (0..bytes.len() - 4).any(|i| is_quoted_dax_col_ref_at(bytes, i))
}

/// Matches unquoted `Table[Column]` references where `Column` contains at least one letter.
fn has_unquoted_dax_col_ref(s: &str) -> bool {
    let bytes = s.as_bytes();
    bytes.len() > 3
        && (1..bytes.len() - 3)
            .any(|i| is_ascii_ident_byte(bytes[i - 1]) && is_alpha_bracket_group_at(s, i))
}

fn dax_var_assign_end(hb: &[u8], i: usize) -> Option<usize> {
    if !hb[i..i + 3].eq_ignore_ascii_case(b"VAR")
        || (i > 0 && is_ascii_ident_byte(hb[i - 1]))
        || !hb.get(i + 3).is_some_and(u8::is_ascii_whitespace)
    {
        return None;
    }
    let mut j = i + 4;
    while j < hb.len() && matches!(hb[j], b' ' | b'\t') {
        j += 1;
    }
    let ident_start = j;
    while j < hb.len() && is_ascii_ident_byte(hb[j]) {
        j += 1;
    }
    if j == ident_start {
        return None;
    }
    while j < hb.len() && matches!(hb[j], b' ' | b'\t') {
        j += 1;
    }
    (hb.get(j) == Some(&b'=') && hb.get(j + 1) != Some(&b'=')).then_some(j + 1)
}

/// Matches DAX `VAR <name> = ... RETURN ...` blocks while excluding JS `var x = 1; return x;`.
fn has_dax_var_return(s: &str) -> bool {
    if s.contains("console.") || s.contains("=>") {
        return false;
    }
    let hb = s.as_bytes();
    hb.len() > 5
        && (0..hb.len() - 5).any(|i| {
            dax_var_assign_end(hb, i)
                .is_some_and(|after_eq| contains_word_ci(&s[after_eq..], "RETURN"))
        })
}

fn is_dax_snippet(trimmed: &str) -> bool {
    // Reject obvious other-language definitions
    if trimmed.contains("fn ")
        || trimmed.contains("pub fn ")
        || trimmed.contains("def ")
        || trimmed.contains("function ")
        || trimmed.contains("#include")
        || trimmed.contains("std::")
    {
        return false;
    }

    let body = skip_leading_comments(trimmed, true);
    if body.is_empty() || body.starts_with('=') {
        return false;
    }

    // Tier 1: DAX-exclusive functions
    if DAX_EXCLUSIVE_FUNCTIONS
        .iter()
        .any(|f| contains_func_call_ci(body, f))
    {
        return true;
    }

    // Tier 1: DAX query headers (`EVALUATE ...` / `DEFINE MEASURE ...`)
    let has_evaluate_line = body.lines().any(|line| {
        let t = line.trim_start();
        !t.starts_with("--") && !t.starts_with("//") && starts_with_word_ci(t, "EVALUATE")
    });
    if has_evaluate_line
        && (body.contains('(')
            || body.contains('[')
            || body.contains('{')
            || contains_word_ci(body, "DEFINE")
            || contains_word_ci(body, "ORDER"))
    {
        return true;
    }
    if starts_with_word_ci(body, "DEFINE")
        && (contains_word_ci(body, "MEASURE") || contains_word_ci(body, "EVALUATE"))
    {
        return true;
    }

    // Tier 2: shorter DAX measures, VAR...RETURN blocks, and Table[Column] expressions
    let has_non_dax_tokens = trimmed.contains("const ")
        || trimmed.contains("let ")
        || trimmed.contains("import ")
        || trimmed.contains("class ")
        || trimmed.contains("struct ")
        || trimmed.contains("impl ")
        || trimmed.contains("=>")
        || trimmed.contains("::");
    if has_non_dax_tokens {
        return false;
    }

    let quoted_col = has_quoted_dax_col_ref(body);
    let unquoted_col = has_unquoted_dax_col_ref(body);
    let bracket_ref = quoted_col || unquoted_col || has_bracketed_field(body);
    let strong_fn = DAX_STRONG_SHARED_FUNCTIONS
        .iter()
        .any(|f| contains_func_call_ci(body, f));
    let generic_fn = DAX_GENERIC_FUNCTIONS
        .iter()
        .any(|f| contains_non_lowercase_func_call(body, f));

    if has_dax_var_return(body)
        && (bracket_ref
            || strong_fn
            || generic_fn
            || (body.contains("VAR ") && body.contains("RETURN") && !body.contains('{')))
    {
        return true;
    }

    if quoted_col && (strong_fn || generic_fn || body.contains('=')) {
        return true;
    }

    if bracket_ref && strong_fn {
        return true;
    }

    unquoted_col && generic_fn
}

/// Formats a valid JSON string with 2-space indentation.
pub(crate) fn format_json(text: &str) -> Option<String> {
    let val: serde_json::Value = serde_json::from_str(text.trim()).ok()?;
    serde_json::to_string_pretty(&val).ok()
}

/// Builds an `egui::text::LayoutJob` with syntax highlighting for the given code snippet using `egui_extras` and `syntect`
/// (or a dedicated in-tree tokenizer for DAX and Power Query), post-processing all token colors to guarantee minimum WCAG
/// contrast ratio (>= 4.5:1) against the canvas background.
pub(crate) fn highlight_code(
    ctx: &egui::Context,
    style: &egui::Style,
    text: &str,
    lang: CodeLanguage,
) -> egui::text::LayoutJob {
    let mut job = match lang {
        CodeLanguage::Dax => highlight_powerbi(style, text, true),
        CodeLanguage::PowerQuery => highlight_powerbi(style, text, false),
        _ => {
            let theme = egui_extras::syntax_highlighting::CodeTheme::from_memory(ctx, style);
            egui_extras::syntax_highlighting::highlight(
                ctx,
                style,
                &theme,
                text,
                lang.syntect_name(),
            )
        }
    };
    let canvas_bg = if style.visuals.dark_mode {
        egui::Color32::from_rgb(26, 27, 34)
    } else {
        egui::Color32::from_rgb(244, 244, 247)
    };
    for sec in &mut job.sections {
        sec.format.color = crate::theme::ensure_contrast(sec.format.color, canvas_bg, 4.5_f32);
    }
    job
}

#[derive(Clone, Copy, PartialEq, Eq)]
enum PowerBiTokenKind {
    Plain,
    Comment,
    String,
    Keyword,
    Function,
    Reference,
    Number,
}

const fn powerbi_token_color(kind: PowerBiTokenKind, dark_mode: bool) -> egui::Color32 {
    if dark_mode {
        match kind {
            PowerBiTokenKind::Plain => egui::Color32::from_rgb(220, 224, 234),
            PowerBiTokenKind::Comment => egui::Color32::from_rgb(132, 144, 162),
            PowerBiTokenKind::String => egui::Color32::from_rgb(152, 209, 128),
            PowerBiTokenKind::Keyword => egui::Color32::from_rgb(198, 134, 232),
            PowerBiTokenKind::Function => egui::Color32::from_rgb(112, 184, 255),
            PowerBiTokenKind::Reference => egui::Color32::from_rgb(240, 198, 116),
            PowerBiTokenKind::Number => egui::Color32::from_rgb(242, 160, 110),
        }
    } else {
        match kind {
            PowerBiTokenKind::Plain => egui::Color32::from_rgb(36, 41, 47),
            PowerBiTokenKind::Comment => egui::Color32::from_rgb(92, 102, 114),
            PowerBiTokenKind::String => egui::Color32::from_rgb(18, 112, 54),
            PowerBiTokenKind::Keyword => egui::Color32::from_rgb(138, 42, 178),
            PowerBiTokenKind::Function => egui::Color32::from_rgb(10, 92, 186),
            PowerBiTokenKind::Reference => egui::Color32::from_rgb(156, 86, 8),
            PowerBiTokenKind::Number => egui::Color32::from_rgb(174, 72, 18),
        }
    }
}

fn is_dax_keyword(word: &str) -> bool {
    const DAX_KEYWORDS: &[&str] = &[
        "VAR",
        "RETURN",
        "DEFINE",
        "EVALUATE",
        "MEASURE",
        "TABLE",
        "COLUMN",
        "ORDER",
        "BY",
        "ASC",
        "DESC",
        "START",
        "AT",
        "IN",
        "NOT",
        "AND",
        "OR",
        "TRUE",
        "FALSE",
        "CREATE",
        "MPARAMETER",
    ];
    DAX_KEYWORDS.iter().any(|kw| word.eq_ignore_ascii_case(kw))
}

fn is_pq_keyword(word: &str) -> bool {
    const PQ_KEYWORDS: &[&str] = &[
        "let",
        "in",
        "each",
        "if",
        "then",
        "else",
        "try",
        "otherwise",
        "type",
        "as",
        "and",
        "or",
        "not",
        "true",
        "false",
        "null",
        "section",
        "shared",
        "meta",
        "error",
        "optional",
        "nullable",
        "is",
    ];
    PQ_KEYWORDS.contains(&word)
}

fn push_colored_span(
    job: &mut egui::text::LayoutJob,
    font_id: &egui::FontId,
    text: &str,
    color: egui::Color32,
) {
    if text.is_empty() {
        return;
    }
    let start = egui::text::ByteIndex(job.text.len());
    if let Some(last) = job.sections.last_mut() {
        if last.format.color == color && last.byte_range.end == start {
            job.text.push_str(text);
            last.byte_range.end = egui::text::ByteIndex(job.text.len());
            return;
        }
    }
    job.append(text, 0.0, egui::TextFormat::simple(font_id.clone(), color));
}

fn scan_quoted_span(bytes: &[u8], start: usize, quote: u8) -> usize {
    let mut j = start + 1;
    while j < bytes.len() {
        if bytes[j] == quote {
            if bytes.get(j + 1) == Some(&quote) {
                j += 2;
                continue;
            }
            return j + 1;
        }
        j += 1;
    }
    bytes.len()
}

fn scan_powerbi_comment(text: &str, bytes: &[u8], i: usize, is_dax: bool) -> Option<usize> {
    let b = bytes[i];
    let next = bytes.get(i + 1).copied();
    if (b == b'/' && next == Some(b'/')) || (is_dax && b == b'-' && next == Some(b'-')) {
        return Some(text[i..].find('\n').map_or(bytes.len(), |off| i + off));
    }
    if b == b'/' && next == Some(b'*') {
        return Some(
            text[i + 2..]
                .find("*/")
                .map_or(bytes.len(), |off| i + 2 + off + 2),
        );
    }
    None
}

fn scan_powerbi_ref_or_string(
    bytes: &[u8],
    i: usize,
    is_dax: bool,
) -> Option<(usize, PowerBiTokenKind)> {
    let b = bytes[i];
    if b == b'"' {
        return Some((scan_quoted_span(bytes, i, b'"'), PowerBiTokenKind::String));
    }
    if is_dax && b == b'\'' {
        return Some((
            scan_quoted_span(bytes, i, b'\''),
            PowerBiTokenKind::Reference,
        ));
    }
    if !is_dax && b == b'#' {
        if bytes.get(i + 1) == Some(&b'"') {
            return Some((
                scan_quoted_span(bytes, i + 1, b'"'),
                PowerBiTokenKind::Reference,
            ));
        }
        if bytes.get(i + 1).is_some_and(u8::is_ascii_alphabetic) {
            let mut j = i + 2;
            while j < bytes.len() && bytes[j].is_ascii_alphabetic() {
                j += 1;
            }
            return Some((j, PowerBiTokenKind::Reference));
        }
    }
    if b == b'[' {
        let mut j = i + 1;
        while j < bytes.len() && bytes[j] != b']' && bytes[j] != b'\n' {
            j += 1;
        }
        let close = if bytes.get(j) == Some(&b']') {
            j + 1
        } else {
            i + 1
        };
        return Some((close, PowerBiTokenKind::Reference));
    }
    None
}

fn scan_powerbi_word(
    text: &str,
    bytes: &[u8],
    i: usize,
    is_dax: bool,
) -> (usize, PowerBiTokenKind) {
    let mut j = i + 1;
    while j < bytes.len() && is_ascii_ident_byte(bytes[j]) {
        j += 1;
    }
    // Allow dotted identifiers like `Table.SelectRows` (PQ) or `STDEVX.P` (DAX)
    if bytes.get(j) == Some(&b'.') && bytes.get(j + 1).is_some_and(u8::is_ascii_alphabetic) {
        let mut k = j + 2;
        while k < bytes.len() && is_ascii_ident_byte(bytes[k]) {
            k += 1;
        }
        let kind = if !is_dax && text[i..k].ends_with(".Type") {
            PowerBiTokenKind::Keyword
        } else {
            PowerBiTokenKind::Function
        };
        return (k, kind);
    }

    let word = &text[i..j];
    let mut look = j;
    while look < bytes.len() && matches!(bytes[look], b' ' | b'\t') {
        look += 1;
    }
    let kind = if (is_dax && is_dax_keyword(word)) || (!is_dax && is_pq_keyword(word)) {
        PowerBiTokenKind::Keyword
    } else if bytes.get(look) == Some(&b'(') {
        PowerBiTokenKind::Function
    } else {
        PowerBiTokenKind::Plain
    };
    (j, kind)
}

fn scan_powerbi_token(
    text: &str,
    bytes: &[u8],
    i: usize,
    is_dax: bool,
) -> (usize, PowerBiTokenKind) {
    if let Some(end) = scan_powerbi_comment(text, bytes, i, is_dax) {
        return (end, PowerBiTokenKind::Comment);
    }
    if let Some(tok) = scan_powerbi_ref_or_string(bytes, i, is_dax) {
        return tok;
    }
    let b = bytes[i];
    if b.is_ascii_digit() {
        let mut j = i + 1;
        while j < bytes.len() && (bytes[j].is_ascii_digit() || bytes[j] == b'.') {
            j += 1;
        }
        return (j, PowerBiTokenKind::Number);
    }
    if b.is_ascii_alphabetic() || b == b'_' {
        return scan_powerbi_word(text, bytes, i, is_dax);
    }
    let ch_len = text[i..].chars().next().map_or(1, char::len_utf8);
    (i + ch_len, PowerBiTokenKind::Plain)
}

/// Lightweight, zero-dependency in-tree syntax highlighter for DAX (`is_dax = true`)
/// and Power Query M (`is_dax = false`).
fn highlight_powerbi(style: &egui::Style, text: &str, is_dax: bool) -> egui::text::LayoutJob {
    let mut job = egui::text::LayoutJob::default();
    let font_id = egui::TextStyle::Monospace.resolve(style);
    let dark = style.visuals.dark_mode;
    let bytes = text.as_bytes();
    let mut i = 0;

    while i < bytes.len() {
        let (end, kind) = scan_powerbi_token(text, bytes, i, is_dax);
        let color = powerbi_token_color(kind, dark);
        push_colored_span(&mut job, &font_id, &text[i..end], color);
        i = end;
    }

    job
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn test_detect_json() {
        let json = r#"{"name": "Alice", "age": 30, "admin": true}"#;
        assert_eq!(detect_code_language(json), Some(CodeLanguage::Json));

        let formatted = format_json(json).expect("Prettify failed");
        assert!(formatted.contains('\n'));
        assert!(formatted.contains(r#""name": "Alice""#));
    }

    #[test]
    fn test_detect_rust() {
        let snippet =
            "pub fn calculate_sum(a: i32, b: i32) -> Result<i32, String> {\n    Ok(a + b)\n}";
        assert_eq!(detect_code_language(snippet), Some(CodeLanguage::Rust));
    }

    #[test]
    fn test_detect_cpp() {
        let snippet = "#include <iostream>\n#include <vector>\n\nint main() {\n    std::vector<int> nums = {1, 2, 3};\n    std::cout << nums.size() << std::endl;\n    return 0;\n}";
        assert_eq!(detect_code_language(snippet), Some(CodeLanguage::Cpp));

        // Objective-C++ / macOS C++ excerpt with Foundation types
        let objc_cpp = "if (response_data) {\n        NSString* error_body = [[NSString alloc] initWithData:response_data encoding:NSUTF8StringEncoding];\n        if (error_body) {\n          error_msg += \": \";\n          error_msg += [error_body UTF8String];";
        assert_eq!(detect_code_language(objc_cpp), Some(CodeLanguage::Cpp));
    }

    #[test]
    fn test_detect_python() {
        let snippet = "def fetch_data(url: str):\n    response = requests.get(url)\n    return response.json()";
        assert_eq!(detect_code_language(snippet), Some(CodeLanguage::Python));
    }

    #[test]
    fn test_detect_sql() {
        let snippet = "SELECT id, name, created_at FROM users WHERE active = 1 ORDER BY id DESC;";
        assert_eq!(detect_code_language(snippet), Some(CodeLanguage::Sql));
    }

    #[test]
    fn test_detect_shell() {
        let snippet = "#!/bin/bash\ncargo test --all-targets --verbose";
        assert_eq!(detect_code_language(snippet), Some(CodeLanguage::Shell));

        // GitHub CLI commands with arguments, environment variables and quotes
        let gh_cmd = r#"gh api "/users/$USER/settings/billing/usage?year=2026&month=11""#;
        assert_eq!(detect_code_language(gh_cmd), Some(CodeLanguage::Shell));

        let quoted_gh_cmd =
            r#""gh api \"/users/$USER/settings/billing/usage?year=2026&month=11\"""#;
        assert_eq!(
            detect_code_language(quoted_gh_cmd),
            Some(CodeLanguage::Shell)
        );

        let prompt_cmd = "$ gh auth status";
        assert_eq!(detect_code_language(prompt_cmd), Some(CodeLanguage::Shell));

        let brew_cmd = "brew install gh";
        assert_eq!(detect_code_language(brew_cmd), Some(CodeLanguage::Shell));

        let pipeline_cmd = "cat /var/log/syslog | grep error";
        assert_eq!(
            detect_code_language(pipeline_cmd),
            Some(CodeLanguage::Shell)
        );
    }

    #[test]
    fn test_highlight_code_produces_sections() {
        let snippet = "let mut count: i32 = 42;\n// compute\nprintln!(\"Count: {}\", count);";
        let ctx = egui::Context::default();
        let style = egui::Style::default();
        let job = highlight_code(&ctx, &style, snippet, CodeLanguage::Rust);
        assert_ne!(job.sections.len(), 0);
        assert_eq!(job.text, snippet);
    }

    #[test]
    fn test_highlight_code_multilingual() {
        let ctx = egui::Context::default();
        let style = egui::Style::default();

        let cpp_snippet = "#include <vector>\nint x = 42;";
        let cpp_job = highlight_code(&ctx, &style, cpp_snippet, CodeLanguage::Cpp);
        assert_ne!(cpp_job.sections.len(), 0);

        let py_snippet = "def hello():\n    return 'world'";
        let py_job = highlight_code(&ctx, &style, py_snippet, CodeLanguage::Python);
        assert_ne!(py_job.sections.len(), 0);

        let sql_snippet = "SELECT * FROM users WHERE active = 1;";
        let sql_job = highlight_code(&ctx, &style, sql_snippet, CodeLanguage::Sql);
        assert_ne!(sql_job.sections.len(), 0);
    }

    #[test]
    fn test_objc_cpp_snippet() {
        let snippet = "if (response_data) {\n        NSString* error_body = [[NSString alloc] initWithData:response_data encoding:NSUTF8StringEncoding];\n        if (error_body) {\n          error_msg += \": \";\n          error_msg += [error_body UTF8String];\n        }\n}";
        let ctx = egui::Context::default();
        let style = egui::Style::default();
        let job = highlight_code(&ctx, &style, snippet, CodeLanguage::Cpp);
        assert_ne!(job.sections.len(), 0);
        assert_eq!(job.text, snippet);
    }

    #[test]
    fn test_detect_dax() {
        // Measure with && and > (must not be hijacked by Shell)
        let calc_measure = "High Value Sales =\nCALCULATE(\n    SUM(Sales[Amount]),\n    Sales[Amount] > 100 && Sales[Status] = \"Closed\"\n)";
        assert_eq!(detect_code_language(calc_measure), Some(CodeLanguage::Dax));

        // European locale semicolon separator
        let euro_dax = "Ventes YTD = TOTALYTD(SUM('Ventes'[Montant]); 'Date'[Date])";
        assert_eq!(detect_code_language(euro_dax), Some(CodeLanguage::Dax));

        // VAR ... RETURN measure with measure-only references
        let var_return = "Margin % =\nVAR Rev = [Total Revenue]\nVAR Cost = [Total Cost]\nRETURN\n    DIVIDE(Rev - Cost, Rev)";
        assert_eq!(detect_code_language(var_return), Some(CodeLanguage::Dax));

        // Simple measure with Table[Column]
        let simple_measure = "Total Sales = SUM(Sales[Amount])";
        assert_eq!(
            detect_code_language(simple_measure),
            Some(CodeLanguage::Dax)
        );

        // DAX Studio / DAX Query View DEFINE + EVALUATE
        let dax_query = "DEFINE\n    MEASURE Sales[Big] = CALCULATE(SUM(Sales[Amount]), Sales[Amount] > 500)\nEVALUATE\n    SUMMARIZECOLUMNS('Date'[Year], \"Big\", [Big])\nORDER BY 'Date'[Year] DESC";
        assert_eq!(detect_code_language(dax_query), Some(CodeLanguage::Dax));

        // Leading --- comment banner must not be misclassified as YAML, and -> in comment must not trigger C++
        let commented_dax = "--- Maps A -> B\nEVALUATE\n    TOPN(10, Sales, Sales[Amount], DESC)";
        assert_eq!(detect_code_language(commented_dax), Some(CodeLanguage::Dax));

        // Iterator function (case-insensitive)
        let iterator = "sumx('Order Lines', 'Order Lines'[Qty] * RELATED(Products[Unit Price]))";
        assert_eq!(detect_code_language(iterator), Some(CodeLanguage::Dax));
    }

    #[test]
    fn test_detect_power_query() {
        // Classic Advanced Editor let ... in ... with > and type (must not be hijacked by Shell or TS)
        let pq_script = "let\n    Source = Sql.Database(\"srv\", \"db\"),\n    #\"Filtered Rows\" = Table.SelectRows(Source, each [Amount] > 100),\n    #\"Changed Type\" = Table.TransformColumnTypes(#\"Filtered Rows\", {{\"Date\", type date}, {\"Amount\", Currency.Type}})\nin\n    #\"Changed Type\"";
        assert_eq!(
            detect_code_language(pq_script),
            Some(CodeLanguage::PowerQuery)
        );

        // Custom M function with parameters and #duration intrinsic
        let pq_fn = "(startDate as date, endDate as date) as table =>\nlet\n    DayCount = Duration.Days(endDate - startDate) + 1,\n    Dates = List.Dates(startDate, DayCount, #duration(1, 0, 0, 0))\nin\n    Table.FromList(Dates, Splitter.SplitByNothing())";
        assert_eq!(detect_code_language(pq_fn), Some(CodeLanguage::PowerQuery));

        // Single-step formula bar snippet starting with '='
        let formula_bar = "= Table.AddColumn(#\"Changed Type\", \"Full Name\", each [First] & \" \" & [Last], type text)";
        assert_eq!(
            detect_code_language(formula_bar),
            Some(CodeLanguage::PowerQuery)
        );

        // Custom column with try ... otherwise
        let try_otherwise = "try Number.From([RawAmount]) otherwise null";
        assert_eq!(
            detect_code_language(try_otherwise),
            Some(CodeLanguage::PowerQuery)
        );

        // Custom column with if ... then ... else + bracketed field
        let custom_col = "if [Amount] > 100 then \"High\" else \"Low\"";
        assert_eq!(
            detect_code_language(custom_col),
            Some(CodeLanguage::PowerQuery)
        );

        // Power Query embedding a DAX query string must still be detected as Power Query
        let pq_with_dax = "let\n    Source = AnalysisServices.Database(\"srv\", \"model\", [Query=\"EVALUATE SUMMARIZECOLUMNS('Date'[Year])\"])\nin\n    Source";
        assert_eq!(
            detect_code_language(pq_with_dax),
            Some(CodeLanguage::PowerQuery)
        );

        // Section / connector document
        let pq_section =
            "section MyConnector;\nshared MyConnector.Contents = () => #table({\"A\"}, {{1}});";
        assert_eq!(
            detect_code_language(pq_section),
            Some(CodeLanguage::PowerQuery)
        );
    }

    #[test]
    fn test_powerbi_false_positive_guards() {
        // Plain English starting with "Evaluate"
        assert_eq!(
            detect_code_language("Evaluate the proposal carefully before signing."),
            None
        );
        // Plain Excel cell formula
        assert_eq!(detect_code_language("=SUM(A1:A10)"), None);
        // JS with Date.now(), Number.isNaN(), and for..in must remain JavaScript
        let js_snippet = "let now = Date.now();\nfor (let k in obj) { console.log(k, now); }";
        assert_eq!(
            detect_code_language(js_snippet),
            Some(CodeLanguage::JavaScript)
        );
        // Rust raw string r#"..."# must not trigger Power Query #"..."
        let rust_raw = "let s = r#\"hello world\"#;\nprintln!(\"{}\", s);";
        assert_eq!(detect_code_language(rust_raw), Some(CodeLanguage::Rust));
        // Python snippet with array indexing and lowercase sum() must not trigger DAX
        let py_snippet = "def total(data, key):\n    return sum(data[key])";
        assert_eq!(detect_code_language(py_snippet), Some(CodeLanguage::Python));
    }

    #[test]
    fn test_highlight_dax_and_power_query() {
        let ctx = egui::Context::default();
        let mut dark_style = egui::Style::default();
        dark_style.visuals.dark_mode = true;
        let mut light_style = egui::Style::default();
        light_style.visuals.dark_mode = false;

        let dax = "-- YoY measure\nVAR Curr = CALCULATE(SUM('Ventes'[Montant €]), 'Date'[Year] = 2026)\nRETURN DIVIDE(Curr, [Prior], 0)";
        for style in [&dark_style, &light_style] {
            let job = highlight_code(&ctx, style, dax, CodeLanguage::Dax);
            assert_eq!(job.text, dax);
            assert!(job.sections.len() > 4);
        }

        let pq = "// Clean rows\nlet\n    #\"Step 1\" = Table.SelectRows(Source, each [Amount] > 100),\n    #\"Step 2\" = #date(2026, 12, 10)\nin\n    #\"Step 1\"";
        for style in [&dark_style, &light_style] {
            let job = highlight_code(&ctx, style, pq, CodeLanguage::PowerQuery);
            assert_eq!(job.text, pq);
            assert!(job.sections.len() > 4);
        }

        assert_eq!(CodeLanguage::Dax.file_extension(), "dax");
        assert_eq!(CodeLanguage::PowerQuery.file_extension(), "pq");
        assert_eq!(CodeLanguage::Dax.markdown_fence_tag(), "dax");
        assert_eq!(CodeLanguage::PowerQuery.markdown_fence_tag(), "powerquery");
    }

    #[test]
    fn test_shell_false_positive_guards_for_tables_and_prose() {
        // Google Sheets TSV table (original and transposed) containing "Format > Mise en forme"
        let gsheets_tsv = "07/09\tSaisissez le caractère de votre choix dans la colonne A pour marquer un élément comme terminé.\n08/09\tPour modifier la mise en forme des éléments terminés, sélectionnez Format > Mise en forme conditionnelle (sur le Web).\n09/09\tPour trier les éléments d'une liste, utilisez les flèches déroulantes situées à côté des en-têtes de colonnes (sur le Web).";
        assert_eq!(detect_code_language(gsheets_tsv), None);

        let transposed_tsv = "07/09\t08/09\t09/09\nSaisissez le caractère de votre choix dans la colonne A pour marquer un élément comme terminé.\tPour modifier la mise en forme des éléments terminés, sélectionnez Format > Mise en forme conditionnelle (sur le Web).\tPour trier les éléments d'une liste, utilisez les flèches déroulantes situées à côté des en-têtes de colonnes (sur le Web).";
        assert_eq!(detect_code_language(transposed_tsv), None);

        // UI breadcrumbs and prose containing '>' or '|'
        assert_eq!(
            detect_code_language(
                "Pour modifier la mise en forme, sélectionnez Format > Mise en forme conditionnelle."
            ),
            None
        );
        assert_eq!(
            detect_code_language("Settings > Privacy & Secret Protection"),
            None
        );
        assert_eq!(detect_code_language("Home | Documentation | Pricing"), None);

        // Legitimate shell pipelines and redirects must still be detected as Shell
        assert_eq!(
            detect_code_language("mytool --verbose | jq '.items'"),
            Some(CodeLanguage::Shell)
        );
        assert_eq!(
            detect_code_language("./build.sh && ./deploy.sh"),
            Some(CodeLanguage::Shell)
        );
        assert_eq!(
            detect_code_language("my_exporter --csv > report.csv"),
            Some(CodeLanguage::Shell)
        );
        // Env-prefixed shell commands and pipelines must still be detected as Shell
        assert_eq!(
            detect_code_language("RUST_LOG=debug cargo test 2>&1 | tee out.log"),
            Some(CodeLanguage::Shell)
        );
        assert_eq!(
            detect_code_language("FOO=bar ./script.sh && ./deploy.sh"),
            Some(CodeLanguage::Shell)
        );
        assert_eq!(
            detect_code_language("RUST_LOG=info RUST_BACKTRACE=1 cargo test"),
            Some(CodeLanguage::Shell)
        );
    }

    #[test]
    fn test_js_false_positive_guards_for_prose() {
        // Code-review prose containing "function " and code identifiers must stay plain text
        let review_note = "\
Findings
[Low] Shell classification regresses for env-prefixed pipelines/chains (29a05c1, src/code.rs:456-520)
What: is_shell_operator_snippet now skips a line unless is_plausible_shell_command_token(first_word) passes.
Why it matters: previously returned Shell; with this change the line is skipped and the function falls through to false.
Suggestion: Before the token check, skip leading NAME=value assignment tokens.";
        assert_eq!(detect_code_language(review_note), None);

        // Ordinary English prose with "let ", "function ", or "const " must not be classified as JS
        assert_eq!(
            detect_code_language("Please let me know when the function is ready for review."),
            None
        );
        assert_eq!(
            detect_code_language("let us check the const value in the documentation."),
            None
        );

        // Legitimate JavaScript and TypeScript declarations must still be detected
        assert_eq!(
            detect_code_language("const total = items.reduce((a, b) => a + b, 0);"),
            Some(CodeLanguage::JavaScript)
        );
        assert_eq!(
            detect_code_language(
                "export async function fetchUsers(url) {\n  return fetch(url);\n}"
            ),
            Some(CodeLanguage::JavaScript)
        );
        assert_eq!(
            detect_code_language("const { id, name } = user;"),
            Some(CodeLanguage::JavaScript)
        );
        assert_eq!(
            detect_code_language("for (const item of items) {\n  process(item);\n}"),
            Some(CodeLanguage::JavaScript)
        );
        assert_eq!(
            detect_code_language("const greeting: string = 'hello';"),
            Some(CodeLanguage::TypeScript)
        );
    }

    #[test]
    fn test_strengthened_language_detectors_and_prose_guards() {
        // 1. YAML: Markdown bullet lists and bare horizontal rules must stay plain text
        assert_eq!(
            detect_code_language("Action items:\n- Review PR\n- Ship 0.8.0"),
            None
        );
        assert_eq!(
            detect_code_language("---\nJust a Markdown separator."),
            None
        );
        assert_eq!(
            detect_code_language("name: CI\non:\n  push:\n    branches:\n      - main"),
            Some(CodeLanguage::Yaml)
        );
        assert_eq!(
            detect_code_language("---\ntitle: Release Notes\nversion: 0.8.0"),
            Some(CodeLanguage::Yaml)
        );

        // 2. C++ / ObjC: ASCII arrows and wiki links must not trigger C++
        assert_eq!(
            detect_code_language("Settings -> General -> Appearance"),
            None
        );
        assert_eq!(
            detect_code_language("See [[Meeting Notes]] for details."),
            None
        );
        assert_eq!(
            detect_code_language("if (node->next != nullptr) {\n    node = node->next;\n}"),
            Some(CodeLanguage::Cpp)
        );

        // 3. SQL: English imperatives starting with Select / Update must stay plain text
        assert_eq!(
            detect_code_language("Select the file you want to upload."),
            None
        );
        assert_eq!(
            detect_code_language("Update your password before Friday."),
            None
        );
        assert_eq!(
            detect_code_language("UPDATE users SET active = 0 WHERE id = 42;"),
            Some(CodeLanguage::Sql)
        );
        assert_eq!(
            detect_code_language("SELECT COUNT(*) FROM orders;"),
            Some(CodeLanguage::Sql)
        );

        // 4. Shell: English sentences starting with find/make/go/source/kill/echo must stay plain text
        assert_eq!(
            detect_code_language("find the latest invoice and send it"),
            None
        );
        assert_eq!(
            detect_code_language("make sure you save before closing"),
            None
        );
        assert_eq!(
            detect_code_language("go to Settings and enable autostart"),
            None
        );
        assert_eq!(
            detect_code_language("source of truth for customer data"),
            None
        );
        assert_eq!(
            detect_code_language("find . -name '*.rs' -type f"),
            Some(CodeLanguage::Shell)
        );
        assert_eq!(
            detect_code_language("make release"),
            Some(CodeLanguage::Shell)
        );
        assert_eq!(
            detect_code_language("go test ./..."),
            Some(CodeLanguage::Shell)
        );
        assert_eq!(
            detect_code_language("kill -9 12345"),
            Some(CodeLanguage::Shell)
        );
        assert_eq!(
            detect_code_language("export RUST_LOG=debug"),
            Some(CodeLanguage::Shell)
        );
    }

    #[test]
    fn test_python_ts_rust_detection_guards() {
        // 5. Python: prose containing "class ... :" or "import ... from" must stay plain text
        assert_eq!(
            detect_code_language("Note: the class starts at 9am tomorrow."),
            None
        );
        assert_eq!(
            detect_code_language("We import goods from France every quarter."),
            None
        );
        assert_eq!(
            detect_code_language("from pathlib import Path\nimport json as js"),
            Some(CodeLanguage::Python)
        );
        assert_eq!(
            detect_code_language("class User(BaseModel):\n    name: str"),
            Some(CodeLanguage::Python)
        );

        // 6. TypeScript: pure interface/type snippets detected; JS comments with "type " stay JS
        assert_eq!(
            detect_code_language("export interface User {\n  id: string;\n  age: number;\n}"),
            Some(CodeLanguage::TypeScript)
        );
        assert_eq!(
            detect_code_language("type Status = 'pending' | 'done';"),
            Some(CodeLanguage::TypeScript)
        );
        assert_eq!(
            detect_code_language("const x = 1; // check the type of user interface"),
            Some(CodeLanguage::JavaScript)
        );

        // 7. Rust: prose with "impl " stays plain text; Rust with -> beats C++
        assert_eq!(
            detect_code_language("We discussed the impl details in the meeting."),
            None
        );
        assert_eq!(
            detect_code_language(
                "impl Foo {\n    fn bar(&self) -> Option<usize> {\n        None\n    }\n}"
            ),
            Some(CodeLanguage::Rust)
        );
    }
}
