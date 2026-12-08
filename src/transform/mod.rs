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
mod text;

#[cfg(test)]
mod tests;

pub(crate) use ai::{add_line_numbers, dedent, redact_secrets, strip_local_paths};
pub(crate) use cleanup::{
    format_preview_snippet, has_strippable_formatting, strip_ansi, strip_source_formatting,
};
pub(crate) use excel::extract_form_mode_cells;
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
    Cleanup,
    Case,
    Lines,
    Developer,
    Url,
    Custom,
}

impl TransformCategory {
    #[must_use]
    pub(crate) const fn label(self) -> &'static str {
        match self {
            Self::AiPrompt => "AI & Prompt",
            Self::Excel => "Excel / Table",
            Self::Cleanup => "Cleanup",
            Self::Case => "Case",
            Self::Lines => "Lines",
            Self::Developer => "Developer & Encode",
            Self::Url => "URL & Web",
            Self::Custom => "Custom Scripts",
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

    /// Machine identifier and user-facing label for this transform.
    const fn id_and_label(self) -> (&'static str, &'static str) {
        match self {
            Self::PrepareCodeForAi => ("prepare_code_for_ai", "Prepare Code for AI"),
            Self::PrepareLogForAi => ("prepare_log_for_ai", "Prepare Log for AI"),
            Self::PrepareTableForAi => ("prepare_table_for_ai", "Prepare Table for AI"),
            Self::AddLineNumbers => ("add_line_numbers", "Add Line Numbers"),
            Self::ExcelTranspose => ("excel_transpose", "Transpose (Rows ↔ Columns)"),
            Self::ExcelTrimCleanCells => ("excel_trim_clean_cells", "Trim & Clean Cells"),
            Self::ExcelDeduplicateRows => ("excel_deduplicate_rows", "Deduplicate Rows"),
            Self::ListToExcelColumn => ("list_to_excel_column", "List → Excel Column"),
            Self::ListToExcelRow => ("list_to_excel_row", "List → Excel Row"),
            Self::MarkdownTableToExcel => ("markdown_table_to_excel", "Markdown Table → Excel"),
            Self::StripFormatting => ("strip_formatting", "Strip Formatting"),
            Self::UnwrapLines => ("unwrap_lines", "Unwrap Hard Line Breaks"),
            Self::CollapseWhitespace => ("collapse_whitespace", "Collapse Whitespace"),
            Self::Uppercase => ("uppercase", "UPPERCASE"),
            Self::Lowercase => ("lowercase", "lowercase"),
            Self::TitleCase => ("title_case", "Title Case"),
            Self::CamelCase => ("camel_case", "camelCase"),
            Self::SnakeCase => ("snake_case", "snake_case"),
            Self::KebabCase => ("kebab_case", "kebab-case"),
            Self::SortLinesAsc => ("sort_lines_asc", "Sort Lines (A–Z)"),
            Self::DeduplicateLines => ("deduplicate_lines", "Deduplicate Lines"),
            Self::RemoveEmptyLines => ("remove_empty_lines", "Remove Empty Lines"),
            Self::JoinWithComma => ("join_with_comma", "Join Lines with Comma"),
            Self::JoinWithSemicolon => ("join_with_semicolon", "Join Lines with Semicolon"),
            Self::JsonPrettify => ("json_prettify", "Prettify JSON"),
            Self::JsonMinify => ("json_minify", "Minify JSON"),
            Self::Base64Encode => ("base64_encode", "Base64 Encode"),
            Self::Base64Decode => ("base64_decode", "Base64 Decode"),
            Self::QuotePathForShell => ("quote_path_for_shell", "Quote Path for Shell"),
            Self::StripTrackingParams => ("strip_tracking_params", "Strip Tracking Parameters"),
        }
    }

    /// Unique machine identifier for this transform.
    #[must_use]
    pub(crate) const fn id(self) -> &'static str {
        self.id_and_label().0
    }

    /// Resolves a built-in transform from its stable machine identifier.
    #[must_use]
    pub(crate) fn from_id(id: &str) -> Option<Self> {
        Self::ALL.iter().copied().find(|t| t.id() == id)
    }

    /// User-facing label for this transform.
    #[must_use]
    pub(crate) const fn label(self) -> &'static str {
        self.id_and_label().1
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
            | Self::MarkdownTableToExcel => TransformCategory::Excel,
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
        match self {
            Self::PrepareCodeForAi => {
                format!("{} Copied AI-ready code block to clipboard!", icons::CHECK)
            }
            Self::PrepareLogForAi => {
                format!("{} Copied AI-ready log block to clipboard!", icons::CHECK)
            }
            Self::PrepareTableForAi => {
                format!("{} Copied Markdown table to clipboard!", icons::CHECK)
            }
            Self::AddLineNumbers => {
                format!("{} Copied numbered lines to clipboard!", icons::CHECK)
            }
            Self::ExcelTranspose => {
                format!(
                    "{} Copied transposed Excel cells to clipboard!",
                    icons::CHECK
                )
            }
            Self::ExcelTrimCleanCells => {
                format!("{} Copied cleaned Excel cells to clipboard!", icons::CHECK)
            }
            Self::ExcelDeduplicateRows => {
                format!(
                    "{} Copied deduplicated Excel rows to clipboard!",
                    icons::CHECK
                )
            }
            Self::ListToExcelColumn => {
                format!("{} Copied Excel column to clipboard!", icons::CHECK)
            }
            Self::ListToExcelRow => {
                format!("{} Copied Excel row to clipboard!", icons::CHECK)
            }
            Self::MarkdownTableToExcel => {
                format!("{} Copied Excel table to clipboard!", icons::CHECK)
            }
            Self::StripFormatting => {
                format!("{} Copied raw plain text to clipboard!", icons::CHECK)
            }
            Self::UnwrapLines => format!("{} Copied unwrapped text to clipboard!", icons::CHECK),
            Self::CollapseWhitespace => {
                format!("{} Copied collapsed text to clipboard!", icons::CHECK)
            }
            Self::Uppercase => format!("{} Copied uppercase text to clipboard!", icons::CHECK),
            Self::Lowercase => format!("{} Copied lowercase text to clipboard!", icons::CHECK),
            Self::TitleCase => format!("{} Copied Title Case text to clipboard!", icons::CHECK),
            Self::CamelCase => format!("{} Copied camelCase text to clipboard!", icons::CHECK),
            Self::SnakeCase => format!("{} Copied snake_case text to clipboard!", icons::CHECK),
            Self::KebabCase => format!("{} Copied kebab-case text to clipboard!", icons::CHECK),
            Self::SortLinesAsc => format!("{} Copied sorted lines to clipboard!", icons::CHECK),
            Self::DeduplicateLines => {
                format!("{} Copied deduplicated lines to clipboard!", icons::CHECK)
            }
            Self::RemoveEmptyLines => {
                format!("{} Copied text without empty lines!", icons::CHECK)
            }
            Self::JoinWithComma => {
                format!("{} Copied comma-joined lines to clipboard!", icons::CHECK)
            }
            Self::JoinWithSemicolon => {
                format!(
                    "{} Copied semicolon-joined lines to clipboard!",
                    icons::CHECK
                )
            }
            Self::JsonPrettify => format!("{} Copied formatted JSON to clipboard!", icons::CHECK),
            Self::JsonMinify => format!("{} Copied minified JSON to clipboard!", icons::CHECK),
            Self::Base64Encode => {
                format!("{} Copied Base64 encoded text to clipboard!", icons::CHECK)
            }
            Self::Base64Decode => {
                format!("{} Copied Base64 decoded text to clipboard!", icons::CHECK)
            }
            Self::QuotePathForShell => {
                format!("{} Copied shell-quoted path to clipboard!", icons::CHECK)
            }
            Self::StripTrackingParams => format!("{} Copied clean URL to clipboard!", icons::CHECK),
        }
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
            Self::PrepareTableForAi => is_likely_tabular(text),
            Self::ExcelTranspose => is_excel_transposable(text, item.is_excel),
            Self::ExcelTrimCleanCells => is_excel_cleanable(text, item.is_excel),
            Self::ExcelDeduplicateRows => is_excel_deduplicatable(text, item.is_excel),
            Self::ListToExcelColumn | Self::ListToExcelRow => {
                !matches!(item.kind, ItemKind::Code | ItemKind::Url) && is_convertible_list(text)
            }
            Self::MarkdownTableToExcel => parse_markdown_table(text).is_some(),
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
