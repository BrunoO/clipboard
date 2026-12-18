//! Lightweight, zero-dependency detection and statistical summary (`Count`, `Sum`, `Average`,
//! `Min`, `Max`, `Median`) for clipboard cards containing numerical lists or spreadsheet tables.
//!
//! Supports English (`1,234.56`) and French/European (`1 234,56`, `1.234,56`, NBSP/NNBSP)
//! formatting, consistent currency symbols (`€`, `$`, `£`, `¥`, `CHF`), percentages (`%`),
//! and accounting negatives `(123.45)`, while rejecting dates, IPs, phone numbers, and
//! leading-zero identifiers.

#![deny(unsafe_code)]

use crate::db::ItemKind;

/// Upper bound on input byte length analyzed so huge clipboard payloads never stall the UI.
const MAX_SCAN_BYTES: usize = 256 * 1024;
/// Upper bound on parsed numeric values per series.
const MAX_VALUES_PER_SERIES: usize = 10_000;
/// Minimum numeric values required before displaying summary statistics.
const MIN_NUMERIC_VALUES: usize = 2;
/// Minimum ratio of numeric tokens among non-empty tokens in a list or table column.
const MIN_NUMERIC_DENSITY: f64 = 0.80;

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub(crate) enum DecimalSep {
    Dot,
    Comma,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub(crate) enum UnitStyle {
    None,
    Prefix(&'static str),
    Suffix(&'static str),
}

#[derive(Debug, Clone)]
pub(crate) struct NumericSeriesStats {
    pub(crate) label: Option<String>,
    pub(crate) col_index: Option<usize>,
    pub(crate) count: usize,
    pub(crate) sum: f64,
    pub(crate) average: f64,
    pub(crate) min: f64,
    pub(crate) max: f64,
    pub(crate) median: f64,
    pub(crate) max_decimals: usize,
    pub(crate) decimal_sep: DecimalSep,
    pub(crate) unit: UnitStyle,
}

#[derive(Debug, Clone)]
pub(crate) struct NumericSummary {
    pub(crate) series: Vec<NumericSeriesStats>,
}

impl NumericSummary {
    /// Returns the sole numeric series when the card has exactly one summarized series.
    #[must_use]
    pub(crate) fn primary(&self) -> Option<&NumericSeriesStats> {
        (self.series.len() == 1).then(|| &self.series[0])
    }

    /// Returns statistics for a specific 0-based table column, if numeric.
    #[must_use]
    pub(crate) fn for_column(&self, col_idx: usize) -> Option<&NumericSeriesStats> {
        self.series.iter().find(|s| s.col_index == Some(col_idx))
    }
}

impl NumericSeriesStats {
    /// Formats a computed value for human-readable UI display (with unit and thousands spacing).
    #[must_use]
    pub(crate) fn format_display(&self, value: f64, is_derived_fraction: bool) -> String {
        let decimals = self.target_decimals(is_derived_fraction);
        let formatted = format_number_grouped(value, decimals, self.decimal_sep, true);
        match self.unit {
            UnitStyle::None => formatted,
            UnitStyle::Prefix(sym) => format!("{sym}{formatted}"),
            UnitStyle::Suffix(sym) => format!("{formatted}{sym}"),
        }
    }

    /// Formats a computed value as a clean raw number for click-to-copy (no currency, no
    /// thousands separators, preserving the input's decimal separator).
    #[must_use]
    pub(crate) fn format_raw(&self, value: f64, is_derived_fraction: bool) -> String {
        let decimals = self.target_decimals(is_derived_fraction);
        format_number_grouped(value, decimals, self.decimal_sep, false)
    }

    fn target_decimals(&self, is_derived_fraction: bool) -> usize {
        if is_derived_fraction {
            self.max_decimals.clamp(2, 4)
        } else {
            self.max_decimals.min(4)
        }
    }
}

/// Analyzes clipboard text for numerical lists or numeric table columns.
///
/// Only runs on `ItemKind::Text` (never on `Secret`, `Code`, `Url`, `Color`, `Files`, or `Image`).
#[must_use]
pub(crate) fn analyze_numeric_data(
    text: &str,
    kind: ItemKind,
    is_excel: bool,
) -> Option<NumericSummary> {
    if kind != ItemKind::Text || text.len() > MAX_SCAN_BYTES {
        return None;
    }
    let trimmed = text.trim();
    if trimmed.is_empty() {
        return None;
    }

    // 1. Multi-line list of single numbers (checked before CSV parsing so French comma-decimal
    // lists like `1 250,50 €\n349,50 €` are not mis-split into 2-column comma CSVs).
    let lines: Vec<&str> = trimmed
        .lines()
        .map(str::trim)
        .filter(|l| !l.is_empty())
        .collect();
    if !trimmed.contains('\t') && !trimmed.contains(';') && lines.len() >= MIN_NUMERIC_VALUES {
        if let Some(stats) = analyze_token_slice(&lines, None, None) {
            return Some(NumericSummary {
                series: vec![stats],
            });
        }
    }

    // 2. Tabular data (TSV / CSV / Excel selection)
    if let Some(rows) = crate::transform::parse_tabular_preview(text, is_excel) {
        if let Some(summary) = analyze_table_rows(&rows) {
            return Some(summary);
        }
    }

    // 3. Single-line delimited list (`10, 20, 30` or `12,5; 18,0; 9,5`)
    if lines.len() == 1 {
        let line = lines[0];
        let parts: Vec<&str> = if line.contains(';') {
            line.split(';')
                .map(str::trim)
                .filter(|s| !s.is_empty())
                .collect()
        } else if line.contains(", ") {
            line.split(", ")
                .map(str::trim)
                .filter(|s| !s.is_empty())
                .collect()
        } else {
            Vec::new()
        };
        if parts.len() >= MIN_NUMERIC_VALUES {
            // Require 100% numeric tokens on single-line lists so ordinary clauses never match.
            if let Some(stats) = analyze_token_slice_with_density(&parts, None, None, 1.0) {
                return Some(NumericSummary {
                    series: vec![stats],
                });
            }
        }
    }

    None
}

fn analyze_table_rows(rows: &[Vec<String>]) -> Option<NumericSummary> {
    if rows.is_empty() {
        return None;
    }
    let ncols = rows.iter().map(Vec::len).max().unwrap_or(0);
    if ncols == 0 {
        return None;
    }

    // Single-row horizontal Excel selection (e.g. `10\t20\t30`)
    if rows.len() == 1 {
        let cells: Vec<&str> = rows[0]
            .iter()
            .map(|s| s.trim())
            .filter(|s| !s.is_empty())
            .collect();
        if let Some(stats) = analyze_token_slice(&cells, None, None) {
            return Some(NumericSummary {
                series: vec![stats],
            });
        }
        return None;
    }

    let mut series = Vec::new();
    for col_idx in 0..ncols {
        let col_cells: Vec<&str> = rows
            .iter()
            .filter_map(|r| r.get(col_idx).map(|s| s.trim()))
            .collect();
        if col_cells.len() < MIN_NUMERIC_VALUES {
            continue;
        }

        // Check if row 0 is a non-numeric header label while rows 1.. are numeric.
        let first_cell = col_cells[0];
        let first_is_header = !first_cell.is_empty()
            && parse_raw_token(first_cell).is_none()
            && col_cells.len() > MIN_NUMERIC_VALUES;

        let (label, data_slice) = if first_is_header {
            (Some(first_cell.to_string()), &col_cells[1..])
        } else {
            (None, &col_cells[..])
        };

        let non_empty: Vec<&str> = data_slice
            .iter()
            .copied()
            .filter(|s| !s.is_empty())
            .collect();
        if let Some(stats) = analyze_token_slice(&non_empty, label, Some(col_idx)) {
            series.push(stats);
        }
    }

    if series.is_empty() {
        None
    } else {
        Some(NumericSummary { series })
    }
}

fn analyze_token_slice(
    tokens: &[&str],
    label: Option<String>,
    col_index: Option<usize>,
) -> Option<NumericSeriesStats> {
    analyze_token_slice_with_density(tokens, label, col_index, MIN_NUMERIC_DENSITY)
}

fn analyze_token_slice_with_density(
    tokens: &[&str],
    label: Option<String>,
    col_index: Option<usize>,
    min_density: f64,
) -> Option<NumericSeriesStats> {
    if tokens.len() < MIN_NUMERIC_VALUES {
        return None;
    }

    // Pass 1: tokenize candidates and infer a consistent decimal separator across the series.
    let mut raw_tokens = Vec::with_capacity(tokens.len().min(MAX_VALUES_PER_SERIES));
    let mut dot_clues = 0usize;
    let mut comma_clues = 0usize;

    for &tok in tokens.iter().take(MAX_VALUES_PER_SERIES) {
        if let Some(rt) = parse_raw_token(tok) {
            match rt.sep_clue {
                SepClue::DotDecimal => dot_clues += 1,
                SepClue::CommaDecimal => comma_clues += 1,
                SepClue::None => {}
            }
            raw_tokens.push(rt);
        }
    }

    let total_checked = tokens.len().min(MAX_VALUES_PER_SERIES);
    if raw_tokens.len() < MIN_NUMERIC_VALUES {
        return None;
    }
    #[allow(
        clippy::cast_precision_loss,
        reason = "usize values are bounded by MAX_VALUES_PER_SERIES, well within f64 exact-integer range"
    )]
    let density = raw_tokens.len() as f64 / total_checked as f64;
    if density < min_density {
        return None;
    }

    let inferred_sep = if comma_clues > dot_clues {
        DecimalSep::Comma
    } else {
        DecimalSep::Dot
    };

    // Pass 2: finalize numeric values and verify unit consistency (never sum mixed currencies).
    let mut values = Vec::with_capacity(raw_tokens.len());
    let mut max_decimals = 0usize;
    let mut unit: Option<UnitStyle> = None;

    for rt in &raw_tokens {
        let Some((val, decimals)) = rt.to_f64(inferred_sep) else {
            continue;
        };
        if !val.is_finite() {
            continue;
        }
        if rt.unit != UnitStyle::None {
            match unit {
                None => unit = Some(rt.unit),
                Some(prev) if prev == rt.unit => {}
                Some(_) => return None, // Mixed currencies or incompatible units — do not aggregate.
            }
        }
        max_decimals = max_decimals.max(decimals);
        values.push(val);
    }

    if values.len() < MIN_NUMERIC_VALUES {
        return None;
    }
    #[allow(
        clippy::cast_precision_loss,
        reason = "usize values are bounded by MAX_VALUES_PER_SERIES, well within f64 exact-integer range"
    )]
    let final_density = values.len() as f64 / total_checked as f64;
    if final_density < min_density {
        return None;
    }

    let sum = neumaier_sum(&values);
    #[allow(
        clippy::cast_precision_loss,
        reason = "usize values are bounded by MAX_VALUES_PER_SERIES, well within f64 exact-integer range"
    )]
    let average = sum / values.len() as f64;

    let mut sorted = values;
    sorted.sort_by(f64::total_cmp);
    let min = sorted[0];
    let max = sorted[sorted.len() - 1];
    let mid = sorted.len() / 2;
    let median = if sorted.len().is_multiple_of(2) {
        f64::midpoint(sorted[mid - 1], sorted[mid])
    } else {
        sorted[mid]
    };

    Some(NumericSeriesStats {
        label,
        col_index,
        count: sorted.len(),
        sum,
        average,
        min,
        max,
        median,
        max_decimals: max_decimals.min(6),
        decimal_sep: inferred_sep,
        unit: unit.unwrap_or(UnitStyle::None),
    })
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
enum SepClue {
    None,
    DotDecimal,
    CommaDecimal,
}

#[derive(Debug, Clone)]
struct RawNumericToken<'a> {
    core: &'a str,
    negative: bool,
    unit: UnitStyle,
    sep_clue: SepClue,
}

fn trim_ws_and_nbsp(s: &str) -> &str {
    s.trim_matches(|c: char| c.is_whitespace() || c == '\u{00A0}' || c == '\u{202F}')
}

fn strip_currency_prefix(s: &str) -> Option<(&'static str, &str)> {
    const PREFIXES: &[(&str, &str)] = &[
        ("CHF", "CHF "),
        ("€", "€"),
        ("$", "$"),
        ("£", "£"),
        ("¥", "¥"),
    ];
    for &(tok, display) in PREFIXES {
        if let Some(rest) = s.strip_prefix(tok) {
            return Some((display, trim_ws_and_nbsp(rest)));
        }
    }
    None
}

fn strip_currency_or_percent_suffix(s: &str) -> Option<(&'static str, &str)> {
    const SUFFIXES: &[(&str, &str)] = &[
        ("%", "%"),
        ("CHF", " CHF"),
        ("€", " €"),
        ("$", " $"),
        ("£", " £"),
        ("¥", " ¥"),
    ];
    for &(tok, display) in SUFFIXES {
        if let Some(rest) = s.strip_suffix(tok) {
            return Some((display, trim_ws_and_nbsp(rest)));
        }
    }
    None
}

fn parse_raw_token(input: &str) -> Option<RawNumericToken<'_>> {
    let mut s = trim_ws_and_nbsp(input);
    if s.is_empty() || s.len() > 48 {
        return None;
    }

    let mut negative = false;
    // Accounting negative: `(1,234.56)` or `($12.50)`
    if let Some(inner) = s.strip_prefix('(').and_then(|r| r.strip_suffix(')')) {
        negative = true;
        s = trim_ws_and_nbsp(inner);
    }

    // Leading sign before currency (e.g. `-$12.50` or `-12,50 €`)
    if let Some(rest) = s.strip_prefix('-').or_else(|| s.strip_prefix('\u{2212}')) {
        negative = !negative;
        s = trim_ws_and_nbsp(rest);
    } else if let Some(rest) = s.strip_prefix('+') {
        s = trim_ws_and_nbsp(rest);
    }

    let mut unit = UnitStyle::None;
    if let Some((sym, rest)) = strip_currency_prefix(s) {
        unit = UnitStyle::Prefix(sym);
        s = rest;
    } else if let Some((sym, rest)) = strip_currency_or_percent_suffix(s) {
        unit = UnitStyle::Suffix(sym);
        s = rest;
    }

    // Leading sign after currency (e.g. `$ -12.50` or `€-12,50`)
    if let Some(rest) = s.strip_prefix('-').or_else(|| s.strip_prefix('\u{2212}')) {
        negative = !negative;
        s = trim_ws_and_nbsp(rest);
    } else if let Some(rest) = s.strip_prefix('+') {
        s = trim_ws_and_nbsp(rest);
    }

    if s.is_empty() {
        return None;
    }

    // Core must consist strictly of ASCII digits and valid numeric separators.
    let mut digit_count = 0usize;
    let mut dot_count = 0usize;
    let mut comma_count = 0usize;
    let mut space_group_sep = false;

    for ch in s.chars() {
        if ch.is_ascii_digit() {
            digit_count += 1;
        } else if ch == '.' {
            dot_count += 1;
        } else if ch == ',' {
            comma_count += 1;
        } else if matches!(ch, ' ' | '\u{00A0}' | '\u{202F}' | '\'') {
            space_group_sep = true;
        } else {
            return None;
        }
    }

    if digit_count == 0 {
        return None;
    }

    // Reject tokens starting or ending with a separator (e.g., `.5` is fine? Better require digit or leading `.`)
    if s.ends_with('.') || s.ends_with(',') {
        return None;
    }

    let sep_clue = classify_separator_clue(s, dot_count, comma_count, space_group_sep)?;

    Some(RawNumericToken {
        core: s,
        negative,
        unit,
        sep_clue,
    })
}

fn classify_separator_clue(
    core: &str,
    dot_count: usize,
    comma_count: usize,
    space_group_sep: bool,
) -> Option<SepClue> {
    if dot_count > 0 && comma_count > 0 {
        let last_dot = core.rfind('.')?;
        let last_comma = core.rfind(',')?;
        if last_dot > last_comma {
            // US style: `1,234.56`
            if dot_count > 1 {
                return None;
            }
            return Some(SepClue::DotDecimal);
        }
        // EU style: `1.234,56`
        if comma_count > 1 {
            return None;
        }
        return Some(SepClue::CommaDecimal);
    }

    if dot_count > 1 {
        // Multiple dots: only valid as EU thousands (`1.234.567`), never IP/semver (`192.168.1.1`).
        return is_valid_thousands_groups(core, '.').then_some(SepClue::CommaDecimal);
    }

    if comma_count > 1 {
        // Multiple commas: only valid as US thousands (`1,234,567`).
        return is_valid_thousands_groups(core, ',').then_some(SepClue::DotDecimal);
    }

    if dot_count == 1 {
        let frac = core.rsplit_once('.')?.1;
        if frac.len() != 3 || space_group_sep {
            return Some(SepClue::DotDecimal);
        }
        return Some(SepClue::None);
    }

    if comma_count == 1 {
        let frac = core.rsplit_once(',')?.1;
        if frac.len() != 3 || space_group_sep {
            return Some(SepClue::CommaDecimal);
        }
        return Some(SepClue::None);
    }

    Some(SepClue::None)
}

fn is_valid_thousands_groups(s: &str, sep: char) -> bool {
    let mut parts = s.split(sep);
    let Some(first) = parts.next() else {
        return false;
    };
    if first.is_empty() || first.len() > 3 || !first.bytes().all(|b| b.is_ascii_digit()) {
        return false;
    }
    let mut count = 0usize;
    for part in parts {
        if part.len() != 3 || !part.bytes().all(|b| b.is_ascii_digit()) {
            return false;
        }
        count += 1;
    }
    count >= 1
}

fn is_valid_space_grouped_int(int_part: &str) -> bool {
    let has_space_sep = int_part
        .chars()
        .any(|c| matches!(c, ' ' | '\u{00A0}' | '\u{202F}' | '\''));
    if !has_space_sep {
        return int_part.bytes().all(|b| b.is_ascii_digit());
    }
    let mut parts = int_part.split([' ', '\u{00A0}', '\u{202F}', '\'']);
    let Some(first) = parts.next() else {
        return false;
    };
    if first.is_empty() || first.len() > 3 || !first.bytes().all(|b| b.is_ascii_digit()) {
        return false;
    }
    for part in parts {
        if part.len() != 3 || !part.bytes().all(|b| b.is_ascii_digit()) {
            return false;
        }
    }
    true
}

impl RawNumericToken<'_> {
    fn to_f64(&self, sep: DecimalSep) -> Option<(f64, usize)> {
        let (dec_ch, thou_ch) = match sep {
            DecimalSep::Dot => ('.', ','),
            DecimalSep::Comma => (',', '.'),
        };

        let (int_part, frac_part) = if let Some((i, f)) = self.core.split_once(dec_ch) {
            if f.contains(dec_ch) || f.contains(thou_ch) {
                return None;
            }
            // Fractional part must be pure digits (no spaces).
            if f.is_empty() || !f.bytes().all(|b| b.is_ascii_digit()) {
                return None;
            }
            (i, Some(f))
        } else {
            (self.core, None)
        };

        // Validate thousands grouping in the integer part.
        if int_part.contains(thou_ch) {
            if !is_valid_thousands_groups(int_part, thou_ch) {
                return None;
            }
        } else if !int_part.is_empty() && !is_valid_space_grouped_int(int_part) {
            return None;
        }

        let clean_int: String = int_part.chars().filter(char::is_ascii_digit).collect();
        // Reject leading-zero integer identifiers (e.g. `00412`, `0612345678`) when there is no
        // decimal part and no currency/percent unit.
        if frac_part.is_none()
            && self.unit == UnitStyle::None
            && clean_int.len() >= 2
            && clean_int.starts_with('0')
        {
            return None;
        }

        let normalized = match frac_part {
            Some(f) if clean_int.is_empty() => format!("0.{f}"),
            Some(f) => format!("{clean_int}.{f}"),
            None => clean_int,
        };
        let parsed: f64 = normalized.parse().ok()?;
        let val = if self.negative && parsed != 0.0 {
            -parsed
        } else {
            parsed
        };
        Some((val, frac_part.map_or(0, str::len)))
    }
}

/// Neumaier compensated summation to minimize floating-point drift on decimal lists.
fn neumaier_sum(values: &[f64]) -> f64 {
    let mut sum = 0.0_f64;
    let mut comp = 0.0_f64;
    for &x in values {
        let t = sum + x;
        if sum.abs() >= x.abs() {
            comp += (sum - t) + x;
        } else {
            comp += (x - t) + sum;
        }
        sum = t;
    }
    sum + comp
}

fn format_number_grouped(value: f64, decimals: usize, sep: DecimalSep, group: bool) -> String {
    // Round to `decimals` and normalize `-0.0` to `0.0`.
    let clean = if value.abs() < 1e-12 { 0.0 } else { value };
    let mut s = format!("{clean:.decimals$}");
    if decimals > 0 {
        while s.ends_with('0') {
            s.pop();
        }
        if s.ends_with('.') {
            s.pop();
        }
    }
    if s == "-0" {
        s = "0".to_string();
    }

    let (neg, unsigned) = s
        .strip_prefix('-')
        .map_or((false, s.as_str()), |r| (true, r));
    let (int_part, frac_part) = unsigned
        .split_once('.')
        .map_or((unsigned, None), |(i, f)| (i, Some(f)));

    let mut out = String::with_capacity(s.len() + 4);
    if neg {
        out.push('-');
    }

    if group && int_part.len() >= 4 {
        let rem = int_part.len() % 3;
        for (idx, ch) in int_part.chars().enumerate() {
            if idx > 0 && (idx == rem || (idx > rem && (idx - rem).is_multiple_of(3))) {
                out.push(' ');
            }
            out.push(ch);
        }
    } else {
        out.push_str(int_part);
    }

    if let Some(frac) = frac_part {
        out.push(match sep {
            DecimalSep::Dot => '.',
            DecimalSep::Comma => ',',
        });
        out.push_str(frac);
    }
    out
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn test_plain_decimal_list_with_neumaier_precision() {
        let summary = analyze_numeric_data("0.1\n0.2\n0.3", ItemKind::Text, false).unwrap();
        let stats = summary.primary().unwrap();
        assert_eq!(stats.count, 3);
        assert_eq!(stats.format_raw(stats.sum, false), "0.6");
        assert_eq!(stats.format_raw(stats.average, true), "0.2");
        assert_eq!(stats.format_raw(stats.min, false), "0.1");
        assert_eq!(stats.format_raw(stats.max, false), "0.3");
        assert_eq!(stats.format_raw(stats.median, true), "0.2");
    }

    #[test]
    fn test_french_currency_with_nbsp_and_comma_decimals() {
        let input = "1\u{00A0}250,50 €\n349,50 €\n400,00 €";
        let summary = analyze_numeric_data(input, ItemKind::Text, false).unwrap();
        let stats = summary.primary().unwrap();
        assert_eq!(stats.decimal_sep, DecimalSep::Comma);
        assert_eq!(stats.unit, UnitStyle::Suffix(" €"));
        assert_eq!(stats.format_display(stats.sum, false), "2 000 €");
        assert_eq!(stats.format_raw(stats.sum, false), "2000");
        assert_eq!(stats.format_raw(stats.average, true), "666,67");
    }

    #[test]
    fn test_us_currency_and_accounting_negatives() {
        let input = "$1,200.00\n($200.50)\n$500.50";
        let summary = analyze_numeric_data(input, ItemKind::Text, false).unwrap();
        let stats = summary.primary().unwrap();
        assert_eq!(stats.decimal_sep, DecimalSep::Dot);
        assert_eq!(stats.unit, UnitStyle::Prefix("$"));
        assert_eq!(stats.format_display(stats.sum, false), "$1 500");
        assert_eq!(stats.format_raw(stats.sum, false), "1500");
        assert_eq!(stats.format_raw(stats.min, false), "-200.5");
    }

    #[test]
    fn test_mixed_currencies_are_not_summed() {
        let input = "$100.00\n200,00 €\n$50.00";
        assert!(analyze_numeric_data(input, ItemKind::Text, false).is_none());
    }

    #[test]
    fn test_multi_column_table_with_header_and_mixed_types() {
        let tsv = "Item\tQty\tPrice\nPen\t3\t1.50\nNotebook\t2\t12.00\nLamp\t1\t34.50";
        let summary = analyze_numeric_data(tsv, ItemKind::Text, true).unwrap();
        assert_eq!(summary.series.len(), 2);

        let qty = summary.for_column(1).unwrap();
        assert_eq!(qty.label.as_deref(), Some("Qty"));
        assert_eq!(qty.format_raw(qty.sum, false), "6");
        assert_eq!(qty.format_raw(qty.average, true), "2");

        let price = summary.for_column(2).unwrap();
        assert_eq!(price.label.as_deref(), Some("Price"));
        assert_eq!(price.format_raw(price.sum, false), "48");
        assert_eq!(price.format_raw(price.average, true), "16");
    }

    #[test]
    fn test_single_line_comma_and_semicolon_lists() {
        let s1 = analyze_numeric_data("10, 20, 30, 40", ItemKind::Text, false).unwrap();
        assert_eq!(
            s1.primary()
                .unwrap()
                .format_raw(s1.primary().unwrap().sum, false),
            "100"
        );
        assert_eq!(
            s1.primary()
                .unwrap()
                .format_raw(s1.primary().unwrap().median, true),
            "25"
        );

        let s2 = analyze_numeric_data("12,5; 17,5; 30,0", ItemKind::Text, false).unwrap();
        assert_eq!(
            s2.primary()
                .unwrap()
                .format_raw(s2.primary().unwrap().sum, false),
            "60"
        );
    }

    #[test]
    fn test_rejects_false_positives_and_non_text_kinds() {
        // Single number
        assert!(analyze_numeric_data("404", ItemKind::Text, false).is_none());
        // Dates
        assert!(analyze_numeric_data("2026-12-14\n2026-12-15", ItemKind::Text, false).is_none());
        // IPs / versions
        assert!(analyze_numeric_data("192.168.1.1\n192.168.1.2", ItemKind::Text, false).is_none());
        assert!(analyze_numeric_data("0.9.5\n0.9.6", ItemKind::Text, false).is_none());
        // Phone numbers / leading-zero IDs
        assert!(
            analyze_numeric_data("06 12 34 56 78\n06 98 76 54 32", ItemKind::Text, false).is_none()
        );
        assert!(analyze_numeric_data("00412\n00413\n00414", ItemKind::Text, false).is_none());
        // Prose
        assert!(analyze_numeric_data(
            "Hello world\nThis has 2 apples\nAnd 3 oranges",
            ItemKind::Text,
            false
        )
        .is_none());
        // Secret & Code kinds must never be analyzed
        assert!(analyze_numeric_data("10\n20\n30", ItemKind::Secret, false).is_none());
        assert!(analyze_numeric_data("10\n20\n30", ItemKind::Code, false).is_none());
    }
}
