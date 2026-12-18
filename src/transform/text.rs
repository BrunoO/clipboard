//! General text, line, case, JSON, Base64, URL, and shell-path transformations.

use super::ai::format_count;
use super::{TransformError, TransformOutput};

/// Joins single newlines within paragraphs while preserving paragraph breaks (`\n\n`).
pub(crate) fn unwrap_lines(input: &str) -> String {
    let normalized = input.replace("\r\n", "\n").replace('\r', "\n");
    let paragraphs = normalized.split("\n\n");
    let mut out_paragraphs = Vec::new();

    for p in paragraphs {
        let lines: Vec<&str> = p.lines().map(str::trim).filter(|l| !l.is_empty()).collect();
        if lines.is_empty() {
            continue;
        }
        let mut joined = String::new();
        for (i, line) in lines.iter().enumerate() {
            if i > 0 {
                if joined.ends_with('-') && !joined.ends_with(" -") {
                    joined.pop(); // Remove hyphen from split word
                } else {
                    joined.push(' ');
                }
            }
            joined.push_str(line);
        }
        out_paragraphs.push(joined);
    }

    out_paragraphs.join("\n\n")
}

/// Collapses runs of whitespace and newlines into a single line.
pub(crate) fn collapse_whitespace(input: &str) -> String {
    input.split_whitespace().collect::<Vec<_>>().join(" ")
}

/// Sorts lines alphabetically case-insensitively.
pub(super) fn sort_lines_asc(input: &str) -> String {
    let mut lines: Vec<&str> = input.lines().collect();
    lines.sort_by_key(|a| a.to_lowercase());
    lines.join("\n")
}

/// Sorts lines reverse-alphabetically, case-insensitively, keeping equal-key lines stable.
pub(super) fn sort_lines_desc(input: &str) -> String {
    let mut lines: Vec<&str> = input.lines().collect();
    lines.sort_by_key(|a| std::cmp::Reverse(a.to_lowercase()));
    lines.join("\n")
}

/// Reverses the order of lines while preserving each line's content.
pub(super) fn reverse_lines(input: &str) -> String {
    let mut lines: Vec<&str> = input.lines().collect();
    lines.reverse();
    lines.join("\n")
}

const fn is_horizontal_whitespace(c: char) -> bool {
    c.is_whitespace() && !matches!(c, '\n' | '\r')
}

/// Trims leading/trailing horizontal whitespace per line while preserving line endings.
pub(super) fn trim_each_line(input: &str) -> String {
    let mut out = String::with_capacity(input.len());
    for chunk in input.split_inclusive('\n') {
        if let Some(line) = chunk.strip_suffix("\r\n") {
            out.push_str(line.trim_matches(is_horizontal_whitespace));
            out.push_str("\r\n");
        } else if let Some(line) = chunk.strip_suffix('\n') {
            out.push_str(line.trim_matches(is_horizontal_whitespace));
            out.push('\n');
        } else {
            out.push_str(chunk.trim_matches(is_horizontal_whitespace));
        }
    }
    out
}

const fn is_smart_quote(c: char) -> bool {
    matches!(c, '“' | '”' | '„' | '«' | '»' | '‘' | '’' | '‚')
}

pub(super) fn has_smart_quotes(text: &str) -> bool {
    text.chars().any(is_smart_quote)
}

/// Converts typographic curly quotes and guillemets into plain ASCII quotes.
pub(super) fn straighten_quotes(input: &str) -> String {
    input
        .chars()
        .map(|c| match c {
            '“' | '”' | '„' | '«' | '»' => '"',
            '‘' | '’' | '‚' => '\'',
            other => other,
        })
        .collect()
}

/// Deduplicates lines preserving their first occurrence.
pub(super) fn deduplicate_lines(input: &str) -> String {
    let mut seen = std::collections::HashSet::new();
    let mut out = Vec::new();
    for line in input.lines() {
        if seen.insert(line) {
            out.push(line);
        }
    }
    out.join("\n")
}

/// Removes blank or whitespace-only lines.
pub(super) fn remove_empty_lines(input: &str) -> String {
    input
        .lines()
        .filter(|line| !line.trim().is_empty())
        .collect::<Vec<_>>()
        .join("\n")
}

/// Joins non-empty trimmed lines with the given separator.
fn join_non_empty_lines(input: &str, separator: &str) -> String {
    input
        .lines()
        .map(str::trim)
        .filter(|line| !line.is_empty())
        .collect::<Vec<_>>()
        .join(separator)
}

/// Joins non-empty lines with a comma delimiter.
pub(super) fn join_with_comma(input: &str) -> String {
    join_non_empty_lines(input, ", ")
}

/// Joins non-empty lines with a semicolon delimiter.
pub(super) fn join_with_semicolon(input: &str) -> String {
    join_non_empty_lines(input, "; ")
}

/// Minifies JSON payload into a single line.
pub(super) fn json_minify(input: &str) -> Result<String, TransformError> {
    let val: serde_json::Value =
        serde_json::from_str(input).map_err(|_| TransformError::InvalidJson)?;
    serde_json::to_string(&val).map_err(|e| TransformError::ExecutionFailed(e.to_string()))
}

/// Strips query parameters associated with web tracking.
pub(super) fn strip_url_tracking_params(input: &str) -> Result<String, TransformError> {
    let trimmed = input.trim();
    let mut url = url::Url::parse(trimmed).map_err(|_| TransformError::InvalidUrl)?;
    if !url.has_host() {
        return Err(TransformError::InvalidUrl);
    }

    let tracking_keys: [&str; 12] = [
        "fbclid", "gclid", "mc_eid", "igshid", "ref", "msclkid", "twclid", "_ga", "_gl", "dclid",
        "s_kwcid", "yclid",
    ];

    let pairs: Vec<(String, String)> = url
        .query_pairs()
        .filter(|(k, _)| {
            let key = k.to_ascii_lowercase();
            !key.starts_with("utm_") && !tracking_keys.contains(&key.as_str())
        })
        .map(|(k, v)| (k.into_owned(), v.into_owned()))
        .collect();

    if pairs.is_empty() {
        url.set_query(None);
    } else {
        url.query_pairs_mut().clear().extend_pairs(pairs).finish();
    }

    Ok(url.to_string())
}

const BASE64_CHARS: &[u8; 64] = b"ABCDEFGHIJKLMNOPQRSTUVWXYZabcdefghijklmnopqrstuvwxyz0123456789+/";

/// Encodes binary bytes as standard Base64 with padding.
pub(super) fn base64_encode(input: &[u8]) -> String {
    let mut out = String::with_capacity(input.len().div_ceil(3) * 4);
    let (chunks, remainder) = input.as_chunks::<3>();
    for chunk in chunks {
        let n = ((u32::from(chunk[0])) << 16) | ((u32::from(chunk[1])) << 8) | u32::from(chunk[2]);
        out.push(BASE64_CHARS[((n >> 18) & 63) as usize] as char);
        out.push(BASE64_CHARS[((n >> 12) & 63) as usize] as char);
        out.push(BASE64_CHARS[((n >> 6) & 63) as usize] as char);
        out.push(BASE64_CHARS[(n & 63) as usize] as char);
    }
    if remainder.len() == 1 {
        let n = (u32::from(remainder[0])) << 16;
        out.push(BASE64_CHARS[((n >> 18) & 63) as usize] as char);
        out.push(BASE64_CHARS[((n >> 12) & 63) as usize] as char);
        out.push('=');
        out.push('=');
    } else if remainder.len() == 2 {
        let n = ((u32::from(remainder[0])) << 16) | ((u32::from(remainder[1])) << 8);
        out.push(BASE64_CHARS[((n >> 18) & 63) as usize] as char);
        out.push(BASE64_CHARS[((n >> 12) & 63) as usize] as char);
        out.push(BASE64_CHARS[((n >> 6) & 63) as usize] as char);
        out.push('=');
    }
    out
}

fn decode_base64_char(c: u8) -> Result<u32, TransformError> {
    match c {
        b'A'..=b'Z' => Ok(u32::from(c - b'A')),
        b'a'..=b'z' => Ok(u32::from(c - b'a' + 26)),
        b'0'..=b'9' => Ok(u32::from(c - b'0' + 52)),
        b'+' => Ok(62),
        b'/' => Ok(63),
        _ => Err(TransformError::InvalidBase64),
    }
}

/// Decodes standard Base64 string into bytes.
pub(super) fn base64_decode(input: &str) -> Result<Vec<u8>, TransformError> {
    let clean: String = input.chars().filter(|c| !c.is_whitespace()).collect();
    if !clean.len().is_multiple_of(4) || clean.is_empty() {
        return Err(TransformError::InvalidBase64);
    }

    let mut out = Vec::with_capacity(clean.len() * 3 / 4);
    let bytes = clean.as_bytes();
    let (chunks, _) = bytes.as_chunks::<4>();

    for chunk in chunks {
        let c0 = decode_base64_char(chunk[0])?;
        let c1 = decode_base64_char(chunk[1])?;

        if chunk[2] == b'=' {
            if chunk[3] != b'=' {
                return Err(TransformError::InvalidBase64);
            }
            let n = (c0 << 18) | (c1 << 12);
            out.push(((n >> 16) & 0xFF) as u8);
        } else if chunk[3] == b'=' {
            let c2 = decode_base64_char(chunk[2])?;
            let n = (c0 << 18) | (c1 << 12) | (c2 << 6);
            out.push(((n >> 16) & 0xFF) as u8);
            out.push(((n >> 8) & 0xFF) as u8);
        } else {
            let c2 = decode_base64_char(chunk[2])?;
            let c3 = decode_base64_char(chunk[3])?;
            let n = (c0 << 18) | (c1 << 12) | (c2 << 6) | c3;
            out.push(((n >> 16) & 0xFF) as u8);
            out.push(((n >> 8) & 0xFF) as u8);
            out.push((n & 0xFF) as u8);
        }
    }

    Ok(out)
}

/// Splits text into word tokens across `camelCase`, `snake_case`, `kebab-case`, or whitespace boundaries.
fn split_words(input: &str) -> Vec<String> {
    let mut words = Vec::new();
    let mut current = String::new();
    let chars: Vec<char> = input.chars().collect();
    let len = chars.len();

    for i in 0..len {
        let ch = chars[i];
        if ch.is_alphanumeric() {
            if !current.is_empty() {
                let prev = chars[i - 1];
                let camel_transition =
                    (prev.is_lowercase() || prev.is_ascii_digit()) && ch.is_uppercase();
                let acronym_transition = prev.is_uppercase()
                    && ch.is_uppercase()
                    && i + 1 < len
                    && chars[i + 1].is_lowercase();

                if camel_transition || acronym_transition {
                    words.push(current);
                    current = String::new();
                }
            }
            current.push(ch);
        } else if !current.is_empty() {
            words.push(current);
            current = String::new();
        }
    }

    if !current.is_empty() {
        words.push(current);
    }

    words
}

pub(super) fn to_snake_case(input: &str) -> String {
    let words = split_words(input);
    words
        .into_iter()
        .map(|w| w.to_lowercase())
        .collect::<Vec<_>>()
        .join("_")
}

pub(super) fn to_kebab_case(input: &str) -> String {
    let words = split_words(input);
    words
        .into_iter()
        .map(|w| w.to_lowercase())
        .collect::<Vec<_>>()
        .join("-")
}

pub(super) fn to_camel_case(input: &str) -> String {
    let words = split_words(input);
    let mut s = String::new();
    for (idx, w) in words.into_iter().enumerate() {
        if idx == 0 {
            s.push_str(&w.to_lowercase());
        } else {
            let mut chars = w.chars();
            if let Some(first) = chars.next() {
                s.extend(first.to_uppercase());
                s.extend(chars.map(|c| c.to_ascii_lowercase()));
            }
        }
    }
    s
}

pub(super) fn to_title_case(input: &str) -> String {
    let words = split_words(input);
    let mut s = Vec::new();
    for w in words {
        let mut chars = w.chars();
        if let Some(first) = chars.next() {
            let mut capitalized = String::new();
            capitalized.extend(first.to_uppercase());
            capitalized.extend(chars.map(|c| c.to_ascii_lowercase()));
            s.push(capitalized);
        }
    }
    s.join(" ")
}

pub(super) fn is_json_heuristic(text: &str) -> bool {
    let trimmed = text.trim();
    ((trimmed.starts_with('{') && trimmed.ends_with('}'))
        || (trimmed.starts_with('[') && trimmed.ends_with(']')))
        && serde_json::from_str::<serde_json::Value>(trimmed).is_ok()
}

pub(super) fn is_likely_base64_text(text: &str) -> bool {
    let trimmed = text.trim();
    if trimmed.len() < 4 || !trimmed.len().is_multiple_of(4) {
        return false;
    }
    if !trimmed
        .chars()
        .all(|c| c.is_ascii_alphanumeric() || c == '+' || c == '/' || c == '=')
    {
        return false;
    }
    base64_decode(trimmed).is_ok_and(|bytes| String::from_utf8(bytes).is_ok())
}

pub(super) fn has_tracking_params(text: &str) -> bool {
    let trimmed = text.trim();
    if let Ok(u) = url::Url::parse(trimmed) {
        if u.has_host() && u.query().is_some() {
            return u.query_pairs().any(|(k, _)| {
                let key = k.to_ascii_lowercase();
                key.starts_with("utm_")
                    || matches!(
                        key.as_str(),
                        "fbclid"
                            | "gclid"
                            | "mc_eid"
                            | "igshid"
                            | "ref"
                            | "msclkid"
                            | "twclid"
                            | "_ga"
                            | "_gl"
                            | "dclid"
                            | "s_kwcid"
                            | "yclid"
                    )
            });
        }
    }
    false
}

// ============================================================================
// Shell Path Quoting
// ============================================================================

/// Returns true if every non-empty line in `text` looks like a Unix or Windows file path.
pub(super) fn is_likely_file_path_list(text: &str) -> bool {
    let lines: Vec<&str> = text
        .lines()
        .map(str::trim)
        .filter(|l| !l.is_empty())
        .collect();
    if lines.is_empty() || lines.len() > 200 {
        return false;
    }
    lines.iter().all(|line| is_likely_single_file_path(line))
}

fn is_likely_single_file_path(raw: &str) -> bool {
    let unquoted = strip_outer_shell_quotes(raw);
    let path = unquoted.as_str();
    if path.len() < 2 || path.contains("://") || path.chars().any(char::is_control) {
        return false;
    }

    // Unix absolute: /foo/bar (exclude //comment or / followed by whitespace)
    if let Some(rest) = path.strip_prefix('/') {
        return rest
            .chars()
            .next()
            .is_some_and(|c| !c.is_whitespace() && c != '/');
    }

    // Unix home or relative: ~/..., ./..., ../...
    if let Some(rest) = path
        .strip_prefix("~/")
        .or_else(|| path.strip_prefix("./"))
        .or_else(|| path.strip_prefix("../"))
    {
        return rest.chars().next().is_some_and(|c| !c.is_whitespace());
    }

    // Windows drive path: C:\... or C:/...
    let bytes = path.as_bytes();
    if bytes.len() >= 3
        && bytes[0].is_ascii_alphabetic()
        && bytes[1] == b':'
        && (bytes[2] == b'\\' || bytes[2] == b'/')
    {
        return true;
    }

    // Windows UNC path: \\server\share
    if let Some(rest) = path.strip_prefix("\\\\") {
        if let Some((host, share)) = rest.split_once('\\') {
            return !host.is_empty() && !share.is_empty() && !host.chars().any(char::is_whitespace);
        }
    }

    false
}

/// Strips one layer of matching outer quotes (`"..."`, `'...'`, or POSIX `~/'...'`) so quoting is idempotent.
fn strip_outer_shell_quotes(raw: &str) -> String {
    let trimmed = raw.trim();
    if let Some(rest) = trimmed.strip_prefix("~/") {
        if let Some(inner) = rest.strip_prefix('\'').and_then(|s| s.strip_suffix('\'')) {
            return format!("~/{}", inner.replace("'\\''", "'"));
        }
    }
    if trimmed.len() >= 2 {
        if let Some(inner) = trimmed
            .strip_prefix('\'')
            .and_then(|s| s.strip_suffix('\''))
        {
            return inner.replace("'\\''", "'");
        }
        if let Some(inner) = trimmed.strip_prefix('"').and_then(|s| s.strip_suffix('"')) {
            return inner.replace("\"\"", "\"");
        }
    }
    trimmed.to_string()
}

/// Quotes one or more newline-separated file paths for the given shell style.
/// Multiple paths are joined with spaces so pasting into a terminal never executes intermediate lines.
pub(super) fn quote_paths_for_shell_detailed(
    input: &str,
    style: crate::platform::ShellPathStyle,
) -> TransformOutput {
    let quoted: Vec<String> = input
        .lines()
        .map(str::trim)
        .filter(|l| !l.is_empty())
        .map(|line| {
            let clean = strip_outer_shell_quotes(line);
            quote_single_path(&clean, style)
        })
        .collect();

    let style_label = match style {
        crate::platform::ShellPathStyle::Posix => "POSIX",
        crate::platform::ShellPathStyle::Windows => "Windows",
    };

    let summary = if quoted.len() > 1 {
        Some(format!(
            "{style_label} · {}",
            format_count(quoted.len(), "path", "paths")
        ))
    } else {
        Some(style_label.to_string())
    };

    TransformOutput {
        text: quoted.join(" "),
        summary,
    }
}

fn quote_single_path(path: &str, style: crate::platform::ShellPathStyle) -> String {
    match style {
        crate::platform::ShellPathStyle::Posix => path.strip_prefix("~/").map_or_else(
            || format!("'{}'", path.replace('\'', "'\\''")),
            |rest| format!("~/'{}'", rest.replace('\'', "'\\''")),
        ),
        crate::platform::ShellPathStyle::Windows => {
            format!("\"{}\"", path.replace('"', "\"\""))
        }
    }
}

// ============================================================================
// Delimited Split & SQL IN List
// ============================================================================

fn dominant_list_delimiter(text: &str) -> char {
    let commas = text.matches(',').count();
    let semis = text.matches(';').count();
    if semis > commas {
        ';'
    } else {
        ','
    }
}

/// Returns true if `text` is a single-line comma- or semicolon-delimited list with at least 2 items.
pub(super) fn is_splittable_delimited_list(text: &str) -> bool {
    let trimmed = text.trim();
    if trimmed.is_empty()
        || trimmed.contains('\n')
        || trimmed.contains('\r')
        || trimmed.contains("://")
        || is_json_heuristic(trimmed)
    {
        return false;
    }
    if !trimmed.contains(',') && !trimmed.contains(';') {
        return false;
    }
    let delim = dominant_list_delimiter(trimmed);
    trimmed
        .split(delim)
        .map(str::trim)
        .filter(|item| !item.is_empty())
        .count()
        >= 2
}

/// Splits a comma- or semicolon-delimited single-line list into one trimmed item per line.
pub(super) fn split_to_lines_detailed(input: &str) -> TransformOutput {
    let delim = dominant_list_delimiter(input);
    let items: Vec<&str> = input
        .split(delim)
        .map(str::trim)
        .filter(|item| !item.is_empty())
        .collect();
    let count = items.len();
    TransformOutput {
        text: items.join("\n"),
        summary: Some(format_count(count, "line", "lines")),
    }
}

/// Returns true when `s` is a plain SQL numeric literal without leading zeros (so IDs like `007` stay quoted).
fn is_plain_sql_number(s: &str) -> bool {
    let unsigned = s.strip_prefix('-').unwrap_or(s);
    if unsigned.is_empty() {
        return false;
    }
    let (int_part, frac_part) = match unsigned.split_once('.') {
        Some((i, f)) => (i, Some(f)),
        None => (unsigned, None),
    };
    if int_part.is_empty() || !int_part.bytes().all(|b| b.is_ascii_digit()) {
        return false;
    }
    if int_part.len() > 1 && int_part.starts_with('0') {
        return false;
    }
    if let Some(frac) = frac_part {
        if frac.is_empty() || !frac.bytes().all(|b| b.is_ascii_digit()) {
            return false;
        }
    }
    true
}

/// Formats a list of values as a SQL `('a', 'b', 'c')` or numeric `(1, 2, 3)` `IN` clause tuple.
pub(super) fn list_to_sql_in_detailed(input: &str) -> Result<TransformOutput, TransformError> {
    let items = super::excel::parse_list_items(input).ok_or(TransformError::InvalidTable)?;
    let count = items.len();
    let all_numeric = items.iter().all(|item| is_plain_sql_number(item));
    let (text, mode) = if all_numeric {
        (format!("({})", items.join(", ")), "numeric")
    } else {
        let quoted: Vec<String> = items
            .iter()
            .map(|item| format!("'{}'", item.replace('\'', "''")))
            .collect();
        (format!("({})", quoted.join(", ")), "quoted")
    };
    Ok(TransformOutput {
        text,
        summary: Some(format!(
            "{} ({mode})",
            format_count(count, "value", "values")
        )),
    })
}

// ============================================================================
// JSON String Escape / Unescape
// ============================================================================

/// Returns true if `text` contains characters that require escaping inside a JSON string literal.
pub(super) fn needs_json_escaping(text: &str) -> bool {
    text.chars()
        .any(|c| matches!(c, '\n' | '\r' | '\t' | '"' | '\\') || (c as u32) < 0x20)
}

/// Escapes `input` for embedding inside a JSON string (without outer quotes).
pub(super) fn json_escape_string(input: &str) -> Result<String, TransformError> {
    let serialized =
        serde_json::to_string(input).map_err(|e| TransformError::ExecutionFailed(e.to_string()))?;
    Ok(serialized[1..serialized.len() - 1].to_string())
}

/// Unescapes a JSON string literal (either wrapped in `"..."` or bare escaped content).
pub(super) fn json_unescape_string(input: &str) -> Result<String, TransformError> {
    let trimmed = input.trim();
    if trimmed.len() >= 2 && trimmed.starts_with('"') && trimmed.ends_with('"') {
        serde_json::from_str::<String>(trimmed).map_err(|_| TransformError::InvalidJson)
    } else {
        let wrapped = format!("\"{input}\"");
        serde_json::from_str::<String>(&wrapped).map_err(|_| TransformError::InvalidJson)
    }
}

/// Returns true if `text` contains valid JSON escape sequences that decode to a different string.
pub(super) fn is_likely_json_escaped_string(text: &str) -> bool {
    if !text.contains('\\') || is_json_heuristic(text) {
        return false;
    }
    json_unescape_string(text).is_ok_and(|decoded| decoded != text)
}

// ============================================================================
// URL & Email Extraction
// ============================================================================

fn parse_http_url(raw: &str) -> Option<url::Url> {
    let parsed = url::Url::parse(raw).ok()?;
    (matches!(parsed.scheme(), "http" | "https") && parsed.has_host()).then_some(parsed)
}

fn trim_url_trailing_punctuation(mut candidate: &str) -> &str {
    while let Some(last) = candidate.chars().next_back() {
        let should_trim = match last {
            '.' | ',' | ';' | ':' | '!' | '?' => true,
            ')' => candidate.matches('(').count() < candidate.matches(')').count(),
            ']' => candidate.matches('[').count() < candidate.matches(']').count(),
            '}' => candidate.matches('{').count() < candidate.matches('}').count(),
            _ => false,
        };
        if !should_trim {
            break;
        }
        let new_len = candidate.len() - last.len_utf8();
        candidate = &candidate[..new_len];
    }
    candidate
}

fn extract_urls(input: &str) -> Vec<String> {
    let mut urls = Vec::new();
    let bytes = input.as_bytes();
    let mut cursor = 0;
    while cursor < input.len() {
        let rest = &bytes[cursor..];
        let scheme_len = if rest.len() >= 8 && rest[..8].eq_ignore_ascii_case(b"https://") {
            Some(8)
        } else if rest.len() >= 7 && rest[..7].eq_ignore_ascii_case(b"http://") {
            Some(7)
        } else {
            None
        };
        if let Some(scheme_len) = scheme_len {
            let boundary_ok = cursor == 0
                || input[..cursor]
                    .chars()
                    .next_back()
                    .is_some_and(|c| !c.is_ascii_alphanumeric() && c != '_');
            if boundary_ok {
                let start = cursor;
                let mut end = cursor + scheme_len;
                while end < input.len() {
                    let ch = input[end..].chars().next().unwrap_or('\0');
                    if ch.is_whitespace() || ch.is_control() || matches!(ch, '"' | '\'' | '<' | '>')
                    {
                        break;
                    }
                    end += ch.len_utf8();
                }
                let candidate = trim_url_trailing_punctuation(&input[start..end]);
                if parse_http_url(candidate).is_some() {
                    urls.push(candidate.to_string());
                    cursor = end;
                    continue;
                }
            }
        }
        cursor += input[cursor..].chars().next().map_or(1, char::len_utf8);
    }
    urls
}

/// Returns true when text contains at least one extractable URL and is not just a bare URL.
pub(super) fn is_extractable_url_text(text: &str) -> bool {
    let urls = extract_urls(text);
    if urls.is_empty() {
        return false;
    }
    !(urls.len() == 1 && urls[0] == text.trim())
}

/// Extracts all valid `http`/`https` URLs from free-form text, one per line.
pub(super) fn extract_urls_detailed(input: &str) -> TransformOutput {
    let urls = extract_urls(input);
    let count = urls.len();
    TransformOutput {
        text: urls.join("\n"),
        summary: Some(format_count(count, "URL", "URLs")),
    }
}

const fn is_email_local_char(c: char) -> bool {
    c.is_ascii_alphanumeric() || matches!(c, '.' | '_' | '%' | '+' | '-')
}

const fn is_email_domain_char(c: char) -> bool {
    c.is_ascii_alphanumeric() || matches!(c, '.' | '-')
}

fn is_valid_email(candidate: &str) -> bool {
    let Some((local, domain)) = candidate.split_once('@') else {
        return false;
    };
    if local.is_empty()
        || local.len() > 64
        || local.starts_with('.')
        || local.ends_with('.')
        || local.contains("..")
    {
        return false;
    }
    if domain.is_empty() || domain.len() > 253 || domain.contains("..") {
        return false;
    }
    let mut labels = domain.split('.');
    let last_label = domain.rsplit('.').next().unwrap_or_default();
    if domain.split('.').count() < 2
        || last_label.len() < 2
        || !last_label.chars().all(|c| c.is_ascii_alphabetic())
    {
        return false;
    }
    labels.all(|label| {
        !label.is_empty()
            && label.len() <= 63
            && !label.starts_with('-')
            && !label.ends_with('-')
            && label.chars().all(|c| c.is_ascii_alphanumeric() || c == '-')
    })
}

fn extract_emails(input: &str) -> Vec<String> {
    let mut emails = Vec::new();
    for (idx, ch) in input.char_indices() {
        if ch != '@' {
            continue;
        }
        let mut start = idx;
        while start > 0 {
            let prev = input[..start].chars().next_back().unwrap_or('\0');
            if is_email_local_char(prev) {
                start -= prev.len_utf8();
            } else {
                break;
            }
        }
        let mut end = idx + ch.len_utf8();
        while end < input.len() {
            let next = input[end..].chars().next().unwrap_or('\0');
            if is_email_domain_char(next) {
                end += next.len_utf8();
            } else {
                break;
            }
        }
        let domain = input[idx + ch.len_utf8()..end].trim_end_matches('.');
        let candidate = &input[start..idx + ch.len_utf8() + domain.len()];
        if start < idx && is_valid_email(candidate) {
            emails.push(candidate.to_string());
        }
    }
    emails
}

/// Returns true when text contains at least one extractable email and is not just a bare email.
pub(super) fn is_extractable_email_text(text: &str) -> bool {
    let emails = extract_emails(text);
    if emails.is_empty() {
        return false;
    }
    !(emails.len() == 1 && emails[0] == text.trim())
}

/// Extracts all valid email addresses from free-form text, one per line.
pub(super) fn extract_emails_detailed(input: &str) -> TransformOutput {
    let emails = extract_emails(input);
    let count = emails.len();
    TransformOutput {
        text: emails.join("\n"),
        summary: Some(format_count(count, "email", "emails")),
    }
}

// ============================================================================
// URL Percent-Encode / Percent-Decode
// ============================================================================

const HEX_UPPER: &[u8; 16] = b"0123456789ABCDEF";

/// Percent-encodes UTF-8 bytes per RFC 3986 (leaving `A-Za-z0-9-_.~` unencoded).
pub(super) fn url_encode(input: &str) -> String {
    let mut out = String::with_capacity(input.len());
    for &b in input.as_bytes() {
        if b.is_ascii_alphanumeric() || matches!(b, b'-' | b'_' | b'.' | b'~') {
            out.push(b as char);
        } else {
            out.push('%');
            out.push(HEX_UPPER[(b >> 4) as usize] as char);
            out.push(HEX_UPPER[(b & 0x0F) as usize] as char);
        }
    }
    out
}

const fn hex_nibble(b: u8) -> Option<u8> {
    match b {
        b'0'..=b'9' => Some(b - b'0'),
        b'a'..=b'f' => Some(b - b'a' + 10),
        b'A'..=b'F' => Some(b - b'A' + 10),
        _ => None,
    }
}

/// Percent-decodes `%XX` sequences in `input` into a UTF-8 string.
pub(super) fn url_decode(input: &str) -> Result<String, TransformError> {
    let bytes = input.as_bytes();
    let mut out = Vec::with_capacity(bytes.len());
    let mut i = 0;
    while i < bytes.len() {
        if bytes[i] == b'%' {
            if i + 2 >= bytes.len() {
                return Err(TransformError::InvalidUrl);
            }
            let hi = hex_nibble(bytes[i + 1]).ok_or(TransformError::InvalidUrl)?;
            let lo = hex_nibble(bytes[i + 2]).ok_or(TransformError::InvalidUrl)?;
            out.push((hi << 4) | lo);
            i += 3;
        } else {
            out.push(bytes[i]);
            i += 1;
        }
    }
    String::from_utf8(out).map_err(|_| TransformError::InvalidUtf8)
}

/// Returns true if `text` contains at least one `%HH` triplet and percent-decodes cleanly.
pub(super) fn is_likely_url_encoded(text: &str) -> bool {
    let bytes = text.as_bytes();
    let has_triplet = bytes
        .windows(3)
        .any(|w| w[0] == b'%' && w[1].is_ascii_hexdigit() && w[2].is_ascii_hexdigit());
    has_triplet && url_decode(text).is_ok_and(|decoded| decoded != text)
}

// ============================================================================
// Unix Timestamp <-> ISO-8601 Date
// ============================================================================

fn parse_unix_timestamp(text: &str) -> Option<(jiff::Timestamp, &'static str)> {
    let trimmed = text.trim();
    if !trimmed.bytes().all(|b| b.is_ascii_digit()) || trimmed.starts_with('0') {
        return None;
    }
    let val: i64 = trimmed.parse().ok()?;
    match trimmed.len() {
        10 => jiff::Timestamp::from_second(val)
            .ok()
            .map(|ts| (ts, "UTC (from seconds)")),
        13 => jiff::Timestamp::from_millisecond(val)
            .ok()
            .map(|ts| (ts, "UTC (from milliseconds)")),
        16 => jiff::Timestamp::from_microsecond(val)
            .ok()
            .map(|ts| (ts, "UTC (from microseconds)")),
        _ => None,
    }
}

/// Returns true if `text` is a 10-digit (s), 13-digit (ms), or 16-digit (µs) Unix epoch timestamp.
pub(super) fn is_unix_timestamp(text: &str) -> bool {
    parse_unix_timestamp(text).is_some()
}

/// Converts a Unix epoch timestamp (s / ms / µs) to an ISO-8601 UTC string.
pub(super) fn unix_timestamp_to_iso_detailed(
    input: &str,
) -> Result<TransformOutput, TransformError> {
    let (ts, unit) = parse_unix_timestamp(input).ok_or(TransformError::InvalidTimestamp)?;
    Ok(TransformOutput {
        text: ts.to_string(),
        summary: Some(unit.to_string()),
    })
}

fn parse_iso_to_timestamp(text: &str) -> Option<(jiff::Timestamp, &'static str)> {
    let trimmed = text.trim();
    let bytes = trimmed.as_bytes();
    if bytes.len() < 10 || bytes.len() > 40 || bytes[4] != b'-' || bytes[7] != b'-' {
        return None;
    }
    if let Ok(ts) = trimmed.parse::<jiff::Timestamp>() {
        return Some((ts, "Unix seconds"));
    }
    if let Ok(zoned) = trimmed.parse::<jiff::ZonedDateTime>() {
        return Some((zoned.timestamp(), "Unix seconds"));
    }
    if let Ok(dt) = trimmed.parse::<jiff::civil::DateTime>() {
        return jiff::tz::Offset::UTC
            .to_timestamp(dt)
            .ok()
            .map(|ts| (ts, "Unix seconds (UTC)"));
    }
    if let Ok(date) = trimmed.parse::<jiff::civil::Date>() {
        return jiff::tz::Offset::UTC
            .to_timestamp(date.at(0, 0, 0, 0))
            .ok()
            .map(|ts| (ts, "Unix seconds (00:00 UTC)"));
    }
    None
}

/// Returns true if `text` is an ISO-8601 date (`YYYY-MM-DD`) or timestamp.
pub(super) fn is_iso_timestamp_or_date(text: &str) -> bool {
    parse_iso_to_timestamp(text).is_some()
}

/// Converts an ISO-8601 date or timestamp to Unix epoch seconds.
pub(super) fn iso_to_unix_timestamp_detailed(
    input: &str,
) -> Result<TransformOutput, TransformError> {
    let (ts, unit) = parse_iso_to_timestamp(input).ok_or(TransformError::InvalidTimestamp)?;
    Ok(TransformOutput {
        text: ts.as_second().to_string(),
        summary: Some(unit.to_string()),
    })
}

// ============================================================================
// Additional Case Conversions
// ============================================================================

/// Converts text or identifiers to `PascalCase`.
pub(super) fn to_pascal_case(input: &str) -> String {
    let words = split_words(input);
    let mut out = String::new();
    for w in words {
        let mut chars = w.chars();
        if let Some(first) = chars.next() {
            out.extend(first.to_uppercase());
            out.extend(chars.map(|c| c.to_ascii_lowercase()));
        }
    }
    out
}

/// Converts text or identifiers to `SCREAMING_SNAKE_CASE`.
pub(super) fn to_screaming_snake_case(input: &str) -> String {
    split_words(input)
        .into_iter()
        .map(|w| w.to_uppercase())
        .collect::<Vec<_>>()
        .join("_")
}

/// Converts text to `Sentence case`, capitalizing the first letter after sentence boundaries or newlines.
pub(super) fn to_sentence_case(input: &str) -> String {
    let mut out = String::with_capacity(input.len());
    let mut capitalize_next = true;
    for ch in input.chars() {
        if ch.is_alphabetic() {
            if capitalize_next {
                out.extend(ch.to_uppercase());
                capitalize_next = false;
            } else {
                out.extend(ch.to_lowercase());
            }
        } else {
            out.push(ch);
            if matches!(ch, '.' | '!' | '?' | '\n') {
                capitalize_next = true;
            }
        }
    }
    out
}

// ============================================================================
// HTML Entity Encode / Decode, JSON Key Sorting & SHA-256
// ============================================================================

/// Returns true if `text` contains HTML special characters (`&`, `<`, `>`, `"`, `'`).
pub(super) fn needs_html_encoding(text: &str) -> bool {
    text.chars()
        .any(|c| matches!(c, '&' | '<' | '>' | '"' | '\''))
}

/// Encodes HTML special characters (`&`, `<`, `>`, `"`, `'`) into named/numeric entities.
pub(super) fn html_encode(input: &str) -> String {
    let mut out = String::with_capacity(input.len());
    for ch in input.chars() {
        match ch {
            '&' => out.push_str("&amp;"),
            '<' => out.push_str("&lt;"),
            '>' => out.push_str("&gt;"),
            '"' => out.push_str("&quot;"),
            '\'' => out.push_str("&#39;"),
            _ => out.push(ch),
        }
    }
    out
}

/// Returns true if `text` contains at least one recognized HTML entity that decodes cleanly.
pub(super) fn has_html_entities(text: &str) -> bool {
    text.contains('&') && super::cleanup::decode_html_entities(text) != text
}

fn sort_json_value_keys(value: serde_json::Value) -> serde_json::Value {
    match value {
        serde_json::Value::Object(map) => {
            let mut entries: Vec<(String, serde_json::Value)> = map
                .into_iter()
                .map(|(k, v)| (k, sort_json_value_keys(v)))
                .collect();
            entries.sort_by(|a, b| a.0.cmp(&b.0));
            let mut sorted = serde_json::Map::with_capacity(entries.len());
            for (k, v) in entries {
                sorted.insert(k, v);
            }
            serde_json::Value::Object(sorted)
        }
        serde_json::Value::Array(items) => {
            serde_json::Value::Array(items.into_iter().map(sort_json_value_keys).collect())
        }
        other => other,
    }
}

/// Recursively sorts all object keys alphabetically and formats JSON with 2-space indentation.
pub(super) fn json_sort_keys(input: &str) -> Result<String, TransformError> {
    let value: serde_json::Value =
        serde_json::from_str(input).map_err(|_| TransformError::InvalidJson)?;
    let sorted = sort_json_value_keys(value);
    serde_json::to_string_pretty(&sorted)
        .map_err(|e| TransformError::ExecutionFailed(e.to_string()))
}

const HEX_LOWER: &[u8; 16] = b"0123456789abcdef";

/// Computes the lowercase hexadecimal SHA-256 digest of `input`.
pub(super) fn sha256_hex(input: &str) -> String {
    use sha2::Digest as _;
    let digest = sha2::Sha256::digest(input.as_bytes());
    let mut out = String::with_capacity(64);
    for byte in digest {
        out.push(HEX_LOWER[(byte >> 4) as usize] as char);
        out.push(HEX_LOWER[(byte & 0x0F) as usize] as char);
    }
    out
}
