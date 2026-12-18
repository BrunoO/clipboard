use super::ai::*;
use super::cleanup::*;
use super::excel::*;
use super::text::*;
use super::*;

#[test]
fn test_strip_ansi_csi_and_osc() {
    let input = "\x1b[31;1mError:\x1b[0m Failed at step 1\r\n";
    assert_eq!(strip_source_formatting(input), "Error: Failed at step 1");

    let osc_input = "\x1b]0;Terminal Title\x07Hello from terminal";
    assert_eq!(strip_source_formatting(osc_input), "Hello from terminal");

    let osc_st_input = "\x1b]0;Title\x1b\\Command output";
    assert_eq!(strip_source_formatting(osc_st_input), "Command output");
}

#[test]
fn test_strip_invisible_and_zero_width_chars() {
    let input = "Secret\u{200B}Key\u{200C}With\u{200D}BOM\u{FEFF}And\u{FE0E}VS\u{FE0F}";
    assert_eq!(strip_source_formatting(input), "SecretKeyWithBOMAndVS");
}

#[test]
fn test_normalize_nbsp_and_newlines() {
    let input = "Hello\u{00A0}world!\r\nLine\rTwo\r\n\r\n\r\n\r\nLine Three  ";
    assert_eq!(
        strip_source_formatting(input),
        "Hello world!\nLine\nTwo\n\nLine Three"
    );
}

#[test]
fn test_strip_html_tags_and_preserve_blocks() {
    let input = "<h1>Title</h1>\n<p>First paragraph with <a href=\"https://example.com\">link</a> &amp; <b>bold</b>.</p><br/><div>Second line.</div>";
    let expected = "Title\n\nFirst paragraph with link & bold.\n\nSecond line.";
    assert_eq!(strip_source_formatting(input), expected);
}

#[test]
fn test_strip_html_script_and_style_blocks() {
    let input = "<script type=\"text/javascript\">alert('ignore');</script>\n<style>body { color: red; }</style>\n<p>Visible content</p>";
    assert_eq!(strip_source_formatting(input), "Visible content");
}

#[test]
fn test_decode_html_entities() {
    let input = "&quot;Hello &amp; welcome!&quot; &lt;tag&gt; &#39;test&#39; &#x2014;";
    assert_eq!(
        strip_source_formatting(input),
        "\"Hello & welcome!\" <tag> 'test' —"
    );
}

#[test]
fn test_strip_markdown_headings_quotes_lists() {
    let input = "# Heading 1\n## Heading 2 ###\n\n> Quoted block\n\n- Bullet 1\n* Bullet 2\n+ Bullet 3\n1. Numbered 1\n2. Numbered 2";
    let expected = "Heading 1\nHeading 2\n\nQuoted block\n\nBullet 1\nBullet 2\nBullet 3\nNumbered 1\nNumbered 2";
    assert_eq!(strip_source_formatting(input), expected);
}

#[test]
fn test_strip_markdown_inline_elements() {
    let input = "Check out [Google](https://google.com) and ![Logo](https://img.png) with **bold**, *italic*, ~~strike~~, and `code`.";
    let expected = "Check out Google and Logo with bold, italic, strike, and code.";
    assert_eq!(strip_source_formatting(input), expected);
}

#[test]
fn test_strip_markdown_fenced_code_blocks() {
    let input = "```rust\nfn main() {\n    println!(\"Hello\");\n}\n```";
    let expected = "fn main() {\n    println!(\"Hello\");\n}";
    assert_eq!(strip_source_formatting(input), expected);
}

#[test]
fn test_unwrap_lines() {
    let input = "This is a sentence\nthat was broken by PDF.\n\nSecond paragraph here\nwith hyphen-\nated word.";
    let unwrapped = unwrap_lines(input);
    assert_eq!(
        unwrapped,
        "This is a sentence that was broken by PDF.\n\nSecond paragraph here with hyphenated word."
    );
}

#[test]
fn test_collapse_whitespace() {
    let input = "  Hello   world \n\t from \n\n clipboard  ";
    assert_eq!(collapse_whitespace(input), "Hello world from clipboard");
}

#[test]
fn test_case_conversions() {
    let input = "helloWorld_test-case XMLParser";
    assert_eq!(to_snake_case(input), "hello_world_test_case_xml_parser");
    assert_eq!(to_kebab_case(input), "hello-world-test-case-xml-parser");
    assert_eq!(to_camel_case(input), "helloWorldTestCaseXmlParser");
    assert_eq!(to_title_case(input), "Hello World Test Case Xml Parser");
}

#[test]
fn test_line_operations() {
    let input = "banana\nApple\nbanana\n\norange\n";
    assert_eq!(sort_lines_asc(input), "\nApple\nbanana\nbanana\norange");
    assert_eq!(deduplicate_lines(input), "banana\nApple\n\norange");
    assert_eq!(remove_empty_lines(input), "banana\nApple\nbanana\norange");
    assert_eq!(join_with_comma(input), "banana, Apple, banana, orange");
    assert_eq!(join_with_semicolon(input), "banana; Apple; banana; orange");
    assert_eq!(
        TextTransform::JoinWithSemicolon
            .apply("alice@acme.com\r\n bob@acme.com \r\n\r\ncarol@acme.com\r\n")
            .unwrap(),
        "alice@acme.com; bob@acme.com; carol@acme.com"
    );
}

#[test]
fn test_json_minify() {
    let pretty = "{\n  \"key\": \"value\",\n  \"num\": 42\n}";
    let minified = json_minify(pretty).unwrap();
    assert_eq!(minified, "{\"key\":\"value\",\"num\":42}");
    assert!(json_minify("not json").is_err());
}

#[test]
fn test_base64_roundtrip() {
    let original = "CipherClipboard encrypted management!";
    let encoded = base64_encode(original.as_bytes());
    assert_eq!(
        encoded,
        "Q2lwaGVyQ2xpcGJvYXJkIGVuY3J5cHRlZCBtYW5hZ2VtZW50IQ=="
    );
    let decoded = base64_decode(&encoded).unwrap();
    assert_eq!(String::from_utf8(decoded).unwrap(), original);

    assert!(base64_decode("invalid===base64").is_err());
}

#[test]
fn test_strip_url_tracking_params() {
    let url = "https://example.com/item?id=99&utm_source=news&fbclid=12345&keep=true";
    let cleaned = strip_url_tracking_params(url).unwrap();
    assert_eq!(cleaned, "https://example.com/item?id=99&keep=true");

    let url_only_tracking = "https://example.com/item?utm_source=twitter&gclid=abcd";
    let cleaned_no_query = strip_url_tracking_params(url_only_tracking).unwrap();
    assert_eq!(cleaned_no_query, "https://example.com/item");
}

#[test]
fn test_text_transform_execution() {
    let json_item = crate::test_support::item(ItemKind::Code, "{\"name\":\"alice\",\"age\":30}");

    assert!(TextTransform::JsonPrettify.applies_to(&json_item));
    let pretty = TextTransform::JsonPrettify
        .apply(&json_item.content)
        .unwrap();
    assert!(pretty.contains('\n'));

    let minified = TextTransform::JsonMinify.apply(&pretty).unwrap();
    assert_eq!(minified, "{\"age\":30,\"name\":\"alice\"}");
}

#[test]
fn test_has_strippable_formatting_detection() {
    let clean_item = crate::test_support::text_item("Plain unformatted text");
    assert!(!has_strippable_formatting(&clean_item));

    let ansi_item = crate::test_support::text_item("\x1b[32mOK\x1b[0m");
    assert!(has_strippable_formatting(&ansi_item));

    let html_item = crate::test_support::text_item("<p>Hello</p>");
    assert!(has_strippable_formatting(&html_item));

    let image_item = crate::test_support::image_item(100, 100);
    assert!(!has_strippable_formatting(&image_item));
}

#[test]
fn test_prepare_code_for_ai_dedent_paths_secrets_and_fence() {
    let fake_pw = ["s3cr3t", "Pass!"].concat();
    let fake_key = ["sk-proj-", "abcdefghijklmnopqrstuvwxyz123456"].concat();
    let input = format!(
        "\n        fn connect() {{\n            let cfg = \"/Users/alice/dev/app/.env\";\n            let db = \"postgres://admin:{fake_pw}@db.internal:5432/prod\";\n            let key = \"{fake_key}\";\n        }}\n    "
    );
    let result = TextTransform::PrepareCodeForAi.apply(&input).unwrap();
    assert!(result.starts_with("```rust\n"));
    assert!(result.ends_with("\n```"));
    assert!(result.contains("fn connect() {\n    let cfg = \"<HOME>/dev/app/.env\";"));
    assert!(result.contains("postgres://admin:[REDACTED]@db.internal:5432/prod"));
    assert!(result.contains("let key = \"[REDACTED_SECRET]\";"));
    assert!(!result.contains("alice"));
    assert!(!result.contains(&fake_pw));
    assert!(!result.contains("sk-proj-"));
}

#[test]
fn test_prepare_code_for_ai_expands_fence_for_inner_backticks() {
    let input = "    let doc = \"```json\\n{}\\n```\";";
    let result = TextTransform::PrepareCodeForAi.apply(input).unwrap();
    assert!(result.starts_with("````"));
    assert!(result.ends_with("\n````"));
}

#[test]
fn test_strip_local_paths_cross_platform() {
    assert_eq!(
        strip_local_paths("at /Users/alice/src/main.rs:42"),
        "at <HOME>/src/main.rs:42"
    );
    assert_eq!(
        strip_local_paths("file:///home/bob.smith/project/Cargo.toml"),
        "file://<HOME>/project/Cargo.toml"
    );
    assert_eq!(
        strip_local_paths(r"C:\Users\carol\Documents\app.rs"),
        r"<HOME>\Documents\app.rs"
    );
    assert_eq!(
        strip_local_paths(r#"{"path": "C:\\Users\\carol\\app"}"#),
        r#"{"path": "<HOME>\\app"}"#
    );
}

#[test]
fn test_redact_secrets_pem_env_and_bearer() {
    let input = "\
-----BEGIN RSA PRIVATE KEY-----
MIIEowIBAAKCAQEAtestkeydata
-----END RSA PRIVATE KEY-----
export API_KEY=\"super_secret_api_value_123\"
\"client_secret\": \"my_client_secret_value\",
Authorization: Bearer abcdef1234567890abcdef
API_KEY=<YOUR_KEY_HERE>";

    let redacted = redact_secrets(input, false);
    assert!(redacted.contains("[REDACTED_PRIVATE_KEY]"));
    assert!(!redacted.contains("MIIEowIBAAKCAQEA"));
    assert!(redacted.contains("export API_KEY=\"[REDACTED]\""));
    assert!(redacted.contains("\"client_secret\": \"[REDACTED]\","));
    assert!(redacted.contains("Authorization: Bearer [REDACTED_TOKEN]"));
    assert!(redacted.contains("API_KEY=<YOUR_KEY_HERE>"));
}

#[test]
fn test_prepare_log_for_ai_ansi_collapse_ips_and_wrap() {
    let input = "\x1b[31mERROR\x1b[0m failed connecting to 10.24.8.15:5432 from /home/ubuntu/svc\n\
                 \x1b[31mERROR\x1b[0m failed connecting to 10.24.8.15:5432 from /home/ubuntu/svc\n\
                 \x1b[31mERROR\x1b[0m failed connecting to 10.24.8.15:5432 from /home/ubuntu/svc\n\
                 \x1b[31mERROR\x1b[0m failed connecting to 10.24.8.15:5432 from /home/ubuntu/svc\n\
                 INFO fallback listening on 127.0.0.1:8080\n\
                 INFO fallback listening on 127.0.0.1:8080";

    let result = TextTransform::PrepareLogForAi.apply(input).unwrap();
    let expected = "<log>\n\
                    ERROR failed connecting to [REDACTED_IP]:5432 from <HOME>/svc\n\
                    ... (repeated 4x)\n\
                    INFO fallback listening on 127.0.0.1:8080\n\
                    INFO fallback listening on 127.0.0.1:8080\n\
                    </log>";
    assert_eq!(result, expected);
}

#[test]
fn test_prepare_table_for_ai_tsv_csv_semicolon_and_invalid() {
    let tsv = "Name\tRole\tNote\nAlice\tAdmin\ta | b\nBob\tUser\tok";
    let tab_table = TextTransform::PrepareTableForAi.apply(tsv).unwrap();
    assert_eq!(
        tab_table,
        "| Name | Role | Note |\n| --- | --- | --- |\n| Alice | Admin | a \\| b |\n| Bob | User | ok |"
    );

    let csv = "Name,City,Quote\n\"Smith, Alice\",Paris,\"He said \"\"hi\"\"\"\nBob,Lyon,Hello";
    let comma_table = TextTransform::PrepareTableForAi.apply(csv).unwrap();
    assert_eq!(
        comma_table,
        "| Name | City | Quote |\n| --- | --- | --- |\n| Smith, Alice | Paris | He said \"hi\" |\n| Bob | Lyon | Hello |"
    );

    let semi = "Item;Price\nCoffee;3.50\nTea;2.80";
    let semi_table = TextTransform::PrepareTableForAi.apply(semi).unwrap();
    assert_eq!(
        semi_table,
        "| Item | Price |\n| --- | --- |\n| Coffee | 3.50 |\n| Tea | 2.80 |"
    );

    let prose = "First line, with a comma.\nSecond line without any delimiter.";
    assert_eq!(
        TextTransform::PrepareTableForAi.apply(prose),
        Err(TransformError::InvalidTable)
    );
}

#[test]
fn test_ai_presets_applicability() {
    let make_item = crate::test_support::item;

    let single_line = make_item(ItemKind::Text, "hello world");
    assert!(TextTransform::PrepareCodeForAi.applies_to(&single_line));
    assert!(!TextTransform::PrepareLogForAi.applies_to(&single_line));
    assert!(!TextTransform::PrepareTableForAi.applies_to(&single_line));

    let ansi_line = make_item(ItemKind::Text, "\x1b[32mOK\x1b[0m");
    assert!(TextTransform::PrepareLogForAi.applies_to(&ansi_line));

    let tsv_item = make_item(ItemKind::Text, "A\tB\n1\t2");
    assert!(TextTransform::PrepareTableForAi.applies_to(&tsv_item));

    let image_item = make_item(ItemKind::Image, "");
    assert!(!TextTransform::PrepareCodeForAi.applies_to(&image_item));
    assert!(!TextTransform::PrepareLogForAi.applies_to(&image_item));
    assert!(!TextTransform::PrepareTableForAi.applies_to(&image_item));
}

#[test]
fn test_ai_presets_summaries_and_toasts() {
    let code = "    fn demo() {\n        let p = \"/Users/alice/app\";\n        let k = \"sk-proj-abcdefghijklmnopqrstuvwxyz123456\";\n    }";
    let code_out = TextTransform::PrepareCodeForAi
        .apply_with_summary(code)
        .unwrap();
    assert_eq!(
        code_out.summary.as_deref(),
        Some("rust fence · dedented · 1 path stripped · 1 secret redacted")
    );
    let code_toast = TextTransform::PrepareCodeForAi.toast_for_output(code_out.summary.as_deref());
    assert!(code_toast.contains("rust fence · dedented · 1 path stripped · 1 secret redacted"));

    let log =
        "\x1b[31mERR\x1b[0m 10.0.0.5\n\x1b[31mERR\x1b[0m 10.0.0.5\n\x1b[31mERR\x1b[0m 10.0.0.5";
    let log_out = TextTransform::PrepareLogForAi
        .apply_with_summary(log)
        .unwrap();
    assert_eq!(
        log_out.summary.as_deref(),
        Some("ANSI stripped · 2 lines collapsed · 3 IPs redacted")
    );

    let tbl_out = TextTransform::PrepareTableForAi
        .apply_with_summary("A\tB\n1\t2\n3\t4")
        .unwrap();
    assert_eq!(tbl_out.summary.as_deref(), Some("3 rows × 2 cols"));
    assert!(TextTransform::PrepareTableForAi
        .toast_for_output(tbl_out.summary.as_deref())
        .contains("3 rows × 2 cols"));
}

#[test]
fn test_format_preview_snippet_bounds_lines_and_width() {
    let text = "short\n123456789012345\nline3\nline4";
    let preview = format_preview_snippet(text, 2, 10);
    assert_eq!(preview, "short\n123456789…\n… (+2 more lines)");
}

#[test]
fn test_quote_path_for_shell_posix_and_windows() {
    use crate::platform::ShellPathStyle;

    let posix_path = "/Users/alice/My Docs/Q4 (Final) O'Reilly.pdf";
    let posix_out = quote_paths_for_shell_detailed(posix_path, ShellPathStyle::Posix);
    assert_eq!(
        posix_out.text,
        "'/Users/alice/My Docs/Q4 (Final) O'\\''Reilly.pdf'"
    );
    // Idempotent when applied to an already-quoted POSIX path
    assert_eq!(
        quote_paths_for_shell_detailed(&posix_out.text, ShellPathStyle::Posix).text,
        posix_out.text
    );

    // Preserves tilde expansion on POSIX ~/ paths
    let tilde_out = quote_paths_for_shell_detailed("~/My Projects/app.rs", ShellPathStyle::Posix);
    assert_eq!(tilde_out.text, "~/'My Projects/app.rs'");
    assert_eq!(
        quote_paths_for_shell_detailed(&tilde_out.text, ShellPathStyle::Posix).text,
        "~/'My Projects/app.rs'"
    );

    // Windows double-quoting and Explorer already-quoted idempotency
    let win_path = r"C:\Program Files (x86)\My App\config.toml";
    let win_out = quote_paths_for_shell_detailed(win_path, ShellPathStyle::Windows);
    assert_eq!(
        win_out.text,
        r#""C:\Program Files (x86)\My App\config.toml""#
    );
    assert_eq!(
        quote_paths_for_shell_detailed(&win_out.text, ShellPathStyle::Windows).text,
        win_out.text
    );

    // Multi-line paths joined safely with spaces
    let multi = "/tmp/first file.txt\n/tmp/second file.txt";
    let multi_out = quote_paths_for_shell_detailed(multi, ShellPathStyle::Posix);
    assert_eq!(
        multi_out.text,
        "'/tmp/first file.txt' '/tmp/second file.txt'"
    );
    assert_eq!(multi_out.summary.as_deref(), Some("POSIX · 2 paths"));
}

#[test]
fn test_quote_path_for_shell_applicability() {
    let make_item = crate::test_support::text_item;

    assert!(TextTransform::QuotePathForShell.applies_to(&make_item("/Users/alice/my file.txt")));
    assert!(TextTransform::QuotePathForShell.applies_to(&make_item("~/Documents/notes.md")));
    assert!(TextTransform::QuotePathForShell.applies_to(&make_item(r"C:\Program Files\App")));
    assert!(TextTransform::QuotePathForShell.applies_to(&make_item(r#""C:\Program Files\App""#)));
    assert!(TextTransform::QuotePathForShell.applies_to(&make_item(r"\\fileserver\shared\doc.pdf")));

    assert!(!TextTransform::QuotePathForShell.applies_to(&make_item("https://example.com/a/b")));
    assert!(!TextTransform::QuotePathForShell.applies_to(&make_item("plain sentence with spaces")));
    assert!(!TextTransform::QuotePathForShell.applies_to(&make_item("// a C++ comment")));
}

#[test]
fn test_add_line_numbers_alignment_empty_lines_and_applicability() {
    let short = "fn main() {\r\n\r\n    println!(\"hi\");\r\n}";
    let short_out = TextTransform::AddLineNumbers
        .apply_with_summary(short)
        .unwrap();
    assert_eq!(
        short_out.text,
        "1: fn main() {\n2:\n3:     println!(\"hi\");\n4: }"
    );
    assert_eq!(short_out.summary.as_deref(), Some("4 lines"));
    assert!(TextTransform::AddLineNumbers
        .toast_for_output(short_out.summary.as_deref())
        .contains("4 lines"));

    let ten_lines = (1..=10)
        .map(|n| format!("line {n}"))
        .collect::<Vec<_>>()
        .join("\n");
    let ten_out = TextTransform::AddLineNumbers.apply(&ten_lines).unwrap();
    assert!(ten_out.starts_with(" 1: line 1\n 2: line 2\n"));
    assert!(ten_out.ends_with("\n10: line 10"));

    let single_item = crate::test_support::text_item("single line");
    assert!(!TextTransform::AddLineNumbers.applies_to(&single_item));

    let multi_item = ClipboardItem {
        content: "line 1\nline 2".to_string(),
        ..single_item
    };
    assert!(TextTransform::AddLineNumbers.applies_to(&multi_item));
}

#[test]
fn test_excel_transpose_trim_and_deduplicate_with_quoted_multiline_cells() {
    let tsv = "Name\tNote\nAlice\t\"Line 1\nLine 2\"\nBob\t\"He said \"\"hi\"\"\"\n";
    let transposed = TextTransform::ExcelTranspose
        .apply_with_summary(tsv)
        .unwrap();
    assert_eq!(transposed.summary.as_deref(), Some("3×2 → 2×3"));
    assert_eq!(
        transposed.text,
        "Name\tAlice\tBob\nNote\t\"Line 1\nLine 2\"\t\"He said \"\"hi\"\"\""
    );

    // Single-row TSV transposes to a column
    let row_out = TextTransform::ExcelTranspose.apply("Q1\tQ2\tQ3").unwrap();
    assert_eq!(row_out, "Q1\nQ2\nQ3");

    // Trim & Clean Cells strips NBSP, zero-width chars, and collapses extra spaces per cell
    let messy = "  Name\u{00A0} \t  Role  \n  Alice   Smith \t  Admin\u{200B}  ";
    let cleaned = TextTransform::ExcelTrimCleanCells
        .apply_with_summary(messy)
        .unwrap();
    assert_eq!(cleaned.text, "Name\tRole\nAlice Smith\tAdmin");
    assert_eq!(cleaned.summary.as_deref(), Some("cleaned 4 cells"));

    // Deduplicate Rows preserves first occurrence and order
    let dupes = "A\t1\nB\t2\nA\t1\nC\t3\nB\t2\n";
    let deduped = TextTransform::ExcelDeduplicateRows
        .apply_with_summary(dupes)
        .unwrap();
    assert_eq!(deduped.text, "A\t1\nB\t2\nC\t3");
    assert_eq!(
        deduped.summary.as_deref(),
        Some("removed 2 duplicate rows, 3 kept")
    );
}

#[test]
fn test_list_and_markdown_table_to_excel() {
    let comma = " apple,  banana , cherry ";
    assert_eq!(
        TextTransform::ListToExcelColumn.apply(comma).unwrap(),
        "apple\nbanana\ncherry"
    );
    assert_eq!(
        TextTransform::ListToExcelRow.apply(comma).unwrap(),
        "apple\tbanana\tcherry"
    );

    let newline_list = "  first \n\n second \n third ";
    assert_eq!(
        TextTransform::ListToExcelRow.apply(newline_list).unwrap(),
        "first\tsecond\tthird"
    );

    let md =
        "| Name | Formula | Value |\n| :--- | :---: | ---: |\n| A | a \\| b | 10 |\n| B | c | 20 |";
    let out = TextTransform::MarkdownTableToExcel
        .apply_with_summary(md)
        .unwrap();
    assert_eq!(out.text, "Name\tFormula\tValue\nA\ta | b\t10\nB\tc\t20");
    assert_eq!(out.summary.as_deref(), Some("3×3 table → Excel"));
}

#[test]
fn test_excel_single_column_applicability_uses_is_excel_flag() {
    let make_item = crate::test_support::excel_item;

    let plain_col = make_item("100\n200\n300", false);
    assert!(!TextTransform::ExcelTranspose.applies_to(&plain_col));
    assert!(!TextTransform::ExcelTrimCleanCells.applies_to(&plain_col));
    assert!(!TextTransform::ExcelDeduplicateRows.applies_to(&plain_col));
    // Ordinary newline lists still offer List -> Excel Row/Column
    assert!(TextTransform::ListToExcelRow.applies_to(&plain_col));

    let excel_col = make_item("100\n200\n100", true);
    assert!(TextTransform::ExcelTranspose.applies_to(&excel_col));
    assert!(TextTransform::ExcelTrimCleanCells.applies_to(&excel_col));
    assert!(TextTransform::ExcelDeduplicateRows.applies_to(&excel_col));
    assert_eq!(
        TextTransform::ExcelTranspose
            .apply(&excel_col.content)
            .unwrap(),
        "100\t200\t100"
    );
}

#[test]
fn test_extract_form_mode_preserves_empty_values_across_sources() {
    let make_item = |kind: ItemKind, content: &str, is_excel: bool| ClipboardItem {
        is_excel,
        ..crate::test_support::item(kind, content)
    };

    // 6-column Excel row with an empty cell in column 4
    let row = make_item(
        ItemKind::Text,
        "Dupont\tJean\tj.dupont@acme.com\t\tCTO\t+33 6 00\r\n",
        true,
    );
    assert_eq!(
        extract_form_mode_cells(&row),
        Some(vec![
            "Dupont".to_string(),
            "Jean".to_string(),
            "j.dupont@acme.com".to_string(),
            String::new(),
            "CTO".to_string(),
            "+33 6 00".to_string(),
        ])
    );

    // Single-column native Excel copy preserves internal empty cells
    let col = make_item(ItemKind::Text, "A\n\nC\n", true);
    assert_eq!(
        extract_form_mode_cells(&col),
        Some(vec!["A".to_string(), String::new(), "C".to_string()])
    );

    // Ordinary multiline text becomes one queued value per line, preserving blank lines.
    assert_eq!(
        extract_form_mode_cells(&make_item(ItemKind::Text, "hello\nworld", false)),
        Some(vec!["hello".to_string(), "world".to_string()])
    );
    assert_eq!(
        extract_form_mode_cells(&make_item(ItemKind::Text, "first\n\nthird\n", false)),
        Some(vec![
            "first".to_string(),
            String::new(),
            "third".to_string()
        ])
    );
    assert_eq!(
        extract_form_mode_cells(&make_item(ItemKind::Text, "single line", false)),
        None
    );
    assert_eq!(
        extract_form_mode_cells(&make_item(ItemKind::Code, "let x = 1\nprintln!(x)", false)),
        None
    );
    let oversized_list = (0..=MAX_FORM_MODE_VALUES)
        .map(|index| format!("value-{index}"))
        .collect::<Vec<_>>()
        .join("\n");
    assert_eq!(
        extract_form_mode_cells(&make_item(ItemKind::Text, &oversized_list, false)),
        None
    );

    // Secrets remain excluded from Form Mode.
    assert_eq!(
        extract_form_mode_cells(&make_item(ItemKind::Secret, "a\tb\tc", false)),
        None
    );
}

#[test]
fn test_list_to_excel_rejects_prose_code_and_urls() {
    let make_item = crate::test_support::item;

    // Ordinary prose with a comma should not trigger List -> Excel
    let prose_comma = make_item(ItemKind::Text, "Hello, how are you doing today?");
    assert!(!TextTransform::ListToExcelColumn.applies_to(&prose_comma));
    assert!(!TextTransform::ListToExcelRow.applies_to(&prose_comma));

    // Multiline prose paragraphs should not trigger List -> Excel
    let prose_multiline = make_item(
        ItemKind::Text,
        "This is the first complete sentence in a paragraph that definitely has more than twelve words.\nThis is the second complete sentence in a paragraph that also has more than twelve words.",
    );
    assert!(!TextTransform::ListToExcelColumn.applies_to(&prose_multiline));

    // Code and URL items should not trigger List -> Excel
    let code_item = make_item(ItemKind::Code, "let a = 1;\nlet b = 2;");
    assert!(!TextTransform::ListToExcelColumn.applies_to(&code_item));
    let url_item = make_item(ItemKind::Url, "https://example.com/?a=1,2");
    assert!(!TextTransform::ListToExcelRow.applies_to(&url_item));

    // Genuine short comma/semicolon/newline lists still apply
    let short_list = make_item(ItemKind::Text, "Alice, Bob");
    assert!(TextTransform::ListToExcelColumn.applies_to(&short_list));
    let semi_list = make_item(ItemKind::Text, "Paris; Lyon; Marseille");
    assert!(TextTransform::ListToExcelRow.applies_to(&semi_list));
}

#[test]
fn test_tsv_unclosed_quote_falls_back_safely() {
    let raw = "\"24in monitor\t199\nMouse\t49";
    let transposed = TextTransform::ExcelTranspose.apply(raw).unwrap();
    assert_eq!(transposed, "\"\"\"24in monitor\"\tMouse\n199\t49");
}

#[test]
fn test_excel_trim_clean_counts_nbsp_and_zero_width_chars() {
    let nbsp_row = "Alice\u{00A0}Smith\tBob";
    let out = TextTransform::ExcelTrimCleanCells
        .apply_with_summary(nbsp_row)
        .unwrap();
    assert_eq!(out.text, "Alice Smith\tBob");
    assert_eq!(out.summary.as_deref(), Some("cleaned 1 cell"));

    let zwsp_row = "Admin\u{200B}\tUser";
    let out_zwsp = TextTransform::ExcelTrimCleanCells
        .apply_with_summary(zwsp_row)
        .unwrap();
    assert_eq!(out_zwsp.text, "Admin\tUser");
    assert_eq!(out_zwsp.summary.as_deref(), Some("cleaned 1 cell"));
}

#[test]
fn test_excel_single_column_preserves_internal_empty_cells() {
    let col = "A\r\nB\r\n\r\nD\r\nE\r\n";
    assert_eq!(
        TextTransform::ExcelTranspose.apply(col).unwrap(),
        "A\tB\t\tD\tE"
    );

    let dirty_col = "  A  \r\n\r\n  C  \r\n";
    let cleaned = TextTransform::ExcelTrimCleanCells
        .apply_with_summary(dirty_col)
        .unwrap();
    assert_eq!(cleaned.text, "A\n\nC");
    assert_eq!(cleaned.summary.as_deref(), Some("cleaned 2 cells"));
}

#[test]
fn test_dax_prettify_formats_measure_and_var_return() {
    let raw = "margin % = var rev = calculate(sum('Sales Fact'[Revenue]), 'Date'[Year] = 2026) return divide(rev, [Total Cost])";
    let out = TextTransform::DaxPrettify.apply_with_summary(raw).unwrap();
    assert!(out.text.contains("VAR rev = CALCULATE("));
    assert!(out.text.contains("SUM('Sales Fact'[Revenue])"));
    assert!(out.text.contains("'Date'[Year] = 2026"));
    assert!(out.text.contains("RETURN\n"));
    assert!(out.text.contains("DIVIDE(rev, [Total Cost])"));
    assert!(out.summary.is_some());
}

#[test]
fn test_dax_extract_refs_separates_columns_and_measures() {
    let dax = "-- ignore [CommentRef]\nMargin % =\nVAR Rev = CALCULATE(SUM('Sales Fact'[Revenue]), Sales[Status] = \"Closed [Ignored]\")\nRETURN DIVIDE(Rev - [Total Cost], [Total Revenue])";
    let out = TextTransform::DaxExtractRefs
        .apply_with_summary(dax)
        .unwrap();
    assert!(out.text.contains("-- Columns (2)"));
    assert!(out.text.contains("'Sales Fact'[Revenue]"));
    assert!(out.text.contains("Sales[Status]"));
    assert!(out.text.contains("-- Measures (2)"));
    assert!(out.text.contains("[Total Cost]"));
    assert!(out.text.contains("[Total Revenue]"));
    assert!(!out.text.contains("CommentRef"));
    assert!(!out.text.contains("Ignored"));
    assert_eq!(out.summary.as_deref(), Some("2 columns, 2 measures"));
}

fn make_powerbi_item(content: &str) -> ClipboardItem {
    crate::test_support::text_item(content)
}

#[test]
fn test_dax_wrap_define_evaluate_measure_and_bare_expr() {
    let named = "Total Sales = SUM(Sales[Amount])";
    let out = TextTransform::DaxWrapDefineEvaluate
        .apply_with_summary(named)
        .unwrap();
    assert!(out
        .text
        .starts_with("DEFINE\n    MEASURE 'Table'[Total Sales] =\n"));
    assert!(out.text.contains("        SUM(Sales[Amount])"));
    assert!(out.text.ends_with("EVALUATE\n    { [Total Sales] }"));
    assert_eq!(out.summary.as_deref(), Some("wrapped [Total Sales]"));

    let bare = "CALCULATE(SUM(Sales[Amount]), Sales[Year] = 2026)";
    let bare_out = TextTransform::DaxWrapDefineEvaluate
        .apply_with_summary(bare)
        .unwrap();
    assert!(bare_out.text.contains("MEASURE 'Table'[Measure] ="));
    assert!(bare_out.text.ends_with("EVALUATE\n    { [Measure] }"));

    // Existing EVALUATE query is rejected and not applicable
    let query = "EVALUATE SUMMARIZECOLUMNS('Date'[Year], \"Sales\", [Total Sales])";
    assert!(TextTransform::DaxWrapDefineEvaluate.apply(query).is_err());
    let query_item = make_powerbi_item(query);
    assert!(!TextTransform::DaxWrapDefineEvaluate.applies_to(&query_item));
    assert!(TextTransform::DaxPrettify.applies_to(&query_item));
}

#[test]
fn test_power_query_prettify_and_step_outline() {
    let raw = "let Source = Sql.Database(\"srv\", \"db\"), #\"Filtered Rows\" = Table.SelectRows(Source, each [Amount] > 100), #\"Changed Type\" = Table.TransformColumnTypes(#\"Filtered Rows\", {{\"Amount\", Currency.Type}}) in #\"Changed Type\"";
    let pretty = TextTransform::PowerQueryPrettify
        .apply_with_summary(raw)
        .unwrap();
    assert!(pretty.text.starts_with("let\n    Source = Sql.Database("));
    assert!(pretty
        .text
        .contains("\n    #\"Filtered Rows\" = Table.SelectRows("));
    assert!(pretty.text.ends_with("\nin\n    #\"Changed Type\""));

    let outline = TextTransform::PowerQueryStepOutline
        .apply_with_summary(raw)
        .unwrap();
    assert_eq!(
        outline.text,
        "1. Source (Sql.Database)\n2. #\"Filtered Rows\" (Table.SelectRows)\n3. #\"Changed Type\" (Table.TransformColumnTypes)\n→ Output: #\"Changed Type\""
    );
    assert_eq!(outline.summary.as_deref(), Some("3 steps"));

    // Single-step formula bar snippet has Prettify/Sanitize applicable, but not StepOutline
    let single_step = make_powerbi_item("= Table.SelectRows(Source, each [Amount] > 100)");
    assert!(TextTransform::PowerQueryPrettify.applies_to(&single_step));
    assert!(TextTransform::PowerQuerySanitizeSources.applies_to(&single_step));
    assert!(!TextTransform::PowerQueryStepOutline.applies_to(&single_step));
}

#[test]
fn test_power_query_sanitize_sources() {
    let pq = r#"let
    SqlSrc = Sql.Database("prod-sql-01.corp.local", "FinanceDW"),
    SpSrc = SharePoint.Files("https://contoso.sharepoint.com/sites/Finance"),
    Local = Excel.Workbook(File.Contents("C:\Users\bruno\Documents\budget.xlsx"))
in
    SqlSrc"#;

    let out = TextTransform::PowerQuerySanitizeSources
        .apply_with_summary(pq)
        .unwrap();
    assert!(out
        .text
        .contains(r#"Sql.Database("<SERVER>", "<DATABASE>")"#));
    assert!(out.text.contains(r#"SharePoint.Files("<SHAREPOINT_URL>")"#));
    assert!(out.text.contains(r#"File.Contents("<FILE_PATH>")"#));
    assert!(!out.text.contains("prod-sql-01"));
    assert!(!out.text.contains("FinanceDW"));
    assert!(!out.text.contains("contoso.sharepoint.com"));
    assert!(!out.text.contains("budget.xlsx"));
    assert_eq!(out.summary.as_deref(), Some("4 sources redacted"));
}

#[test]
fn test_excel_to_power_query_table() {
    let tsv =
        "Customer Name\tAmount\tActive\tZip\nAlice \"A\"\t120.5\tTRUE\t00123\nBob\t\tfalse\t04567";
    let item = make_powerbi_item(tsv);
    assert!(TextTransform::ExcelToPowerQueryTable.applies_to(&item));

    let out = TextTransform::ExcelToPowerQueryTable
        .apply_with_summary(tsv)
        .unwrap();
    assert_eq!(
        out.text,
        "#table(\n    type table [#\"Customer Name\" = text, Amount = number, Active = logical, Zip = text],\n    {\n        {\"Alice \"\"A\"\"\", 120.5, true, \"00123\"},\n        {\"Bob\", null, false, \"04567\"}\n    }\n)"
    );
    assert_eq!(out.summary.as_deref(), Some("2 rows × 4 cols"));
}

#[test]
fn test_tabular_dimensions_for_table_badge() {
    let gsheets = "07/09\tSaisissez\n08/09\tFormat > Mise en forme\n09/09\tPour trier";
    assert_eq!(tabular_dimensions(gsheets, false), Some((3, 2)));

    let transposed = "07/09\t08/09\t09/09\nSaisissez\tFormat > Mise en forme\tPour trier";
    assert_eq!(tabular_dimensions(transposed, false), Some((2, 3)));

    // Single-row / single-column require native Excel flag
    assert_eq!(tabular_dimensions("A\tB\tC", false), None);
    assert_eq!(tabular_dimensions("A\tB\tC", true), Some((1, 3)));
    assert_eq!(tabular_dimensions("A\nB\nC", false), None);
    assert_eq!(tabular_dimensions("A\nB\nC", true), Some((3, 1)));

    // Plain prose is not a table
    assert_eq!(
        tabular_dimensions("Hello world, this is plain text.", false),
        None
    );
}

#[test]
fn test_text_transform_metadata_ids_and_labels_are_consistent() {
    let mut seen = std::collections::HashSet::new();
    for &t in TextTransform::ALL {
        assert!(seen.insert(t.id()), "duplicate transform id: {}", t.id());
        assert_eq!(TextTransform::from_id(t.id()), Some(t));
        assert!(!t.label().is_empty(), "empty label for {}", t.id());
        assert!(!t.tooltip().is_empty(), "empty tooltip for {}", t.id());
        assert!(t.toast_success().contains(icons::CHECK));
    }
}

#[test]
fn test_split_to_lines_and_applicability() {
    let comma_item = crate::test_support::text_item("alpha, beta, gamma");
    assert!(TextTransform::SplitToLines.applies_to(&comma_item));
    let out = TextTransform::SplitToLines
        .apply_with_summary(&comma_item.content)
        .unwrap();
    assert_eq!(out.text, "alpha\nbeta\ngamma");
    assert_eq!(out.summary.as_deref(), Some("3 lines"));

    let semi_item = crate::test_support::text_item("a@x.com; b@x.com; c@x.com;");
    assert!(TextTransform::SplitToLines.applies_to(&semi_item));
    assert_eq!(
        TextTransform::SplitToLines
            .apply(&semi_item.content)
            .unwrap(),
        "a@x.com\nb@x.com\nc@x.com"
    );

    // Multiline, JSON arrays, URLs, and single values do not trigger SplitToLines
    assert!(!TextTransform::SplitToLines.applies_to(&crate::test_support::text_item("a\nb")));
    assert!(
        !TextTransform::SplitToLines.applies_to(&crate::test_support::text_item(r#"["a", "b"]"#))
    );
    assert!(
        !TextTransform::SplitToLines.applies_to(&crate::test_support::text_item(
            "https://example.com/?a=1,2"
        ))
    );
    assert!(!TextTransform::SplitToLines.applies_to(&crate::test_support::text_item("only_one")));
}

#[test]
fn test_list_to_sql_in_quoted_numeric_and_leading_zeros() {
    let names = crate::test_support::text_item("Alice\nBob\nO'Connor");
    assert!(TextTransform::ListToSqlIn.applies_to(&names));
    let out = TextTransform::ListToSqlIn
        .apply_with_summary(&names.content)
        .unwrap();
    assert_eq!(out.text, "('Alice', 'Bob', 'O''Connor')");
    assert_eq!(out.summary.as_deref(), Some("3 values (quoted)"));

    let nums = crate::test_support::text_item("101\n202\n-3.5\n0");
    assert!(TextTransform::ListToSqlIn.applies_to(&nums));
    let out = TextTransform::ListToSqlIn
        .apply_with_summary(&nums.content)
        .unwrap();
    assert_eq!(out.text, "(101, 202, -3.5, 0)");
    assert_eq!(out.summary.as_deref(), Some("4 values (numeric)"));

    // Leading-zero codes (ZIP/IDs) must remain quoted
    let zip_codes = crate::test_support::text_item("007, 042, 100");
    assert_eq!(
        TextTransform::ListToSqlIn
            .apply(&zip_codes.content)
            .unwrap(),
        "('007', '042', '100')"
    );
}

#[test]
fn test_json_escape_and_unescape_roundtrip_and_guards() {
    let raw = "line 1\n\t\"quoted\" \\ path";
    let raw_item = crate::test_support::text_item(raw);
    assert!(TextTransform::JsonEscape.applies_to(&raw_item));
    assert!(!TextTransform::JsonEscape.applies_to(&crate::test_support::text_item("plain text")));

    let escaped = TextTransform::JsonEscape.apply(raw).unwrap();
    assert_eq!(escaped, r#"line 1\n\t\"quoted\" \\ path"#);

    let escaped_item = crate::test_support::text_item(&escaped);
    assert!(TextTransform::JsonUnescape.applies_to(&escaped_item));
    assert_eq!(TextTransform::JsonUnescape.apply(&escaped).unwrap(), raw);

    // Also unescapes full quoted JSON string literals
    let quoted_literal = r#""hello\nworld""#;
    assert!(TextTransform::JsonUnescape.applies_to(&crate::test_support::text_item(quoted_literal)));
    assert_eq!(
        TextTransform::JsonUnescape.apply(quoted_literal).unwrap(),
        "hello\nworld"
    );

    // Rejects Windows paths and full JSON objects
    assert!(!TextTransform::JsonUnescape
        .applies_to(&crate::test_support::text_item(r"C:\Users\Alice\file.txt")));
    assert!(!TextTransform::JsonUnescape
        .applies_to(&crate::test_support::text_item(r#"{"msg":"a\nb"}"#)));
}

#[test]
fn test_url_encode_and_decode_roundtrip_and_guards() {
    let raw = "hello world & café=100%";
    let encoded = TextTransform::UrlEncode.apply(raw).unwrap();
    assert_eq!(encoded, "hello%20world%20%26%20caf%C3%A9%3D100%25");

    let encoded_item = crate::test_support::text_item(&encoded);
    assert!(TextTransform::UrlDecode.applies_to(&encoded_item));
    assert_eq!(TextTransform::UrlDecode.apply(&encoded).unwrap(), raw);

    // Plain percentage without hex digits must not trigger UrlDecode
    assert!(!TextTransform::UrlDecode.applies_to(&crate::test_support::text_item("100% complete")));
    assert!(TextTransform::UrlDecode.apply("bad%ZZescape").is_err());
    assert!(TextTransform::UrlDecode.apply("truncated%2").is_err());
}

#[test]
fn test_unix_timestamp_and_iso_conversions() {
    // 10-digit seconds
    let sec_item = crate::test_support::text_item("1700000000");
    assert!(TextTransform::UnixTimestampToIso.applies_to(&sec_item));
    assert!(!TextTransform::IsoToUnixTimestamp.applies_to(&sec_item));
    let out = TextTransform::UnixTimestampToIso
        .apply_with_summary("1700000000")
        .unwrap();
    assert_eq!(out.text, "2023-11-14T22:13:20Z");
    assert_eq!(out.summary.as_deref(), Some("UTC (from seconds)"));

    // 13-digit milliseconds
    let ms_out = TextTransform::UnixTimestampToIso
        .apply_with_summary("1700000000123")
        .unwrap();
    assert_eq!(ms_out.text, "2023-11-14T22:13:20.123Z");
    assert_eq!(ms_out.summary.as_deref(), Some("UTC (from milliseconds)"));

    // 16-digit microseconds
    assert!(TextTransform::UnixTimestampToIso
        .applies_to(&crate::test_support::text_item("1700000000123456")));

    // Reject short numbers and leading-zero phone numbers
    assert!(!TextTransform::UnixTimestampToIso.applies_to(&crate::test_support::text_item("2026")));
    assert!(!TextTransform::UnixTimestampToIso
        .applies_to(&crate::test_support::text_item("0612345678")));

    // ISO-8601 timestamp, naive datetime, and date -> Unix seconds
    let iso_item = crate::test_support::text_item("2023-11-14T22:13:20Z");
    assert!(TextTransform::IsoToUnixTimestamp.applies_to(&iso_item));
    assert_eq!(
        TextTransform::IsoToUnixTimestamp
            .apply("2023-11-14T22:13:20Z")
            .unwrap(),
        "1700000000"
    );
    assert_eq!(
        TextTransform::IsoToUnixTimestamp
            .apply("2023-11-14T23:13:20+01:00")
            .unwrap(),
        "1700000000"
    );
    assert_eq!(
        TextTransform::IsoToUnixTimestamp
            .apply("2023-11-14 22:13:20")
            .unwrap(),
        "1700000000"
    );
    assert_eq!(
        TextTransform::IsoToUnixTimestamp
            .apply("2023-11-14")
            .unwrap(),
        "1699920000"
    );
    assert!(!TextTransform::IsoToUnixTimestamp
        .applies_to(&crate::test_support::text_item("not-a-date-at-all")));
}

#[test]
fn test_tier3_case_conversions() {
    assert_eq!(
        TextTransform::PascalCase.apply("hello_world_api").unwrap(),
        "HelloWorldApi"
    );
    assert_eq!(
        TextTransform::PascalCase.apply("user-profile-id").unwrap(),
        "UserProfileId"
    );
    assert_eq!(
        TextTransform::ScreamingSnakeCase
            .apply("helloWorldApi")
            .unwrap(),
        "HELLO_WORLD_API"
    );
    assert_eq!(
        TextTransform::SentenceCase
            .apply("HELLO WORLD. THIS IS A TEST!\nNEW LINE? YES.")
            .unwrap(),
        "Hello world. This is a test!\nNew line? Yes."
    );
}

#[test]
fn test_html_encode_and_decode_roundtrip_and_guards() {
    let raw = r#"<div class="a">Tom & 'Jerry'</div>"#;
    let raw_item = crate::test_support::text_item(raw);
    assert!(TextTransform::HtmlEncode.applies_to(&raw_item));
    assert!(!TextTransform::HtmlEncode.applies_to(&crate::test_support::text_item("plain text")));

    let encoded = TextTransform::HtmlEncode.apply(raw).unwrap();
    assert_eq!(
        encoded,
        "&lt;div class=&quot;a&quot;&gt;Tom &amp; &#39;Jerry&#39;&lt;/div&gt;"
    );

    let encoded_item = crate::test_support::text_item(&encoded);
    assert!(TextTransform::HtmlDecode.applies_to(&encoded_item));
    assert_eq!(TextTransform::HtmlDecode.apply(&encoded).unwrap(), raw);

    // Plain ampersand without a recognized entity must not trigger HtmlDecode
    assert!(!TextTransform::HtmlDecode.applies_to(&crate::test_support::text_item("Tom & Jerry")));
}

#[test]
fn test_json_sort_keys_recursive() {
    let raw = r#"{"z":1,"a":{"d":4,"b":2},"m":[{"y":9,"x":8}]}"#;
    let item = crate::test_support::text_item(raw);
    assert!(TextTransform::JsonSortKeys.applies_to(&item));
    assert!(!TextTransform::JsonSortKeys.applies_to(&crate::test_support::text_item("not json")));

    let sorted = TextTransform::JsonSortKeys.apply(raw).unwrap();
    let expected = "{\n  \"a\": {\n    \"b\": 2,\n    \"d\": 4\n  },\n  \"m\": [\n    {\n      \"x\": 8,\n      \"y\": 9\n    }\n  ],\n  \"z\": 1\n}";
    assert_eq!(sorted, expected);
}

#[test]
fn test_sha256_hash_known_vectors() {
    // Known NIST SHA-256 test vector for "abc"
    assert_eq!(
        TextTransform::Sha256Hash.apply("abc").unwrap(),
        "ba7816bf8f01cfea414140de5dae2223b00361a396177a9cb410ff61f20015ad"
    );
    assert_eq!(
        TextTransform::Sha256Hash.apply("hello world").unwrap(),
        "b94d27b9934d3e08a52e52d7da7dabfac484efe37a5380ee9088f7ace2efcde9"
    );
    assert!(TextTransform::Sha256Hash.applies_to(&crate::test_support::text_item("abc")));
    assert!(!TextTransform::Sha256Hash.applies_to(&crate::test_support::text_item("   ")));
}

#[test]
fn test_tier2_line_and_quote_transforms() {
    let spaced = "  alpha   beta\t\r\n\tline two  \n  \nend\t";
    let spaced_item = crate::test_support::text_item(spaced);
    assert!(TextTransform::TrimEachLine.applies_to(&spaced_item));
    assert_eq!(
        TextTransform::TrimEachLine.apply(spaced).unwrap(),
        "alpha   beta\r\nline two\n\nend"
    );
    assert!(
        !TextTransform::TrimEachLine.applies_to(&crate::test_support::text_item("already\nclean"))
    );

    let quotes = "“Hello” «monde» „ok“ ‘a’ ‚b‚";
    assert!(TextTransform::StraightenQuotes.applies_to(&crate::test_support::text_item(quotes)));
    assert_eq!(
        TextTransform::StraightenQuotes.apply(quotes).unwrap(),
        "\"Hello\" \"monde\" \"ok\" 'a' 'b'"
    );
    assert!(!TextTransform::StraightenQuotes
        .applies_to(&crate::test_support::text_item("\"plain\" 'quotes'")));

    let sort_input = "Beta\nAlpha\nalpha\nGamma";
    assert!(TextTransform::SortLinesDesc.applies_to(&crate::test_support::text_item(sort_input)));
    assert_eq!(
        TextTransform::SortLinesDesc.apply(sort_input).unwrap(),
        "Gamma\nBeta\nAlpha\nalpha"
    );
    assert!(
        !TextTransform::SortLinesDesc.applies_to(&crate::test_support::text_item("single line"))
    );

    let reverse_input = "one\ntwo\nthree";
    assert!(TextTransform::ReverseLines.applies_to(&crate::test_support::text_item(reverse_input)));
    assert_eq!(
        TextTransform::ReverseLines.apply(reverse_input).unwrap(),
        "three\ntwo\none"
    );
    assert!(!TextTransform::ReverseLines.applies_to(&crate::test_support::text_item("single line")));
}

#[test]
fn test_tier2_extract_urls_and_emails() {
    let url_text = "See https://example.com/path), http://foo.test/a(b)c, and (https://paren.example/x). Also ftp://ignored.test. Again https://example.com/path.";
    let url_item = crate::test_support::text_item(url_text);
    assert!(TextTransform::ExtractUrls.applies_to(&url_item));
    let urls = TextTransform::ExtractUrls
        .apply_with_summary(url_text)
        .unwrap();
    assert_eq!(
        urls.text,
        "https://example.com/path\nhttp://foo.test/a(b)c\nhttps://paren.example/x\nhttps://example.com/path"
    );
    assert_eq!(urls.summary.as_deref(), Some("4 URLs"));
    assert_eq!(
        TextTransform::ExtractUrls
            .apply_with_summary("just https://example.com")
            .unwrap()
            .summary
            .as_deref(),
        Some("1 URL")
    );
    assert!(!TextTransform::ExtractUrls
        .applies_to(&crate::test_support::text_item("https://example.com/a")));
    assert!(
        !TextTransform::ExtractUrls.applies_to(&crate::test_support::text_item("no links here"))
    );
    assert!(!TextTransform::ExtractUrls
        .applies_to(&crate::test_support::text_item("ftp://example.com/file")));

    let email_text = "Contact alice@example.com, bob+tag@sub.example.co.uk. Invalid: foo@bar, user@@example.com, @nope.com. Also (carol@example.org) and mailto:dave@example.net.";
    let email_item = crate::test_support::text_item(email_text);
    assert!(TextTransform::ExtractEmails.applies_to(&email_item));
    let emails = TextTransform::ExtractEmails
        .apply_with_summary(email_text)
        .unwrap();
    assert_eq!(
        emails.text,
        "alice@example.com\nbob+tag@sub.example.co.uk\ncarol@example.org\ndave@example.net"
    );
    assert_eq!(emails.summary.as_deref(), Some("4 emails"));
    assert_eq!(
        TextTransform::ExtractEmails
            .apply_with_summary("just alice@example.com")
            .unwrap()
            .summary
            .as_deref(),
        Some("1 email")
    );
    assert!(!TextTransform::ExtractEmails
        .applies_to(&crate::test_support::text_item("alice@example.com")));
    assert!(
        !TextTransform::ExtractEmails.applies_to(&crate::test_support::text_item("no email here"))
    );
    assert!(!TextTransform::ExtractEmails.applies_to(&crate::test_support::text_item("foo@bar")));
}
