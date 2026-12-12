//! Pure functional text transformation engine for `CipherClipboard`.
//!
//! Provides deterministic, allocation-bounded string transformations including source formatting
//! stripping (ANSI, HTML, Markdown, invisible characters, CRLF/NBSP normalization), whitespace/line
//! unwrapping, case and identifier conversions, line operations, structured data minification, Base64
//! encoding/decoding, and URL tracking parameter stripping.
//!
//! All transformations are 100% safe Rust and adhere to `unsafe_code = "deny"`.

use crate::db::{ClipboardItem, ItemKind};
use crate::icons;

mod ai;
mod cleanup;
mod excel;
mod powerbi;
mod text;

#[cfg(test)]
mod tests;

pub(crate) use ai::{add_line_numbers, dedent, redact_secrets, strip_local_paths};
pub(crate) use cleanup::{
    format_preview_snippet, has_strippable_formatting, strip_ansi, strip_source_formatting,
};
pub(crate) use excel::{extract_form_mode_cells, tabular_dimensions};
pub(crate) use text::{collapse_whitespace, unwrap_lines};

use ai::{
    add_line_numbers_detailed, prepare_code_for_ai_detailed, prepare_log_for_ai_detailed,
    prepare_table_for_ai_detailed,
};
use excel::{
    excel_deduplicate_rows_detailed, excel_transpose_detailed, excel_trim_clean_cells_detailed,
    is_convertible_list, is_excel_cleanable, is_excel_deduplicatable, is_excel_transposable,
    is_likely_tabular, list_to_excel_column_detailed, list_to_excel_row_detailed,
    markdown_table_to_excel_detailed, parse_markdown_table,
};
use powerbi::{
    dax_extract_refs_detailed, dax_has_evaluate, dax_prettify_detailed,
    dax_wrap_define_evaluate_detailed, excel_to_power_query_table_detailed,
    power_query_prettify_detailed, power_query_sanitize_sources_detailed,
    power_query_step_outline_detailed, pq_has_let_steps,
};
use text::{
    base64_decode, base64_encode, deduplicate_lines, has_tracking_params, is_json_heuristic,
    is_likely_base64_text, is_likely_file_path_list, join_with_comma, join_with_semicolon,
    json_minify, quote_paths_for_shell_detailed, remove_empty_lines, sort_lines_asc,
    strip_url_tracking_params, to_camel_case, to_kebab_case, to_snake_case, to_title_case,
};

/// Categories for organizing transformations in menus and palettes.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub(crate) enum TransformCategory {
    AiPrompt,
    Excel,
    PowerBi,
    Cleanup,
    Case,
    Lines,
    Developer,
    Url,
    Custom,
}

impl TransformCategory {
    #[must_use]
    pub(crate) fn label(self) -> &'static str {
        let cats = &crate::i18n::current().transform_categories;
        match self {
            Self::AiPrompt => &cats.ai_prompt,
            Self::Excel => &cats.excel,
            Self::PowerBi => &cats.power_bi,
            Self::Cleanup => &cats.cleanup,
            Self::Case => &cats.case,
            Self::Lines => &cats.lines,
            Self::Developer => &cats.developer,
            Self::Url => &cats.url,
            Self::Custom => &cats.custom,
        }
    }

    #[must_use]
    pub(crate) const fn tooltip(self) -> &'static str {
        match self {
            Self::AiPrompt => {
                "Clean, sanitize, and format code, logs, or tables for Copilot and AI coding agents"
            }
            Self::Excel => {
                "Transpose, clean, and deduplicate spreadsheet data, or convert lists and Markdown tables for Excel"
            }
            Self::PowerBi => {
                "Format DAX and Power Query (M), extract references or step outlines, wrap DAX queries, and sanitize data sources"
            }
            Self::Cleanup => {
                "Strip source formatting, unwrap hard line breaks, or collapse whitespace"
            }
            Self::Case => {
                "Convert text or identifiers between uppercase, lowercase, title, camel, snake, and kebab case"
            }
            Self::Lines => {
                "Sort, deduplicate, remove blank lines, or join lines with commas or semicolons"
            }
            Self::Developer => {
                "Prettify or minify JSON, encode or decode Base64, or quote file paths for your shell"
            }
            Self::Url => "Remove analytics and tracking query parameters from copied URLs",
            Self::Custom => "User-defined sandboxed Rhai transformation scripts",
        }
    }
}

/// Output of a text transformation, including an optional summary of actions taken.
#[derive(Debug, Clone, PartialEq, Eq)]
pub(crate) struct TransformOutput {
    pub(crate) text: String,
    pub(crate) summary: Option<String>,
}

/// Errors that can occur during text transformation.
#[derive(Debug, Clone, PartialEq, Eq)]
pub(crate) enum TransformError {
    InvalidJson,
    InvalidBase64,
    InvalidUtf8,
    InvalidUrl,
    InvalidTable,
    ExecutionFailed(String),
}

impl std::fmt::Display for TransformError {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        match self {
            Self::InvalidJson => write!(f, "Invalid JSON payload"),
            Self::InvalidBase64 => write!(f, "Invalid Base64 sequence"),
            Self::InvalidUtf8 => write!(f, "Decoded payload is not valid UTF-8"),
            Self::InvalidUrl => write!(f, "Invalid URL format"),
            Self::InvalidTable => write!(f, "Input is not a valid TSV or CSV table"),
            Self::ExecutionFailed(msg) => write!(f, "{msg}"),
        }
    }
}

impl std::error::Error for TransformError {}

/// Unified descriptor for pure text transformations.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub(crate) enum TextTransform {
    // AI & Prompt
    PrepareCodeForAi,
    PrepareLogForAi,
    PrepareTableForAi,
    AddLineNumbers,

    // Excel / Table
    ExcelTranspose,
    ExcelTrimCleanCells,
    ExcelDeduplicateRows,
    ListToExcelColumn,
    ListToExcelRow,
    MarkdownTableToExcel,
    ExcelToPowerQueryTable,

    // Power BI (DAX & Power Query)
    DaxPrettify,
    DaxExtractRefs,
    DaxWrapDefineEvaluate,
    PowerQueryPrettify,
    PowerQuerySanitizeSources,
    PowerQueryStepOutline,

    // Cleanup
    StripFormatting,
    UnwrapLines,
    CollapseWhitespace,

    // Case
    Uppercase,
    Lowercase,
    TitleCase,
    CamelCase,
    SnakeCase,
    KebabCase,

    // Lines
    SortLinesAsc,
    DeduplicateLines,
    RemoveEmptyLines,
    JoinWithComma,
    JoinWithSemicolon,

    // Developer & Encode
    JsonPrettify,
    JsonMinify,
    Base64Encode,
    Base64Decode,
    QuotePathForShell,

    // URL
    StripTrackingParams,
}

impl TextTransform {
    /// Complete catalog of all transformations.
    pub(crate) const ALL: &[Self] = &[
        // AI & Prompt
        Self::PrepareCodeForAi,
        Self::PrepareLogForAi,
        Self::PrepareTableForAi,
        Self::AddLineNumbers,
        // Excel / Table
        Self::ExcelTranspose,
        Self::ExcelTrimCleanCells,
        Self::ExcelDeduplicateRows,
        Self::ListToExcelColumn,
        Self::ListToExcelRow,
        Self::MarkdownTableToExcel,
        Self::ExcelToPowerQueryTable,
        // Power BI
        Self::DaxPrettify,
        Self::DaxExtractRefs,
        Self::DaxWrapDefineEvaluate,
        Self::PowerQueryPrettify,
        Self::PowerQuerySanitizeSources,
        Self::PowerQueryStepOutline,
        // Cleanup
        Self::StripFormatting,
        Self::UnwrapLines,
        Self::CollapseWhitespace,
        // Case
        Self::Uppercase,
        Self::Lowercase,
        Self::TitleCase,
        Self::CamelCase,
        Self::SnakeCase,
        Self::KebabCase,
        // Lines
        Self::SortLinesAsc,
        Self::DeduplicateLines,
        Self::RemoveEmptyLines,
        Self::JoinWithComma,
        Self::JoinWithSemicolon,
        // Developer & Encode
        Self::JsonPrettify,
        Self::JsonMinify,
        Self::Base64Encode,
        Self::Base64Decode,
        Self::QuotePathForShell,
        // URL
        Self::StripTrackingParams,
    ];

    /// Unique machine identifier for this transform (never localized).
    #[must_use]
    pub(crate) const fn id(self) -> &'static str {
        match self {
            Self::PrepareCodeForAi => "prepare_code_for_ai",
            Self::PrepareLogForAi => "prepare_log_for_ai",
            Self::PrepareTableForAi => "prepare_table_for_ai",
            Self::AddLineNumbers => "add_line_numbers",
            Self::ExcelTranspose => "excel_transpose",
            Self::ExcelTrimCleanCells => "excel_trim_clean_cells",
            Self::ExcelDeduplicateRows => "excel_deduplicate_rows",
            Self::ListToExcelColumn => "list_to_excel_column",
            Self::ListToExcelRow => "list_to_excel_row",
            Self::MarkdownTableToExcel => "markdown_table_to_excel",
            Self::ExcelToPowerQueryTable => "excel_to_power_query_table",
            Self::DaxPrettify => "dax_prettify",
            Self::DaxExtractRefs => "dax_extract_refs",
            Self::DaxWrapDefineEvaluate => "dax_wrap_define_evaluate",
            Self::PowerQueryPrettify => "power_query_prettify",
            Self::PowerQuerySanitizeSources => "power_query_sanitize_sources",
            Self::PowerQueryStepOutline => "power_query_step_outline",
            Self::StripFormatting => "strip_formatting",
            Self::UnwrapLines => "unwrap_lines",
            Self::CollapseWhitespace => "collapse_whitespace",
            Self::Uppercase => "uppercase",
            Self::Lowercase => "lowercase",
            Self::TitleCase => "title_case",
            Self::CamelCase => "camel_case",
            Self::SnakeCase => "snake_case",
            Self::KebabCase => "kebab_case",
            Self::SortLinesAsc => "sort_lines_asc",
            Self::DeduplicateLines => "deduplicate_lines",
            Self::RemoveEmptyLines => "remove_empty_lines",
            Self::JoinWithComma => "join_with_comma",
            Self::JoinWithSemicolon => "join_with_semicolon",
            Self::JsonPrettify => "json_prettify",
            Self::JsonMinify => "json_minify",
            Self::Base64Encode => "base64_encode",
            Self::Base64Decode => "base64_decode",
            Self::QuotePathForShell => "quote_path_for_shell",
            Self::StripTrackingParams => "strip_tracking_params",
        }
    }

    /// Resolves a built-in transform from its stable machine identifier.
    #[must_use]
    pub(crate) fn from_id(id: &str) -> Option<Self> {
        Self::ALL.iter().copied().find(|t| t.id() == id)
    }

    /// User-facing label for this transform.
    #[must_use]
    pub(crate) fn label(self) -> &'static str {
        let tr = &crate::i18n::current().transforms;
        match self {
            Self::PrepareCodeForAi => &tr.prepare_code_for_ai,
            Self::PrepareLogForAi => &tr.prepare_log_for_ai,
            Self::PrepareTableForAi => &tr.prepare_table_for_ai,
            Self::AddLineNumbers => &tr.add_line_numbers,
            Self::ExcelTranspose => &tr.excel_transpose,
            Self::ExcelTrimCleanCells => &tr.excel_trim_clean_cells,
            Self::ExcelDeduplicateRows => &tr.excel_deduplicate_rows,
            Self::ListToExcelColumn => &tr.list_to_excel_column,
            Self::ListToExcelRow => &tr.list_to_excel_row,
            Self::MarkdownTableToExcel => &tr.markdown_table_to_excel,
            Self::ExcelToPowerQueryTable => &tr.excel_to_power_query_table,
            Self::DaxPrettify => &tr.dax_prettify,
            Self::DaxExtractRefs => &tr.dax_extract_refs,
            Self::DaxWrapDefineEvaluate => &tr.dax_wrap_define_evaluate,
            Self::PowerQueryPrettify => &tr.power_query_prettify,
            Self::PowerQuerySanitizeSources => &tr.power_query_sanitize_sources,
            Self::PowerQueryStepOutline => &tr.power_query_step_outline,
            Self::StripFormatting => &tr.strip_formatting,
            Self::UnwrapLines => &tr.unwrap_lines,
            Self::CollapseWhitespace => &tr.collapse_whitespace,
            Self::Uppercase => &tr.uppercase,
            Self::Lowercase => &tr.lowercase,
            Self::TitleCase => &tr.title_case,
            Self::CamelCase => &tr.camel_case,
            Self::SnakeCase => &tr.snake_case,
            Self::KebabCase => &tr.kebab_case,
            Self::SortLinesAsc => &tr.sort_lines_asc,
            Self::DeduplicateLines => &tr.deduplicate_lines,
            Self::RemoveEmptyLines => &tr.remove_empty_lines,
            Self::JoinWithComma => &tr.join_with_comma,
            Self::JoinWithSemicolon => &tr.join_with_semicolon,
            Self::JsonPrettify => &tr.json_prettify,
            Self::JsonMinify => &tr.json_minify,
            Self::Base64Encode => &tr.base64_encode,
            Self::Base64Decode => &tr.base64_decode,
            Self::QuotePathForShell => &tr.quote_path_for_shell,
            Self::StripTrackingParams => &tr.strip_tracking_params,
        }
    }

    /// Category for organizing in menus.
    #[must_use]
    pub(crate) const fn category(self) -> TransformCategory {
        match self {
            Self::PrepareCodeForAi
            | Self::PrepareLogForAi
            | Self::PrepareTableForAi
            | Self::AddLineNumbers => TransformCategory::AiPrompt,
            Self::ExcelTranspose
            | Self::ExcelTrimCleanCells
            | Self::ExcelDeduplicateRows
            | Self::ListToExcelColumn
            | Self::ListToExcelRow
            | Self::MarkdownTableToExcel
            | Self::ExcelToPowerQueryTable => TransformCategory::Excel,
            Self::DaxPrettify
            | Self::DaxExtractRefs
            | Self::DaxWrapDefineEvaluate
            | Self::PowerQueryPrettify
            | Self::PowerQuerySanitizeSources
            | Self::PowerQueryStepOutline => TransformCategory::PowerBi,
            Self::StripFormatting | Self::UnwrapLines | Self::CollapseWhitespace => {
                TransformCategory::Cleanup
            }
            Self::Uppercase
            | Self::Lowercase
            | Self::TitleCase
            | Self::CamelCase
            | Self::SnakeCase
            | Self::KebabCase => TransformCategory::Case,
            Self::SortLinesAsc
            | Self::DeduplicateLines
            | Self::RemoveEmptyLines
            | Self::JoinWithComma
            | Self::JoinWithSemicolon => TransformCategory::Lines,
            Self::JsonPrettify
            | Self::JsonMinify
            | Self::Base64Encode
            | Self::Base64Decode
            | Self::QuotePathForShell => TransformCategory::Developer,
            Self::StripTrackingParams => TransformCategory::Url,
        }
    }

    /// User-facing tooltip explaining what this transform does.
    #[must_use]
    pub(crate) const fn tooltip(self) -> &'static str {
        match self {
            Self::PrepareCodeForAi => {
                "Dedent, strip local home paths, redact secrets, and wrap in a fenced code block"
            }
            Self::PrepareLogForAi => {
                "Strip ANSI codes, collapse repeated lines, redact secrets & IPs, and wrap in <log> tags"
            }
            Self::PrepareTableForAi => {
                "Convert tab-separated (TSV) or comma-separated (CSV) rows into a Markdown table"
            }
            Self::AddLineNumbers => {
                "Prefix each line with a 1-based line number (1: ...) for easy reference in AI chats"
            }
            Self::ExcelTranspose => {
                "Swap rows and columns into Excel-ready tab-separated cells (supports single-row and single-column Excel selections)"
            }
            Self::ExcelTrimCleanCells => {
                "Trim whitespace, strip invisible characters, and collapse extra spaces inside each spreadsheet cell"
            }
            Self::ExcelDeduplicateRows => {
                "Remove duplicate spreadsheet rows while keeping the first occurrence in order"
            }
            Self::ListToExcelColumn => {
                "Convert a comma-, semicolon-, or newline-separated list into a clean Excel column"
            }
            Self::ListToExcelRow => {
                "Convert a comma-, semicolon-, or newline-separated list into a single tab-separated Excel row"
            }
            Self::MarkdownTableToExcel => {
                "Convert a Markdown pipe table into tab-separated cells ready to paste into Excel"
            }
            Self::ExcelToPowerQueryTable => {
                "Convert a copied Excel, TSV, or CSV table into a Power Query #table(...) literal with inferred column types"
            }
            Self::DaxPrettify => {
                "Format DAX offline with uppercase keywords, aligned VAR/RETURN blocks, and clean indentation"
            }
            Self::DaxExtractRefs => {
                "Extract a sorted, deduplicated list of all 'Table'[Column] and [Measure] references in a DAX snippet"
            }
            Self::DaxWrapDefineEvaluate => {
                "Wrap a DAX measure or expression in a ready-to-run DEFINE MEASURE ... EVALUATE query for DAX Studio"
            }
            Self::PowerQueryPrettify => {
                "Format Power Query (M) let ... in blocks with clean 4-space step indentation"
            }
            Self::PowerQuerySanitizeSources => {
                "Redact server names, databases, SharePoint URLs, local file paths, and secrets in Power Query scripts"
            }
            Self::PowerQueryStepOutline => {
                "Extract a numbered pipeline outline of steps and operations from a Power Query let ... in script"
            }
            Self::StripFormatting => {
                "Strip HTML tags, Markdown syntax, ANSI escape codes, and zero-width characters"
            }
            Self::UnwrapLines => "Join lines broken mid-sentence while preserving paragraph breaks",
            Self::CollapseWhitespace => {
                "Collapse runs of whitespace and newlines into a single line"
            }
            Self::Uppercase => "Convert all letters to uppercase",
            Self::Lowercase => "Convert all letters to lowercase",
            Self::TitleCase => "Capitalize the first letter of each word",
            Self::CamelCase => "Convert text or identifiers to camelCase",
            Self::SnakeCase => "Convert text or identifiers to snake_case",
            Self::KebabCase => "Convert text or identifiers to kebab-case",
            Self::SortLinesAsc => "Sort lines alphabetically (A–Z)",
            Self::DeduplicateLines => "Remove duplicate lines while preserving original order",
            Self::RemoveEmptyLines => "Filter out empty or blank lines",
            Self::JoinWithComma => "Join non-empty lines with a comma delimiter",
            Self::JoinWithSemicolon => {
                "Join non-empty lines with a semicolon delimiter (ideal for email recipients)"
            }
            Self::JsonPrettify => "Format JSON with clean 2-space indentation",
            Self::JsonMinify => "Compress JSON into a single compact line",
            Self::Base64Encode => "Encode plain text as Base64",
            Self::Base64Decode => "Decode Base64 sequence back into plain text",
            Self::QuotePathForShell => match crate::platform::DEFAULT_SHELL_PATH_STYLE {
                crate::platform::ShellPathStyle::Posix => {
                    "Wrap file path(s) in shell-safe single quotes (escaping embedded quotes)"
                }
                crate::platform::ShellPathStyle::Windows => {
                    "Wrap file path(s) in shell-safe double quotes for PowerShell / cmd"
                }
            },
            Self::StripTrackingParams => {
                "Remove analytics query parameters (utm_*, fbclid, gclid, etc.) from URL"
            }
        }
    }

    /// Confirmation toast message on successful copy.
    #[must_use]
    pub(crate) fn toast_success(self) -> String {
        if self == Self::RemoveEmptyLines {
            return format!("{} Copied text without empty lines!", icons::CHECK);
        }
        let subject = match self {
            Self::PrepareCodeForAi => "AI-ready code block",
            Self::PrepareLogForAi => "AI-ready log block",
            Self::PrepareTableForAi => "Markdown table",
            Self::AddLineNumbers => "numbered lines",
            Self::ExcelTranspose => "transposed Excel cells",
            Self::ExcelTrimCleanCells => "cleaned Excel cells",
            Self::ExcelDeduplicateRows => "deduplicated Excel rows",
            Self::ListToExcelColumn => "Excel column",
            Self::ListToExcelRow => "Excel row",
            Self::MarkdownTableToExcel => "Excel table",
            Self::ExcelToPowerQueryTable => "Power Query #table",
            Self::DaxPrettify => "formatted DAX",
            Self::DaxExtractRefs => "DAX references",
            Self::DaxWrapDefineEvaluate => "DAX EVALUATE query",
            Self::PowerQueryPrettify => "formatted Power Query",
            Self::PowerQuerySanitizeSources => "sanitized Power Query",
            Self::PowerQueryStepOutline => "Power Query step outline",
            Self::StripFormatting => "raw plain text",
            Self::UnwrapLines => "unwrapped text",
            Self::CollapseWhitespace => "collapsed text",
            Self::Uppercase => "uppercase text",
            Self::Lowercase => "lowercase text",
            Self::TitleCase => "Title Case text",
            Self::CamelCase => "camelCase text",
            Self::SnakeCase => "snake_case text",
            Self::KebabCase => "kebab-case text",
            Self::SortLinesAsc => "sorted lines",
            Self::DeduplicateLines => "deduplicated lines",
            Self::RemoveEmptyLines => unreachable!(),
            Self::JoinWithComma => "comma-joined lines",
            Self::JoinWithSemicolon => "semicolon-joined lines",
            Self::JsonPrettify => "formatted JSON",
            Self::JsonMinify => "minified JSON",
            Self::Base64Encode => "Base64 encoded text",
            Self::Base64Decode => "Base64 decoded text",
            Self::QuotePathForShell => "shell-quoted path",
            Self::StripTrackingParams => "clean URL",
        };
        format!("{} Copied {subject} to clipboard!", icons::CHECK)
    }

    /// Checks if this transform is applicable to the given clipboard item.
    #[must_use]
    pub(crate) fn applies_to(self, item: &ClipboardItem) -> bool {
        if matches!(item.kind, ItemKind::Image | ItemKind::Files) {
            return false;
        }
        let text = &item.content;
        match self {
            Self::PrepareLogForAi => text.contains('\n') || text.contains('\x1b'),
            Self::PrepareTableForAi | Self::ExcelToPowerQueryTable => is_likely_tabular(text),
            Self::ExcelTranspose => is_excel_transposable(text, item.is_excel),
            Self::ExcelTrimCleanCells => is_excel_cleanable(text, item.is_excel),
            Self::ExcelDeduplicateRows => is_excel_deduplicatable(text, item.is_excel),
            Self::ListToExcelColumn | Self::ListToExcelRow => {
                !matches!(item.kind, ItemKind::Code | ItemKind::Url) && is_convertible_list(text)
            }
            Self::MarkdownTableToExcel => parse_markdown_table(text).is_some(),
            Self::DaxPrettify | Self::DaxExtractRefs => {
                item.code_language() == Some(crate::code::CodeLanguage::Dax)
            }
            Self::DaxWrapDefineEvaluate => {
                item.code_language() == Some(crate::code::CodeLanguage::Dax)
                    && !dax_has_evaluate(text)
            }
            Self::PowerQueryPrettify | Self::PowerQuerySanitizeSources => {
                item.code_language() == Some(crate::code::CodeLanguage::PowerQuery)
            }
            Self::PowerQueryStepOutline => {
                item.code_language() == Some(crate::code::CodeLanguage::PowerQuery)
                    && pq_has_let_steps(text)
            }
            Self::StripFormatting => has_strippable_formatting(item),
            Self::AddLineNumbers
            | Self::UnwrapLines
            | Self::SortLinesAsc
            | Self::DeduplicateLines
            | Self::RemoveEmptyLines
            | Self::JoinWithComma
            | Self::JoinWithSemicolon => text.contains('\n'),
            Self::CollapseWhitespace => text.chars().any(char::is_whitespace),
            Self::PrepareCodeForAi
            | Self::Uppercase
            | Self::Lowercase
            | Self::TitleCase
            | Self::CamelCase
            | Self::SnakeCase
            | Self::KebabCase
            | Self::Base64Encode => !text.trim().is_empty(),
            Self::JsonPrettify | Self::JsonMinify => {
                item.code_language() == Some(crate::code::CodeLanguage::Json)
                    || is_json_heuristic(text)
            }
            Self::Base64Decode => is_likely_base64_text(text),
            Self::QuotePathForShell => is_likely_file_path_list(text),
            Self::StripTrackingParams => has_tracking_params(text),
        }
    }

    /// Confirmation toast message tailored to an optional transformation summary.
    #[must_use]
    pub(crate) fn toast_for_output(self, summary: Option<&str>) -> String {
        let Some(summary) = summary.filter(|s| !s.is_empty()) else {
            return self.toast_success();
        };
        match self {
            Self::PrepareCodeForAi => {
                format!("{} Copied AI-ready code block ({summary})", icons::CHECK)
            }
            Self::PrepareLogForAi => {
                format!("{} Copied AI-ready log block ({summary})", icons::CHECK)
            }
            Self::PrepareTableForAi => {
                format!("{} Copied Markdown table ({summary})", icons::CHECK)
            }
            Self::AddLineNumbers => {
                format!("{} Copied numbered lines ({summary})", icons::CHECK)
            }
            Self::ExcelTranspose => {
                format!("{} Copied transposed Excel cells ({summary})", icons::CHECK)
            }
            Self::ExcelTrimCleanCells => {
                format!("{} Copied cleaned Excel cells ({summary})", icons::CHECK)
            }
            Self::ExcelDeduplicateRows => {
                format!(
                    "{} Copied deduplicated Excel rows ({summary})",
                    icons::CHECK
                )
            }
            Self::ListToExcelColumn => {
                format!("{} Copied Excel column ({summary})", icons::CHECK)
            }
            Self::ListToExcelRow => {
                format!("{} Copied Excel row ({summary})", icons::CHECK)
            }
            Self::MarkdownTableToExcel => {
                format!("{} Copied Excel table ({summary})", icons::CHECK)
            }
            Self::ExcelToPowerQueryTable => {
                format!("{} Copied Power Query #table ({summary})", icons::CHECK)
            }
            Self::DaxPrettify => {
                format!("{} Copied formatted DAX ({summary})", icons::CHECK)
            }
            Self::DaxExtractRefs => {
                format!("{} Copied DAX references ({summary})", icons::CHECK)
            }
            Self::DaxWrapDefineEvaluate => {
                format!("{} Copied DAX EVALUATE query ({summary})", icons::CHECK)
            }
            Self::PowerQueryPrettify => {
                format!("{} Copied formatted Power Query ({summary})", icons::CHECK)
            }
            Self::PowerQuerySanitizeSources => {
                format!("{} Copied sanitized Power Query ({summary})", icons::CHECK)
            }
            Self::PowerQueryStepOutline => {
                format!(
                    "{} Copied Power Query step outline ({summary})",
                    icons::CHECK
                )
            }
            Self::QuotePathForShell => {
                format!("{} Copied shell-quoted path ({summary})", icons::CHECK)
            }
            _ => self.toast_success(),
        }
    }

    /// Executes the transformation and returns both the output text and an optional action summary.
    pub(crate) fn apply_with_summary(self, input: &str) -> Result<TransformOutput, TransformError> {
        match self {
            Self::PrepareCodeForAi => Ok(prepare_code_for_ai_detailed(input)),
            Self::PrepareLogForAi => Ok(prepare_log_for_ai_detailed(input)),
            Self::PrepareTableForAi => prepare_table_for_ai_detailed(input),
            Self::AddLineNumbers => Ok(add_line_numbers_detailed(input)),
            Self::ExcelTranspose => excel_transpose_detailed(input),
            Self::ExcelTrimCleanCells => excel_trim_clean_cells_detailed(input),
            Self::ExcelDeduplicateRows => excel_deduplicate_rows_detailed(input),
            Self::ListToExcelColumn => list_to_excel_column_detailed(input),
            Self::ListToExcelRow => list_to_excel_row_detailed(input),
            Self::MarkdownTableToExcel => markdown_table_to_excel_detailed(input),
            Self::ExcelToPowerQueryTable => excel_to_power_query_table_detailed(input),
            Self::DaxPrettify => Ok(dax_prettify_detailed(input)),
            Self::DaxExtractRefs => dax_extract_refs_detailed(input),
            Self::DaxWrapDefineEvaluate => dax_wrap_define_evaluate_detailed(input),
            Self::PowerQueryPrettify => Ok(power_query_prettify_detailed(input)),
            Self::PowerQuerySanitizeSources => Ok(power_query_sanitize_sources_detailed(input)),
            Self::PowerQueryStepOutline => power_query_step_outline_detailed(input),
            Self::QuotePathForShell => Ok(quote_paths_for_shell_detailed(
                input,
                crate::platform::DEFAULT_SHELL_PATH_STYLE,
            )),
            other => Ok(TransformOutput {
                text: other.apply(input)?,
                summary: None,
            }),
        }
    }

    /// Executes the transformation on the provided input text.
    pub(crate) fn apply(self, input: &str) -> Result<String, TransformError> {
        match self {
            Self::PrepareCodeForAi => Ok(prepare_code_for_ai_detailed(input).text),
            Self::PrepareLogForAi => Ok(prepare_log_for_ai_detailed(input).text),
            Self::PrepareTableForAi => prepare_table_for_ai_detailed(input).map(|o| o.text),
            Self::AddLineNumbers => Ok(add_line_numbers_detailed(input).text),
            Self::ExcelTranspose => excel_transpose_detailed(input).map(|o| o.text),
            Self::ExcelTrimCleanCells => excel_trim_clean_cells_detailed(input).map(|o| o.text),
            Self::ExcelDeduplicateRows => excel_deduplicate_rows_detailed(input).map(|o| o.text),
            Self::ListToExcelColumn => list_to_excel_column_detailed(input).map(|o| o.text),
            Self::ListToExcelRow => list_to_excel_row_detailed(input).map(|o| o.text),
            Self::MarkdownTableToExcel => markdown_table_to_excel_detailed(input).map(|o| o.text),
            Self::ExcelToPowerQueryTable => {
                excel_to_power_query_table_detailed(input).map(|o| o.text)
            }
            Self::DaxPrettify => Ok(dax_prettify_detailed(input).text),
            Self::DaxExtractRefs => dax_extract_refs_detailed(input).map(|o| o.text),
            Self::DaxWrapDefineEvaluate => dax_wrap_define_evaluate_detailed(input).map(|o| o.text),
            Self::PowerQueryPrettify => Ok(power_query_prettify_detailed(input).text),
            Self::PowerQuerySanitizeSources => {
                Ok(power_query_sanitize_sources_detailed(input).text)
            }
            Self::PowerQueryStepOutline => power_query_step_outline_detailed(input).map(|o| o.text),
            Self::StripFormatting => Ok(strip_source_formatting(input)),
            Self::UnwrapLines => Ok(unwrap_lines(input)),
            Self::CollapseWhitespace => Ok(collapse_whitespace(input)),
            Self::Uppercase => Ok(input.to_uppercase()),
            Self::Lowercase => Ok(input.to_lowercase()),
            Self::TitleCase => Ok(to_title_case(input)),
            Self::CamelCase => Ok(to_camel_case(input)),
            Self::SnakeCase => Ok(to_snake_case(input)),
            Self::KebabCase => Ok(to_kebab_case(input)),
            Self::SortLinesAsc => Ok(sort_lines_asc(input)),
            Self::DeduplicateLines => Ok(deduplicate_lines(input)),
            Self::RemoveEmptyLines => Ok(remove_empty_lines(input)),
            Self::JoinWithComma => Ok(join_with_comma(input)),
            Self::JoinWithSemicolon => Ok(join_with_semicolon(input)),
            Self::JsonPrettify => {
                crate::code::format_json(input).ok_or(TransformError::InvalidJson)
            }
            Self::JsonMinify => json_minify(input),
            Self::Base64Encode => Ok(base64_encode(input.as_bytes())),
            Self::Base64Decode => {
                let bytes = base64_decode(input.trim())?;
                String::from_utf8(bytes).map_err(|_| TransformError::InvalidUtf8)
            }
            Self::QuotePathForShell => Ok(quote_paths_for_shell_detailed(
                input,
                crate::platform::DEFAULT_SHELL_PATH_STYLE,
            )
            .text),
            Self::StripTrackingParams => strip_url_tracking_params(input),
        }
    }
}
