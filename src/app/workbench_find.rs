//! Pure-Rust Find & Replace engine and special/invisible character helpers for the Transform Workbench.

use std::ops::Range;

/// Categories of special/invisible characters offered in the quick-insert picker and auto-detector.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash)]
pub(crate) enum SpecialCharKind {
    Newline,
    Crlf,
    Tab,
    Nbsp,
    NarrowNbsp,
    Zwsp,
    Zwnj,
    Zwj,
    Bom,
    SoftHyphen,
    CarriageReturn,
}

impl SpecialCharKind {
    /// Ordered list of items shown in the `+ Special` quick-insert menu.
    pub(crate) const PICKER_ITEMS: &[Self] = &[
        Self::Newline,
        Self::Crlf,
        Self::Tab,
        Self::Nbsp,
        Self::NarrowNbsp,
        Self::Zwsp,
        Self::Zwnj,
        Self::Zwj,
        Self::Bom,
        Self::SoftHyphen,
    ];

    /// Escape token inserted into Find / Replace inputs when escape mode is enabled.
    #[must_use]
    pub(crate) const fn token(self) -> &'static str {
        match self {
            Self::Newline => r"\n",
            Self::Crlf => r"\r\n",
            Self::Tab => r"\t",
            Self::Nbsp => r"\u{00A0}",
            Self::NarrowNbsp => r"\u{202F}",
            Self::Zwsp => r"\u{200B}",
            Self::Zwnj => r"\u{200C}",
            Self::Zwj => r"\u{200D}",
            Self::Bom => r"\u{FEFF}",
            Self::SoftHyphen => r"\u{00AD}",
            Self::CarriageReturn => r"\r",
        }
    }

    /// Short compact badge label for detected-character pills.
    #[must_use]
    pub(crate) const fn short_label(self) -> &'static str {
        match self {
            Self::Newline => "LF",
            Self::Crlf => "CRLF",
            Self::Tab => "Tab",
            Self::Nbsp => "NBSP",
            Self::NarrowNbsp => "NNBSP",
            Self::Zwsp => "ZWSP",
            Self::Zwnj => "ZWNJ",
            Self::Zwj => "ZWJ",
            Self::Bom => "BOM",
            Self::SoftHyphen => "SHY",
            Self::CarriageReturn => "CR",
        }
    }

    /// Visual symbol prefixed to pills and menu items.
    #[must_use]
    pub(crate) const fn symbol(self) -> &'static str {
        match self {
            Self::Newline | Self::Crlf => "↵",
            Self::Tab => "⇥",
            Self::Nbsp | Self::NarrowNbsp => "⍽",
            Self::Zwsp | Self::Zwnj | Self::Zwj | Self::Bom | Self::SoftHyphen => "◌",
            Self::CarriageReturn => "⏎",
        }
    }

    /// Suggested replacement token when a user clicks a detected-character pill
    /// while the Replace box is empty.
    #[must_use]
    pub(crate) const fn suggested_replacement(self) -> Option<&'static str> {
        match self {
            Self::Crlf | Self::CarriageReturn => Some(r"\n"),
            Self::Nbsp | Self::NarrowNbsp | Self::Tab => Some(" "),
            Self::Zwsp | Self::Zwnj | Self::Zwj | Self::Bom | Self::SoftHyphen => Some(""),
            Self::Newline => None,
        }
    }
}

/// Occurrence count of a detected special or invisible character in the active buffer.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub(crate) struct DetectedSpecialChar {
    pub(crate) kind: SpecialCharKind,
    pub(crate) count: usize,
}

/// Scans `text` for tricky whitespace and invisible characters (`CRLF`, standalone `CR`, `Tab`,
/// `NBSP`, `NNBSP`, `ZWSP`, `ZWNJ`, `ZWJ`, `BOM`, `SoftHyphen`).
///
/// Ordinary `\n` and ASCII spaces are intentionally omitted so the detected strip stays high-signal.
#[must_use]
pub(crate) fn detect_special_chars(text: &str) -> Vec<DetectedSpecialChar> {
    let mut crlf = 0usize;
    let mut cr = 0usize;
    let mut tab = 0usize;
    let mut nbsp = 0usize;
    let mut narrow_nbsp = 0usize;
    let mut zero_width_space = 0usize;
    let mut zero_width_non_joiner = 0usize;
    let mut zero_width_joiner = 0usize;
    let mut bom = 0usize;
    let mut soft_hyphen = 0usize;

    let mut chars = text.chars().peekable();
    while let Some(ch) = chars.next() {
        match ch {
            '\r' => {
                if chars.peek() == Some(&'\n') {
                    chars.next();
                    crlf += 1;
                } else {
                    cr += 1;
                }
            }
            '\t' => tab += 1,
            '\u{00A0}' => nbsp += 1,
            '\u{202F}' => narrow_nbsp += 1,
            '\u{200B}' => zero_width_space += 1,
            '\u{200C}' => zero_width_non_joiner += 1,
            '\u{200D}' => zero_width_joiner += 1,
            '\u{FEFF}' => bom += 1,
            '\u{00AD}' => soft_hyphen += 1,
            _ => {}
        }
    }

    let candidates = [
        (SpecialCharKind::Nbsp, nbsp),
        (SpecialCharKind::NarrowNbsp, narrow_nbsp),
        (SpecialCharKind::Tab, tab),
        (SpecialCharKind::Crlf, crlf),
        (SpecialCharKind::CarriageReturn, cr),
        (SpecialCharKind::Zwsp, zero_width_space),
        (SpecialCharKind::Zwnj, zero_width_non_joiner),
        (SpecialCharKind::Zwj, zero_width_joiner),
        (SpecialCharKind::Bom, bom),
        (SpecialCharKind::SoftHyphen, soft_hyphen),
    ];

    candidates
        .into_iter()
        .filter(|(_, count)| *count > 0)
        .map(|(kind, count)| DetectedSpecialChar { kind, count })
        .collect()
}

/// Decodes escape tokens (`\n`, `\r`, `\t`, `\\`, `\u{XXXX}`, `\uXXXX`) into literal characters.
///
/// Unrecognized backslash sequences (such as `C:\Users`) are kept verbatim so users typing
/// ordinary Windows paths do not hit surprise errors; only malformed `\u` escapes return an error.
pub(crate) fn decode_escape_tokens(input: &str) -> Result<String, String> {
    if !input.contains('\\') {
        return Ok(input.to_string());
    }

    let mut out = String::with_capacity(input.len());
    let mut chars = input.chars().peekable();

    while let Some(ch) = chars.next() {
        if ch != '\\' {
            out.push(ch);
            continue;
        }
        match chars.peek().copied() {
            Some('n') => {
                chars.next();
                out.push('\n');
            }
            Some('r') => {
                chars.next();
                out.push('\r');
            }
            Some('t') => {
                chars.next();
                out.push('\t');
            }
            Some('\\') => {
                chars.next();
                out.push('\\');
            }
            Some('u') => {
                chars.next();
                if let Some(decoded) = parse_unicode_escape(&mut chars)? {
                    out.push(decoded);
                } else {
                    // A non-hex `\u` sequence is likely a literal path component (e.g. `\users`).
                    out.push('\\');
                    out.push('u');
                }
            }
            Some(other) => {
                // Keep unrecognized backslash sequences verbatim (e.g. Windows paths).
                out.push('\\');
                out.push(other);
                chars.next();
            }
            None => {
                out.push('\\');
            }
        }
    }

    Ok(out)
}

fn parse_unicode_escape(
    chars: &mut std::iter::Peekable<std::str::Chars<'_>>,
) -> Result<Option<char>, String> {
    if chars.peek() == Some(&'{') {
        chars.next();
        let mut hex = String::new();
        let mut closed = false;
        for c in chars.by_ref() {
            if c == '}' {
                closed = true;
                break;
            }
            hex.push(c);
        }
        if !closed || hex.is_empty() || hex.len() > 6 {
            return Err(format!("Invalid Unicode escape \\u{{{hex}}}"));
        }
        let code =
            u32::from_str_radix(&hex, 16).map_err(|_| format!("Invalid hex in \\u{{{hex}}}"))?;
        char::from_u32(code)
            .map(Some)
            .ok_or_else(|| format!("Invalid Unicode codepoint \\u{{{hex}}}"))
    } else {
        let mut hex = String::with_capacity(4);
        let mut lookahead = chars.clone().take(4);
        for _ in 0..4 {
            match lookahead.next() {
                Some(c) if c.is_ascii_hexdigit() => hex.push(c),
                Some(_) => return Ok(None),
                None => return Err(format!("Incomplete Unicode escape \\u{hex}")),
            }
        }
        for _ in 0..4 {
            chars.next();
        }
        let code = u32::from_str_radix(&hex, 16).map_err(|_| format!("Invalid hex in \\u{hex}"))?;
        char::from_u32(code)
            .map(Some)
            .ok_or_else(|| format!("Invalid Unicode codepoint \\u{hex}"))
    }
}

/// Finds all non-overlapping UTF-8 byte ranges where `needle` occurs in `haystack`.
#[must_use]
pub(crate) fn find_matches(haystack: &str, needle: &str, match_case: bool) -> Vec<Range<usize>> {
    if needle.is_empty() || haystack.is_empty() {
        return Vec::new();
    }

    if match_case {
        return haystack
            .match_indices(needle)
            .map(|(start, matched)| start..start + matched.len())
            .collect();
    }

    if needle.is_ascii() {
        let needle_bytes = needle.as_bytes();
        let hay_bytes = haystack.as_bytes();
        if needle_bytes.len() > hay_bytes.len() {
            return Vec::new();
        }
        let mut ranges = Vec::new();
        let mut i = 0;
        let limit = hay_bytes.len() - needle_bytes.len();
        while i <= limit {
            if hay_bytes[i..i + needle_bytes.len()].eq_ignore_ascii_case(needle_bytes) {
                ranges.push(i..i + needle_bytes.len());
                i += needle_bytes.len();
            } else {
                i += 1;
            }
        }
        return ranges;
    }

    find_unicode_case_insensitive_matches(haystack, needle)
}

/// Maps non-overlapping matches in the lowercased haystack back to original UTF-8 byte ranges.
fn find_unicode_case_insensitive_matches(haystack: &str, needle: &str) -> Vec<Range<usize>> {
    let needle_lower = needle.to_lowercase();
    if needle_lower.is_empty() {
        return Vec::new();
    }

    let mut lower_hay = String::with_capacity(haystack.len());
    // For each byte in `lower_hay`, store `(orig_char_start, orig_char_end)`.
    let mut byte_map: Vec<(usize, usize)> = Vec::with_capacity(haystack.len());

    for (orig_start, ch) in haystack.char_indices() {
        let orig_end = orig_start + ch.len_utf8();
        for lower_ch in ch.to_lowercase() {
            let mut buf = [0u8; 4];
            let encoded = lower_ch.encode_utf8(&mut buf);
            lower_hay.push_str(encoded);
            for _ in 0..encoded.len() {
                byte_map.push((orig_start, orig_end));
            }
        }
    }

    let mut ranges: Vec<Range<usize>> = Vec::new();
    let mut search_from = 0;
    while let Some(rel_start) = lower_hay[search_from..].find(&needle_lower) {
        let abs_start = search_from + rel_start;
        let abs_end = abs_start + needle_lower.len();
        let orig_start = byte_map[abs_start].0;
        let orig_end = byte_map[abs_end - 1].1;
        // Avoid overlapping original ranges if case-folding expanded a single char.
        if ranges.last().is_none_or(|prev| orig_start >= prev.end) {
            ranges.push(orig_start..orig_end);
        }
        search_from = abs_end;
    }

    ranges
}

/// Replaces a single byte range in `haystack` with `replacement`.
#[must_use]
pub(crate) fn replace_single(haystack: &str, range: Range<usize>, replacement: &str) -> String {
    let mut out = String::with_capacity(
        haystack
            .len()
            .saturating_sub(range.len())
            .saturating_add(replacement.len()),
    );
    out.push_str(&haystack[..range.start]);
    out.push_str(replacement);
    out.push_str(&haystack[range.end..]);
    out
}

/// Replaces all sorted, non-overlapping `ranges` in `haystack` with `replacement` in a single pass.
#[must_use]
pub(crate) fn replace_all(haystack: &str, ranges: &[Range<usize>], replacement: &str) -> String {
    if ranges.is_empty() {
        return haystack.to_string();
    }
    let mut out = String::with_capacity(haystack.len());
    let mut cursor = 0;
    for range in ranges {
        if range.start < cursor || range.end > haystack.len() {
            continue;
        }
        out.push_str(&haystack[cursor..range.start]);
        out.push_str(replacement);
        cursor = range.end;
    }
    out.push_str(&haystack[cursor..]);
    out
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn test_decode_escape_tokens() {
        assert_eq!(decode_escape_tokens(r"\n").unwrap(), "\n");
        assert_eq!(decode_escape_tokens(r"\r\n").unwrap(), "\r\n");
        assert_eq!(decode_escape_tokens(r"\t").unwrap(), "\t");
        assert_eq!(decode_escape_tokens(r"\\").unwrap(), "\\");
        assert_eq!(decode_escape_tokens(r"\u{00A0}").unwrap(), "\u{00A0}");
        assert_eq!(decode_escape_tokens(r"\u{200B}").unwrap(), "\u{200B}");
        assert_eq!(decode_escape_tokens(r"\u00A0").unwrap(), "\u{00A0}");
        // Unrecognized escapes stay verbatim (e.g. Windows paths)
        assert_eq!(
            decode_escape_tokens(r"C:\Users\Alice").unwrap(),
            r"C:\Users\Alice"
        );
        assert_eq!(
            decode_escape_tokens(r"C:\users\alice").unwrap(),
            r"C:\users\alice"
        );
        assert_eq!(decode_escape_tokens(r"C:\usr\bin").unwrap(), r"C:\usr\bin");
        // Malformed unicode escapes error cleanly
        assert!(decode_escape_tokens(r"\u{ZZZZ}").is_err());
        assert!(decode_escape_tokens(r"\u{123").is_err());
        assert!(decode_escape_tokens(r"\u12").is_err());
    }

    #[test]
    fn test_detect_special_chars() {
        let text = "A\u{00A0}B\u{00A0}C\tD\r\nE\u{200B}F\nG\rH\u{202F}I\u{FEFF}";
        let detected = detect_special_chars(text);
        let pairs: Vec<(SpecialCharKind, usize)> =
            detected.into_iter().map(|d| (d.kind, d.count)).collect();
        assert_eq!(
            pairs,
            vec![
                (SpecialCharKind::Nbsp, 2),
                (SpecialCharKind::NarrowNbsp, 1),
                (SpecialCharKind::Tab, 1),
                (SpecialCharKind::Crlf, 1),
                (SpecialCharKind::CarriageReturn, 1),
                (SpecialCharKind::Zwsp, 1),
                (SpecialCharKind::Bom, 1),
            ]
        );
    }

    #[test]
    fn test_find_and_replace_case_and_unicode() {
        let text = "Café café CAFÉ";
        let insensitive = find_matches(text, "café", false);
        assert_eq!(insensitive.len(), 3);
        assert_eq!(replace_all(text, &insensitive, "thé"), "thé thé thé");

        let sensitive = find_matches(text, "café", true);
        assert_eq!(sensitive.len(), 1);
        assert_eq!(
            replace_single(text, sensitive[0].clone(), "thé"),
            "Café thé CAFÉ"
        );
    }

    #[test]
    fn test_find_and_replace_invisibles() {
        let text = "1\u{00A0}000\u{200B}\tEUR\r\n2\u{00A0}000";
        let nbsp_ranges = find_matches(text, "\u{00A0}", true);
        assert_eq!(nbsp_ranges.len(), 2);
        let cleaned = replace_all(text, &nbsp_ranges, " ");
        assert_eq!(cleaned, "1 000\u{200B}\tEUR\r\n2 000");
    }
}
