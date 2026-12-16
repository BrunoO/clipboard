const MAX_SCAN_BYTES: usize = 65_536;
const MAX_ENV_SCAN_LINES: usize = 200;

/// Truncates `s` to at most `max_bytes` on a valid UTF-8 character boundary.
fn truncate_utf8(s: &str, max_bytes: usize) -> &str {
    if s.len() <= max_bytes {
        return s;
    }
    let mut end = max_bytes;
    while end > 0 && !s.is_char_boundary(end) {
        end -= 1;
    }
    &s[..end]
}

/// Heuristic and pattern-based detector for secrets, API keys, tokens, and credentials.
///
/// Designed to run on clipboard text before saving to history so sensitive items
/// are automatically classified as `ItemKind::Secret` and masked in the UI.
#[must_use]
pub(crate) fn is_likely_secret(content: &str) -> bool {
    let trimmed = content.trim();
    if trimmed.is_empty() {
        return false;
    }
    let scan_slice = truncate_utf8(trimmed, MAX_SCAN_BYTES);

    // 1. PEM private keys / PGP private key blocks
    if is_pem_private_key(scan_slice) {
        return true;
    }

    // 2. Authorization Bearer tokens (standalone or inline in e.g. curl commands)
    if is_bearer_token(scan_slice) {
        return true;
    }

    // 3. Credentials embedded in URLs (e.g., postgres://user:pass@host)
    if has_url_credentials(scan_slice) {
        return true;
    }

    // 4. Known token / API key prefixes, JWTs, & inline Bearer/URL credentials
    if contains_inline_known_secret(scan_slice) {
        return true;
    }

    // 5. .env / key-value secret assignments (e.g., API_KEY=..., PASSWORD=...)
    if is_secret_env_assignment(scan_slice) {
        return true;
    }

    // 6. High-entropy standalone password/secret heuristic
    is_high_entropy_secret(scan_slice)
}

fn contains_inline_known_secret(text: &str) -> bool {
    let mut prev_was_bearer = false;
    for raw_token in text.split_whitespace().take(1024) {
        let cleaned = raw_token.trim_matches(|c: char| {
            matches!(
                c,
                '"' | '\'' | '`' | ',' | ';' | '(' | ')' | '[' | ']' | '{' | '}' | '<' | '>'
            )
        });
        if cleaned.is_empty() {
            prev_was_bearer = false;
            continue;
        }
        if prev_was_bearer && cleaned.len() >= 16 && !is_placeholder_value(cleaned) {
            return true;
        }
        prev_was_bearer = cleaned.eq_ignore_ascii_case("bearer");

        if is_known_token_format(cleaned) || has_url_credentials(cleaned) {
            return true;
        }

        // Handle key=value or key:value tokens like `--token=ghp_...` or `"key":"sk-proj-..."`
        if let Some((_, rhs)) = cleaned.split_once('=').or_else(|| cleaned.split_once(':')) {
            let rhs_clean = rhs.trim_matches(|c: char| matches!(c, '"' | '\'' | '`' | ',' | ';'));
            if is_known_token_format(rhs_clean) || has_url_credentials(rhs_clean) {
                return true;
            }
        }
    }
    false
}

fn is_pem_private_key(text: &str) -> bool {
    text.contains("-----BEGIN ")
        && (text.contains("PRIVATE KEY-----") || text.contains("PGP PRIVATE KEY BLOCK-----"))
}

fn is_bearer_token(text: &str) -> bool {
    let Some(rest) = text
        .strip_prefix("Bearer ")
        .or_else(|| text.strip_prefix("bearer "))
    else {
        return false;
    };
    let token = rest.trim();
    token.len() >= 16 && !token.chars().any(char::is_whitespace)
}

fn has_url_credentials(text: &str) -> bool {
    if text.chars().any(char::is_whitespace) {
        return false;
    }
    let Some((_, after_scheme)) = text.split_once("://") else {
        return false;
    };
    let authority = after_scheme.split('/').next().unwrap_or("");
    let Some((userinfo, host)) = authority.split_once('@') else {
        return false;
    };
    if host.is_empty() {
        return false;
    }
    let Some((_, password)) = userinfo.split_once(':') else {
        return false;
    };
    !password.is_empty()
}

pub(crate) fn is_known_token_format(token: &str) -> bool {
    if token.len() < 16 {
        return false;
    }

    // JWT: three non-empty base64url segments starting with eyJ
    if token.starts_with("eyJ") && token.len() >= 30 {
        let parts: Vec<&str> = token.split('.').collect();
        if parts.len() == 3
            && parts.iter().all(|p| {
                !p.is_empty()
                    && p.bytes()
                        .all(|b| b.is_ascii_alphanumeric() || b == b'-' || b == b'_')
            })
        {
            return true;
        }
    }

    // AWS Access Key ID: exact 20 uppercase alphanumeric chars starting with AKIA or ASIA
    if token.len() == 20
        && (token.starts_with("AKIA") || token.starts_with("ASIA"))
        && token
            .bytes()
            .all(|b| b.is_ascii_uppercase() || b.is_ascii_digit())
    {
        return true;
    }

    let prefixes = [
        "sk-proj-",
        "sk-ant-",
        "sk-",
        "ghp_",
        "gho_",
        "ghu_",
        "ghs_",
        "ghr_",
        "github_pat_",
        "glpat-",
        "xoxb-",
        "xoxp-",
        "xoxa-",
        "xoxr-",
        "xoxs-",
        "sk_live_",
        "rk_live_",
        "sk_test_",
        "rk_test_",
        "AIza",
        "hf_",
        "npm_",
        "pypi-",
        "SG.",
    ];

    for prefix in prefixes {
        if let Some(rest) = token.strip_prefix(prefix) {
            if rest.len() >= 12
                && rest
                    .bytes()
                    .all(|b| b.is_ascii_alphanumeric() || b == b'_' || b == b'-' || b == b'.')
            {
                return true;
            }
        }
    }

    false
}

fn is_secret_env_assignment(text: &str) -> bool {
    for line in text.lines().take(MAX_ENV_SCAN_LINES) {
        let line = line.trim();
        if line.is_empty() || line.starts_with('#') {
            continue;
        }
        let line = line.strip_prefix("export ").unwrap_or(line).trim();
        let Some((key, raw_val)) = line.split_once('=') else {
            continue;
        };
        let key_upper = key.trim().to_ascii_uppercase();
        if key_upper.is_empty()
            || !key_upper
                .bytes()
                .all(|b| b.is_ascii_alphanumeric() || b == b'_')
        {
            continue;
        }

        if !is_sensitive_key_name(&key_upper) {
            continue;
        }

        let val = raw_val
            .trim()
            .trim_matches(|c| c == '"' || c == '\'')
            .trim();
        if val.len() >= 6 && !is_placeholder_value(val) {
            return true;
        }
    }

    false
}

pub(crate) fn is_sensitive_key_name(key_upper: &str) -> bool {
    const SENSITIVE_SUFFIXES: &[&str] = &[
        "PASSWORD",
        "PASSWD",
        "SECRET",
        "API_KEY",
        "APIKEY",
        "ACCESS_KEY",
        "SECRET_KEY",
        "PRIVATE_KEY",
        "AUTH_TOKEN",
        "ACCESS_TOKEN",
        "REFRESH_TOKEN",
        "CLIENT_SECRET",
        "TOKEN",
    ];
    SENSITIVE_SUFFIXES
        .iter()
        .any(|suffix| key_upper == *suffix || key_upper.ends_with(&format!("_{suffix}")))
}

pub(crate) fn is_placeholder_value(val: &str) -> bool {
    let lower = val.to_ascii_lowercase();
    matches!(
        lower.as_str(),
        "null" | "none" | "changeme" | "example" | "your_key_here" | "todo"
    ) || (val.starts_with('<') && val.ends_with('>'))
        || val.chars().all(|c| c == '*')
}

fn is_high_entropy_secret(text: &str) -> bool {
    let char_count = text.chars().count();
    if !(12..=128).contains(&char_count) || text.chars().any(char::is_whitespace) {
        return false;
    }

    // Exclude URLs, file paths, colors, UUIDs, and email addresses
    if crate::db::is_valid_url(text) || crate::color::parse_color(text).is_some() {
        return false;
    }
    if looks_like_path(text) || is_uuid(text) || looks_like_email(text) {
        return false;
    }

    // Let is_secret_env_assignment handle KEY=VALUE strings so placeholders aren't flagged here.
    if let Some((lhs, _)) = text.split_once('=') {
        let lhs = lhs.trim();
        if !lhs.is_empty() && lhs.bytes().all(|b| b.is_ascii_alphanumeric() || b == b'_') {
            return false;
        }
    }

    let mut has_upper = false;
    let mut has_lower = false;
    let mut has_digit = false;
    let mut has_symbol = false;

    for ch in text.chars() {
        if ch.is_ascii_uppercase() {
            has_upper = true;
        } else if ch.is_ascii_lowercase() {
            has_lower = true;
        } else if ch.is_ascii_digit() {
            has_digit = true;
        } else if ch.is_ascii_punctuation() {
            has_symbol = true;
        }
    }

    let class_count =
        u8::from(has_upper) + u8::from(has_lower) + u8::from(has_digit) + u8::from(has_symbol);
    let entropy = shannon_entropy(text);

    // Either strong mixed-class password with symbols, or long 3-class token
    (class_count == 4 && entropy >= 3.3)
        || (has_symbol && class_count >= 3 && entropy >= 3.5)
        || (char_count >= 24 && class_count >= 3 && entropy >= 3.8 && !text.contains('/'))
}

/// Returns true if the text looks like an email address (`local@domain.tld`)
/// rather than a high-entropy password or token.
fn looks_like_email(text: &str) -> bool {
    if text.chars().any(char::is_whitespace) {
        return false;
    }
    let Some((local, domain)) = text.split_once('@') else {
        return false;
    };
    if local.is_empty()
        || local.len() > 64
        || domain.is_empty()
        || domain.len() > 253
        || domain.contains('@')
    {
        return false;
    }
    if local.starts_with('.') || local.ends_with('.') || local.contains("..") {
        return false;
    }
    if !local
        .bytes()
        .all(|b| b.is_ascii_alphanumeric() || matches!(b, b'.' | b'_' | b'-' | b'+'))
    {
        return false;
    }
    let Some((_, tld)) = domain.rsplit_once('.') else {
        return false;
    };
    if tld.len() < 2 || !tld.bytes().all(|b| b.is_ascii_alphabetic()) {
        return false;
    }
    domain.split('.').all(|label| {
        !label.is_empty()
            && !label.starts_with('-')
            && !label.ends_with('-')
            && label
                .bytes()
                .all(|b| b.is_ascii_alphanumeric() || b == b'-')
    })
}

/// Returns true if the text looks like a filesystem path rather than a secret.
///
/// Covers Unix paths (`/usr/bin`, `./src`, `~/notes.txt`) as well as the Windows
/// spellings that are common in clipboard traffic: drive-letter absolute paths with
/// either separator (`C:\\Users`, `C:/Users`), UNC shares (`\\\\server\\share\\file`),
/// and backslash-separated relative paths (`src\\lib\\main.rs`). Backslash-relative
/// paths require a plausible `name.ext` last segment or at least two separators, so
/// passwords that merely contain a single backslash are still detected.
fn looks_like_path(text: &str) -> bool {
    if text.contains(char::is_whitespace) {
        return false;
    }
    if text.starts_with('/')
        || text.starts_with("./")
        || text.starts_with("../")
        || text.starts_with("~/")
        || text.starts_with("\\\\")
    {
        return true;
    }
    let bytes = text.as_bytes();
    // Windows drive-letter absolute paths: `C:\...` and `C:/...`
    if bytes.len() >= 3
        && bytes[0].is_ascii_alphabetic()
        && bytes[1] == b':'
        && (bytes[2] == b'\\' || bytes[2] == b'/')
    {
        return true;
    }
    // Windows relative paths using backslash separators (e.g. `src\\app\\main.rs`,
    // `dir\\sub1\\file.txt`).
    if text.contains('\\') {
        let has_extension = text.rsplit_once('\\').is_some_and(|(_, last)| {
            last.rsplit_once('.').is_some_and(|(_, ext)| {
                !ext.is_empty() && ext.len() <= 5 && ext.bytes().all(|b| b.is_ascii_alphanumeric())
            })
        });
        if has_extension || text.matches('\\').count() >= 2 {
            return true;
        }
    }
    false
}

fn is_uuid(text: &str) -> bool {
    let parts: Vec<&str> = text.split('-').collect();
    parts.len() == 5
        && parts[0].len() == 8
        && parts[1].len() == 4
        && parts[2].len() == 4
        && parts[3].len() == 4
        && parts[4].len() == 12
        && parts
            .iter()
            .all(|p| p.bytes().all(|b| b.is_ascii_hexdigit()))
}

fn shannon_entropy(text: &str) -> f64 {
    let mut counts = [0_u32; 256];
    let bytes = text.as_bytes();
    if bytes.is_empty() {
        return 0.0;
    }
    for &b in bytes {
        counts[usize::from(b)] += 1;
    }
    #[allow(clippy::cast_precision_loss)]
    let len = bytes.len() as f64;
    let mut entropy = 0.0_f64;
    for count in counts {
        if count > 0 {
            let p = f64::from(count) / len;
            entropy = p.mul_add(-p.log2(), entropy);
        }
    }
    entropy
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn test_detects_known_tokens_and_keys() {
        let gh = ["ghp", "1234567890abcdef1234567890abcdef1234"].join("_");
        let oai = ["sk", "proj", "abcdefghijklmnopqrstuvwxyz123456"].join("-");
        let ant = ["sk", "ant", "api03", "abcdefghijklmnopqrstuvwxyz"].join("-");
        let aws = ["AKIA", "IOSFODNN7EXAMPLE"].concat();
        let slack = [
            "xoxb",
            "123456789012",
            "123456789012",
            "abcdefghijklmnopqrst",
        ]
        .join("-");

        assert!(is_likely_secret(&gh));
        assert!(is_likely_secret(&oai));
        assert!(is_likely_secret(&ant));
        assert!(is_likely_secret(&aws));
        assert!(is_likely_secret(&slack));
        assert!(is_likely_secret(
            "Bearer eyJhbGciOiJIUzI1NiIsInR5cCI6IkpXVCJ9.abc"
        ));
        assert!(is_likely_secret(
            "eyJhbGciOiJIUzI1NiIsInR5cCI6IkpXVCJ9.eyJzdWIiOiIxMjM0NTY3ODkwIn0.dozjgNryP4J3jVmNHl0w5N_XgL0n3I9PlFUP0THsR8U"
        ));
        let fake_ssh_key = [
            "-----BEGIN ",
            "OPENSSH PRIVATE KEY-----\n",
            "b3BlbnNzaC1rZXktdjEAAAA...\n",
            "-----END ",
            "OPENSSH PRIVATE KEY-----",
        ]
        .concat();
        assert!(is_likely_secret(&fake_ssh_key));
    }

    #[test]
    fn test_detects_url_credentials_and_env_secrets() {
        let fake_pg_url = [
            "postgres",
            "://admin:",
            "s3cr3tP@ss",
            "@db.internal:5432/prod",
        ]
        .concat();
        assert!(is_likely_secret(&fake_pg_url));
        assert!(is_likely_secret(
            "OPENAI_API_KEY=sk-1234567890abcdef1234567890"
        ));
        assert!(is_likely_secret("export DB_PASSWORD=\"superSecret99!\""));
    }

    #[test]
    fn test_detects_high_entropy_passwords() {
        assert!(is_likely_secret(
            "T#hN}5Hws!d(K:fr0}MfGZ9.Ih4s]c_;Fd&qP|=q^C,<eSTHqk:RV0nsxe[zthvk"
        ));
        assert!(is_likely_secret("K9#mP2$vL8@qR4!x"));
    }

    #[test]
    fn test_avoids_false_positives() {
        assert!(!is_likely_secret("https://github.com/BrunoO/clipboard"));
        assert!(!is_likely_secret("/Users/bruno/Documents/notes.txt"));
        assert!(!is_likely_secret("#ff8800"));
        assert!(!is_likely_secret("550e8400-e29b-41d4-a716-446655440000"));
        assert!(!is_likely_secret("myCamelCaseVariableName123"));
        assert!(!is_likely_secret(
            "Hello, this is a normal sentence copied from an email."
        ));
        assert!(!is_likely_secret("API_KEY=<your-api-key>"));
        assert!(!is_likely_secret("fn main() { println!(\"hello\"); }"));
    }

    #[test]
    fn test_avoids_flagging_windows_paths() {
        // Windows paths in all common spellings must not be classified as secrets.
        assert!(!is_likely_secret(r"C:\Users\bruno\Documents\notes.txt"));
        assert!(!is_likely_secret(r"C:\Windows\System32\drivers\etc\hosts"));
        assert!(!is_likely_secret("C:/Users/bruno/AppData/Local/Temp/x7k2"));
        assert!(!is_likely_secret("C:/Temp/x7k2/config.json"));
        assert!(!is_likely_secret(r"\\fileserver\share\reports\q3.xlsx"));
        assert!(!is_likely_secret(r"src\lib\main.rs"));
        assert!(!is_likely_secret(r"dir\sub1\file.txt"));
        assert!(!is_likely_secret(r"dir\file1.txt"));
        assert!(!is_likely_secret(r"C:/Users/bruno\Documents/mixed.txt"));
    }

    #[test]
    fn test_still_detects_backslash_containing_passwords() {
        // A high-entropy password that merely contains a backslash (and no
        // path-like name.ext tail) must still be classified as a secret.
        let pw = "K9#mP2$vL8@qR4!x\\Yw7Zn";
        assert!(is_likely_secret(pw));
    }

    #[test]
    fn test_detects_large_env_and_mixed_lines() {
        use std::fmt::Write;
        let mut env_block = String::from("not an env = line with spaces\n");
        for i in 0..15 {
            let _ = writeln!(env_block, "APP_SETTING_{i}=normal_value_{i}");
        }
        env_block.push_str("DATABASE_PASSWORD=\"MyProdPass2026!\"\n");
        assert!(is_likely_secret(&env_block));
    }

    #[test]
    fn test_detects_inline_tokens_and_large_payloads() {
        let curl = r#"curl -H "Authorization: Bearer eyJhbGciOiJIUzI1NiIsInR5cCI6IkpXVCJ9.abc" https://api.example.com"#;
        assert!(is_likely_secret(curl));

        let json = format!(
            "{{\"token\": \"{}\"}}",
            ["ghp", "1234567890abcdef1234567890abcdef1234"].join("_")
        );
        assert!(is_likely_secret(&json));

        // > 8192 bytes payload containing a private key block
        let mut large = "x".repeat(9000);
        large.push_str("\n-----BEGIN PRIVATE KEY-----\nabc\n-----END PRIVATE KEY-----\n");
        assert!(is_likely_secret(&large));
    }

    #[test]
    fn test_does_not_flag_email_addresses_as_secrets() {
        assert!(!is_likely_secret("First.Last12@company.com"));
        assert!(!is_likely_secret(
            "Bruno.Orsier+work99@sub.example-domain.co.uk"
        ));
        assert!(!is_likely_secret("admin_01-ops@internal-mail.org"));
        assert!(!is_likely_secret("Support.Team_2026@acme.io"));
    }

    #[test]
    fn test_still_detects_passwords_containing_at_sign() {
        assert!(is_likely_secret("K9#mP2$vL8@qR4.x!"));
        assert!(is_likely_secret("My.P@ssw0rd!2026"));
        assert!(is_likely_secret("Ab9$Xy2@Zw7.12"));
    }
}
