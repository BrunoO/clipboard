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
use cleanup::decode_html_entities;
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
    base64_decode, base64_encode, deduplicate_lines, extract_emails_detailed,
    extract_urls_detailed, has_html_entities, has_smart_quotes, has_tracking_params, html_encode,
    is_extractable_email_text, is_extractable_url_text, is_iso_timestamp_or_date,
    is_json_heuristic, is_likely_base64_text, is_likely_file_path_list,
    is_likely_json_escaped_string, is_likely_url_encoded, is_splittable_delimited_list,
    is_unix_timestamp, iso_to_unix_timestamp_detailed, join_with_comma, join_with_semicolon,
    json_escape_string, json_minify, json_sort_keys, json_unescape_string, list_to_sql_in_detailed,
    needs_html_encoding, needs_json_escaping, quote_paths_for_shell_detailed, remove_empty_lines,
    reverse_lines, sha256_hex, sort_lines_asc, sort_lines_desc, split_to_lines_detailed,
    straighten_quotes, strip_url_tracking_params, to_camel_case, to_kebab_case, to_pascal_case,
    to_screaming_snake_case, to_sentence_case, to_snake_case, to_title_case, trim_each_line,
    unix_timestamp_to_iso_detailed, url_decode, url_encode,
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

impl TransformOutput {
    const fn text(text: String) -> Self {
        Self {
            text,
            summary: None,
        }
    }
}

/// Errors that can occur during text transformation.
#[derive(Debug, Clone, PartialEq, Eq)]
pub(crate) enum TransformError {
    InvalidJson,
    InvalidBase64,
    InvalidUtf8,
    InvalidUrl,
    InvalidTable,
    InvalidTimestamp,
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
            Self::InvalidTimestamp => write!(f, "Invalid Unix timestamp or ISO-8601 date"),
            Self::ExecutionFailed(msg) => write!(f, "{msg}"),
        }
    }
}

impl std::error::Error for TransformError {}

macro_rules! define_text_transforms {
    (
        $(
            $variant:ident : $id:literal, $category:ident,
            label($label:ident), tooltip($tooltip:ident), toast($toast:ident)
        ),* $(,)?
    ) => {
        /// Unified descriptor for pure text transformations.
        #[derive(Debug, Clone, Copy, PartialEq, Eq)]
        pub(crate) enum TextTransform {
            $( $variant, )*
        }

        impl TextTransform {
            /// Complete catalog of all transformations.
            pub(crate) const ALL: &[Self] = &[ $( Self::$variant, )* ];

            /// Unique machine identifier for this transform (never localized).
            #[must_use]
            pub(crate) const fn id(self) -> &'static str {
                match self {
                    $( Self::$variant => $id, )*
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
                    $( Self::$variant => &tr.$label, )*
                }
            }

            /// Category for organizing in menus.
            #[must_use]
            pub(crate) const fn category(self) -> TransformCategory {
                match self {
                    $( Self::$variant => TransformCategory::$category, )*
                }
            }

            /// User-facing tooltip explaining what this transform does.
            #[must_use]
            pub(crate) fn tooltip(self) -> &'static str {
                let tt = &crate::i18n::current().transform_tooltips;
                if self == Self::QuotePathForShell {
                    return match crate::platform::DEFAULT_SHELL_PATH_STYLE {
                        crate::platform::ShellPathStyle::Posix => {
                            &tt.quote_path_for_shell_posix
                        }
                        crate::platform::ShellPathStyle::Windows => {
                            &tt.quote_path_for_shell_windows
                        }
                    };
                }
                match self {
                    $( Self::$variant => &tt.$tooltip, )*
                }
            }

            /// Localized toast subject for this transform, or `None` for transforms with a bespoke toast.
            fn toast_subject(self) -> Option<&'static str> {
                if self == Self::RemoveEmptyLines {
                    return None;
                }
                let toasts = &crate::i18n::current().transform_toasts;
                let subject = match self {
                    $( Self::$variant => &toasts.$toast, )*
                };
                Some(subject)
            }
        }
    };
}

define_text_transforms!(
        // AI & Prompt
        PrepareCodeForAi: "prepare_code_for_ai", AiPrompt, label(prepare_code_for_ai), tooltip(prepare_code_for_ai), toast(prepare_code_for_ai),
        PrepareLogForAi: "prepare_log_for_ai", AiPrompt, label(prepare_log_for_ai), tooltip(prepare_log_for_ai), toast(prepare_log_for_ai),
        PrepareTableForAi: "prepare_table_for_ai", AiPrompt, label(prepare_table_for_ai), tooltip(prepare_table_for_ai), toast(prepare_table_for_ai),
        AddLineNumbers: "add_line_numbers", AiPrompt, label(add_line_numbers), tooltip(add_line_numbers), toast(add_line_numbers),
        // Excel / Table
        ExcelTranspose: "excel_transpose", Excel, label(excel_transpose), tooltip(excel_transpose), toast(excel_transpose),
        ExcelTrimCleanCells: "excel_trim_clean_cells", Excel, label(excel_trim_clean_cells), tooltip(excel_trim_clean_cells), toast(excel_trim_clean_cells),
        ExcelDeduplicateRows: "excel_deduplicate_rows", Excel, label(excel_deduplicate_rows), tooltip(excel_deduplicate_rows), toast(excel_deduplicate_rows),
        ListToExcelColumn: "list_to_excel_column", Excel, label(list_to_excel_column), tooltip(list_to_excel_column), toast(list_to_excel_column),
        ListToExcelRow: "list_to_excel_row", Excel, label(list_to_excel_row), tooltip(list_to_excel_row), toast(list_to_excel_row),
        MarkdownTableToExcel: "markdown_table_to_excel", Excel, label(markdown_table_to_excel), tooltip(markdown_table_to_excel), toast(markdown_table_to_excel),
        ExcelToPowerQueryTable: "excel_to_power_query_table", Excel, label(excel_to_power_query_table), tooltip(excel_to_power_query_table), toast(excel_to_power_query_table),
        // Power BI (DAX & Power Query)
        DaxPrettify: "dax_prettify", PowerBi, label(dax_prettify), tooltip(dax_prettify), toast(dax_prettify),
        DaxExtractRefs: "dax_extract_refs", PowerBi, label(dax_extract_refs), tooltip(dax_extract_refs), toast(dax_extract_refs),
        DaxWrapDefineEvaluate: "dax_wrap_define_evaluate", PowerBi, label(dax_wrap_define_evaluate), tooltip(dax_wrap_define_evaluate), toast(dax_wrap_define_evaluate),
        PowerQueryPrettify: "power_query_prettify", PowerBi, label(power_query_prettify), tooltip(power_query_prettify), toast(power_query_prettify),
        PowerQuerySanitizeSources: "power_query_sanitize_sources", PowerBi, label(power_query_sanitize_sources), tooltip(power_query_sanitize_sources), toast(power_query_sanitize_sources),
        PowerQueryStepOutline: "power_query_step_outline", PowerBi, label(power_query_step_outline), tooltip(power_query_step_outline), toast(power_query_step_outline),
        // Cleanup
        StripFormatting: "strip_formatting", Cleanup, label(strip_formatting), tooltip(strip_formatting), toast(strip_formatting),
        UnwrapLines: "unwrap_lines", Cleanup, label(unwrap_lines), tooltip(unwrap_lines), toast(unwrap_lines),
        CollapseWhitespace: "collapse_whitespace", Cleanup, label(collapse_whitespace), tooltip(collapse_whitespace), toast(collapse_whitespace),
        TrimEachLine: "trim_each_line", Cleanup, label(trim_each_line), tooltip(trim_each_line), toast(trim_each_line),
        StraightenQuotes: "straighten_quotes", Cleanup, label(straighten_quotes), tooltip(straighten_quotes), toast(straighten_quotes),
        // Case
        Uppercase: "uppercase", Case, label(uppercase), tooltip(uppercase), toast(uppercase),
        Lowercase: "lowercase", Case, label(lowercase), tooltip(lowercase), toast(lowercase),
        TitleCase: "title_case", Case, label(title_case), tooltip(title_case), toast(title_case),
        SentenceCase: "sentence_case", Case, label(sentence_case), tooltip(sentence_case), toast(sentence_case),
        CamelCase: "camel_case", Case, label(camel_case), tooltip(camel_case), toast(camel_case),
        PascalCase: "pascal_case", Case, label(pascal_case), tooltip(pascal_case), toast(pascal_case),
        SnakeCase: "snake_case", Case, label(snake_case), tooltip(snake_case), toast(snake_case),
        ScreamingSnakeCase: "screaming_snake_case", Case, label(screaming_snake_case), tooltip(screaming_snake_case), toast(screaming_snake_case),
        KebabCase: "kebab_case", Case, label(kebab_case), tooltip(kebab_case), toast(kebab_case),
        // Lines
        SortLinesAsc: "sort_lines_asc", Lines, label(sort_lines_asc), tooltip(sort_lines_asc), toast(sort_lines_asc),
        SortLinesDesc: "sort_lines_desc", Lines, label(sort_lines_desc), tooltip(sort_lines_desc), toast(sort_lines_desc),
        ReverseLines: "reverse_lines", Lines, label(reverse_lines), tooltip(reverse_lines), toast(reverse_lines),
        DeduplicateLines: "deduplicate_lines", Lines, label(deduplicate_lines), tooltip(deduplicate_lines), toast(deduplicate_lines),
        RemoveEmptyLines: "remove_empty_lines", Lines, label(remove_empty_lines), tooltip(remove_empty_lines), toast(remove_empty_lines),
        JoinWithComma: "join_with_comma", Lines, label(join_with_comma), tooltip(join_with_comma), toast(join_with_comma),
        JoinWithSemicolon: "join_with_semicolon", Lines, label(join_with_semicolon), tooltip(join_with_semicolon), toast(join_with_semicolon),
        SplitToLines: "split_to_lines", Lines, label(split_to_lines), tooltip(split_to_lines), toast(split_to_lines),
        ListToSqlIn: "list_to_sql_in", Lines, label(list_to_sql_in), tooltip(list_to_sql_in), toast(list_to_sql_in),
        ExtractEmails: "extract_emails", Lines, label(extract_emails), tooltip(extract_emails), toast(extract_emails),
        // Developer & Encode
        JsonPrettify: "json_prettify", Developer, label(json_prettify), tooltip(json_prettify), toast(json_prettify),
        JsonMinify: "json_minify", Developer, label(json_minify), tooltip(json_minify), toast(json_minify),
        JsonSortKeys: "json_sort_keys", Developer, label(json_sort_keys), tooltip(json_sort_keys), toast(json_sort_keys),
        JsonEscape: "json_escape", Developer, label(json_escape), tooltip(json_escape), toast(json_escape),
        JsonUnescape: "json_unescape", Developer, label(json_unescape), tooltip(json_unescape), toast(json_unescape),
        HtmlEncode: "html_encode", Developer, label(html_encode), tooltip(html_encode), toast(html_encode),
        HtmlDecode: "html_decode", Developer, label(html_decode), tooltip(html_decode), toast(html_decode),
        Base64Encode: "base64_encode", Developer, label(base64_encode), tooltip(base64_encode), toast(base64_encode),
        Base64Decode: "base64_decode", Developer, label(base64_decode), tooltip(base64_decode), toast(base64_decode),
        Sha256Hash: "sha256_hash", Developer, label(sha256_hash), tooltip(sha256_hash), toast(sha256_hash),
        UnixTimestampToIso: "unix_timestamp_to_iso", Developer, label(unix_timestamp_to_iso), tooltip(unix_timestamp_to_iso), toast(unix_timestamp_to_iso),
        IsoToUnixTimestamp: "iso_to_unix_timestamp", Developer, label(iso_to_unix_timestamp), tooltip(iso_to_unix_timestamp), toast(iso_to_unix_timestamp),
        QuotePathForShell: "quote_path_for_shell", Developer, label(quote_path_for_shell), tooltip(quote_path_for_shell_posix), toast(quote_path_for_shell),
        // URL
        ExtractUrls: "extract_urls", Url, label(extract_urls), tooltip(extract_urls), toast(extract_urls),
        StripTrackingParams: "strip_tracking_params", Url, label(strip_tracking_params), tooltip(strip_tracking_params), toast(strip_tracking_params),
        UrlEncode: "url_encode", Url, label(url_encode), tooltip(url_encode), toast(url_encode),
        UrlDecode: "url_decode", Url, label(url_decode), tooltip(url_decode), toast(url_decode),
);

impl TextTransform {
    /// Confirmation toast message on successful copy.
    #[must_use]
    pub(crate) fn toast_success(self) -> String {
        let toasts = &crate::i18n::current().transform_toasts;
        let Some(subject) = self.toast_subject() else {
            return format!("{} {}", icons::CHECK, toasts.remove_empty_lines);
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
            Self::ListToExcelColumn | Self::ListToExcelRow | Self::ListToSqlIn => {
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
            | Self::SortLinesDesc
            | Self::ReverseLines
            | Self::DeduplicateLines
            | Self::RemoveEmptyLines
            | Self::JoinWithComma
            | Self::JoinWithSemicolon => text.contains('\n'),
            Self::SplitToLines => {
                !matches!(item.kind, ItemKind::Code | ItemKind::Url)
                    && is_splittable_delimited_list(text)
            }
            Self::TrimEachLine => trim_each_line(text) != text.as_str(),
            Self::StraightenQuotes => has_smart_quotes(text),
            Self::ExtractEmails => is_extractable_email_text(text),
            Self::ExtractUrls => is_extractable_url_text(text),
            Self::CollapseWhitespace => text.chars().any(char::is_whitespace),
            Self::PrepareCodeForAi
            | Self::Uppercase
            | Self::Lowercase
            | Self::TitleCase
            | Self::SentenceCase
            | Self::CamelCase
            | Self::PascalCase
            | Self::SnakeCase
            | Self::ScreamingSnakeCase
            | Self::KebabCase
            | Self::Base64Encode
            | Self::Sha256Hash
            | Self::UrlEncode => !text.trim().is_empty(),
            Self::JsonPrettify | Self::JsonMinify | Self::JsonSortKeys => {
                item.code_language() == Some(crate::code::CodeLanguage::Json)
                    || is_json_heuristic(text)
            }
            Self::JsonEscape => needs_json_escaping(text),
            Self::JsonUnescape => is_likely_json_escaped_string(text),
            Self::HtmlEncode => needs_html_encoding(text),
            Self::HtmlDecode => has_html_entities(text),
            Self::Base64Decode => is_likely_base64_text(text),
            Self::UnixTimestampToIso => is_unix_timestamp(text),
            Self::IsoToUnixTimestamp => is_iso_timestamp_or_date(text),
            Self::QuotePathForShell => is_likely_file_path_list(text),
            Self::StripTrackingParams => has_tracking_params(text),
            Self::UrlDecode => is_likely_url_encoded(text),
        }
    }

    /// Confirmation toast message tailored to an optional transformation summary.
    #[must_use]
    pub(crate) fn toast_for_output(self, summary: Option<&str>) -> String {
        let Some(summary) = summary.filter(|s| !s.is_empty()) else {
            return self.toast_success();
        };
        let Some(subject) = self.toast_subject() else {
            return self.toast_success();
        };
        let toasts = &crate::i18n::current().transform_toasts;
        format!(
            "{} {}",
            icons::CHECK,
            crate::i18n::fmt2(&toasts.copied_summary_template, subject, summary)
        )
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
            Self::StripFormatting => Ok(TransformOutput::text(strip_source_formatting(input))),
            Self::UnwrapLines => Ok(TransformOutput::text(unwrap_lines(input))),
            Self::CollapseWhitespace => Ok(TransformOutput::text(collapse_whitespace(input))),
            Self::TrimEachLine => Ok(TransformOutput::text(trim_each_line(input))),
            Self::StraightenQuotes => Ok(TransformOutput::text(straighten_quotes(input))),
            Self::Uppercase => Ok(TransformOutput::text(input.to_uppercase())),
            Self::Lowercase => Ok(TransformOutput::text(input.to_lowercase())),
            Self::TitleCase => Ok(TransformOutput::text(to_title_case(input))),
            Self::SentenceCase => Ok(TransformOutput::text(to_sentence_case(input))),
            Self::CamelCase => Ok(TransformOutput::text(to_camel_case(input))),
            Self::PascalCase => Ok(TransformOutput::text(to_pascal_case(input))),
            Self::SnakeCase => Ok(TransformOutput::text(to_snake_case(input))),
            Self::ScreamingSnakeCase => Ok(TransformOutput::text(to_screaming_snake_case(input))),
            Self::KebabCase => Ok(TransformOutput::text(to_kebab_case(input))),
            Self::SortLinesAsc => Ok(TransformOutput::text(sort_lines_asc(input))),
            Self::SortLinesDesc => Ok(TransformOutput::text(sort_lines_desc(input))),
            Self::ReverseLines => Ok(TransformOutput::text(reverse_lines(input))),
            Self::DeduplicateLines => Ok(TransformOutput::text(deduplicate_lines(input))),
            Self::RemoveEmptyLines => Ok(TransformOutput::text(remove_empty_lines(input))),
            Self::JoinWithComma => Ok(TransformOutput::text(join_with_comma(input))),
            Self::JoinWithSemicolon => Ok(TransformOutput::text(join_with_semicolon(input))),
            Self::SplitToLines => Ok(split_to_lines_detailed(input)),
            Self::ListToSqlIn => list_to_sql_in_detailed(input),
            Self::ExtractEmails => Ok(extract_emails_detailed(input)),
            Self::JsonPrettify => crate::code::format_json(input)
                .ok_or(TransformError::InvalidJson)
                .map(TransformOutput::text),
            Self::JsonMinify => json_minify(input).map(TransformOutput::text),
            Self::JsonSortKeys => json_sort_keys(input).map(TransformOutput::text),
            Self::JsonEscape => json_escape_string(input).map(TransformOutput::text),
            Self::JsonUnescape => json_unescape_string(input).map(TransformOutput::text),
            Self::HtmlEncode => Ok(TransformOutput::text(html_encode(input))),
            Self::HtmlDecode => Ok(TransformOutput::text(decode_html_entities(input))),
            Self::Base64Encode => Ok(TransformOutput::text(base64_encode(input.as_bytes()))),
            Self::Base64Decode => {
                let bytes = base64_decode(input.trim())?;
                String::from_utf8(bytes)
                    .map(TransformOutput::text)
                    .map_err(|_| TransformError::InvalidUtf8)
            }
            Self::Sha256Hash => Ok(TransformOutput::text(sha256_hex(input))),
            Self::UnixTimestampToIso => unix_timestamp_to_iso_detailed(input),
            Self::IsoToUnixTimestamp => iso_to_unix_timestamp_detailed(input),
            Self::StripTrackingParams => {
                strip_url_tracking_params(input).map(TransformOutput::text)
            }
            Self::UrlEncode => Ok(TransformOutput::text(url_encode(input))),
            Self::UrlDecode => url_decode(input).map(TransformOutput::text),
            Self::ExtractUrls => Ok(extract_urls_detailed(input)),
        }
    }

    /// Executes the transformation on the provided input text.
    pub(crate) fn apply(self, input: &str) -> Result<String, TransformError> {
        self.apply_with_summary(input).map(|output| output.text)
    }
}
