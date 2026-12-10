//! Search match highlighting and context-windowing helpers for history cards.

use eframe::egui;
use std::borrow::Cow;

/// Invisible Unicode variation selectors and zero-width characters that egui's font
/// rasterizer renders as missing-glyph tofu boxes (`□`).
const fn is_invisible_format_char(ch: char) -> bool {
    matches!(
        ch,
        '\u{FE0E}' | '\u{FE0F}' | '\u{200B}' | '\u{200D}' | '\u{FEFF}'
    )
}

/// Strips invisible format characters, borrowing `content` without allocating in the
/// common case where none are present.
fn strip_invisible_chars(content: &str) -> Cow<'_, str> {
    if content.chars().any(is_invisible_format_char) {
        Cow::Owned(
            content
                .chars()
                .filter(|&ch| !is_invisible_format_char(ch))
                .collect(),
        )
    } else {
        Cow::Borrowed(content)
    }
}

/// Splits a search query into terms on whitespace, preserving `"quoted phrases"`
/// as single contiguous terms (an unclosed trailing quote still yields its phrase).
#[must_use]
pub(super) fn parse_search_terms(query: &str) -> Vec<String> {
    let mut terms = Vec::new();
    let mut chars = query.trim().chars().peekable();

    while let Some(&ch) = chars.peek() {
        if ch.is_whitespace() {
            chars.next();
            continue;
        }
        if ch == '"' {
            chars.next();
            let mut phrase = String::new();
            for c in chars.by_ref() {
                if c == '"' {
                    break;
                }
                phrase.push(c);
            }
            let trimmed = phrase.trim();
            if !trimmed.is_empty() {
                terms.push(trimmed.to_string());
            }
        } else {
            let mut word = String::new();
            while let Some(&c) = chars.peek() {
                if c.is_whitespace() || c == '"' {
                    break;
                }
                word.push(c);
                chars.next();
            }
            if !word.is_empty() {
                terms.push(word);
            }
        }
    }

    terms
}

fn count_single_term_matches(text: &str, term: &str) -> usize {
    if term.is_empty() || text.is_empty() {
        return 0;
    }
    if term.is_ascii() {
        let needle = term.as_bytes();
        let hay = text.as_bytes();
        if needle.len() > hay.len() {
            return 0;
        }
        let mut count = 0;
        let mut i = 0;
        let limit = hay.len() - needle.len();
        while i <= limit {
            if hay[i..i + needle.len()].eq_ignore_ascii_case(needle) {
                count += 1;
                i += needle.len();
            } else {
                i += 1;
            }
        }
        return count;
    }
    find_single_term_ranges(text, term).len()
}

/// Counts all non-overlapping case-insensitive match spans for `query` (single or multi-term) in `text`.
///
/// Uses a zero-allocation ASCII byte scan in the common single-term case.
#[must_use]
pub(super) fn count_case_insensitive_matches(text: &str, query: &str) -> usize {
    let terms = parse_search_terms(query);
    if terms.is_empty() || text.is_empty() {
        return 0;
    }
    if terms.len() == 1 {
        return count_single_term_matches(text, &terms[0]);
    }
    find_case_insensitive_ranges(text, query).len()
}

fn has_single_term_match(text: &str, term: &str) -> bool {
    if term.is_empty() {
        return false;
    }
    if term.is_ascii() {
        let needle = term.as_bytes();
        return text
            .as_bytes()
            .windows(needle.len())
            .any(|w| w.eq_ignore_ascii_case(needle));
    }
    text.to_lowercase().contains(&term.to_lowercase())
}

/// Returns whether `text` contains any term of `query` case-insensitively.
#[must_use]
pub(super) fn has_case_insensitive_match(text: &str, query: &str) -> bool {
    let terms = parse_search_terms(query);
    terms.iter().any(|term| has_single_term_match(text, term))
}

fn find_single_term_ranges(text: &str, term: &str) -> Vec<(usize, usize)> {
    if term.is_empty() || text.is_empty() {
        return Vec::new();
    }

    if term.is_ascii() {
        let needle = term.as_bytes();
        let hay = text.as_bytes();
        if needle.len() > hay.len() {
            return Vec::new();
        }
        let mut ranges = Vec::new();
        let mut i = 0;
        let limit = hay.len() - needle.len();
        while i <= limit {
            if hay[i..i + needle.len()].eq_ignore_ascii_case(needle) {
                ranges.push((i, i + needle.len()));
                i += needle.len();
            } else {
                i += 1;
            }
        }
        return ranges;
    }

    let term_lower = term.to_lowercase();
    if term_lower.is_empty() {
        return Vec::new();
    }

    let mut lower = String::with_capacity(text.len());
    let mut byte_to_orig: Vec<(usize, usize)> = Vec::with_capacity(text.len());
    for (orig_start, ch) in text.char_indices() {
        let orig_end = orig_start + ch.len_utf8();
        for lc in ch.to_lowercase() {
            let start_len = lower.len();
            lower.push(lc);
            let added = lower.len() - start_len;
            for _ in 0..added {
                byte_to_orig.push((orig_start, orig_end));
            }
        }
    }

    let mut ranges = Vec::new();
    let mut search_from = 0;
    let mut last_orig_end = 0;
    while search_from < lower.len() {
        let Some(rel) = lower[search_from..].find(&term_lower) else {
            break;
        };
        let match_start = search_from + rel;
        let match_end = match_start + term_lower.len();
        let orig_start = byte_to_orig[match_start].0;
        let orig_end = byte_to_orig[match_end - 1].1;
        if orig_start >= last_orig_end && orig_start < orig_end {
            ranges.push((orig_start, orig_end));
            last_orig_end = orig_end;
        }
        search_from = match_end;
    }
    ranges
}

/// Finds all sorted, non-overlapping case-insensitive match byte ranges `(start, end)` in `text`
/// across all parsed terms of `query` (merging overlapping term matches).
///
/// Returned byte offsets are guaranteed to lie on valid UTF-8 character boundaries of `text`,
/// including for Unicode case-folding expansions such as `İ` or `ß`.
#[must_use]
pub(super) fn find_case_insensitive_ranges(text: &str, query: &str) -> Vec<(usize, usize)> {
    let terms = parse_search_terms(query);
    if terms.is_empty() || text.is_empty() {
        return Vec::new();
    }
    if terms.len() == 1 {
        return find_single_term_ranges(text, &terms[0]);
    }

    let mut all = Vec::new();
    for term in &terms {
        all.extend(find_single_term_ranges(text, term));
    }
    if all.len() <= 1 {
        return all;
    }
    all.sort_unstable_by_key(|&(start, end)| (start, std::cmp::Reverse(end)));

    let mut merged: Vec<(usize, usize)> = Vec::with_capacity(all.len());
    for (start, end) in all {
        if let Some(last) = merged.last_mut() {
            if start <= last.1 {
                last.1 = last.1.max(end);
                continue;
            }
        }
        merged.push((start, end));
    }
    merged
}

fn find_first_single_term_range(text: &str, term: &str) -> Option<(usize, usize)> {
    if term.is_empty() || text.is_empty() {
        return None;
    }

    if term.is_ascii() {
        let needle = term.as_bytes();
        let hay = text.as_bytes();
        if needle.len() > hay.len() {
            return None;
        }
        for i in 0..=hay.len() - needle.len() {
            if hay[i..i + needle.len()].eq_ignore_ascii_case(needle) {
                return Some((i, i + needle.len()));
            }
        }
        return None;
    }

    find_single_term_ranges(text, term).into_iter().next()
}

/// Finds the earliest case-insensitive match byte range `(start, end)` in `text`
/// across all parsed terms of `query`.
#[must_use]
pub(super) fn find_first_case_insensitive_range(text: &str, query: &str) -> Option<(usize, usize)> {
    let terms = parse_search_terms(query);
    if terms.is_empty() || text.is_empty() {
        return None;
    }
    if terms.len() == 1 {
        return find_first_single_term_range(text, &terms[0]);
    }
    terms
        .iter()
        .filter_map(|term| find_first_single_term_range(text, term))
        .min_by_key(|&(start, end)| (start, std::cmp::Reverse(end)))
}

/// Truncates `content` to at most `max_chars` visible characters, stripping invisible format chars.
///
/// When `search_query` is non-empty and matches past the initial `max_chars` prefix, shifts the
/// preview window around the first match (with leading/trailing `…`) so the matching text is
/// immediately visible inside long entries.
#[must_use]
pub(super) fn format_preview_for_search(
    content: &str,
    search_query: &str,
    max_chars: usize,
) -> String {
    if max_chars == 0 {
        return String::new();
    }

    let query = search_query.trim();
    if query.is_empty() {
        return format_plain_prefix(content, max_chars);
    }

    let cleaned = strip_invisible_chars(content);
    let Some((match_start_byte, match_end_byte)) =
        find_first_case_insensitive_range(&cleaned, query)
    else {
        return format_plain_prefix(&cleaned, max_chars);
    };

    // If the first `max_chars` characters already cover the entire first match (or the whole
    // string fits within `max_chars`), keep the unshifted prefix without scanning further.
    let prefix_end_byte = cleaned
        .char_indices()
        .nth(max_chars)
        .map_or(cleaned.len(), |(byte_idx, _)| byte_idx);
    if match_end_byte <= prefix_end_byte {
        return format_plain_prefix(&cleaned, max_chars);
    }

    // Shift in O(max_chars) without collecting the entire string into a Vec<char>.
    let match_len_chars = cleaned[match_start_byte..match_end_byte].chars().count();
    let context_before = max_chars.saturating_sub(match_len_chars) / 3;
    let mut start_byte = walk_back_chars(&cleaned, match_start_byte, context_before);

    // Gently snap forward to a word boundary when shifting into prose so the preview
    // doesn't start mid-word, while keeping the match comfortably in view.
    if start_byte > 0 && start_byte < match_start_byte {
        start_byte = snap_forward_to_word_start(&cleaned, start_byte, match_start_byte, 12);
    }

    let (end_byte, taken_chars) = walk_forward_chars(&cleaned, start_byte, max_chars);
    // If we hit the end of the string with spare room, pull `start_byte` back so the
    // preview uses the full `max_chars` budget.
    if end_byte == cleaned.len() && taken_chars < max_chars && start_byte > 0 {
        start_byte = walk_back_chars(&cleaned, start_byte, max_chars - taken_chars);
    }

    let mut out = String::with_capacity(end_byte.saturating_sub(start_byte) + 6);
    if start_byte > 0 {
        out.push('…');
    }
    out.push_str(&cleaned[start_byte..end_byte]);
    if end_byte < cleaned.len() {
        out.push('…');
    }
    out
}

/// Walks backwards up to `count` UTF-8 characters from `from_byte`, returning the resulting byte offset.
fn walk_back_chars(text: &str, from_byte: usize, count: usize) -> usize {
    if count == 0 || from_byte == 0 {
        return from_byte;
    }
    let mut pos = from_byte;
    for (idx, (byte_pos, _)) in text[..from_byte].char_indices().rev().enumerate() {
        pos = byte_pos;
        if idx + 1 >= count {
            break;
        }
    }
    pos
}

/// Walks forward up to `count` UTF-8 characters from `from_byte`, returning `(end_byte, chars_taken)`.
fn walk_forward_chars(text: &str, from_byte: usize, count: usize) -> (usize, usize) {
    let mut taken = 0;
    for (rel_byte, ch) in text[from_byte..].char_indices() {
        taken += 1;
        if taken == count {
            return (from_byte + rel_byte + ch.len_utf8(), taken);
        }
    }
    (text.len(), taken)
}

/// Advances `start_byte` up to `max_lookahead` chars to the start of the next word before `limit_byte`.
fn snap_forward_to_word_start(
    text: &str,
    start_byte: usize,
    limit_byte: usize,
    max_lookahead: usize,
) -> usize {
    let mut saw_ws = false;
    for (idx, (rel_byte, ch)) in text[start_byte..limit_byte].char_indices().enumerate() {
        if saw_ws {
            if !ch.is_whitespace() {
                return start_byte + rel_byte;
            }
        } else if idx >= max_lookahead {
            break;
        } else if ch.is_whitespace() {
            saw_ws = true;
        }
    }
    start_byte
}

/// Strips invisible format characters and takes the first `max_chars` characters,
/// appending `"..."` if truncated.
#[must_use]
pub(super) fn format_plain_prefix(content: &str, max_chars: usize) -> String {
    format_prefix_inner(content, max_chars, true)
}

/// Takes the first `max_chars` characters without stripping invisible format characters,
/// appending `"..."` if truncated.
#[must_use]
fn format_prefix_inner(content: &str, max_chars: usize, strip_invisibles: bool) -> String {
    let mut out = String::with_capacity(content.len().min(max_chars * 4));
    let mut count = 0;
    let mut truncated = false;
    for ch in content.chars() {
        if strip_invisibles && is_invisible_format_char(ch) {
            continue;
        }
        if count >= max_chars {
            truncated = true;
            break;
        }
        out.push(ch);
        count += 1;
    }
    if truncated {
        out.push_str("...");
    }
    out
}

/// Like [`format_preview_for_search`], but preserves invisible/special characters when
/// `preserve_invisibles` is true so `reveal_invisibles_in_job` can display them.
#[must_use]
pub(super) fn format_preview_for_search_with_invisibles(
    content: &str,
    search_query: &str,
    max_chars: usize,
    preserve_invisibles: bool,
) -> String {
    if !preserve_invisibles {
        return format_preview_for_search(content, search_query, max_chars);
    }
    if max_chars == 0 {
        return String::new();
    }
    let query = search_query.trim();
    if query.is_empty() {
        return format_prefix_inner(content, max_chars, false);
    }
    // When searching, still shift around the match if beyond max_chars while preserving raw chars.
    let Some((match_start, match_end)) = find_first_case_insensitive_range(content, query) else {
        return format_prefix_inner(content, max_chars, false);
    };
    let prefix_end = content
        .char_indices()
        .nth(max_chars)
        .map_or(content.len(), |(b, _)| b);
    if match_end <= prefix_end {
        return format_prefix_inner(content, max_chars, false);
    }
    let match_len_chars = content[match_start..match_end].chars().count();
    let context_before = max_chars.saturating_sub(match_len_chars) / 3;
    let mut start_byte = walk_back_chars(content, match_start, context_before);
    let (end_byte, taken_chars) = walk_forward_chars(content, start_byte, max_chars);
    if end_byte == content.len() && taken_chars < max_chars && start_byte > 0 {
        start_byte = walk_back_chars(content, start_byte, max_chars - taken_chars);
    }
    let mut out = String::with_capacity(end_byte.saturating_sub(start_byte) + 6);
    if start_byte > 0 {
        out.push('…');
    }
    out.push_str(&content[start_byte..end_byte]);
    if end_byte < content.len() {
        out.push('…');
    }
    out
}

/// Builds a bounded code preview of up to `max_lines` lines.
#[cfg(test)]
#[must_use]
pub(super) fn build_code_preview_for_search(
    content: &str,
    search_query: &str,
    max_lines: usize,
) -> String {
    build_code_preview_for_search_with_invisibles(content, search_query, max_lines, false)
}

/// Like [`build_code_preview_for_search`], optionally preserving `\r\n` endings when
/// invisible-character reveal is active.
#[must_use]
pub(super) fn build_code_preview_for_search_with_invisibles(
    content: &str,
    search_query: &str,
    max_lines: usize,
    preserve_crlf: bool,
) -> String {
    const MAX_CODE_LINE_CHARS_FOR_SEARCH: usize = 240;

    let query = search_query.trim();
    if query.is_empty() {
        if preserve_crlf {
            let mut lines = content.split_inclusive('\n');
            let preview_lines: Vec<&str> = lines.by_ref().take(max_lines).collect();
            let has_more = lines.next().is_some();
            let mut preview: String = preview_lines.concat();
            if has_more {
                if !preview.ends_with('\n') {
                    preview.push('\n');
                }
                preview.push_str("// ... (more lines)");
            }
            return preview;
        }
        let mut lines = content.lines();
        let preview_lines: Vec<&str> = lines.by_ref().take(max_lines).collect();
        let has_more = lines.next().is_some();
        let preview = preview_lines.join("\n");
        return if has_more {
            format!("{preview}\n// ... (more lines)")
        } else {
            preview
        };
    }

    let all_lines: Vec<&str> = content.lines().collect();
    if all_lines.is_empty() {
        return String::new();
    }

    // Prefer the line matching the most distinct query terms (breaking ties by earliest line).
    let terms = parse_search_terms(query);
    let first_match_line = all_lines
        .iter()
        .enumerate()
        .filter_map(|(idx, line)| {
            let matched = terms
                .iter()
                .filter(|term| has_single_term_match(line, term))
                .count();
            (matched > 0).then_some((idx, matched))
        })
        .max_by_key(|&(idx, matched)| (matched, std::cmp::Reverse(idx)))
        .map(|(idx, _)| idx);

    let start_line = match first_match_line {
        Some(idx) if idx >= max_lines => {
            let max_start = all_lines.len().saturating_sub(max_lines);
            idx.saturating_sub(max_lines / 3).min(max_start)
        }
        _ => 0,
    };
    let end_line = (start_line + max_lines).min(all_lines.len());

    let mut out_lines: Vec<Cow<'_, str>> = Vec::with_capacity(end_line - start_line + 2);
    if start_line > 0 {
        if let Some(match_idx) = first_match_line {
            out_lines.push(Cow::Owned(format!("// ... (line {})", match_idx + 1)));
        } else {
            out_lines.push(Cow::Borrowed("// ... (earlier lines)"));
        }
    }
    for &line in &all_lines[start_line..end_line] {
        if line.chars().count() > MAX_CODE_LINE_CHARS_FOR_SEARCH
            && has_case_insensitive_match(line, query)
        {
            out_lines.push(Cow::Owned(format_preview_for_search(
                line,
                query,
                MAX_CODE_LINE_CHARS_FOR_SEARCH,
            )));
        } else {
            out_lines.push(Cow::Borrowed(line));
        }
    }
    if end_line < all_lines.len() {
        out_lines.push(Cow::Borrowed("// ... (more lines)"));
    }

    out_lines.join("\n")
}

/// Appends `text` onto an existing `LayoutJob`, highlighting all case-insensitive
/// occurrences of `query` using the theme's search-highlight colors.
pub(super) fn append_highlighted_segment(
    job: &mut egui::text::LayoutJob,
    text: &str,
    query: &str,
    base_format: egui::TextFormat,
    is_dark: bool,
) {
    let ranges = find_case_insensitive_ranges(text, query);
    if ranges.is_empty() {
        job.append(text, 0.0, base_format);
        return;
    }

    let (text_color, bg_color) = crate::theme::search_highlight_colors(is_dark);
    let mut hl_format = base_format.clone();
    hl_format.color = text_color;
    hl_format.background = bg_color;

    let mut cursor = 0;
    for (start, end) in ranges {
        if start > cursor {
            job.append(&text[cursor..start], 0.0, base_format.clone());
        }
        job.append(&text[start..end], 0.0, hl_format.clone());
        cursor = end;
    }
    if cursor < text.len() {
        job.append(&text[cursor..], 0.0, base_format);
    }
}

/// Builds an `egui::text::LayoutJob` with all case-insensitive occurrences of `query`
/// highlighted using the theme's search-highlight colors.
#[must_use]
pub(super) fn build_highlighted_job(
    text: &str,
    query: &str,
    base_format: egui::TextFormat,
    is_dark: bool,
) -> egui::text::LayoutJob {
    let mut job = egui::text::LayoutJob::default();
    append_highlighted_segment(&mut job, text, query, base_format, is_dark);
    job
}

/// Overlays search-match highlights onto an existing `LayoutJob` (such as a syntax-highlighted
/// code block) while preserving all original section fonts, colors, and layout settings.
pub(super) fn apply_highlights_to_job(job: &mut egui::text::LayoutJob, query: &str, is_dark: bool) {
    let ranges = find_case_insensitive_ranges(&job.text, query);
    if ranges.is_empty() {
        return;
    }

    let (text_color, bg_color) = crate::theme::search_highlight_colors(is_dark);
    let orig_text = std::mem::take(&mut job.text);
    let orig_sections = std::mem::take(&mut job.sections);

    let mut match_idx = 0;
    for section in orig_sections {
        let sec_start = section.byte_range.start.0;
        let sec_end = section.byte_range.end.0;
        if sec_start >= sec_end || sec_end > orig_text.len() {
            continue;
        }

        let mut pos = sec_start;
        let mut leading = section.leading_space;
        while pos < sec_end {
            while match_idx < ranges.len() && ranges[match_idx].1 <= pos {
                match_idx += 1;
            }

            if match_idx >= ranges.len() || ranges[match_idx].0 >= sec_end {
                job.append(&orig_text[pos..sec_end], leading, section.format);
                break;
            }

            let (m_start, m_end) = ranges[match_idx];
            if m_start > pos {
                job.append(&orig_text[pos..m_start], leading, section.format.clone());
                leading = 0.0;
                pos = m_start;
            } else {
                let end = m_end.min(sec_end);
                let mut hl_fmt = section.format.clone();
                hl_fmt.color = text_color;
                hl_fmt.background = bg_color;
                job.append(&orig_text[pos..end], leading, hl_fmt);
                leading = 0.0;
                pos = end;
            }
        }
    }
}

enum InvisibleMarker {
    /// Subtle whitespace/line-ending marker (e.g. `·`, `→ `, `↵`, `[CRLF]`).
    Subtle(&'static str, bool), // (marker_text, append_real_newline)
    /// High-visibility warning marker for hidden/control/non-standard chars.
    Warning(String),
}

const fn is_trailing_space(full_text: &str, abs_pos: usize) -> bool {
    let bytes = full_text.as_bytes();
    let mut i = abs_pos;
    while i < bytes.len() && bytes[i] == b' ' {
        i += 1;
    }
    i == bytes.len() || bytes[i] == b'\n' || bytes[i] == b'\r'
}

fn classify_invisible_char(
    ch: char,
    full_text: &str,
    abs_pos: usize,
    mode: crate::settings::InvisibleCharsMode,
) -> Option<(InvisibleMarker, bool)> {
    // Returns (marker, consumed_following_lf)
    match ch {
        '\r' => {
            if full_text.as_bytes().get(abs_pos + 1) == Some(&b'\n') {
                Some((InvisibleMarker::Subtle("[CRLF]", true), true))
            } else {
                Some((InvisibleMarker::Warning("[CR]".to_string()), false))
            }
        }
        '\n' => Some((InvisibleMarker::Subtle("↵", true), false)),
        '\t' => Some((InvisibleMarker::Subtle("→ ", false), false)),
        ' ' => {
            if mode == crate::settings::InvisibleCharsMode::AllWhitespace
                || is_trailing_space(full_text, abs_pos)
            {
                Some((InvisibleMarker::Subtle("·", false), false))
            } else {
                None
            }
        }
        '\u{00A0}' => Some((InvisibleMarker::Warning("[NBSP]".to_string()), false)),
        '\u{00AD}' => Some((InvisibleMarker::Warning("[SHY]".to_string()), false)),
        '\u{200B}' => Some((InvisibleMarker::Warning("[ZWSP]".to_string()), false)),
        '\u{200C}' => Some((InvisibleMarker::Warning("[ZWNJ]".to_string()), false)),
        '\u{200D}' => Some((InvisibleMarker::Warning("[ZWJ]".to_string()), false)),
        '\u{200E}' => Some((InvisibleMarker::Warning("[LRM]".to_string()), false)),
        '\u{200F}' => Some((InvisibleMarker::Warning("[RLM]".to_string()), false)),
        '\u{2028}' => Some((InvisibleMarker::Warning("[LS]".to_string()), false)),
        '\u{2029}' => Some((InvisibleMarker::Warning("[PS]".to_string()), false)),
        '\u{202A}' => Some((InvisibleMarker::Warning("[LRE]".to_string()), false)),
        '\u{202B}' => Some((InvisibleMarker::Warning("[RLE]".to_string()), false)),
        '\u{202C}' => Some((InvisibleMarker::Warning("[PDF]".to_string()), false)),
        '\u{202D}' => Some((InvisibleMarker::Warning("[LRO]".to_string()), false)),
        '\u{202E}' => Some((InvisibleMarker::Warning("[RLO]".to_string()), false)),
        '\u{2060}' => Some((InvisibleMarker::Warning("[WJ]".to_string()), false)),
        '\u{2066}' => Some((InvisibleMarker::Warning("[LRI]".to_string()), false)),
        '\u{2067}' => Some((InvisibleMarker::Warning("[RLI]".to_string()), false)),
        '\u{2068}' => Some((InvisibleMarker::Warning("[FSI]".to_string()), false)),
        '\u{2069}' => Some((InvisibleMarker::Warning("[PDI]".to_string()), false)),
        '\u{FE0E}' => Some((InvisibleMarker::Warning("[VS15]".to_string()), false)),
        '\u{FE0F}' => Some((InvisibleMarker::Warning("[VS16]".to_string()), false)),
        '\u{FEFF}' => Some((InvisibleMarker::Warning("[BOM]".to_string()), false)),
        '\x00' => Some((InvisibleMarker::Warning("[NUL]".to_string()), false)),
        '\x07' => Some((InvisibleMarker::Warning("[BEL]".to_string()), false)),
        '\x08' => Some((InvisibleMarker::Warning("[BS]".to_string()), false)),
        '\x0C' => Some((InvisibleMarker::Warning("[FF]".to_string()), false)),
        '\x1B' => Some((InvisibleMarker::Warning("[ESC]".to_string()), false)),
        '\x7F' => Some((InvisibleMarker::Warning("[DEL]".to_string()), false)),
        c if c.is_control()
            || matches!(
                c,
                '\u{2000}'..='\u{200A}' | '\u{202F}' | '\u{205F}' | '\u{3000}'
            ) =>
        {
            Some((
                InvisibleMarker::Warning(format!("[U+{:04X}]", c as u32)),
                false,
            ))
        }
        _ => None,
    }
}

/// Counts sneaky/non-standard invisible or control characters (NBSP, ZWSP, BOM, bidi overrides,
/// bare CR, ANSI ESC, NUL/control chars, exotic Unicode spaces) — excluding normal spaces, tabs,
/// LF, and CRLF so ordinary text, code, and tables never trigger false alerts.
#[must_use]
pub(super) fn count_hidden_warning_chars(text: &str) -> usize {
    let mut count = 0_usize;
    for (idx, ch) in text.char_indices() {
        if matches!(
            classify_invisible_char(
                ch,
                text,
                idx,
                crate::settings::InvisibleCharsMode::SpecialOnly
            ),
            Some((InvisibleMarker::Warning(_), _))
        ) {
            count += 1;
        }
    }
    count
}

/// Returns a concise, deduplicated list of hidden/warning character tags present in `text`
/// (up to 4 distinct kinds) for card-header hover tooltips.
#[must_use]
pub(super) fn summarize_hidden_warning_chars(text: &str) -> String {
    let mut kinds: Vec<String> = Vec::new();
    let mut extra = false;
    for (idx, ch) in text.char_indices() {
        if let Some((InvisibleMarker::Warning(tag), _)) = classify_invisible_char(
            ch,
            text,
            idx,
            crate::settings::InvisibleCharsMode::SpecialOnly,
        ) {
            let clean = tag
                .strip_prefix('[')
                .and_then(|s| s.strip_suffix(']'))
                .unwrap_or(&tag);
            if !kinds.iter().any(|k| k == clean) {
                if kinds.len() < 4 {
                    kinds.push(clean.to_string());
                } else {
                    extra = true;
                    break;
                }
            }
        }
    }
    let mut out = kinds.join(", ");
    if extra {
        out.push_str(", …");
    }
    out
}

#[derive(Clone, Copy)]
struct InvisiblePalette {
    subtle_fg: egui::Color32,
    warn_text: egui::Color32,
    warn_fill: egui::Color32,
}

impl InvisiblePalette {
    const fn for_theme(is_dark: bool) -> Self {
        if is_dark {
            Self {
                subtle_fg: egui::Color32::from_rgb(138, 152, 174),
                warn_text: egui::Color32::from_rgb(255, 196, 92),
                warn_fill: egui::Color32::from_rgb(66, 48, 18),
            }
        } else {
            Self {
                subtle_fg: egui::Color32::from_rgb(96, 108, 126),
                warn_text: egui::Color32::from_rgb(148, 66, 0),
                warn_fill: egui::Color32::from_rgb(255, 238, 204),
            }
        }
    }
}

fn flush_plain_slice(
    job: &mut egui::text::LayoutJob,
    orig_text: &str,
    plain_start: usize,
    cursor: usize,
    leading: &mut f32,
    base_fmt: &egui::TextFormat,
) {
    if plain_start < cursor {
        job.append(&orig_text[plain_start..cursor], *leading, base_fmt.clone());
        *leading = 0.0;
    }
}

fn append_invisible_marker(
    job: &mut egui::text::LayoutJob,
    base_fmt: &egui::TextFormat,
    leading: &mut f32,
    marker: InvisibleMarker,
    palette: InvisiblePalette,
) {
    let mut fmt = base_fmt.clone();
    match marker {
        InvisibleMarker::Subtle(sym, add_nl) => {
            fmt.color = palette.subtle_fg;
            job.append(sym, *leading, fmt);
            *leading = 0.0;
            if add_nl {
                job.append("\n", 0.0, base_fmt.clone());
            }
        }
        InvisibleMarker::Warning(tag) => {
            fmt.color = palette.warn_text;
            if fmt.background == egui::Color32::TRANSPARENT {
                fmt.background = palette.warn_fill;
            }
            job.append(&tag, *leading, fmt);
            *leading = 0.0;
        }
    }
}

fn reveal_invisibles_in_section(
    job: &mut egui::text::LayoutJob,
    orig_text: &str,
    section: egui::text::LayoutSection,
    mode: crate::settings::InvisibleCharsMode,
    palette: InvisiblePalette,
    skip_next_lf: &mut bool,
) {
    let sec_start = section.byte_range.start.0;
    let sec_end = section.byte_range.end.0;
    if sec_start >= sec_end || sec_end > orig_text.len() {
        return;
    }

    let mut leading = section.leading_space;
    let mut plain_start = sec_start;
    let mut cursor = sec_start;

    while cursor < sec_end {
        let Some(ch) = orig_text[cursor..sec_end].chars().next() else {
            break;
        };
        let ch_len = ch.len_utf8();

        if *skip_next_lf && ch == '\n' {
            *skip_next_lf = false;
            flush_plain_slice(
                job,
                orig_text,
                plain_start,
                cursor,
                &mut leading,
                &section.format,
            );
            cursor += ch_len;
            plain_start = cursor;
            continue;
        }
        *skip_next_lf = false;

        if let Some((marker, consumed_lf)) = classify_invisible_char(ch, orig_text, cursor, mode) {
            flush_plain_slice(
                job,
                orig_text,
                plain_start,
                cursor,
                &mut leading,
                &section.format,
            );
            append_invisible_marker(job, &section.format, &mut leading, marker, palette);
            *skip_next_lf = consumed_lf;
            cursor += ch_len;
            plain_start = cursor;
        } else {
            cursor += ch_len;
        }
    }

    if plain_start < sec_end {
        job.append(&orig_text[plain_start..sec_end], leading, section.format);
    }
}

/// Post-processes an `egui::text::LayoutJob` to visually reveal whitespace, line endings,
/// and hidden Unicode/control characters while preserving syntax and search-match highlights.
pub(super) fn reveal_invisibles_in_job(
    job: &mut egui::text::LayoutJob,
    mode: crate::settings::InvisibleCharsMode,
    is_dark: bool,
) {
    if !mode.is_enabled() || job.text.is_empty() {
        return;
    }

    let palette = InvisiblePalette::for_theme(is_dark);
    let orig_text = std::mem::take(&mut job.text);
    let orig_sections = std::mem::take(&mut job.sections);
    let mut skip_next_lf = false;

    for section in orig_sections {
        reveal_invisibles_in_section(job, &orig_text, section, mode, palette, &mut skip_next_lf);
    }
}

/// Computes the starting index into a `files` slice so that at least one matching file
/// is visible inside a preview window of size `max_visible`.
#[must_use]
pub(super) fn files_preview_start_index<T, F>(
    files: &[T],
    max_visible: usize,
    query: &str,
    mut name_of: F,
) -> usize
where
    F: FnMut(&T) -> &str,
{
    let query = query.trim();
    if query.is_empty() || files.len() <= max_visible || max_visible == 0 {
        return 0;
    }
    if files
        .iter()
        .take(max_visible)
        .any(|f| has_case_insensitive_match(name_of(f), query))
    {
        return 0;
    }
    let Some(first_match) = files
        .iter()
        .position(|f| has_case_insensitive_match(name_of(f), query))
    else {
        return 0;
    };
    first_match.min(files.len().saturating_sub(max_visible))
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn test_find_ranges_ascii_case_insensitive_multiple() {
        let text = "Hello world, hello RUST, hElLo!";
        let ranges = find_case_insensitive_ranges(text, "hello");
        assert_eq!(ranges, vec![(0, 5), (13, 18), (25, 30)]);
        assert_eq!(&text[ranges[0].0..ranges[0].1], "Hello");
        assert_eq!(&text[ranges[1].0..ranges[1].1], "hello");
        assert_eq!(&text[ranges[2].0..ranges[2].1], "hElLo");
    }

    #[test]
    fn test_find_ranges_unicode_safe() {
        let text = "Café résumé CAFÉ";
        let ranges = find_case_insensitive_ranges(text, "café");
        assert_eq!(ranges.len(), 2);
        assert_eq!(&text[ranges[0].0..ranges[0].1], "Café");
        assert_eq!(&text[ranges[1].0..ranges[1].1], "CAFÉ");

        // Turkish dotted capital I expands in to_lowercase(); must never panic.
        let turkish = "İstanbul is great";
        let t_ranges = find_case_insensitive_ranges(turkish, "İst");
        assert_eq!(t_ranges.len(), 1);
        assert_eq!(&turkish[t_ranges[0].0..t_ranges[0].1], "İst");
    }

    #[test]
    fn test_format_preview_for_search_keeps_prefix_when_match_already_visible() {
        let text = format!("needle at start {}", "x".repeat(250));
        let preview = format_preview_for_search(&text, "needle", 180);
        assert!(preview.starts_with("needle at start"));
        assert!(preview.ends_with("..."));
    }

    #[test]
    fn test_format_preview_for_search_shifts_long_text_to_reveal_match() {
        let prefix = "alpha beta gamma ".repeat(20); // 340 chars
        let suffix = " delta epsilon zeta".repeat(20);
        let text = format!("{prefix}TARGET_TOKEN{suffix}");
        let preview = format_preview_for_search(&text, "target_token", 120);
        assert!(
            preview.starts_with('…'),
            "expected leading ellipsis, got: {preview:?}"
        );
        assert!(
            preview.ends_with('…'),
            "expected trailing ellipsis, got: {preview:?}"
        );
        assert!(
            preview.contains("TARGET_TOKEN"),
            "expected match to be visible in shifted preview: {preview:?}"
        );
        assert!(preview.chars().count() <= 122);
    }

    #[test]
    fn test_format_preview_for_search_handles_match_at_very_end() {
        let text = format!("{}FINAL_NEEDLE", "a".repeat(300));
        let preview = format_preview_for_search(&text, "final_needle", 100);
        assert!(preview.starts_with('…'));
        assert!(!preview.ends_with('…'));
        assert!(preview.ends_with("FINAL_NEEDLE"));
    }

    #[test]
    fn test_build_code_preview_shifts_lines_around_match() {
        let mut lines = Vec::new();
        for i in 1..=30 {
            if i == 22 {
                lines.push("    let target_secret_fn = compute();".to_string());
            } else {
                lines.push(format!("    let var_{i} = {i};"));
            }
        }
        let code = lines.join("\n");
        let preview = build_code_preview_for_search(&code, "target_secret_fn", 8);
        assert!(preview.starts_with("// ... (line 22)\n"));
        assert!(preview.contains("target_secret_fn"));
        assert!(preview.ends_with("\n// ... (more lines)"));
    }

    #[test]
    fn test_count_case_insensitive_matches_ascii_and_unicode() {
        assert_eq!(count_case_insensitive_matches("foo FOO Foo", "foo"), 3);
        assert_eq!(count_case_insensitive_matches("aaaa", "aa"), 2);
        assert_eq!(count_case_insensitive_matches("Café and CAFÉ", "café"), 2);
        assert_eq!(count_case_insensitive_matches("hello", ""), 0);
    }

    #[test]
    fn test_parse_search_terms_and_multi_term_highlighting() {
        assert_eq!(
            parse_search_terms(r#"  chrome "connection refused" 5432  "#),
            vec!["chrome", "connection refused", "5432"]
        );
        assert_eq!(
            parse_search_terms(r#""unclosed phrase"#),
            vec!["unclosed phrase"]
        );
        assert_eq!(parse_search_terms(r#"  ""  "#), Vec::<String>::new());

        let text = "Error: connection refused on port 5432";
        let ranges = find_case_insensitive_ranges(text, "error 5432");
        assert_eq!(ranges.len(), 2);
        assert_eq!(&text[ranges[0].0..ranges[0].1], "Error");
        assert_eq!(&text[ranges[1].0..ranges[1].1], "5432");

        // Overlapping terms merge into a single clean highlight span.
        let overlap = find_case_insensitive_ranges("foobar", "foob obar");
        assert_eq!(overlap, vec![(0, 6)]);
    }

    #[test]
    fn test_build_code_preview_prefers_line_matching_most_terms() {
        let mut lines = vec!["// error header".to_string()];
        for i in 2..=25 {
            if i == 20 {
                lines.push("    log::error!(\"port 5432 refused\");".to_string());
            } else {
                lines.push(format!("    let x_{i} = {i};"));
            }
        }
        let code = lines.join("\n");
        let preview = build_code_preview_for_search(&code, "error 5432", 8);
        assert!(preview.starts_with("// ... (line 20)\n"));
        assert!(preview.contains("port 5432 refused"));
    }

    #[test]
    fn test_build_code_preview_windows_long_single_line() {
        let minified = format!(
            "{{\"pad\":\"{}\",\"needle\":\"found_me\",\"tail\":\"{}\"}}",
            "x".repeat(400),
            "y".repeat(400)
        );
        let preview = build_code_preview_for_search(&minified, "found_me", 8);
        assert!(preview.contains("found_me"));
        assert!(preview.starts_with('…'));
        assert!(preview.ends_with('…'));
    }

    #[test]
    fn test_apply_highlights_to_job_splits_sections_preserving_text() {
        let mut job = egui::text::LayoutJob::default();
        let base_a = egui::TextFormat::simple(
            egui::FontId::monospace(12.0),
            egui::Color32::from_rgb(200, 200, 200),
        );
        let base_b = egui::TextFormat::simple(
            egui::FontId::monospace(12.0),
            egui::Color32::from_rgb(100, 180, 255),
        );
        // Match "foo_bar" spans across two syntax-highlighted sections!
        job.append("let foo", 0.0, base_a);
        job.append("_bar = 1;", 0.0, base_b);

        apply_highlights_to_job(&mut job, "foo_bar", true);
        assert_eq!(job.text, "let foo_bar = 1;");

        let (text_color, bg_color) = crate::theme::search_highlight_colors(true);
        let highlighted: String = job
            .sections
            .iter()
            .filter(|s| s.format.background == bg_color && s.format.color == text_color)
            .map(|s| &job.text[s.byte_range.start.0..s.byte_range.end.0])
            .collect();
        assert_eq!(highlighted, "foo_bar");
    }

    #[test]
    fn test_files_preview_start_index_shifts_to_matching_file() {
        let files = ["a.txt", "b.txt", "c.txt", "d.txt", "target.rs", "z.txt"];
        assert_eq!(files_preview_start_index(&files, 3, "", |s| s), 0);
        assert_eq!(files_preview_start_index(&files, 3, "b.txt", |s| s), 0);
        assert_eq!(files_preview_start_index(&files, 3, "target", |s| s), 3);
        assert_eq!(files_preview_start_index(&files, 1, "target", |s| s), 4);
    }

    #[test]
    fn test_reveal_invisibles_special_only_and_all_whitespace() {
        use crate::settings::InvisibleCharsMode;

        let sample = "a\tb c  \r\nd\u{00A0}e\u{200B}f\u{FEFF}\u{202E}\x1B\ng";
        let base = egui::TextFormat::simple(
            egui::FontId::monospace(12.0),
            egui::Color32::from_rgb(220, 220, 220),
        );

        // Off leaves job untouched
        let mut off_job = build_highlighted_job(sample, "", base.clone(), true);
        reveal_invisibles_in_job(&mut off_job, InvisibleCharsMode::Off, true);
        assert_eq!(off_job.text, sample);

        // SpecialOnly keeps inner space between b and c, but marks trailing spaces, tabs, CRLF, LF, NBSP, ZWSP, BOM, RLO, ESC
        let mut special_job = build_highlighted_job(sample, "", base.clone(), true);
        reveal_invisibles_in_job(&mut special_job, InvisibleCharsMode::SpecialOnly, true);
        assert_eq!(
            special_job.text,
            "a→ b c··[CRLF]\nd[NBSP]e[ZWSP]f[BOM][RLO][ESC]↵\ng"
        );

        // AllWhitespace also reveals inner space as '·'
        let mut all_job = build_highlighted_job(sample, "", base, true);
        reveal_invisibles_in_job(&mut all_job, InvisibleCharsMode::AllWhitespace, true);
        assert_eq!(
            all_job.text,
            "a→ b·c··[CRLF]\nd[NBSP]e[ZWSP]f[BOM][RLO][ESC]↵\ng"
        );

        // Raw preview preserves ZWSP and CRLF when preserve_invisibles is true
        let raw_preview = format_preview_for_search_with_invisibles(sample, "", 180, true);
        assert!(raw_preview.contains('\u{200B}'));
        assert!(raw_preview.contains("\r\n"));
        let code_preview = build_code_preview_for_search_with_invisibles("a\r\nb", "", 8, true);
        assert_eq!(code_preview, "a\r\nb");

        // Mode cycling
        assert_eq!(
            InvisibleCharsMode::Off.next(),
            InvisibleCharsMode::SpecialOnly
        );
        assert_eq!(
            InvisibleCharsMode::SpecialOnly.next(),
            InvisibleCharsMode::AllWhitespace
        );
        assert_eq!(
            InvisibleCharsMode::AllWhitespace.next(),
            InvisibleCharsMode::Off
        );

        // Hidden warning char counting ignores normal spaces/tabs/LF/CRLF
        assert_eq!(count_hidden_warning_chars("hello\tworld\r\nline 2  \n"), 0);
        assert_eq!(count_hidden_warning_chars(sample), 5);
        assert_eq!(
            summarize_hidden_warning_chars(sample),
            "NBSP, ZWSP, BOM, RLO, …"
        );
    }
}
