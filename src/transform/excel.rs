//! Excel / Table TSV & Markdown parsing, spreadsheet transforms, and Form Mode value extraction.

use super::cleanup::strip_invisible_and_normalize_newlines;
use super::{TransformError, TransformOutput};
use crate::db::{ClipboardItem, ItemKind};

/// Checks whether `text` looks like a multi-row TSV, CSV, or semicolon-separated table.
pub(super) fn is_likely_tabular(text: &str) -> bool {
    parse_tabular_rows(text).is_some()
}

/// Returns `(rows, cols)` if `text` is a recognized spreadsheet/tabular snippet
/// (multi-row TSV/CSV/semicolon table, or single-row/single-column native Excel copy).
#[must_use]
pub(crate) fn tabular_dimensions(text: &str, is_excel: bool) -> Option<(usize, usize)> {
    if let Some(rows) = parse_tabular_rows(text) {
        let cols = rows.iter().map(Vec::len).max().unwrap_or(0);
        if rows.len() >= 2 && cols >= 2 {
            return Some((rows.len(), cols));
        }
    }
    if is_excel {
        let normalized = strip_invisible_and_normalize_newlines(text);
        let trimmed = normalized.trim_end_matches('\n');
        if trimmed.is_empty() {
            return None;
        }
        if !trimmed.contains('\n') && trimmed.contains('\t') {
            let cols = trimmed.split('\t').count();
            if cols >= 2 {
                return Some((1, cols));
            }
        } else if !trimmed.contains('\t') && trimmed.contains('\n') {
            let rows = trimmed.lines().count();
            if rows >= 2 {
                return Some((rows, 1));
            }
        }
    }
    None
}

/// Parses recognized spreadsheet/tabular text (multi-row TSV/CSV/semicolon, or single-row /
/// single-column native Excel copy) into a 2D cell grid for Quick Look rendering.
#[must_use]
pub(crate) fn parse_tabular_preview(text: &str, is_excel: bool) -> Option<Vec<Vec<String>>> {
    if let Some(rows) = parse_tabular_rows(text) {
        let cols = rows.iter().map(Vec::len).max().unwrap_or(0);
        if rows.len() >= 2 && cols >= 2 {
            return Some(rows);
        }
    }
    if is_excel {
        let normalized = strip_invisible_and_normalize_newlines(text);
        let trimmed = normalized.trim_end_matches('\n');
        if trimmed.is_empty() {
            return None;
        }
        if !trimmed.contains('\n') && trimmed.contains('\t') {
            let cells: Vec<String> = trimmed.split('\t').map(ToOwned::to_owned).collect();
            if cells.len() >= 2 {
                return Some(vec![cells]);
            }
        } else if !trimmed.contains('\t') && trimmed.contains('\n') {
            let rows: Vec<Vec<String>> = trimmed.lines().map(|l| vec![l.to_owned()]).collect();
            if rows.len() >= 2 {
                return Some(rows);
            }
        }
    }
    None
}

/// Parses TSV (with RFC 4180 Excel quoting for embedded newlines/tabs/quotes), CSV, or
/// semicolon-separated tabular rows (requiring at least 2 rows and 2 columns).
pub(super) fn parse_tabular_rows(input: &str) -> Option<Vec<Vec<String>>> {
    let normalized = strip_invisible_and_normalize_newlines(input);

    // 1. TSV: unambiguous tab-delimited rows (e.g., copied from Excel, Sheets, or SQL clients)
    if normalized.contains('\t') {
        let tsv_rows = parse_tsv_grid(&normalized);
        let multi_col_rows = tsv_rows.iter().filter(|r| r.len() >= 2).count();
        if tsv_rows.len() >= 2 && multi_col_rows >= 2 {
            return Some(tsv_rows);
        }
    }

    let lines: Vec<&str> = normalized
        .lines()
        .filter(|line| !line.trim().is_empty())
        .collect();
    if lines.len() < 2 {
        return None;
    }

    // 2. CSV or semicolon-separated with RFC 4180 quoting and consistent column counts
    for delimiter in [',', ';'] {
        if !lines[0].contains(delimiter) {
            continue;
        }
        let rows: Vec<Vec<String>> = lines
            .iter()
            .map(|l| parse_delimited_line(l, delimiter))
            .collect();
        let cols = rows[0].len();
        if cols >= 2 && rows.iter().all(|r| r.len() == cols) {
            return Some(rows);
        }
    }

    None
}

/// Parses Excel-style TSV text supporting `"..."`-quoted cells containing embedded newlines,
/// tabs, or doubled quotes (`""`). Falls back to literal tab splitting if an unclosed quote
/// would otherwise swallow the rest of the table. Drops trailing empty rows appended by Excel.
fn parse_tsv_grid(normalized: &str) -> Vec<Vec<String>> {
    let mut rows: Vec<Vec<String>> = Vec::new();
    let mut row: Vec<String> = Vec::new();
    let mut cell = String::new();
    let mut chars = normalized.chars().peekable();
    let mut in_quotes = false;

    while let Some(ch) = chars.next() {
        if in_quotes {
            if ch == '"' {
                if chars.peek() == Some(&'"') {
                    chars.next();
                    cell.push('"');
                } else {
                    in_quotes = false;
                }
            } else {
                cell.push(ch);
            }
            continue;
        }

        match ch {
            '"' if cell.is_empty() => in_quotes = true,
            '\t' => {
                row.push(std::mem::take(&mut cell));
            }
            '\n' => {
                row.push(std::mem::take(&mut cell));
                rows.push(std::mem::take(&mut row));
            }
            _ => cell.push(ch),
        }
    }

    if in_quotes {
        // Unclosed quote would have swallowed subsequent tabs/rows — fall back to literal TSV.
        rows = normalized
            .lines()
            .map(|line| line.split('\t').map(ToString::to_string).collect())
            .collect();
    } else if !cell.is_empty() || !row.is_empty() {
        row.push(cell);
        rows.push(row);
    }

    while rows
        .last()
        .is_some_and(|r| r.iter().all(|c| c.trim().is_empty()))
    {
        rows.pop();
    }
    rows
}

/// Formats a single cell for Excel TSV output, quoting it when it contains `\t`, `\n`, `\r`, or `"`.
fn format_tsv_cell(cell: &str) -> String {
    if cell.contains(['\t', '\n', '\r', '"']) {
        format!("\"{}\"", cell.replace('"', "\"\""))
    } else {
        cell.to_string()
    }
}

/// Formats a 2D grid as Excel-ready TSV.
fn format_tsv_grid(rows: &[Vec<String>]) -> String {
    rows.iter()
        .map(|row| {
            row.iter()
                .map(|cell| format_tsv_cell(cell))
                .collect::<Vec<_>>()
                .join("\t")
        })
        .collect::<Vec<_>>()
        .join("\n")
}

/// Parses a spreadsheet grid from TSV (including single-row TSV), CSV/semicolon tables, or
/// (when `allow_single_column` is true) newline-separated single-column Excel selections.
fn parse_excel_grid(input: &str, allow_single_column: bool) -> Option<Vec<Vec<String>>> {
    let normalized = strip_invisible_and_normalize_newlines(input);
    parse_excel_grid_normalized(&normalized, allow_single_column)
}

fn parse_excel_grid_normalized(
    normalized: &str,
    allow_single_column: bool,
) -> Option<Vec<Vec<String>>> {
    if normalized.trim().is_empty() {
        return None;
    }

    if normalized.contains('\t') {
        let tsv_rows = parse_tsv_grid(normalized);
        if tsv_rows.iter().any(|r| r.len() >= 2) {
            return Some(tsv_rows);
        }
    }

    if let Some(rows) = parse_tabular_rows(normalized) {
        return Some(rows);
    }

    if allow_single_column {
        let mut rows: Vec<Vec<String>> = normalized
            .lines()
            .map(|line| vec![line.to_string()])
            .collect();
        while rows
            .last()
            .is_some_and(|r| r.iter().all(|c| c.trim().is_empty()))
        {
            rows.pop();
        }
        if !rows.is_empty() {
            return Some(rows);
        }
    }

    None
}

/// Maximum number of values accepted into a sequential Form Mode Paste Next queue.
pub(crate) const MAX_FORM_MODE_VALUES: usize = 500;

/// Extracts ordered values from a clipboard item for sequential Form Mode pasting via Paste Next.
///
/// Supports single-row TSV, multi-row TSV/CSV/semicolon tables (flattened row-by-row),
/// single-column native Excel copies (`item.is_excel`), and ordinary multiline text (one
/// value per line). Empty table cells and text lines are preserved so they advance the form
/// cursor without pasting.
#[must_use]
pub(crate) fn extract_form_mode_cells(item: &ClipboardItem) -> Option<Vec<String>> {
    if matches!(
        item.kind,
        ItemKind::Image | ItemKind::Files | ItemKind::Secret
    ) {
        return None;
    }

    let normalized = strip_invisible_and_normalize_newlines(&item.content);
    if normalized.trim().is_empty() {
        return None;
    }

    let cells: Vec<String> = if normalized.contains('\t') {
        let rows = parse_tsv_grid(&normalized);
        if !rows.iter().any(|r| r.len() >= 2) {
            return None;
        }
        rows.into_iter().flatten().collect()
    } else if let Some(rows) = parse_tabular_rows(&normalized) {
        rows.into_iter().flatten().collect()
    } else if item.is_excel {
        // Single-column Excel selection: preserve internal empty lines as empty cells,
        // dropping only Excel's trailing newline(s).
        let mut lines: Vec<String> = normalized.lines().map(ToString::to_string).collect();
        while lines.last().is_some_and(String::is_empty) {
            lines.pop();
        }
        lines
    } else if item.kind == ItemKind::Text {
        // For ordinary text, the user explicitly opts into line-by-line pasting from the
        // card menu. Preserve blank lines as empty values; `PasteStackState` advances past
        // them without writing to the clipboard.
        normalized.lines().map(ToString::to_string).collect()
    } else {
        return None;
    };

    if cells.len() < 2 || cells.len() > MAX_FORM_MODE_VALUES {
        return None;
    }
    Some(cells)
}

pub(super) fn is_excel_transposable(text: &str, is_excel: bool) -> bool {
    let Some(rows) = parse_excel_grid(text, is_excel) else {
        return false;
    };
    let max_cols = rows.iter().map(Vec::len).max().unwrap_or(0);
    rows.len() >= 2 || max_cols >= 2
}

pub(super) fn is_excel_cleanable(text: &str, is_excel: bool) -> bool {
    parse_excel_grid(text, is_excel).is_some()
}

pub(super) fn is_excel_deduplicatable(text: &str, is_excel: bool) -> bool {
    parse_excel_grid(text, is_excel).is_some_and(|rows| rows.len() >= 2)
}

pub(super) fn excel_transpose_detailed(input: &str) -> Result<TransformOutput, TransformError> {
    let rows = parse_excel_grid(input, true).ok_or(TransformError::InvalidTable)?;
    let row_count = rows.len();
    let col_count = rows.iter().map(Vec::len).max().unwrap_or(0);
    if row_count == 0 || col_count == 0 || (row_count == 1 && col_count == 1) {
        return Err(TransformError::InvalidTable);
    }

    let mut transposed = Vec::with_capacity(col_count);
    for col in 0..col_count {
        let mut new_row = Vec::with_capacity(row_count);
        for row in &rows {
            new_row.push(row.get(col).cloned().unwrap_or_default());
        }
        transposed.push(new_row);
    }

    Ok(TransformOutput {
        text: format_tsv_grid(&transposed),
        summary: Some(format!("{row_count}×{col_count} → {col_count}×{row_count}")),
    })
}

fn clean_single_cell(raw: &str) -> String {
    let normalized = strip_invisible_and_normalize_newlines(raw);
    normalized
        .lines()
        .map(|line| line.split_whitespace().collect::<Vec<_>>().join(" "))
        .collect::<Vec<_>>()
        .join("\n")
        .trim()
        .to_string()
}

pub(super) fn excel_trim_clean_cells_detailed(
    input: &str,
) -> Result<TransformOutput, TransformError> {
    // Normalize only line endings before splitting so NBSP / zero-width chars remain visible
    // to `clean != cell` and are accurately reflected in the cleaned-cell summary.
    let raw_lf = input.replace("\r\n", "\n").replace('\r', "\n");
    let rows = parse_excel_grid_normalized(&raw_lf, true).ok_or(TransformError::InvalidTable)?;
    let mut cleaned_cells: usize = 0;
    let cleaned: Vec<Vec<String>> = rows
        .into_iter()
        .map(|row| {
            row.into_iter()
                .map(|cell| {
                    let clean = clean_single_cell(&cell);
                    if clean != cell {
                        cleaned_cells += 1;
                    }
                    clean
                })
                .collect()
        })
        .collect();

    let summary = if cleaned_cells == 0 {
        "cells already clean".to_string()
    } else if cleaned_cells == 1 {
        "cleaned 1 cell".to_string()
    } else {
        format!("cleaned {cleaned_cells} cells")
    };

    Ok(TransformOutput {
        text: format_tsv_grid(&cleaned),
        summary: Some(summary),
    })
}

pub(super) fn excel_deduplicate_rows_detailed(
    input: &str,
) -> Result<TransformOutput, TransformError> {
    let rows = parse_excel_grid(input, true).ok_or(TransformError::InvalidTable)?;
    if rows.len() < 2 {
        return Err(TransformError::InvalidTable);
    }

    let original_len = rows.len();
    let mut seen = std::collections::HashSet::with_capacity(original_len);
    let mut unique = Vec::with_capacity(original_len);
    for row in rows {
        if seen.insert(row.clone()) {
            unique.push(row);
        }
    }

    let removed = original_len - unique.len();
    let summary = if removed == 0 {
        format!("{} unique rows", unique.len())
    } else if removed == 1 {
        format!("removed 1 duplicate row, {} kept", unique.len())
    } else {
        format!("removed {removed} duplicate rows, {} kept", unique.len())
    };

    Ok(TransformOutput {
        text: format_tsv_grid(&unique),
        summary: Some(summary),
    })
}

fn looks_like_prose_sentence(s: &str) -> bool {
    s.split_whitespace().count() > 12 && s.ends_with(['.', '?', '!'])
}

fn looks_like_delimited_list(items: &[String]) -> bool {
    if items.len() < 2 {
        return false;
    }
    if items.len() == 2 {
        return items.iter().all(|item| {
            item.chars().count() <= 40
                && item.split_whitespace().count() <= 5
                && !item.ends_with(['.', '?', '!'])
        });
    }
    let total_chars: usize = items.iter().map(|item| item.chars().count()).sum();
    let long_clause_count = items
        .iter()
        .filter(|item| item.split_whitespace().count() > 10)
        .count();
    total_chars / items.len() <= 80 && long_clause_count * 2 < items.len()
}

/// Extracts clean list items from a comma-, semicolon-, or newline-separated list for Excel
/// conversion. Rejects multi-column TSV tables, Markdown pipe tables, and ordinary prose.
pub(super) fn parse_list_items(input: &str) -> Option<Vec<String>> {
    let normalized = strip_invisible_and_normalize_newlines(input);
    let trimmed = normalized.trim();
    if trimmed.is_empty() || trimmed.contains('\t') || parse_markdown_table(trimmed).is_some() {
        return None;
    }

    if trimmed.contains('\n') {
        let items: Vec<String> = trimmed
            .lines()
            .map(str::trim)
            .filter(|line| !line.is_empty())
            .map(ToString::to_string)
            .collect();
        if items.len() < 2 || items.iter().any(|line| line.chars().count() > 120) {
            return None;
        }
        let prose_lines = items
            .iter()
            .filter(|line| looks_like_prose_sentence(line))
            .count();
        return (prose_lines * 2 < items.len()).then_some(items);
    }

    for delimiter in [',', ';'] {
        if !trimmed.contains(delimiter) {
            continue;
        }
        let items: Vec<String> = parse_delimited_line(trimmed, delimiter)
            .into_iter()
            .map(|item| item.trim().to_string())
            .filter(|item| !item.is_empty())
            .collect();
        if looks_like_delimited_list(&items) {
            return Some(items);
        }
    }

    None
}

pub(super) fn is_convertible_list(text: &str) -> bool {
    parse_list_items(text).is_some()
}

pub(super) fn list_to_excel_column_detailed(
    input: &str,
) -> Result<TransformOutput, TransformError> {
    let items = parse_list_items(input).ok_or(TransformError::InvalidTable)?;
    let count = items.len();
    let text = items
        .iter()
        .map(|item| format_tsv_cell(item))
        .collect::<Vec<_>>()
        .join("\n");
    Ok(TransformOutput {
        text,
        summary: Some(format!("{count} items → column")),
    })
}

pub(super) fn list_to_excel_row_detailed(input: &str) -> Result<TransformOutput, TransformError> {
    let items = parse_list_items(input).ok_or(TransformError::InvalidTable)?;
    let count = items.len();
    let text = items
        .iter()
        .map(|item| format_tsv_cell(item))
        .collect::<Vec<_>>()
        .join("\t");
    Ok(TransformOutput {
        text,
        summary: Some(format!("{count} items → row")),
    })
}

/// Splits a single Markdown pipe-table row, honoring escaped pipes (`\|`).
fn split_markdown_table_row(line: &str) -> Option<Vec<String>> {
    let trimmed = line.trim();
    if !trimmed.contains('|') {
        return None;
    }
    let inner = trimmed.strip_prefix('|').unwrap_or(trimmed);
    let inner = inner.strip_suffix('|').unwrap_or(inner);

    let mut cells = Vec::new();
    let mut current = String::new();
    let mut chars = inner.chars().peekable();
    while let Some(ch) = chars.next() {
        if ch == '\\' && chars.peek() == Some(&'|') {
            chars.next();
            current.push('|');
        } else if ch == '|' {
            cells.push(current.trim().to_string());
            current.clear();
        } else {
            current.push(ch);
        }
    }
    cells.push(current.trim().to_string());
    (cells.len() >= 2).then_some(cells)
}

fn is_markdown_separator_cell(cell: &str) -> bool {
    let trimmed = cell.trim();
    let core = trimmed.strip_prefix(':').unwrap_or(trimmed);
    let core = core.strip_suffix(':').unwrap_or(core);
    core.len() >= 3 && core.chars().all(|c| c == '-')
}

/// Parses a GitHub-Flavored Markdown pipe table (header + alignment separator + ≥ 1 data row).
pub(super) fn parse_markdown_table(input: &str) -> Option<Vec<Vec<String>>> {
    let normalized = strip_invisible_and_normalize_newlines(input);
    let lines: Vec<&str> = normalized
        .lines()
        .map(str::trim)
        .filter(|line| !line.is_empty())
        .collect();
    if lines.len() < 3 {
        return None;
    }

    let header = split_markdown_table_row(lines[0])?;
    let sep = split_markdown_table_row(lines[1])?;
    if sep.len() != header.len() || !sep.iter().all(|c| is_markdown_separator_cell(c)) {
        return None;
    }

    let mut rows = Vec::with_capacity(lines.len() - 1);
    rows.push(header);
    for line in &lines[2..] {
        let cells = split_markdown_table_row(line)?;
        rows.push(cells);
    }
    Some(rows)
}

pub(super) fn markdown_table_to_excel_detailed(
    input: &str,
) -> Result<TransformOutput, TransformError> {
    let rows = parse_markdown_table(input).ok_or(TransformError::InvalidTable)?;
    let row_count = rows.len();
    let col_count = rows.iter().map(Vec::len).max().unwrap_or(0);
    Ok(TransformOutput {
        text: format_tsv_grid(&rows),
        summary: Some(format!("{row_count}×{col_count} table → Excel")),
    })
}

/// Parses a single delimited line (CSV / semicolon) supporting quoted fields and `""` escapes.
fn parse_delimited_line(line: &str, delimiter: char) -> Vec<String> {
    let mut fields = Vec::new();
    let mut current = String::new();
    let mut chars = line.chars().peekable();
    let mut in_quotes = false;

    while let Some(ch) = chars.next() {
        if in_quotes {
            if ch == '"' {
                if chars.peek() == Some(&'"') {
                    chars.next();
                    current.push('"');
                } else {
                    in_quotes = false;
                }
            } else {
                current.push(ch);
            }
        } else if ch == '"' && current.trim().is_empty() {
            current.clear();
            in_quotes = true;
        } else if ch == delimiter {
            fields.push(std::mem::take(&mut current));
        } else {
            current.push(ch);
        }
    }

    fields.push(current);
    fields
}
