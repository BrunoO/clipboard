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
pub(crate) use excel::{extract_form_mode_cells, parse_tabular_preview, tabular_dimensions};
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
    pub(crate) fn tooltip(self) -> &'static str {
        let tips = &crate::i18n::current().transform_category_tooltips;
        match self {
            Self::AiPrompt => &tips.ai_prompt,
            Self::Excel => &tips.excel,
            Self::PowerBi => &tips.power_bi,
            Self::Cleanup => &tips.cleanup,
            Self::Case => &tips.case,
            Self::Lines => &tips.lines,
            Self::Developer => &tips.developer,
            Self::Url => &tips.url,
            Self::Custom => &tips.custom,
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
    pub(crate) fn tooltip(self) -> &'static str {
        let tt = &crate::i18n::current().transform_tooltips;
        match self {
            Self::PrepareCodeForAi => &tt.prepare_code_for_ai,
            Self::PrepareLogForAi => &tt.prepare_log_for_ai,
            Self::PrepareTableForAi => &tt.prepare_table_for_ai,
            Self::AddLineNumbers => &tt.add_line_numbers,
            Self::ExcelTranspose => &tt.excel_transpose,
            Self::ExcelTrimCleanCells => &tt.excel_trim_clean_cells,
            Self::ExcelDeduplicateRows => &tt.excel_deduplicate_rows,
            Self::ListToExcelColumn => &tt.list_to_excel_column,
            Self::ListToExcelRow => &tt.list_to_excel_row,
            Self::MarkdownTableToExcel => &tt.markdown_table_to_excel,
            Self::ExcelToPowerQueryTable => &tt.excel_to_power_query_table,
            Self::DaxPrettify => &tt.dax_prettify,
            Self::DaxExtractRefs => &tt.dax_extract_refs,
            Self::DaxWrapDefineEvaluate => &tt.dax_wrap_define_evaluate,
            Self::PowerQueryPrettify => &tt.power_query_prettify,
            Self::PowerQuerySanitizeSources => &tt.power_query_sanitize_sources,
            Self::PowerQueryStepOutline => &tt.power_query_step_outline,
            Self::StripFormatting => &tt.strip_formatting,
            Self::UnwrapLines => &tt.unwrap_lines,
            Self::CollapseWhitespace => &tt.collapse_whitespace,
            Self::Uppercase => &tt.uppercase,
            Self::Lowercase => &tt.lowercase,
            Self::TitleCase => &tt.title_case,
            Self::CamelCase => &tt.camel_case,
            Self::SnakeCase => &tt.snake_case,
            Self::KebabCase => &tt.kebab_case,
            Self::SortLinesAsc => &tt.sort_lines_asc,
            Self::DeduplicateLines => &tt.deduplicate_lines,
            Self::RemoveEmptyLines => &tt.remove_empty_lines,
            Self::JoinWithComma => &tt.join_with_comma,
            Self::JoinWithSemicolon => &tt.join_with_semicolon,
            Self::JsonPrettify => &tt.json_prettify,
            Self::JsonMinify => &tt.json_minify,
            Self::Base64Encode => &tt.base64_encode,
            Self::Base64Decode => &tt.base64_decode,
            Self::QuotePathForShell => match crate::platform::DEFAULT_SHELL_PATH_STYLE {
                crate::platform::ShellPathStyle::Posix => &tt.quote_path_for_shell_posix,
                crate::platform::ShellPathStyle::Windows => &tt.quote_path_for_shell_windows,
            },
            Self::StripTrackingParams => &tt.strip_tracking_params,
        }
    }

    /// Confirmation toast message on successful copy.
    #[must_use]
    pub(crate) fn toast_success(self) -> String {
        let toasts = &crate::i18n::current().transform_toasts;
        if self == Self::RemoveEmptyLines {
            return format!("{} {}", icons::CHECK, toasts.remove_empty_lines);
        }
        let subject = match self {
            Self::PrepareCodeForAi => &toasts.prepare_code_for_ai,
            Self::PrepareLogForAi => &toasts.prepare_log_for_ai,
            Self::PrepareTableForAi => &toasts.prepare_table_for_ai,
            Self::AddLineNumbers => &toasts.add_line_numbers,
            Self::ExcelTranspose => &toasts.excel_transpose,
            Self::ExcelTrimCleanCells => &toasts.excel_trim_clean_cells,
            Self::ExcelDeduplicateRows => &toasts.excel_deduplicate_rows,
            Self::ListToExcelColumn => &toasts.list_to_excel_column,
            Self::ListToExcelRow => &toasts.list_to_excel_row,
            Self::MarkdownTableToExcel => &toasts.markdown_table_to_excel,
            Self::ExcelToPowerQueryTable => &toasts.excel_to_power_query_table,
            Self::DaxPrettify => &toasts.dax_prettify,
            Self::DaxExtractRefs => &toasts.dax_extract_refs,
            Self::DaxWrapDefineEvaluate => &toasts.dax_wrap_define_evaluate,
            Self::PowerQueryPrettify => &toasts.power_query_prettify,
            Self::PowerQuerySanitizeSources => &toasts.power_query_sanitize_sources,
            Self::PowerQueryStepOutline => &toasts.power_query_step_outline,
            Self::StripFormatting => &toasts.strip_formatting,
            Self::UnwrapLines => &toasts.unwrap_lines,
            Self::CollapseWhitespace => &toasts.collapse_whitespace,
            Self::Uppercase => &toasts.uppercase,
            Self::Lowercase => &toasts.lowercase,
            Self::TitleCase => &toasts.title_case,
            Self::CamelCase => &toasts.camel_case,
            Self::SnakeCase => &toasts.snake_case,
            Self::KebabCase => &toasts.kebab_case,
            Self::SortLinesAsc => &toasts.sort_lines_asc,
            Self::DeduplicateLines => &toasts.deduplicate_lines,
            Self::RemoveEmptyLines => unreachable!(),
            Self::JoinWithComma => &toasts.join_with_comma,
            Self::JoinWithSemicolon => &toasts.join_with_semicolon,
            Self::JsonPrettify => &toasts.json_prettify,
            Self::JsonMinify => &toasts.json_minify,
            Self::Base64Encode => &toasts.base64_encode,
            Self::Base64Decode => &toasts.base64_decode,
            Self::QuotePathForShell => &toasts.quote_path_for_shell,
            Self::StripTrackingParams => &toasts.strip_tracking_params,
        };
        format!(
            "{} {}",
            icons::CHECK,
            crate::i18n::fmt1(&toasts.copied_template, subject)
        )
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
