//! Power BI (DAX & Power Query M) offline text transformations.

use std::collections::BTreeSet;
use std::fmt::Write as _;

use super::ai::redact_secrets_counted;
use super::cleanup::strip_invisible_and_normalize_newlines;
use super::excel::parse_tabular_rows;
use super::{TransformError, TransformOutput};

const fn is_ident_byte(b: u8) -> bool {
    b.is_ascii_alphanumeric() || b == b'_'
}

fn scan_quoted(bytes: &[u8], start: usize, quote: u8) -> usize {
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

fn is_dax_keyword(word: &str) -> bool {
    const KEYWORDS: &[&str] = &[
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
    KEYWORDS.iter().any(|kw| word.eq_ignore_ascii_case(kw))
}

#[derive(Debug, Clone, PartialEq, Eq)]
enum DaxTok {
    Comment(String),
    StringLit(String),
    QuotedRef(String),
    BracketRef(String),
    Word(String),
    Number(String),
    LParen,
    RParen,
    LBrace,
    RBrace,
    Sep(char),
    Op(String),
    Other(String),
}

fn scan_dax_comment_or_literal(input: &str, bytes: &[u8], i: usize) -> Option<(usize, DaxTok)> {
    let b = bytes[i];
    let next = bytes.get(i + 1).copied();
    if (b == b'-' && next == Some(b'-')) || (b == b'/' && next == Some(b'/')) {
        let end = input[i..].find('\n').map_or(bytes.len(), |off| i + off);
        return Some((end, DaxTok::Comment(input[i..end].trim_end().to_string())));
    }
    if b == b'/' && next == Some(b'*') {
        let end = input[i + 2..]
            .find("*/")
            .map_or(bytes.len(), |off| i + 2 + off + 2);
        return Some((end, DaxTok::Comment(input[i..end].to_string())));
    }
    if b == b'"' {
        let end = scan_quoted(bytes, i, b'"');
        return Some((end, DaxTok::StringLit(input[i..end].to_string())));
    }
    if b == b'\'' {
        let end = scan_quoted(bytes, i, b'\'');
        return Some((end, DaxTok::QuotedRef(input[i..end].to_string())));
    }
    if b == b'[' {
        let mut j = i + 1;
        while j < bytes.len() && bytes[j] != b']' && bytes[j] != b'\n' {
            j += 1;
        }
        let end = if bytes.get(j) == Some(&b']') {
            j + 1
        } else {
            j
        };
        return Some((end, DaxTok::BracketRef(input[i..end].to_string())));
    }
    None
}

fn scan_dax_punct_or_op(input: &str, bytes: &[u8], i: usize) -> Option<(usize, DaxTok)> {
    let b = bytes[i];
    let single = match b {
        b'(' => Some(DaxTok::LParen),
        b')' => Some(DaxTok::RParen),
        b'{' => Some(DaxTok::LBrace),
        b'}' => Some(DaxTok::RBrace),
        b',' | b';' => Some(DaxTok::Sep(b as char)),
        _ => None,
    };
    if let Some(tok) = single {
        return Some((i + 1, tok));
    }
    if matches!(
        (b, bytes.get(i + 1).copied()),
        (b'<', Some(b'>' | b'='))
            | (b'>' | b'=', Some(b'='))
            | (b'&', Some(b'&'))
            | (b'|', Some(b'|'))
    ) {
        return Some((i + 2, DaxTok::Op(input[i..i + 2].to_string())));
    }
    if matches!(
        b,
        b'=' | b'+' | b'-' | b'*' | b'/' | b'&' | b'<' | b'>' | b'^'
    ) {
        return Some((i + 1, DaxTok::Op(input[i..=i].to_string())));
    }
    None
}

fn scan_dax_token(input: &str, bytes: &[u8], i: usize) -> (usize, DaxTok) {
    if let Some(tok) = scan_dax_comment_or_literal(input, bytes, i) {
        return tok;
    }
    if let Some(tok) = scan_dax_punct_or_op(input, bytes, i) {
        return tok;
    }
    let b = bytes[i];
    if b.is_ascii_digit() {
        let mut j = i + 1;
        while j < bytes.len() && (bytes[j].is_ascii_digit() || bytes[j] == b'.') {
            j += 1;
        }
        return (j, DaxTok::Number(input[i..j].to_string()));
    }
    if b.is_ascii_alphabetic() || b == b'_' {
        let mut j = i + 1;
        while j < bytes.len()
            && (is_ident_byte(bytes[j])
                || (bytes[j] == b'.' && bytes.get(j + 1).is_some_and(u8::is_ascii_alphabetic)))
        {
            j += 1;
        }
        return (j, DaxTok::Word(input[i..j].to_string()));
    }
    let ch_len = input[i..].chars().next().map_or(1, char::len_utf8);
    (i + ch_len, DaxTok::Other(input[i..i + ch_len].to_string()))
}

fn tokenize_dax(input: &str) -> Vec<DaxTok> {
    let bytes = input.as_bytes();
    let mut tokens = Vec::new();
    let mut i = 0;

    while i < bytes.len() {
        if bytes[i].is_ascii_whitespace() {
            i += 1;
            continue;
        }
        let (next_i, tok) = scan_dax_token(input, bytes, i);
        tokens.push(tok);
        i = next_i;
    }

    tokens
}

/// Checks whether a parenthesized group starting at `lparen_idx` should be expanded across multiple lines.
fn should_expand_dax_parens(tokens: &[DaxTok], lparen_idx: usize) -> bool {
    let mut depth = 0_usize;
    let mut top_seps = 0_usize;
    let mut has_nested_call = false;
    let mut approx_len = 0_usize;

    for tok in &tokens[lparen_idx + 1..] {
        match tok {
            DaxTok::LParen => {
                depth += 1;
                has_nested_call = true;
            }
            DaxTok::RParen => {
                if depth == 0 {
                    break;
                }
                depth -= 1;
            }
            DaxTok::Sep(_) if depth == 0 => {
                top_seps += 1;
                approx_len += 2;
            }
            DaxTok::Comment(_) => return true,
            DaxTok::Word(w)
            | DaxTok::StringLit(w)
            | DaxTok::QuotedRef(w)
            | DaxTok::BracketRef(w) => {
                approx_len += w.len() + 1;
            }
            DaxTok::Number(n) | DaxTok::Op(n) | DaxTok::Other(n) => {
                approx_len += n.len() + 1;
            }
            _ => approx_len += 2,
        }
    }

    (top_seps >= 1 && (has_nested_call || approx_len > 36)) || (top_seps >= 2 && approx_len > 24)
}

fn push_indent(out: &mut String, level: usize) {
    for _ in 0..level {
        out.push_str("    ");
    }
}

fn ensure_newline(out: &mut String, indent: usize) {
    if !out.is_empty() && !out.ends_with('\n') {
        while out.ends_with(' ') {
            out.pop();
        }
        out.push('\n');
    }
    push_indent(out, indent);
}

struct DaxFormatter {
    out: String,
    indent: usize,
    in_define: bool,
    paren_expanded: Vec<bool>,
    return_indent: Option<usize>,
}

impl DaxFormatter {
    fn new(capacity: usize) -> Self {
        Self {
            out: String::with_capacity(capacity),
            indent: 0,
            in_define: false,
            paren_expanded: Vec::new(),
            return_indent: None,
        }
    }

    fn at_line_start(&self) -> bool {
        self.out.is_empty() || self.out.ends_with('\n')
    }

    fn handle_top_level_keyword(
        &mut self,
        upper: &str,
        rendered: &str,
        next: Option<&DaxTok>,
    ) -> bool {
        match upper {
            "DEFINE" => {
                self.in_define = true;
                if !self.out.is_empty() {
                    ensure_newline(&mut self.out, 0);
                }
                self.out.push_str("DEFINE\n");
                self.indent = 1;
                true
            }
            "EVALUATE" => {
                self.in_define = false;
                self.return_indent = None;
                if !self.out.is_empty() {
                    ensure_newline(&mut self.out, 0);
                }
                self.out.push_str("EVALUATE\n");
                self.indent = 1;
                true
            }
            "MEASURE" | "TABLE" | "COLUMN" if self.in_define => {
                self.indent = 1;
                ensure_newline(&mut self.out, self.indent);
                self.out.push_str(rendered);
                true
            }
            "ORDER" if matches!(next, Some(DaxTok::Word(nw)) if nw.eq_ignore_ascii_case("BY")) => {
                self.indent = 0;
                ensure_newline(&mut self.out, 0);
                self.out.push_str("ORDER");
                true
            }
            "VAR" => {
                if let Some(ri) = self.return_indent {
                    self.indent = ri;
                }
                if !self.out.is_empty() {
                    ensure_newline(&mut self.out, self.indent);
                }
                self.out.push_str("VAR");
                true
            }
            "RETURN" => {
                if let Some(ri) = self.return_indent.take() {
                    self.indent = ri;
                }
                ensure_newline(&mut self.out, self.indent);
                self.out.push_str("RETURN\n");
                self.indent += 1;
                true
            }
            _ => false,
        }
    }

    fn push_spaced(&mut self, text: &str, at_line_start: bool, suppress_space: bool) {
        if at_line_start {
            push_indent(&mut self.out, self.indent);
        } else if !suppress_space && !self.out.ends_with(' ') {
            self.out.push(' ');
        }
        self.out.push_str(text);
    }

    fn push_word(
        &mut self,
        w: &str,
        prev: Option<&DaxTok>,
        next: Option<&DaxTok>,
        at_line_start: bool,
    ) {
        let is_call = matches!(next, Some(DaxTok::LParen));
        let upper = w.to_ascii_uppercase();
        let rendered = if is_call || is_dax_keyword(w) {
            upper.as_str()
        } else {
            w
        };
        if self.paren_expanded.is_empty()
            && self.handle_top_level_keyword(upper.as_str(), rendered, next)
        {
            return;
        }
        let suppress_space = matches!(prev, Some(DaxTok::LParen | DaxTok::LBrace));
        self.push_spaced(rendered, at_line_start, suppress_space);
    }

    fn push_token(&mut self, tokens: &[DaxTok], idx: usize) {
        let tok = &tokens[idx];
        let prev = idx.checked_sub(1).and_then(|p| tokens.get(p));
        let next = tokens.get(idx + 1);
        let at_line_start = self.at_line_start();

        match tok {
            DaxTok::Comment(c) => {
                if at_line_start {
                    push_indent(&mut self.out, self.indent);
                } else {
                    self.out.push(' ');
                }
                self.out.push_str(c);
                self.out.push('\n');
            }
            DaxTok::Word(w) => self.push_word(w, prev, next, at_line_start),
            DaxTok::LParen => {
                let expand = should_expand_dax_parens(tokens, idx);
                self.paren_expanded.push(expand);
                self.push_spaced("(", at_line_start, true);
                if expand {
                    self.indent += 1;
                    self.out.push('\n');
                }
            }
            DaxTok::RParen => {
                if self.paren_expanded.pop().unwrap_or(false) {
                    self.indent = self.indent.saturating_sub(1);
                    ensure_newline(&mut self.out, self.indent);
                }
                self.out.push(')');
            }
            DaxTok::LBrace => {
                self.push_spaced("{ ", at_line_start, matches!(prev, Some(DaxTok::LParen)));
            }
            DaxTok::RBrace => {
                if !self.out.ends_with(' ') && !self.out.ends_with('\n') {
                    self.out.push(' ');
                }
                self.out.push('}');
            }
            DaxTok::Sep(ch) => {
                self.out.push(*ch);
                let trailing = if self.paren_expanded.last().copied().unwrap_or(false) {
                    '\n'
                } else {
                    ' '
                };
                self.out.push(trailing);
            }
            DaxTok::Op(op) => self.push_op(op, prev, next, at_line_start),
            DaxTok::BracketRef(r) => {
                let suppress = matches!(
                    prev,
                    Some(DaxTok::QuotedRef(_) | DaxTok::Word(_) | DaxTok::LParen)
                );
                self.push_spaced(r, at_line_start, suppress);
            }
            DaxTok::StringLit(s) | DaxTok::QuotedRef(s) | DaxTok::Number(s) | DaxTok::Other(s) => {
                self.push_spaced(s, at_line_start, matches!(prev, Some(DaxTok::LParen)));
            }
        }
    }

    fn push_op(
        &mut self,
        op: &str,
        prev: Option<&DaxTok>,
        next: Option<&DaxTok>,
        at_line_start: bool,
    ) {
        let is_unary_minus = op == "-"
            && matches!(
                prev,
                None | Some(DaxTok::LParen | DaxTok::LBrace | DaxTok::Sep(_) | DaxTok::Op(_))
            );
        if at_line_start {
            push_indent(&mut self.out, self.indent);
        } else if !is_unary_minus
            && !self.out.ends_with(' ')
            && !matches!(prev, Some(DaxTok::LParen))
        {
            self.out.push(' ');
        }
        self.out.push_str(op);
        if !is_unary_minus {
            let is_measure_assign = op == "="
                && self.paren_expanded.is_empty()
                && matches!(next, Some(DaxTok::Word(nw)) if nw.eq_ignore_ascii_case("VAR"));
            if is_measure_assign {
                self.return_indent = Some(self.indent);
                self.out.push('\n');
            } else {
                self.out.push(' ');
            }
        }
    }
}

/// Offline formatter for DAX measures and queries.
pub(super) fn dax_prettify_detailed(input: &str) -> TransformOutput {
    let normalized = strip_invisible_and_normalize_newlines(input);
    let tokens = tokenize_dax(normalized.trim());
    if tokens.is_empty() {
        return TransformOutput {
            text: String::new(),
            summary: None,
        };
    }

    let mut fmt = DaxFormatter::new(normalized.len() + 64);
    for idx in 0..tokens.len() {
        fmt.push_token(&tokens, idx);
    }

    let formatted = fmt
        .out
        .lines()
        .map(str::trim_end)
        .collect::<Vec<_>>()
        .join("\n")
        .trim()
        .to_string();
    let line_count = formatted.lines().count();
    TransformOutput {
        text: formatted,
        summary: Some(format!(
            "{line_count} {}",
            if line_count == 1 { "line" } else { "lines" }
        )),
    }
}

/// Extracts all unique `'Table'[Column]`, `Table[Column]`, and `[Measure]` references from a DAX snippet.
pub(super) fn dax_extract_refs_detailed(input: &str) -> Result<TransformOutput, TransformError> {
    let normalized = strip_invisible_and_normalize_newlines(input);
    let tokens = tokenize_dax(&normalized);

    let mut columns = BTreeSet::new();
    let mut measures = BTreeSet::new();

    for (idx, tok) in tokens.iter().enumerate() {
        if let DaxTok::BracketRef(br) = tok {
            let prev = idx.checked_sub(1).and_then(|p| tokens.get(p));
            match prev {
                Some(DaxTok::QuotedRef(tbl)) => {
                    columns.insert(format!("{tbl}{br}"));
                }
                Some(DaxTok::Word(tbl)) if !is_dax_keyword(tbl) => {
                    columns.insert(format!("{tbl}{br}"));
                }
                _ => {
                    measures.insert(br.clone());
                }
            }
        }
    }

    if columns.is_empty() && measures.is_empty() {
        return Err(TransformError::ExecutionFailed(
            "No column or measure references found in DAX snippet".to_string(),
        ));
    }

    let mut sections = Vec::new();
    if !columns.is_empty() {
        let mut block = String::new();
        if !measures.is_empty() {
            let _ = writeln!(block, "-- Columns ({})", columns.len());
        }
        block.push_str(&columns.iter().cloned().collect::<Vec<_>>().join("\n"));
        sections.push(block);
    }
    if !measures.is_empty() {
        let mut block = String::new();
        if !columns.is_empty() {
            let _ = writeln!(block, "-- Measures ({})", measures.len());
        }
        block.push_str(&measures.iter().cloned().collect::<Vec<_>>().join("\n"));
        sections.push(block);
    }

    let mut parts = Vec::new();
    if !columns.is_empty() {
        parts.push(format!(
            "{} {}",
            columns.len(),
            if columns.len() == 1 {
                "column"
            } else {
                "columns"
            }
        ));
    }
    if !measures.is_empty() {
        parts.push(format!(
            "{} {}",
            measures.len(),
            if measures.len() == 1 {
                "measure"
            } else {
                "measures"
            }
        ));
    }

    Ok(TransformOutput {
        text: sections.join("\n\n"),
        summary: Some(parts.join(", ")),
    })
}

/// Returns true if the DAX snippet already has an `EVALUATE` query clause outside comments.
pub(super) fn dax_has_evaluate(input: &str) -> bool {
    tokenize_dax(input)
        .iter()
        .any(|t| matches!(t, DaxTok::Word(w) if w.eq_ignore_ascii_case("EVALUATE")))
}

/// Wraps a DAX measure or expression in a ready-to-run DAX Studio / Query View `DEFINE ... EVALUATE` query.
pub(super) fn dax_wrap_define_evaluate_detailed(
    input: &str,
) -> Result<TransformOutput, TransformError> {
    let normalized = strip_invisible_and_normalize_newlines(input);
    let trimmed = normalized.trim();
    if trimmed.is_empty() {
        return Err(TransformError::ExecutionFailed(
            "Empty DAX snippet".to_string(),
        ));
    }
    if dax_has_evaluate(trimmed) {
        return Err(TransformError::ExecutionFailed(
            "Snippet is already a DAX EVALUATE query".to_string(),
        ));
    }

    let (measure_name, expr_body) = split_dax_measure_header(trimmed);
    let indented_body = expr_body
        .lines()
        .map(|l| {
            if l.trim().is_empty() {
                String::new()
            } else {
                format!("        {l}")
            }
        })
        .collect::<Vec<_>>()
        .join("\n");

    let wrapped = format!(
        "DEFINE\n    MEASURE 'Table'[{measure_name}] =\n{indented_body}\n\nEVALUATE\n    {{ [{measure_name}] }}"
    );

    Ok(TransformOutput {
        text: wrapped,
        summary: Some(format!("wrapped [{measure_name}]")),
    })
}

fn split_dax_measure_header(trimmed: &str) -> (String, String) {
    let mut offset = 0;
    for line in trimmed.lines() {
        let t = line.trim();
        if t.is_empty() || t.starts_with("--") || t.starts_with("//") {
            offset += line.len() + 1;
            continue;
        }
        if let Some(eq_pos) = line.find('=') {
            let lhs = line[..eq_pos].trim();
            let rhs_after_eq = line.get(eq_pos + 1..).unwrap_or("");
            let is_eq_op = rhs_after_eq.starts_with('=');
            let lhs_looks_like_name = !is_eq_op
                && !lhs.is_empty()
                && lhs.len() <= 120
                && !lhs.contains('(')
                && !lhs.contains(')')
                && !lhs.contains('"')
                && !lhs.to_ascii_uppercase().starts_with("VAR ")
                && !lhs.to_ascii_uppercase().starts_with("RETURN");
            if lhs_looks_like_name {
                let clean_name = lhs
                    .strip_prefix('[')
                    .and_then(|s| s.strip_suffix(']'))
                    .unwrap_or(lhs)
                    .trim()
                    .to_string();
                let abs_rhs = (offset + eq_pos + 1).min(trimmed.len());
                let body = trimmed[abs_rhs..].trim().to_string();
                if !clean_name.is_empty() && !body.is_empty() {
                    return (clean_name, body);
                }
            }
        }
        break;
    }

    ("Measure".to_string(), trimmed.to_string())
}

struct PqLetBlock {
    prefix: String,
    bindings: Vec<(String, String)>,
    in_expr: String,
}

fn find_pq_let_start(input: &str) -> Option<usize> {
    let bytes = input.as_bytes();
    let mut i = 0;
    while i < bytes.len() {
        let b = bytes[i];
        if b == b'/' && bytes.get(i + 1) == Some(&b'/') {
            i = input[i..].find('\n').map_or(bytes.len(), |off| i + off + 1);
        } else if b == b'/' && bytes.get(i + 1) == Some(&b'*') {
            i = input[i + 2..]
                .find("*/")
                .map_or(bytes.len(), |off| i + 2 + off + 2);
        } else if b == b'"' {
            i = scan_quoted(bytes, i, b'"');
        } else if input[i..].starts_with("let")
            && (i == 0 || !is_ident_byte(bytes[i - 1]))
            && bytes.get(i + 3).is_none_or(|&nb| !is_ident_byte(nb))
        {
            return Some(i);
        } else {
            let ch_len = input[i..].chars().next().map_or(1, char::len_utf8);
            i += ch_len;
        }
    }
    None
}

fn skip_pq_comment_or_string(input: &str, bytes: &[u8], cur: usize) -> Option<usize> {
    let b = bytes[cur];
    let next = bytes.get(cur + 1).copied();
    if b == b'/' && next == Some(b'/') {
        return Some(
            input[cur..]
                .find('\n')
                .map_or(bytes.len(), |off| cur + off + 1),
        );
    }
    if b == b'/' && next == Some(b'*') {
        return Some(
            input[cur + 2..]
                .find("*/")
                .map_or(bytes.len(), |off| cur + 2 + off + 2),
        );
    }
    if b == b'"' {
        return Some(scan_quoted(bytes, cur, b'"'));
    }
    if b == b'#' && next == Some(b'"') {
        return Some(scan_quoted(bytes, cur + 1, b'"'));
    }
    None
}

#[derive(Default)]
struct PqDelimDepths {
    paren: usize,
    brace: usize,
    bracket: usize,
    let_nesting: usize,
}

impl PqDelimDepths {
    const fn is_flat_delims(&self) -> bool {
        self.paren == 0 && self.brace == 0 && self.bracket == 0
    }

    const fn is_top_level(&self) -> bool {
        self.is_flat_delims() && self.let_nesting == 0
    }

    const fn update_delim(&mut self, b: u8) {
        match b {
            b'(' => self.paren += 1,
            b')' => self.paren = self.paren.saturating_sub(1),
            b'{' => self.brace += 1,
            b'}' => self.brace = self.brace.saturating_sub(1),
            b'[' => self.bracket += 1,
            b']' => self.bracket = self.bracket.saturating_sub(1),
            _ => {}
        }
    }
}

/// Splits a Power Query `let ... in ...` block into prefix, bindings, and `in` expression at top-level depth.
fn parse_pq_let_block(input: &str) -> Option<PqLetBlock> {
    let bytes = input.as_bytes();
    let let_pos = find_pq_let_start(input)?;
    let prefix = input[..let_pos].trim().to_string();
    let body_start = let_pos + 3;

    let mut depths = PqDelimDepths::default();
    let mut cur = body_start;
    let mut step_start = body_start;
    let mut raw_steps = Vec::new();
    let mut in_pos = None;

    while cur < bytes.len() {
        if let Some(next_cur) = skip_pq_comment_or_string(input, bytes, cur) {
            cur = next_cur;
            continue;
        }
        let b = bytes[cur];
        if b == b',' && depths.is_top_level() {
            raw_steps.push(input[step_start..cur].trim());
            step_start = cur + 1;
            cur += 1;
            continue;
        }
        if b.is_ascii_alphabetic() || b == b'_' {
            let mut end = cur + 1;
            while end < bytes.len() && is_ident_byte(bytes[end]) {
                end += 1;
            }
            if depths.is_flat_delims() {
                match &input[cur..end] {
                    "let" => depths.let_nesting += 1,
                    "in" if depths.let_nesting == 0 => {
                        raw_steps.push(input[step_start..cur].trim());
                        in_pos = Some(end);
                        break;
                    }
                    "in" => depths.let_nesting -= 1,
                    _ => {}
                }
            }
            cur = end;
            continue;
        }
        depths.update_delim(b);
        cur += input[cur..].chars().next().map_or(1, char::len_utf8);
    }

    let in_end = in_pos?;
    let in_expr = input[in_end..].trim().to_string();
    let bindings: Vec<(String, String)> = raw_steps
        .into_iter()
        .filter(|r| !r.is_empty())
        .filter_map(split_pq_binding)
        .collect();

    if bindings.is_empty() {
        return None;
    }

    Some(PqLetBlock {
        prefix,
        bindings,
        in_expr,
    })
}

fn split_pq_binding(raw: &str) -> Option<(String, String)> {
    let bytes = raw.as_bytes();
    let mut i = 0;
    while i < bytes.len() {
        let b = bytes[i];
        if b == b'/' && bytes.get(i + 1) == Some(&b'/') {
            i = raw[i..].find('\n').map_or(bytes.len(), |off| i + off + 1);
            continue;
        }
        if b == b'/' && bytes.get(i + 1) == Some(&b'*') {
            i = raw[i + 2..]
                .find("*/")
                .map_or(bytes.len(), |off| i + 2 + off + 2);
            continue;
        }
        if b == b'#' && bytes.get(i + 1) == Some(&b'"') {
            i = scan_quoted(bytes, i + 1, b'"');
            continue;
        }
        if b == b'"' {
            i = scan_quoted(bytes, i, b'"');
            continue;
        }
        if b == b'=' && bytes.get(i + 1) != Some(&b'>') && bytes.get(i + 1) != Some(&b'=') {
            let lhs = raw[..i].trim().to_string();
            let rhs = raw[i + 1..].trim().to_string();
            if !lhs.is_empty() && !rhs.is_empty() {
                return Some((lhs, rhs));
            }
            return None;
        }
        let ch_len = raw[i..].chars().next().map_or(1, char::len_utf8);
        i += ch_len;
    }
    None
}

/// Returns true if the Power Query snippet contains a parseable `let ... in ...` block.
pub(super) fn pq_has_let_steps(input: &str) -> bool {
    parse_pq_let_block(input).is_some()
}

fn collapse_inline_pq_ws(expr: &str) -> String {
    let bytes = expr.as_bytes();
    let mut out = String::with_capacity(expr.len());
    let mut i = 0;
    let mut last_was_space = false;

    while i < bytes.len() {
        let b = bytes[i];
        if b == b'"' {
            let end = scan_quoted(bytes, i, b'"');
            out.push_str(&expr[i..end]);
            last_was_space = false;
            i = end;
        } else if b == b'#' && bytes.get(i + 1) == Some(&b'"') {
            let end = scan_quoted(bytes, i + 1, b'"');
            out.push_str(&expr[i..end]);
            last_was_space = false;
            i = end;
        } else if b == b'/' && bytes.get(i + 1) == Some(&b'/') {
            let end = expr[i..].find('\n').map_or(bytes.len(), |off| i + off);
            out.push_str(expr[i..end].trim_end());
            out.push('\n');
            last_was_space = true;
            i = end;
        } else if b.is_ascii_whitespace() {
            if !last_was_space && !out.is_empty() {
                out.push(' ');
                last_was_space = true;
            }
            i += 1;
        } else {
            let ch_len = expr[i..].chars().next().map_or(1, char::len_utf8);
            out.push_str(&expr[i..i + ch_len]);
            last_was_space = false;
            i += ch_len;
        }
    }

    out.trim().to_string()
}

/// Offline formatter for Power Query (M) scripts and expressions.
pub(super) fn power_query_prettify_detailed(input: &str) -> TransformOutput {
    let normalized = strip_invisible_and_normalize_newlines(input);
    let trimmed = normalized.trim();
    if trimmed.is_empty() {
        return TransformOutput {
            text: String::new(),
            summary: None,
        };
    }

    let formatted = if let Some(block) = parse_pq_let_block(trimmed) {
        let mut out = String::with_capacity(trimmed.len() + 64);
        if !block.prefix.is_empty() {
            out.push_str(&block.prefix);
            out.push('\n');
        }
        out.push_str("let\n");
        let last_idx = block.bindings.len().saturating_sub(1);
        for (idx, (lhs, rhs)) in block.bindings.iter().enumerate() {
            let rhs_clean = if rhs.contains('\n') && rhs.contains("let") && rhs.contains("in") {
                rhs.lines()
                    .enumerate()
                    .map(|(li, l)| {
                        if li == 0 {
                            l.trim().to_string()
                        } else {
                            format!("        {}", l.trim())
                        }
                    })
                    .collect::<Vec<_>>()
                    .join("\n")
            } else {
                collapse_inline_pq_ws(rhs)
            };
            for line in lhs.lines() {
                out.push_str("    ");
                out.push_str(line.trim());
                if line.trim().starts_with("//") || line.trim().starts_with("/*") {
                    out.push('\n');
                }
            }
            out.push_str(" = ");
            out.push_str(&rhs_clean);
            if idx < last_idx {
                out.push(',');
            }
            out.push('\n');
        }
        out.push_str("in\n    ");
        out.push_str(&collapse_inline_pq_ws(&block.in_expr));
        out
    } else {
        collapse_inline_pq_ws(trimmed)
    };

    let line_count = formatted.lines().count();
    TransformOutput {
        text: formatted,
        summary: Some(format!(
            "{line_count} {}",
            if line_count == 1 { "line" } else { "lines" }
        )),
    }
}

/// Extracts the ordered step pipeline outline from a Power Query `let ... in ...` script.
pub(super) fn power_query_step_outline_detailed(
    input: &str,
) -> Result<TransformOutput, TransformError> {
    let normalized = strip_invisible_and_normalize_newlines(input);
    let Some(block) = parse_pq_let_block(normalized.trim()) else {
        return Err(TransformError::ExecutionFailed(
            "No let ... in steps found in Power Query snippet".to_string(),
        ));
    };

    let mut lines = Vec::with_capacity(block.bindings.len() + 1);
    for (idx, (lhs, rhs)) in block.bindings.iter().enumerate() {
        let step_name = lhs
            .lines()
            .rev()
            .find(|l| {
                let t = l.trim();
                !t.is_empty() && !t.starts_with("//") && !t.starts_with("/*")
            })
            .map_or(lhs.as_str(), str::trim);
        if let Some(op) = extract_primary_pq_func(rhs) {
            lines.push(format!("{}. {step_name} ({op})", idx + 1));
        } else {
            lines.push(format!("{}. {step_name}", idx + 1));
        }
    }
    let output_step = block.in_expr.lines().next().map_or("", str::trim);
    if !output_step.is_empty() {
        lines.push(format!("→ Output: {output_step}"));
    }

    let step_count = block.bindings.len();
    Ok(TransformOutput {
        text: lines.join("\n"),
        summary: Some(format!(
            "{step_count} {}",
            if step_count == 1 { "step" } else { "steps" }
        )),
    })
}

fn extract_primary_pq_func(rhs: &str) -> Option<String> {
    let t = rhs.trim_start();
    let bytes = t.as_bytes();
    if bytes.first().is_none_or(|b| !b.is_ascii_alphabetic()) {
        return None;
    }
    let mut i = 1;
    while i < bytes.len() && is_ident_byte(bytes[i]) {
        i += 1;
    }
    if bytes.get(i) != Some(&b'.') {
        return None;
    }
    let mut j = i + 1;
    if bytes.get(j).is_none_or(|b| !b.is_ascii_uppercase()) {
        return None;
    }
    while j < bytes.len() && is_ident_byte(bytes[j]) {
        j += 1;
    }
    if bytes.get(j) == Some(&b'(') {
        Some(t[..j].to_string())
    } else {
        None
    }
}

/// Connector redaction rules: `(call_prefix, arg_placeholders)`.
const PQ_SOURCE_RULES: &[(&str, &[&str])] = &[
    ("Sql.Database(", &["<SERVER>", "<DATABASE>"]),
    ("Sql.Databases(", &["<SERVER>"]),
    ("PostgreSQL.Database(", &["<SERVER>", "<DATABASE>"]),
    ("MySQL.Database(", &["<SERVER>", "<DATABASE>"]),
    ("Oracle.Database(", &["<SERVER>"]),
    ("Snowflake.Databases(", &["<ACCOUNT>", "<WAREHOUSE>"]),
    ("Databricks.Catalogs(", &["<SERVER>", "<HTTP_PATH>"]),
    ("AnalysisServices.Database(", &["<SERVER>", "<DATABASE>"]),
    ("AnalysisServices.Databases(", &["<SERVER>"]),
    ("SharePoint.Files(", &["<SHAREPOINT_URL>"]),
    ("SharePoint.Tables(", &["<SHAREPOINT_URL>"]),
    ("SharePoint.Contents(", &["<SHAREPOINT_URL>"]),
    ("Web.Contents(", &["<URL>"]),
    ("Web.Page(", &["<URL>"]),
    ("OData.Feed(", &["<URL>"]),
    ("File.Contents(", &["<FILE_PATH>"]),
    ("Folder.Files(", &["<FOLDER_PATH>"]),
    ("Folder.Contents(", &["<FOLDER_PATH>"]),
    ("AzureStorage.Blobs(", &["<STORAGE_ACCOUNT>"]),
    ("AzureStorage.Tables(", &["<STORAGE_ACCOUNT>"]),
    ("AzureDataLakeStorage.Contents(", &["<STORAGE_URL>"]),
    ("GoogleBigQuery.Database(", &["<PROJECT>"]),
];

/// Sanitizes Power Query connector calls, local file paths, `SharePoint` URLs, and secrets for safe sharing.
pub(super) fn power_query_sanitize_sources_detailed(input: &str) -> TransformOutput {
    let normalized = strip_invisible_and_normalize_newlines(input);
    let bytes = normalized.as_bytes();
    let mut out = String::with_capacity(normalized.len());
    let mut i = 0;
    let mut sources_redacted = 0_usize;

    while i < bytes.len() {
        if bytes[i] == b'/' && bytes.get(i + 1) == Some(&b'/') {
            let end = normalized[i..]
                .find('\n')
                .map_or(bytes.len(), |off| i + off);
            out.push_str(&normalized[i..end]);
            i = end;
            continue;
        }
        if bytes[i] == b'/' && bytes.get(i + 1) == Some(&b'*') {
            let end = normalized[i + 2..]
                .find("*/")
                .map_or(bytes.len(), |off| i + 2 + off + 2);
            out.push_str(&normalized[i..end]);
            i = end;
            continue;
        }

        let before_ok = i == 0 || (!is_ident_byte(bytes[i - 1]) && bytes[i - 1] != b'.');
        if before_ok {
            if let Some((prefix, placeholders)) = PQ_SOURCE_RULES
                .iter()
                .find(|(p, _)| normalized[i..].starts_with(*p))
            {
                out.push_str(prefix);
                i += prefix.len();
                let (new_i, count) =
                    redact_leading_string_args(&normalized, i, placeholders, &mut out);
                sources_redacted += count;
                i = new_i;
                continue;
            }
        }

        if bytes[i] == b'"' && !(i > 0 && bytes[i - 1] == b'#') {
            let end = scan_quoted(bytes, i, b'"');
            let lit = &normalized[i..end];
            let inner = &lit[1..lit.len().saturating_sub(1)];
            if inner.to_ascii_lowercase().contains(".sharepoint.com") {
                out.push_str("\"<SHAREPOINT_URL>\"");
                sources_redacted += 1;
            } else if is_local_or_unc_path(inner) {
                out.push_str("\"<FILE_PATH>\"");
                sources_redacted += 1;
            } else {
                out.push_str(lit);
            }
            i = end;
            continue;
        }

        let ch_len = normalized[i..].chars().next().map_or(1, char::len_utf8);
        out.push_str(&normalized[i..i + ch_len]);
        i += ch_len;
    }

    let (final_text, secret_stats) = redact_secrets_counted(&out, false);
    let total = sources_redacted + secret_stats.secrets;
    let summary = if total > 0 {
        Some(format!(
            "{total} {} redacted",
            if total == 1 { "source" } else { "sources" }
        ))
    } else {
        Some("no sources needed redaction".to_string())
    };

    TransformOutput {
        text: final_text,
        summary,
    }
}

fn redact_leading_string_args(
    src: &str,
    mut i: usize,
    placeholders: &[&str],
    out: &mut String,
) -> (usize, usize) {
    let bytes = src.as_bytes();
    let mut redacted = 0_usize;

    for (arg_idx, placeholder) in placeholders.iter().enumerate() {
        while i < bytes.len() && bytes[i].is_ascii_whitespace() {
            out.push(bytes[i] as char);
            i += 1;
        }
        if bytes.get(i) == Some(&b'"') {
            let end = scan_quoted(bytes, i, b'"');
            let lit = &src[i..end];
            if lit != format!("\"{placeholder}\"") {
                redacted += 1;
            }
            out.push('"');
            out.push_str(placeholder);
            out.push('"');
            i = end;
        } else {
            break;
        }

        if arg_idx + 1 < placeholders.len() {
            let mut look = i;
            while look < bytes.len() && bytes[look].is_ascii_whitespace() {
                look += 1;
            }
            if bytes.get(look) == Some(&b',') {
                out.push_str(&src[i..=look]);
                i = look + 1;
            } else {
                break;
            }
        }
    }

    (i, redacted)
}

fn is_local_or_unc_path(inner: &str) -> bool {
    let bytes = inner.as_bytes();
    let is_win_drive = bytes.len() >= 3
        && bytes[0].is_ascii_alphabetic()
        && bytes[1] == b':'
        && (bytes[2] == b'\\' || bytes[2] == b'/');
    let is_unc = inner.starts_with(r"\\") && inner.len() > 4;
    let is_unix_home = inner.starts_with("/Users/") || inner.starts_with("/home/");
    is_win_drive || is_unc || is_unix_home
}

#[derive(Clone, Copy, PartialEq, Eq)]
enum MColType {
    Number,
    Logical,
    Text,
}

impl MColType {
    const fn m_name(self) -> &'static str {
        match self {
            Self::Number => "number",
            Self::Logical => "logical",
            Self::Text => "text",
        }
    }
}

fn infer_m_column_type(rows: &[Vec<String>], col: usize) -> MColType {
    let mut saw_non_empty = false;
    let mut all_number = true;
    let mut all_logical = true;

    for row in rows.iter().skip(1) {
        let cell = row.get(col).map_or("", |s| s.trim());
        if cell.is_empty() {
            continue;
        }
        saw_non_empty = true;
        let is_leading_zero_id = cell.len() > 1
            && cell.starts_with('0')
            && !cell.starts_with("0.")
            && cell.bytes().all(|b| b.is_ascii_digit());
        if is_leading_zero_id || cell.parse::<f64>().is_err() {
            all_number = false;
        }
        if !cell.eq_ignore_ascii_case("true") && !cell.eq_ignore_ascii_case("false") {
            all_logical = false;
        }
    }

    if !saw_non_empty {
        return MColType::Text;
    }
    if all_logical {
        MColType::Logical
    } else if all_number {
        MColType::Number
    } else {
        MColType::Text
    }
}

fn format_m_field_name(name: &str) -> String {
    let is_simple_ident = !name.is_empty()
        && name
            .as_bytes()
            .first()
            .is_some_and(|b| b.is_ascii_alphabetic() || *b == b'_')
        && name.bytes().all(is_ident_byte);
    if is_simple_ident {
        name.to_string()
    } else {
        format!("#\"{}\"", name.replace('"', "\"\""))
    }
}

fn format_m_cell_literal(raw: &str, col_type: MColType) -> String {
    let trimmed = raw.trim();
    if trimmed.is_empty() {
        return "null".to_string();
    }
    match col_type {
        MColType::Number => trimmed.to_string(),
        MColType::Logical => trimmed.to_ascii_lowercase(),
        MColType::Text => format!("\"{}\"", raw.replace('"', "\"\"")),
    }
}

/// Converts a copied Excel/TSV/CSV table into a Power Query `#table(...)` literal.
pub(super) fn excel_to_power_query_table_detailed(
    input: &str,
) -> Result<TransformOutput, TransformError> {
    let rows = parse_tabular_rows(input).ok_or(TransformError::InvalidTable)?;
    let col_count = rows.iter().map(Vec::len).max().unwrap_or(0);
    if rows.len() < 2 || col_count < 1 {
        return Err(TransformError::InvalidTable);
    }

    let headers: Vec<String> = (0..col_count)
        .map(|c| {
            let h = rows[0].get(c).map_or("", |s| s.trim());
            if h.is_empty() {
                format!("Column{}", c + 1)
            } else {
                h.to_string()
            }
        })
        .collect();

    let col_types: Vec<MColType> = (0..col_count)
        .map(|c| infer_m_column_type(&rows, c))
        .collect();

    let schema_fields: Vec<String> = headers
        .iter()
        .zip(col_types.iter())
        .map(|(h, t)| format!("{} = {}", format_m_field_name(h), t.m_name()))
        .collect();

    let data_rows: Vec<String> = rows
        .iter()
        .skip(1)
        .map(|row| {
            let cells: Vec<String> = (0..col_count)
                .map(|c| {
                    let val = row.get(c).map_or("", String::as_str);
                    format_m_cell_literal(val, col_types[c])
                })
                .collect();
            format!("        {{{}}}", cells.join(", "))
        })
        .collect();

    let result = format!(
        "#table(\n    type table [{}],\n    {{\n{}\n    }}\n)",
        schema_fields.join(", "),
        data_rows.join(",\n")
    );

    let data_row_count = rows.len() - 1;
    Ok(TransformOutput {
        text: result,
        summary: Some(format!(
            "{data_row_count} {} × {col_count} {}",
            if data_row_count == 1 { "row" } else { "rows" },
            if col_count == 1 { "col" } else { "cols" }
        )),
    })
}
