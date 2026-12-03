//! Source-formatting stripping (ANSI, HTML, Markdown, invisible chars) and preview formatting.

use crate::db::{ClipboardItem, ItemKind};

/// Strips all source formatting from text, returning clean plain text.
#[must_use]
pub(crate) fn strip_source_formatting(input: &str) -> String {
    let s1 = strip_ansi(input);
    let s2 = strip_invisible_and_normalize_newlines(&s1);
    let s3 = strip_html_tags(&s2);
    let s4 = decode_html_entities(&s3);
    let s5 = strip_markdown(&s4);
    normalize_whitespace(&s5)
}

/// Fast predicate checking whether `item` contains strippable source formatting.
#[must_use]
pub(crate) fn has_strippable_formatting(item: &ClipboardItem) -> bool {
    if item.kind == ItemKind::Image {
        return false;
    }

    let text = &item.content;
    let has_candidate_chars = text.chars().any(|c| {
        matches!(
            c,
            '\x1b'
                | '\r'
                | '\u{00a0}'
                | '\u{200B}'
                | '\u{200C}'
                | '\u{200D}'
                | '\u{FEFF}'
                | '\u{FE0E}'
                | '\u{FE0F}'
                | '<'
                | '&'
                | '`'
                | '*'
                | '_'
                | '~'
                | '#'
                | '>'
                | '['
        )
    });

    let has_excess_whitespace = text.starts_with(char::is_whitespace)
        || text.ends_with(char::is_whitespace)
        || text.contains("\n\n\n")
        || text.lines().any(|l| l.ends_with(' ') || l.ends_with('\t'));

    if !has_candidate_chars && !has_excess_whitespace {
        return false;
    }

    let stripped = strip_source_formatting(text);
    stripped != *text
}

/// Strips ANSI CSI and OSC escape sequences from `input`.
pub(crate) fn strip_ansi(input: &str) -> String {
    if !input.contains('\x1b') {
        return input.to_string();
    }

    let mut out = String::with_capacity(input.len());
    let mut chars = input.chars().peekable();

    while let Some(ch) = chars.next() {
        if ch == '\x1b' {
            consume_escape_sequence(&mut chars);
        } else {
            out.push(ch);
        }
    }

    out
}

/// Consumes the payload following an ESC byte, if it is a recognized sequence.
fn consume_escape_sequence(chars: &mut std::iter::Peekable<std::str::Chars<'_>>) {
    match chars.peek().copied() {
        Some('[') => consume_csi_sequence(chars),
        Some(']') => consume_osc_sequence(chars),
        Some(c) if c.is_ascii() => {
            chars.next();
        }
        _ => {}
    }
}

/// Consumes CSI parameter bytes (0x20..=0x3F) and the final byte (0x40..=0x7E).
fn consume_csi_sequence(chars: &mut std::iter::Peekable<std::str::Chars<'_>>) {
    chars.next(); // Consume '['
    while let Some(&c) = chars.peek() {
        if matches!(c, ' '..='?') {
            chars.next();
        } else {
            break;
        }
    }
    if let Some(&c) = chars.peek() {
        if matches!(c, '@'..='~') {
            chars.next();
        }
    }
}

/// Consumes an OSC payload terminated by BEL or the ESC `\` string terminator.
fn consume_osc_sequence(chars: &mut std::iter::Peekable<std::str::Chars<'_>>) {
    chars.next(); // Consume ']'
    while let Some(c) = chars.next() {
        if c == '\x07' {
            break;
        }
        if c == '\x1b' && chars.peek() == Some(&'\\') {
            chars.next();
            break;
        }
    }
}

/// Strips zero-width/invisible characters and normalizes CRLF and NBSP.
pub(super) fn strip_invisible_and_normalize_newlines(input: &str) -> String {
    let mut out = String::with_capacity(input.len());
    let mut chars = input.chars().peekable();

    while let Some(ch) = chars.next() {
        match ch {
            '\u{200B}' | '\u{200C}' | '\u{200D}' | '\u{FEFF}' | '\u{FE0E}' | '\u{FE0F}' => {}
            '\u{00A0}' => out.push(' '),
            '\r' => {
                if chars.peek() == Some(&'\n') {
                    chars.next();
                }
                out.push('\n');
            }
            other => out.push(other),
        }
    }

    out
}

/// Strips HTML/XML tags, drops script/style blocks, and converts block tags to newlines.
pub(super) fn strip_html_tags(input: &str) -> String {
    if !input.contains('<') {
        return input.to_string();
    }

    let mut out = String::with_capacity(input.len());
    let chars: Vec<char> = input.chars().collect();
    let len = chars.len();
    let mut i = 0;

    while i < len {
        if chars[i] != '<' {
            out.push(chars[i]);
            i += 1;
            continue;
        }

        let remaining = &chars[i..];
        if starts_with_tag_ignore_case(remaining, "script") {
            i = skip_closed_block(&chars, i, "script", "/script");
            continue;
        }
        if starts_with_tag_ignore_case(remaining, "style") {
            i = skip_closed_block(&chars, i, "style", "/style");
            continue;
        }

        let (tag_content, next_i) = consume_tag_content(&chars, i);
        i = next_i;
        if is_block_tag_content(&tag_content) {
            out.push('\n');
        }
    }

    out
}

/// Skips an opening tag and everything up to and including its closing tag.
fn skip_closed_block(chars: &[char], mut i: usize, open_tag: &str, close_tag: &str) -> usize {
    let len = chars.len();
    i += open_tag.len() + 1; // Skip '<' and the opening tag name.

    while i < len {
        if chars[i] == '<' && starts_with_tag_ignore_case(&chars[i..], close_tag) {
            while i < len && chars[i] != '>' {
                i += 1;
            }
            if i < len {
                i += 1;
            }
            break;
        }
        i += 1;
    }

    i
}

/// Reads a tag body up to its unquoted `>`, returning the body and the next index.
fn consume_tag_content(chars: &[char], mut i: usize) -> (String, usize) {
    let len = chars.len();
    let mut tag_content = String::new();
    let mut in_quotes = None;
    i += 1; // Skip '<'

    while i < len {
        let ch = chars[i];
        if let Some(q) = in_quotes {
            if ch == q {
                in_quotes = None;
            }
        } else if ch == '"' || ch == '\'' {
            in_quotes = Some(ch);
        } else if ch == '>' {
            i += 1;
            break;
        }
        tag_content.push(ch);
        i += 1;
    }

    (tag_content, i)
}

/// Reports whether a raw tag body (e.g. `/div class="x"`) names a block tag.
fn is_block_tag_content(tag_content: &str) -> bool {
    let tag_name = tag_content
        .trim()
        .trim_start_matches('/')
        .split_whitespace()
        .next()
        .unwrap_or("")
        .to_ascii_lowercase();
    is_block_tag(&tag_name)
}

fn starts_with_tag_ignore_case(chars: &[char], tag_name: &str) -> bool {
    if chars.is_empty() || chars[0] != '<' {
        return false;
    }
    let slice = &chars[1..];
    let tag_chars: Vec<char> = tag_name.chars().collect();
    if slice.len() < tag_chars.len() {
        return false;
    }
    for (a, b) in slice.iter().zip(tag_chars.iter()) {
        if !a.eq_ignore_ascii_case(b) {
            return false;
        }
    }
    let next_idx = tag_chars.len();
    if next_idx < slice.len() {
        let next_ch = slice[next_idx];
        next_ch == '>' || next_ch == '/' || next_ch.is_whitespace()
    } else {
        true
    }
}

fn is_block_tag(name: &str) -> bool {
    matches!(
        name,
        "p" | "div"
            | "br"
            | "br/"
            | "li"
            | "ul"
            | "ol"
            | "tr"
            | "table"
            | "h1"
            | "h2"
            | "h3"
            | "h4"
            | "h5"
            | "h6"
            | "blockquote"
            | "hr"
            | "hr/"
            | "pre"
            | "section"
            | "header"
            | "footer"
            | "article"
    )
}

/// Decodes common HTML entities to their plain character equivalents.
pub(super) fn decode_html_entities(input: &str) -> String {
    if !input.contains('&') {
        return input.to_string();
    }

    let mut out = String::with_capacity(input.len());
    let chars: Vec<char> = input.chars().collect();
    let len = chars.len();
    let mut i = 0;

    while i < len {
        if chars[i] == '&' {
            let mut end = i + 1;
            while end < len
                && end - i <= 10
                && chars[end] != ';'
                && chars[end] != '&'
                && !chars[end].is_whitespace()
            {
                end += 1;
            }

            if end < len && chars[end] == ';' {
                let entity: String = chars[i + 1..end].iter().collect();
                if let Some(decoded) = decode_entity(&entity) {
                    out.push_str(&decoded);
                    i = end + 1;
                    continue;
                }
            }
        }
        out.push(chars[i]);
        i += 1;
    }

    out
}

fn decode_entity(entity: &str) -> Option<String> {
    match entity {
        "amp" => Some("&".to_string()),
        "lt" => Some("<".to_string()),
        "gt" => Some(">".to_string()),
        "quot" => Some("\"".to_string()),
        "apos" => Some("'".to_string()),
        "nbsp" => Some(" ".to_string()),
        "copy" => Some("©".to_string()),
        "reg" => Some("®".to_string()),
        "trade" => Some("™".to_string()),
        "mdash" => Some("—".to_string()),
        "ndash" => Some("–".to_string()),
        "hellip" => Some("…".to_string()),
        "bull" => Some("•".to_string()),
        "euro" => Some("€".to_string()),
        "pound" => Some("£".to_string()),
        "yen" => Some("¥".to_string()),
        "cent" => Some("¢".to_string()),
        "deg" => Some("°".to_string()),
        "plusmn" => Some("±".to_string()),
        "times" => Some("×".to_string()),
        "divide" => Some("÷".to_string()),
        "lsquo" => Some("‘".to_string()),
        "rsquo" => Some("’".to_string()),
        "ldquo" => Some("“".to_string()),
        "rdquo" => Some("”".to_string()),
        _ if entity.starts_with('#') => {
            let val = if entity.starts_with("#x") || entity.starts_with("#X") {
                u32::from_str_radix(&entity[2..], 16).ok()
            } else {
                entity[1..].parse::<u32>().ok()
            };
            val.and_then(char::from_u32).map(|c| c.to_string())
        }
        _ => None,
    }
}

/// Strips common Markdown formatting tokens from `input`.
pub(super) fn strip_markdown(input: &str) -> String {
    let mut out_lines = Vec::new();
    let mut in_fenced_code = false;

    for raw_line in input.lines() {
        let trimmed_start = raw_line.trim_start();

        if trimmed_start.starts_with("```") || trimmed_start.starts_with("~~~") {
            in_fenced_code = !in_fenced_code;
            continue;
        }

        if in_fenced_code {
            out_lines.push(raw_line.to_string());
            continue;
        }

        let mut line = raw_line.to_string();

        if let Some(rest) = strip_heading_prefix(&line) {
            line = rest;
        }

        if let Some(rest) = strip_blockquote_prefix(&line) {
            line = rest;
        }

        if let Some(rest) = strip_list_prefix(&line) {
            line = rest;
        }

        line = strip_inline_markdown(&line);
        out_lines.push(line);
    }

    out_lines.join("\n")
}

fn strip_heading_prefix(line: &str) -> Option<String> {
    let trimmed = line.trim_start();
    if !trimmed.starts_with('#') {
        return None;
    }
    let mut hashes = 0;
    for ch in trimmed.chars() {
        if ch == '#' {
            hashes += 1;
        } else {
            break;
        }
    }
    if (1..=6).contains(&hashes) {
        let remainder = &trimmed[hashes..];
        if remainder.is_empty() {
            return Some(String::new());
        }
        if remainder.starts_with(' ') {
            let heading_text = remainder.trim_start();
            let stripped_trailing = heading_text.trim_end_matches('#').trim_end();
            return Some(stripped_trailing.to_string());
        }
    }
    None
}

fn strip_blockquote_prefix(line: &str) -> Option<String> {
    let trimmed = line.trim_start();
    trimmed
        .strip_prefix("> ")
        .map(ToString::to_string)
        .or_else(|| (trimmed == ">").then(String::new))
}

fn strip_list_prefix(line: &str) -> Option<String> {
    let trimmed = line.trim_start();
    if let Some(rest) = trimmed
        .strip_prefix("- ")
        .or_else(|| trimmed.strip_prefix("* "))
        .or_else(|| trimmed.strip_prefix("+ "))
    {
        return Some(rest.to_string());
    }

    let digits = trimmed.chars().take_while(char::is_ascii_digit).count();
    if digits > 0 && digits < 10 {
        let after_digits = &trimmed[digits..];
        if let Some(rest) = after_digits.strip_prefix(". ") {
            return Some(rest.to_string());
        }
    }

    None
}

fn strip_inline_markdown(line: &str) -> String {
    let s1 = strip_images(line);
    let s2 = strip_links(&s1);
    let s3 = strip_inline_code(&s2);
    strip_emphasis(&s3)
}

fn strip_images(input: &str) -> String {
    strip_bracket_links(input, true)
}

fn strip_links(input: &str) -> String {
    strip_bracket_links(input, false)
}

fn strip_bracket_links(input: &str, is_image: bool) -> String {
    let prefix = if is_image { "![" } else { "[" };
    if !input.contains(prefix) {
        return input.to_string();
    }

    let mut out = String::with_capacity(input.len());
    let chars: Vec<char> = input.chars().collect();
    let len = chars.len();
    let mut i = 0;

    while i < len {
        if matches_link_prefix(&chars, i, is_image) {
            let label_start = if is_image { i + 2 } else { i + 1 };
            if let Some((label, next_i)) = consume_bracket_link(&chars, label_start) {
                out.push_str(&label);
                i = next_i;
                continue;
            }
        }

        out.push(chars[i]);
        i += 1;
    }

    out
}

/// Reports whether a `[label]` or `![label]` begins at `i`.
const fn matches_link_prefix(chars: &[char], i: usize, is_image: bool) -> bool {
    if is_image {
        i + 1 < chars.len() && chars[i] == '!' && chars[i + 1] == '['
    } else {
        chars[i] == '[' && (i == 0 || chars[i - 1] != '!')
    }
}

/// Consumes `[label](url)` starting at the label, returning the label and the next index.
fn consume_bracket_link(chars: &[char], label_start: usize) -> Option<(String, usize)> {
    let len = chars.len();
    let mut label_end = label_start;
    while label_end < len && chars[label_end] != ']' {
        label_end += 1;
    }

    if label_end + 1 >= len || chars[label_end] != ']' || chars[label_end + 1] != '(' {
        return None;
    }

    let url_start = label_end + 2;
    let mut url_end = url_start;
    while url_end < len && chars[url_end] != ')' {
        url_end += 1;
    }

    if url_end >= len || chars[url_end] != ')' {
        return None;
    }

    let label: String = chars[label_start..label_end].iter().collect();
    Some((label, url_end + 1))
}

fn strip_inline_code(input: &str) -> String {
    if !input.contains('`') {
        return input.to_string();
    }

    let mut out = String::with_capacity(input.len());
    let chars: Vec<char> = input.chars().collect();
    let len = chars.len();
    let mut i = 0;

    while i < len {
        if chars[i] == '`' {
            let start = i + 1;
            let mut end = start;
            while end < len && chars[end] != '`' {
                end += 1;
            }
            if end < len && chars[end] == '`' {
                let code: String = chars[start..end].iter().collect();
                out.push_str(&code);
                i = end + 1;
                continue;
            }
        }
        out.push(chars[i]);
        i += 1;
    }

    out
}

fn strip_emphasis(input: &str) -> String {
    let mut s = input.to_string();
    s = replace_delimiter_pair(&s, "~~");
    s = replace_delimiter_pair(&s, "**");
    s = replace_delimiter_pair(&s, "__");
    s = replace_single_delimiter(&s, '*');
    s = replace_single_delimiter(&s, '_');
    s
}

fn replace_delimiter_pair(input: &str, delim: &str) -> String {
    if !input.contains(delim) {
        return input.to_string();
    }

    let mut out = String::with_capacity(input.len());
    let mut rest = input;

    while let Some(start_idx) = rest.find(delim) {
        out.push_str(&rest[..start_idx]);
        let after_start = &rest[start_idx + delim.len()..];
        if let Some(end_idx) = after_start.find(delim) {
            let inner = &after_start[..end_idx];
            if !inner.trim().is_empty() {
                out.push_str(inner);
                rest = &after_start[end_idx + delim.len()..];
                continue;
            }
        }
        out.push_str(delim);
        rest = after_start;
    }

    out.push_str(rest);
    out
}

fn replace_single_delimiter(input: &str, delim: char) -> String {
    if !input.contains(delim) {
        return input.to_string();
    }

    let mut out = String::with_capacity(input.len());
    let chars: Vec<char> = input.chars().collect();
    let len = chars.len();
    let mut i = 0;

    while i < len {
        if chars[i] == delim
            && i + 1 < len
            && !chars[i + 1].is_whitespace()
            && chars[i + 1] != delim
        {
            let start = i + 1;
            let mut end = start;
            while end < len && chars[end] != delim {
                end += 1;
            }
            if end < len && chars[end] == delim && !chars[end - 1].is_whitespace() {
                let inner: String = chars[start..end].iter().collect();
                out.push_str(&inner);
                i = end + 1;
                continue;
            }
        }
        out.push(chars[i]);
        i += 1;
    }

    out
}

/// Normalizes whitespace by trimming trailing line spaces, collapsing 3+ newlines to 2,
/// and trimming outer whitespace.
pub(super) fn normalize_whitespace(input: &str) -> String {
    let mut lines = Vec::new();
    for line in input.lines() {
        lines.push(line.trim_end());
    }
    let joined = lines.join("\n");

    let mut collapsed = String::with_capacity(joined.len());
    let mut consecutive_newlines = 0;

    for ch in joined.chars() {
        if ch == '\n' {
            consecutive_newlines += 1;
            if consecutive_newlines <= 2 {
                collapsed.push('\n');
            }
        } else {
            consecutive_newlines = 0;
            collapsed.push(ch);
        }
    }

    collapsed.trim().to_string()
}

// ============================================================================
// AI & Prompt Presets
// ============================================================================

/// Formats a bounded preview snippet suitable for hover tooltips.
#[must_use]
pub(crate) fn format_preview_snippet(
    text: &str,
    max_lines: usize,
    max_chars_per_line: usize,
) -> String {
    let all_lines: Vec<&str> = text.lines().collect();
    let total = all_lines.len();
    let mut out = Vec::with_capacity(max_lines.min(total) + 1);

    for line in all_lines.iter().take(max_lines) {
        let char_count = line.chars().count();
        if char_count > max_chars_per_line {
            let truncated: String = line
                .chars()
                .take(max_chars_per_line.saturating_sub(1))
                .collect();
            out.push(format!("{truncated}…"));
        } else {
            out.push((*line).to_string());
        }
    }

    if total > max_lines {
        let remaining = total - max_lines;
        let noun = if remaining == 1 { "line" } else { "lines" };
        out.push(format!("… (+{remaining} more {noun})"));
    }

    out.join("\n")
}
