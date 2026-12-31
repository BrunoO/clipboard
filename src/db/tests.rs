use super::*;
use tempfile::tempdir;

fn test_hex_key(seed: u64) -> String {
    format!("{seed:016x}").repeat(4)
}

#[test]
fn test_open_and_insert() {
    let dir = tempdir().unwrap();
    let db_path = dir.path().join("test.db");
    let db = Database::open(&db_path, &test_hex_key(1)).expect("Failed to open encrypted db");

    let id = db.insert("Hello World").expect("Insert failed");
    assert_eq!(id, Some(1));

    let items = db.get_recent(10, None).expect("Query failed");
    assert_eq!(items.len(), 1);
    assert_eq!(items[0].kind, ItemKind::Text);
    assert_eq!(items[0].content, "Hello World");
}

#[test]
fn test_seed_pinned_texts_only_when_history_is_empty() {
    let dir = tempdir().unwrap();
    let db_path = dir.path().join("quick_start_seed.db");
    let db = Database::open(&db_path, &test_hex_key(1)).unwrap();

    assert!(db
        .seed_pinned_texts_if_empty(&[
            ("Keyboard shortcuts", "Keyboard Shortcuts"),
            ("Rhai prompt", "Rhai Script Generation Prompt"),
            ("# Quick Start", "Quick Start Guide"),
        ])
        .unwrap());
    let items = db.get_recent(10, None).unwrap();
    assert_eq!(items.len(), 3);
    assert!(items[0].is_pinned);
    assert_eq!(items[0].label.as_deref(), Some("Quick Start Guide"));
    assert_eq!(
        items[1].label.as_deref(),
        Some("Rhai Script Generation Prompt")
    );
    assert_eq!(items[2].label.as_deref(), Some("Keyboard Shortcuts"));

    assert!(!db
        .seed_pinned_texts_if_empty(&[("# Another Guide", "Quick Start Guide")])
        .unwrap());
    let items_after_second_seed = db.get_recent(10, None).unwrap();
    assert_eq!(items_after_second_seed.len(), 3);
    assert_eq!(items_after_second_seed[0].content, "# Quick Start");

    let populated_db_path = dir.path().join("quick_start_populated.db");
    let populated_db = Database::open(&populated_db_path, &test_hex_key(2)).unwrap();
    populated_db.insert("An existing clip").unwrap();
    assert!(!populated_db
        .seed_pinned_texts_if_empty(&[("# Quick Start", "Quick Start Guide")])
        .unwrap());
    let populated_items = populated_db.get_recent(10, None).unwrap();
    assert_eq!(populated_items.len(), 1);
    assert_eq!(populated_items[0].content, "An existing clip");
}

#[test]
fn test_seed_pinned_child_only_when_parent_remains_pinned() {
    let dir = tempdir().unwrap();
    let db_path = dir.path().join("quick_start_child_seed.db");
    let db = Database::open(&db_path, &test_hex_key(1)).unwrap();

    db.seed_pinned_texts_if_empty(&[("# Quick Start", "Quick Start Guide")])
        .unwrap();
    assert!(db
        .seed_pinned_text_if_parent_exists(
            "Rhai prompt",
            "Rhai Script Generation Prompt",
            "Quick Start Guide",
        )
        .unwrap());
    assert!(!db
        .seed_pinned_text_if_parent_exists(
            "Updated Rhai prompt",
            "Rhai Script Generation Prompt",
            "Quick Start Guide",
        )
        .unwrap());

    let guide_id = db.get_recent(10, None).unwrap()[1].id;
    assert!(!db.toggle_item_pin(guide_id).unwrap());
    assert!(!db
        .seed_pinned_text_if_parent_exists(
            "Another prompt",
            "Another Rhai Prompt",
            "Quick Start Guide",
        )
        .unwrap());
}

#[test]
fn test_insert_image_and_deduplication() {
    let dir = tempdir().unwrap();
    let db_path = dir.path().join("image_test.db");
    let db = Database::open(&db_path, &test_hex_key(1)).unwrap();

    let dummy_png = vec![137, 80, 78, 71, 13, 10, 26, 10, 1, 2, 3, 4];
    let id = db.insert_image(320, 240, &dummy_png).unwrap();
    assert_eq!(id, Some(1));

    // Duplicate insert should be skipped
    let dup = db.insert_image(320, 240, &dummy_png).unwrap();
    assert_eq!(dup, None);

    let items = db.get_recent(10, None).unwrap();
    assert_eq!(items.len(), 1);
    assert_eq!(items[0].kind, ItemKind::Image);
    assert_eq!(items[0].width, Some(320));
    assert_eq!(items[0].height, Some(240));

    let loaded = db.get_image_data(items[0].id).unwrap();
    assert_eq!(loaded.as_deref(), Some(dummy_png.as_slice()));
    assert_eq!(db.get_image_data(999).unwrap(), None);
}

#[test]
fn test_deduplication() {
    let dir = tempdir().unwrap();
    let db_path = dir.path().join("dedup.db");
    let db = Database::open(&db_path, &test_hex_key(1)).unwrap();

    let first = db.insert("Duplicate content").unwrap();
    assert!(first.is_some());

    let second = db.insert("Duplicate content").unwrap();
    assert_eq!(second, None, "Consecutive identical insert must be skipped");

    let items = db.get_recent(10, None).unwrap();
    assert_eq!(items.len(), 1);

    // Alternating deduplication: A -> B -> A promotes A to the top
    let id_a1 = db.insert("Alpha").unwrap().unwrap();
    let _id_b = db.insert("Beta").unwrap().unwrap();
    let id_a2 = db.insert("Alpha").unwrap().unwrap();
    assert_ne!(id_a1, id_a2, "Re-copied item should receive new highest id");

    let items_alt = db.get_recent(10, None).unwrap();
    // Should only have "Alpha", "Beta", and "Duplicate content" (3 items total, no duplicate Alpha)
    assert_eq!(items_alt.len(), 3);
    assert_eq!(items_alt[0].content, "Alpha");
    assert_eq!(items_alt[1].content, "Beta");
    assert_eq!(items_alt[2].content, "Duplicate content");
}

#[test]
fn test_insert_outcomes_distinguish_inserted_recent_and_promoted() {
    let dir = tempdir().unwrap();
    let db_path = dir.path().join("outcomes.db");
    let db = Database::open(&db_path, &test_hex_key(1)).unwrap();

    // Text: inserted -> already most recent -> promoted after an intervening entry.
    let first_id = match db.insert_with_excel_outcome("Alpha", false).unwrap() {
        InsertOutcome::Inserted(id) => id,
        other => panic!("expected Inserted, got {other:?}"),
    };
    assert_eq!(
        db.insert_with_excel_outcome("Alpha", false).unwrap(),
        InsertOutcome::AlreadyMostRecent
    );
    db.insert_with_excel_outcome("Beta", false).unwrap();
    match db.insert_with_excel_outcome("Alpha", false).unwrap() {
        InsertOutcome::Promoted(id) => assert_ne!(id, first_id),
        other => panic!("expected Promoted, got {other:?}"),
    }

    // Secret: same three-way distinction.
    assert!(matches!(
        db.insert_secret_outcome("outcome-secret").unwrap(),
        InsertOutcome::Inserted(_)
    ));
    assert_eq!(
        db.insert_secret_outcome("outcome-secret").unwrap(),
        InsertOutcome::AlreadyMostRecent
    );
    db.insert_with_excel_outcome("noise", false).unwrap();
    assert!(matches!(
        db.insert_secret_outcome("outcome-secret").unwrap(),
        InsertOutcome::Promoted(_)
    ));

    // Image: same three-way distinction.
    let png_a = vec![137, 80, 78, 71, 1];
    let png_b = vec![137, 80, 78, 71, 2];
    assert!(matches!(
        db.insert_image_source_outcome(2, 2, &png_a, None).unwrap(),
        InsertOutcome::Inserted(_)
    ));
    assert_eq!(
        db.insert_image_source_outcome(2, 2, &png_a, None).unwrap(),
        InsertOutcome::AlreadyMostRecent
    );
    db.insert_image_source_outcome(2, 2, &png_b, None).unwrap();
    assert!(matches!(
        db.insert_image_source_outcome(2, 2, &png_a, None).unwrap(),
        InsertOutcome::Promoted(_)
    ));

    // Legacy Option mapping stays compatible.
    assert_eq!(InsertOutcome::AlreadyMostRecent.into_option(), None);
    assert_eq!(InsertOutcome::Inserted(7).into_option(), Some(7));
    assert_eq!(InsertOutcome::Promoted(8).into_option(), Some(8));
}

#[test]
fn test_history_auto_pruning() {
    let dir = tempdir().unwrap();
    let db_path = dir.path().join("prune.db");
    let db = Database::open(&db_path, &test_hex_key(1)).unwrap();

    // Each "Item N" is 6 bytes; 18 bytes fits exactly 3 items
    db.set_max_db_bytes(18);
    assert_eq!(db.max_db_bytes(), 18);

    db.insert("Item 1").unwrap();
    db.insert("Item 2").unwrap();
    db.insert("Item 3").unwrap();
    db.insert("Item 4").unwrap();
    db.insert("Item 5").unwrap();

    let items = db.get_recent(10, None).unwrap();
    assert_eq!(items.len(), 3, "Database must prune beyond max_db_bytes");
    assert_eq!(items[0].content, "Item 5");
    assert_eq!(items[1].content, "Item 4");
    assert_eq!(items[2].content, "Item 3");

    // Explicit manual prune to 12 bytes (2 items)
    let purged = db.prune_by_size(12).unwrap();
    assert_eq!(purged, 1);
    let items_pruned = db.get_recent(10, None).unwrap();
    assert_eq!(items_pruned.len(), 2);
    assert_eq!(items_pruned[0].content, "Item 5");
    assert_eq!(items_pruned[1].content, "Item 4");

    // Even if a single newest entry exceeds the budget, it is always preserved
    let purged_tiny = db.prune_by_size(1).unwrap();
    assert_eq!(purged_tiny, 1);
    let items_newest = db.get_recent(10, None).unwrap();
    assert_eq!(items_newest.len(), 1);
    assert_eq!(items_newest[0].content, "Item 5");

    // Vacuum database test
    db.vacuum().unwrap();
}

#[test]
fn test_pinned_secrets_preserved_on_prune_and_unpinned_pruned() {
    let dir = tempdir().unwrap();
    let db_path = dir.path().join("pinned_secrets_prune.db");
    let db = Database::open(&db_path, &test_hex_key(1)).unwrap();

    // Each "Regular N" is 9 bytes; 18 bytes fits 2 regular items (and evicts older unpinned secret)
    db.set_max_db_bytes(18);

    // Insert a pinned secret and an unpinned secret
    let pinned_secret_id = db.insert_secret("PinnedSecret123").unwrap().unwrap();
    assert!(db.toggle_item_pin(pinned_secret_id).unwrap());
    let unpinned_secret_id = db.insert_secret("EphemeralSecret456").unwrap().unwrap();

    // Insert 2 regular text items: unpinned secret ages out, pinned secret stays
    db.insert("Regular 1").unwrap();
    db.insert("Regular 2").unwrap();

    let items = db.get_recent(10, None).unwrap();
    assert_eq!(items.len(), 3);
    assert_eq!(items[0].content, "Regular 2");
    assert_eq!(items[1].content, "Regular 1");
    assert_eq!(items[2].id, pinned_secret_id);
    assert_eq!(items[2].kind, ItemKind::Secret);
    assert!(items[2].is_pinned);
    assert!(!items.iter().any(|i| i.id == unpinned_secret_id));

    // Explicit manual prune to 9 bytes: Regular 1 pruned, pinned secret kept
    let purged = db.prune_by_size(9).unwrap();
    assert_eq!(purged, 1);
    let items_after = db.get_recent(10, None).unwrap();
    assert_eq!(items_after.len(), 2);
    assert_eq!(items_after[0].content, "Regular 2");
    assert_eq!(items_after[1].id, pinned_secret_id);

    // Unpinning allows prune_by_size to delete the secret
    assert!(!db.toggle_item_pin(pinned_secret_id).unwrap());
    db.prune_by_size(9).unwrap();
    let items_unpinned = db.get_recent(10, None).unwrap();
    assert_eq!(items_unpinned.len(), 1);
    assert_eq!(items_unpinned[0].content, "Regular 2");
}

#[test]
fn test_search_filter() {
    let dir = tempdir().unwrap();
    let db_path = dir.path().join("search.db");
    let db = Database::open(&db_path, &test_hex_key(1)).unwrap();

    db.insert("cargo build --release").unwrap();
    db.insert("git commit -m 'feat: add tests'").unwrap();
    db.insert("cargo clippy --all-targets").unwrap();
    let dummy_png = vec![1, 2, 3];
    db.insert_image(1920, 1080, &dummy_png).unwrap();

    let cargo_items = db.get_recent(10, Some("cargo")).unwrap();
    assert_eq!(cargo_items.len(), 2);

    let git_items = db.get_recent(10, Some("git")).unwrap();
    assert_eq!(git_items.len(), 1);
    assert_eq!(git_items[0].content, "git commit -m 'feat: add tests'");

    let image_items = db.get_recent(10, Some("Image")).unwrap();
    assert_eq!(image_items.len(), 1);
    assert_eq!(image_items[0].kind, ItemKind::Image);

    let empty_search = db.get_recent(10, Some("   ")).unwrap();
    assert_eq!(empty_search.len(), 4);
}

#[test]
fn test_delete_and_clear() {
    let dir = tempdir().unwrap();
    let db_path = dir.path().join("delete.db");
    let db = Database::open(&db_path, &test_hex_key(1)).unwrap();

    let id1 = db.insert("First").unwrap().unwrap();
    let id2 = db.insert("Second").unwrap().unwrap();

    db.delete(id1).unwrap();
    let items = db.get_recent(10, None).unwrap();
    assert_eq!(items.len(), 1);
    assert_eq!(items[0].id, id2);

    db.clear().unwrap();
    let items_after_clear = db.get_recent(10, None).unwrap();
    assert!(items_after_clear.is_empty());
}

#[test]
fn test_invalid_key_fails_to_open() {
    let dir = tempdir().unwrap();
    let db_path = dir.path().join("crypto_gate.db");

    // 1. Create with correct key
    {
        let db = Database::open(&db_path, &test_hex_key(1)).unwrap();
        db.insert("Secret message").unwrap();
    }

    // 2. Open with wrong key - must fail verification
    let wrong_key = test_hex_key(2);
    let result = Database::open(&db_path, &wrong_key);
    assert!(result.is_err(), "Opening with wrong key must fail");
}

#[test]
fn test_is_valid_url() {
    assert!(is_valid_url("https://github.com/rust-lang/rust"));
    assert!(is_valid_url("http://localhost:8080/dashboard"));
    assert!(is_valid_url("  https://docs.rs/eframe/latest  \n"));
    assert!(!is_valid_url("not a url"));
    assert!(!is_valid_url("ftp://files.example.com"));
    assert!(!is_valid_url("https://"));
    assert!(!is_valid_url("Hello https://github.com world"));
}

#[test]
fn test_insert_url_and_domain_extraction() {
    let dir = tempdir().unwrap();
    let db_path = dir.path().join("url_test.db");
    let db = Database::open(&db_path, &test_hex_key(1)).unwrap();

    let id = db
        .insert("https://github.com/BrunoO/clipboard")
        .unwrap()
        .unwrap();
    assert_eq!(id, 1);

    let items = db.get_recent(10, None).unwrap();
    assert_eq!(items.len(), 1);
    assert_eq!(items[0].kind, ItemKind::Url);
    assert_eq!(items[0].url_host().as_deref(), Some("github.com"));

    // Deduplication for URLs
    let dup = db.insert("https://github.com/BrunoO/clipboard").unwrap();
    assert_eq!(dup, None);
}

#[test]
fn test_insert_code_and_detection() {
    let dir = tempdir().unwrap();
    let db_path = dir.path().join("code_test.db");
    let db = Database::open(&db_path, &test_hex_key(1)).unwrap();

    let rust_code = "pub fn add(x: i32, y: i32) -> i32 {\n    x + y\n}";
    let id = db.insert(rust_code).unwrap().unwrap();
    assert_eq!(id, 1);

    let items = db.get_recent(10, None).unwrap();
    assert_eq!(items.len(), 1);
    assert_eq!(items[0].kind, ItemKind::Code);
    assert_eq!(
        items[0].code_language(),
        Some(crate::code::CodeLanguage::Rust)
    );

    // Deduplication for code
    let dup = db.insert(rust_code).unwrap();
    assert_eq!(dup, None);
}

#[test]
fn test_insert_color_and_detection() {
    let dir = tempdir().unwrap();
    let db_path = dir.path().join("color_test.db");
    let db = Database::open(&db_path, &test_hex_key(1)).unwrap();

    let hex_color = "#FF5733";
    let id = db.insert(hex_color).unwrap().unwrap();
    assert_eq!(id, 1);

    let items = db.get_recent(10, None).unwrap();
    assert_eq!(items.len(), 1);
    assert_eq!(items[0].kind, ItemKind::Color);
    let parsed = items[0].parsed_color().expect("Should parse color");
    assert_eq!(parsed.r, 255);
    assert_eq!(parsed.g, 87);
    assert_eq!(parsed.b, 51);
    assert_eq!(parsed.to_hex(), "#FF5733");

    // Deduplication for colors
    let dup = db.insert(hex_color).unwrap();
    assert_eq!(dup, None);
}

#[test]
fn test_settings_persistence() {
    let dir = tempdir().unwrap();
    let db_path = dir.path().join("settings_test.db");
    let db = Database::open(&db_path, &test_hex_key(1)).unwrap();

    assert_eq!(db.get_setting("hotkey").unwrap(), None);

    db.set_setting("hotkey", "CtrlShiftV").unwrap();
    assert_eq!(
        db.get_setting("hotkey").unwrap(),
        Some("CtrlShiftV".to_string())
    );

    // Test overwrite / upsert
    db.set_setting("hotkey", "AltSpace").unwrap();
    assert_eq!(
        db.get_setting("hotkey").unwrap(),
        Some("AltSpace".to_string())
    );
}

#[test]
fn test_insert_secret_and_toggle_secret() {
    let dir = tempdir().unwrap();
    let db_path = dir.path().join("secret_test.db");
    let db = Database::open(&db_path, &test_hex_key(1)).unwrap();

    let secret = format!("fixture-{:08x}", 0x005E_C3E7);
    let id = db
        .insert_secret(&secret)
        .unwrap()
        .expect("Should insert secret");
    let items = db.get_recent(10, None).unwrap();
    assert_eq!(items.len(), 1);
    assert_eq!(items[0].kind, ItemKind::Secret);

    // Consecutive duplicate secret is ignored
    assert_eq!(db.insert_secret(&secret).unwrap(), None);

    // Unmarking secret restores auto-detected kind (text)
    db.set_item_secret(id, false).unwrap();
    let items = db.get_recent(10, None).unwrap();
    assert_eq!(items[0].kind, ItemKind::Text);

    // Marking back as secret
    db.set_item_secret(id, true).unwrap();
    let items = db.get_recent(10, None).unwrap();
    assert_eq!(items[0].kind, ItemKind::Secret);
}

#[test]
fn test_auto_detect_secrets_on_insert() {
    let dir = tempdir().unwrap();
    let db_path = dir.path().join("auto_detect_secret_test.db");
    let db = Database::open(&db_path, &test_hex_key(1)).unwrap();

    let token = format!("ghp_{}", "a1".repeat(20));
    db.insert(&token).unwrap().expect("Should insert token");
    let items = db.get_recent(10, None).unwrap();
    assert_eq!(items[0].kind, ItemKind::Secret);

    // When disabled, a newly inserted token is not classified as secret
    db.set_auto_detect_secrets(false);
    let token2 = format!("{}-proj-{}", "sk", "fixture".repeat(5));
    db.insert(&token2).unwrap().expect("Should insert token2");
    let items = db.get_recent(10, None).unwrap();
    assert_ne!(items[0].kind, ItemKind::Secret);
}

#[test]
fn test_secure_delete_and_wal_truncate_on_clear() {
    let dir = tempdir().unwrap();
    let db_path = dir.path().join("secure_delete_test.db");
    let db = Database::open(&db_path, &test_hex_key(1)).unwrap();

    let secure_delete: i64 = db
        .lock_conn()
        .query_row("PRAGMA secure_delete;", [], |row| row.get(0))
        .unwrap();
    assert_eq!(secure_delete, 1, "PRAGMA secure_delete must be ON");

    db.insert_secret(&format!("fixture-{:08x}", 0x0000_C1EA))
        .unwrap();
    db.clear().unwrap();

    let wal_path = dir.path().join("secure_delete_test.db-wal");
    if let Ok(meta) = std::fs::metadata(&wal_path) {
        assert_eq!(
            meta.len(),
            0,
            "WAL file must be truncated to 0 bytes after clear()"
        );
    }
}

#[test]
fn test_clear_reports_delete_failure() {
    let dir = tempdir().unwrap();
    let db_path = dir.path().join("clear_delete_failure.db");
    let db = Database::open(&db_path, &test_hex_key(1)).unwrap();
    db.insert("fixture entry").unwrap();

    db.lock_conn()
        .pragma_update(None, "query_only", "ON")
        .unwrap();

    assert!(matches!(db.clear(), Err(ClearError::Delete(_))));
}

#[test]
fn test_clear_reports_compaction_failure_after_deleting_rows() {
    let dir = tempdir().unwrap();
    let db_path = dir.path().join("clear_compaction_failure.db");
    let db = Database::open(&db_path, &test_hex_key(1)).unwrap();
    db.insert("fixture entry").unwrap();

    // An open transaction on the same connection makes VACUUM fail after
    // the DELETE succeeds, exercising the compaction error path.
    db.lock_conn().execute_batch("BEGIN").unwrap();
    let result = db.clear();
    db.lock_conn().execute_batch("ROLLBACK").unwrap();

    assert!(matches!(
        result,
        Err(ClearError::Compaction {
            vacuum: Some(_),
            ..
        })
    ));
}

#[test]
fn test_search_escapes_wildcards_and_excludes_secrets() {
    let dir = tempdir().unwrap();
    let db_path = dir.path().join("search_security_test.db");
    let db = Database::open(&db_path, &test_hex_key(1)).unwrap();

    db.insert("100% pure rust").unwrap();
    db.insert("snake_case_name").unwrap();
    db.insert("plain hello world").unwrap();
    let marker = format!("{}-{}", "top", "secret");
    db.insert_secret(&format!("my-{marker}-password-999"))
        .unwrap();

    // '%' must match literally, not act as a wildcard matching all rows
    let pct_hits = db.get_recent(10, Some("%")).unwrap();
    assert_eq!(pct_hits.len(), 1);
    assert_eq!(pct_hits[0].content, "100% pure rust");

    // '_' must match literally, not act as a single-char wildcard
    let underscore_hits = db.get_recent(10, Some("_")).unwrap();
    assert_eq!(underscore_hits.len(), 1);
    assert_eq!(underscore_hits[0].content, "snake_case_name");

    // Masked secrets must not be probeable via search
    let secret_hits = db.get_recent(10, Some(marker.as_str())).unwrap();
    assert!(secret_hits.is_empty());

    // Unfiltered query still returns the secret (so it appears in History/Vault views)
    let all = db.get_recent(10, None).unwrap();
    assert_eq!(all.len(), 4);
}

#[test]
fn test_prune_in_tx_failure_rolls_back_insert() {
    let dir = tempdir().unwrap();
    let db_path = dir.path().join("prune_failure_rollback.db");
    let db = Database::open(&db_path, &test_hex_key(1)).unwrap();
    // Each "initial entry N" is 15 bytes; 30 bytes fits exactly 2 baseline entries
    db.set_max_db_bytes(30);

    // Populate two baseline entries
    let id1 = db
        .insert("initial entry 1")
        .unwrap()
        .expect("insert initial 1");
    let id2 = db
        .insert("initial entry 2")
        .unwrap()
        .expect("insert initial 2");

    // Install a trigger that aborts any DELETE when clipboard_history exceeds 2 rows,
    // cleanly isolating the prune DELETE from deduplication DELETEs.
    db.lock_conn()
        .execute_batch(
            "CREATE TRIGGER abort_prune BEFORE DELETE ON clipboard_history
             WHEN (SELECT count(*) FROM clipboard_history) > 2
             BEGIN
                 SELECT RAISE(ABORT, 'forced prune failure');
             END;",
        )
        .unwrap();

    // 1. insert() path: prune fails, returning Err and rolling back insert
    let insert_res = db.insert("entry 3 - should fail");
    assert!(
        insert_res.is_err(),
        "insert must return Err when prune fails"
    );

    let items = db.get_recent(10, None).unwrap();
    assert_eq!(
        items.len(),
        2,
        "Transaction must rollback, leaving exactly 2 items"
    );
    assert_eq!(items[0].id, id2);
    assert_eq!(items[1].id, id1);

    // 2. insert_secret() path: prune fails, returning Err and rolling back secret insert.
    db.set_max_db_bytes(25);
    let secret_res = db.insert_secret("secret 3 - should fail");
    assert!(
        secret_res.is_err(),
        "insert_secret must return Err when prune fails"
    );

    let items_after_secret = db.get_recent(10, None).unwrap();
    assert_eq!(
        items_after_secret.len(),
        2,
        "Transaction must rollback secret insert"
    );
    assert_eq!(items_after_secret[0].id, id2);
    assert_eq!(items_after_secret[1].id, id1);

    // 3. insert_image() path: prune fails, returning Err and rolling back image insert
    let image_res = db.insert_image(10, 10, &[0x89, b'P', b'N', b'G']);
    assert!(
        image_res.is_err(),
        "insert_image must return Err when prune fails"
    );

    let items_after_image = db.get_recent(10, None).unwrap();
    assert_eq!(
        items_after_image.len(),
        2,
        "Transaction must rollback image insert"
    );
    assert_eq!(items_after_image[0].id, id2);
    assert_eq!(items_after_image[1].id, id1);
}

#[test]
fn test_is_duplicate_column_error_classifier() {
    let dir = tempdir().unwrap();
    let db_path = dir.path().join("dup_column_classifier.db");
    let conn = Connection::open(&db_path).unwrap();
    conn.execute_batch("CREATE TABLE t (col1 TEXT);").unwrap();

    // Adding col1 again produces an actual duplicate column error
    let dup_err = conn
        .execute("ALTER TABLE t ADD COLUMN col1 TEXT", [])
        .unwrap_err();
    assert!(
        is_duplicate_column_error(&dup_err),
        "Expected duplicate column error to be classified as true"
    );

    // A syntax error or missing table error must NOT be classified as duplicate column error
    let syntax_err = conn.execute("INVALID SQL STATEMENT", []).unwrap_err();
    assert!(
        !is_duplicate_column_error(&syntax_err),
        "Syntax error must not be classified as duplicate column error"
    );

    let missing_table_err = conn
        .execute("ALTER TABLE nonexistent ADD COLUMN col1 TEXT", [])
        .unwrap_err();
    assert!(
        !is_duplicate_column_error(&missing_table_err),
        "Missing table error must not be classified as duplicate column error"
    );
}

#[test]
fn test_schema_migration_unexpected_error_aborts_open() {
    let dir = tempdir().unwrap();
    let db_path = dir.path().join("migration_failure.db");
    let key = test_hex_key(1);

    // Pre-create an encrypted database where clipboard_history already has the maximum
    // number of columns allowed by SQLite (2000).
    // During Database::open, the migration statement attempting to ALTER TABLE fails because
    // the table exceeds SQLite's column limit. Since this is not a duplicate column error,
    // it exercises the unexpected migration failure abort path.
    {
        let conn = Connection::open(&db_path).unwrap();
        conn.pragma_update(None, "key", &key).unwrap();
        let mut cols = String::with_capacity(2000 * 8);
        for i in 0..1998 {
            use std::fmt::Write as _;
            let _ = write!(cols, ", c{i} INT");
        }
        conn.execute_batch(&format!(
            "CREATE TABLE clipboard_history (id INTEGER PRIMARY KEY, kind TEXT{cols});"
        ))
        .unwrap();
    }

    let open_res = Database::open(&db_path, &key);
    assert!(
        open_res.is_err(),
        "Database::open must fail when schema migration encounters an unexpected error"
    );

    let err = open_res.err().unwrap();
    assert!(matches!(err, DbOpenError::Migration { .. }));
    assert!(std::error::Error::source(&err).is_some());
    let err_msg = err.to_string();
    assert!(
        err_msg.contains(
            "Schema migration failed for `ALTER TABLE clipboard_history ADD COLUMN kind TEXT NOT NULL DEFAULT 'text'`"
        ),
        "Error message must provide migration context with failing SQL statement, got: {err_msg}"
    );
}

#[test]
fn test_database_apply_settings() {
    let dir = tempdir().unwrap();
    let db_path = dir.path().join("apply_settings.db");
    let db = Database::open(&db_path, &test_hex_key(1)).unwrap();

    let settings = crate::settings::AppSettings {
        max_db_size_mb: 250,
        ignore_concealed: false,
        allow_rdp_concealed: false,
        auto_detect_secrets: false,
        ..Default::default()
    };

    db.apply_settings(&settings);

    assert_eq!(db.max_db_bytes(), 250 * 1024 * 1024);
    assert!(!db.ignore_concealed());
    assert!(!db.allow_rdp_concealed());
    assert!(!db.auto_detect_secrets());
}

#[test]
fn test_clipboard_item_precomputed_embedded_colors() {
    let dir = tempdir().unwrap();
    let db_path = dir.path().join("embedded_colors.db");
    let db = Database::open(&db_path, &test_hex_key(1)).unwrap();

    db.insert("Theme palette: primary #ff5733 and secondary rgb(0, 128, 255)")
        .unwrap();
    let items = db.get_recent(10, None).unwrap();
    assert_eq!(items.len(), 1);
    let embedded = items[0].embedded_colors();
    assert_eq!(embedded.len(), 2);
    assert_eq!(embedded[0].to_hex(), "#FF5733");
}

#[test]
fn test_schema_migration_adds_annotation_columns() {
    let dir = tempdir().unwrap();
    let db_path = dir.path().join("annotation_migration.db");
    let key = test_hex_key(1);

    {
        let conn = Connection::open(&db_path).unwrap();
        conn.pragma_update(None, "key", &key).unwrap();
        conn.execute_batch(
            "CREATE TABLE clipboard_history (
                id INTEGER PRIMARY KEY AUTOINCREMENT,
                kind TEXT NOT NULL DEFAULT 'text',
                content TEXT NOT NULL,
                image_data BLOB,
                width INTEGER,
                height INTEGER,
                created_at TEXT NOT NULL
            );
            CREATE TABLE app_settings (key TEXT PRIMARY KEY, value TEXT NOT NULL);
            INSERT INTO clipboard_history (kind, content, created_at) VALUES ('text', 'old', '2026-01-01 00:00:00');",
        )
        .unwrap();
    }

    let db = Database::open(&db_path, &key).unwrap();
    let items = db.get_recent(10, None).unwrap();
    assert_eq!(items.len(), 1);
    assert_eq!(items[0].label, None);
    assert_eq!(items[0].notes, None);
    assert!(!items[0].is_pinned);
}

#[test]
fn test_schema_migration_renames_legacy_in_vault_column() {
    let dir = tempdir().unwrap();
    let db_path = dir.path().join("legacy_in_vault_migration.db");
    let key = test_hex_key(1);

    {
        let conn = Connection::open(&db_path).unwrap();
        conn.pragma_update(None, "key", &key).unwrap();
        conn.execute_batch(
            "CREATE TABLE clipboard_history (
                id INTEGER PRIMARY KEY AUTOINCREMENT,
                kind TEXT NOT NULL DEFAULT 'text',
                content TEXT NOT NULL,
                image_data BLOB,
                width INTEGER,
                height INTEGER,
                created_at TEXT NOT NULL,
                label TEXT,
                notes TEXT,
                in_vault INTEGER NOT NULL DEFAULT 0
            );
            CREATE TABLE app_settings (key TEXT PRIMARY KEY, value TEXT NOT NULL);
            INSERT INTO clipboard_history (kind, content, created_at, label, in_vault)
            VALUES ('text', 'saved snippet', '2026-01-01 00:00:00', 'Snippet', 1);",
        )
        .unwrap();
    }

    let db = Database::open(&db_path, &key).unwrap();
    let items = db.get_recent(10, None).unwrap();
    assert_eq!(items.len(), 1);
    assert_eq!(items[0].label.as_deref(), Some("Snippet"));
    assert!(items[0].is_pinned);
}

#[test]
fn test_set_item_annotation_and_search() {
    let dir = tempdir().unwrap();
    let db_path = dir.path().join("annotation_search.db");
    let db = Database::open(&db_path, &test_hex_key(1)).unwrap();

    let id = db.insert("plain content").unwrap().unwrap();
    db.set_item_annotation(id, Some("GitHub PAT"), Some("user: dev@company.com"))
        .unwrap();

    let items = db.get_recent(10, Some("github")).unwrap();
    assert_eq!(items.len(), 1);
    assert_eq!(items[0].label.as_deref(), Some("GitHub PAT"));
    assert_eq!(items[0].notes.as_deref(), Some("user: dev@company.com"));

    let notes_match = db.get_recent(10, Some("dev@company")).unwrap();
    assert_eq!(notes_match.len(), 1);
}

#[test]
fn test_secret_search_matches_only_annotations() {
    let dir = tempdir().unwrap();
    let db_path = dir.path().join("secret_annotation_search.db");
    let db = Database::open(&db_path, &test_hex_key(1)).unwrap();

    let secret = "super-secret-token-value";
    let id = db.insert_secret(secret).unwrap().unwrap();
    db.set_item_annotation(id, Some("AWS Root"), Some("prod account"))
        .unwrap();

    let by_label = db.get_recent(10, Some("aws")).unwrap();
    assert_eq!(by_label.len(), 1);
    assert_eq!(by_label[0].id, id);

    let by_notes = db.get_recent(10, Some("prod")).unwrap();
    assert_eq!(by_notes.len(), 1);

    let by_content = db.get_recent(10, Some("super-secret-token")).unwrap();
    assert!(
        by_content.is_empty(),
        "secret content must not be searchable"
    );
}

#[test]
fn test_pinned_items_exempt_from_prune_and_clear() {
    let dir = tempdir().unwrap();
    let db_path = dir.path().join("pinned_prune_clear.db");
    let db = Database::open(&db_path, &test_hex_key(1)).unwrap();

    db.set_max_db_bytes(12);
    let pinned_id = db.insert("Pinned item").unwrap().unwrap();
    assert!(db.toggle_item_pin(pinned_id).unwrap());

    db.insert("Item 2").unwrap();
    db.insert("Item 3").unwrap();
    db.insert("Item 4").unwrap();

    let items = db.get_recent(10, None).unwrap();
    assert!(items.iter().any(|i| i.id == pinned_id));
    assert!(items.iter().filter(|i| !i.is_pinned).count() <= 2);

    db.clear().unwrap();
    let after_clear = db.get_recent(10, None).unwrap();
    assert_eq!(after_clear.len(), 1);
    assert_eq!(after_clear[0].id, pinned_id);
    assert!(after_clear[0].is_pinned);
}

#[test]
fn test_import_pinned_commands_adds_promotes_and_preserves_annotations() {
    let dir = tempdir().unwrap();
    let db_path = dir.path().join("import_pinned_commands.db");
    let db = Database::open(&db_path, &test_hex_key(1)).unwrap();
    let existing_id = db.insert("cargo test").unwrap().unwrap();
    db.set_item_annotation(existing_id, Some("Run tests"), Some("Before a release"))
        .unwrap();

    let commands = ["cargo test", "cargo build", "cargo test"];
    let summary = db.import_pinned_commands(&commands).unwrap();
    assert_eq!(
        summary,
        PinnedImportSummary {
            added: 1,
            promoted: 1,
            already_pinned: 0,
            duplicate_inputs: 1,
        }
    );

    let items = db.get_recent(10, None).unwrap();
    let imported = items
        .iter()
        .find(|item| item.content == "cargo test")
        .unwrap();
    assert_eq!(imported.id, existing_id);
    assert!(imported.is_pinned);
    assert_eq!(imported.label.as_deref(), Some("Run tests"));
    assert_eq!(imported.notes.as_deref(), Some("Before a release"));
    assert_eq!(
        items
            .iter()
            .filter(|item| item.content == "cargo test")
            .count(),
        1
    );
    assert!(
        items
            .iter()
            .find(|item| item.content == "cargo build")
            .unwrap()
            .is_pinned
    );
}

#[test]
fn test_import_pinned_commands_keeps_existing_pins_and_clear_protection() {
    let dir = tempdir().unwrap();
    let db_path = dir.path().join("import_pinned_preserve.db");
    let db = Database::open(&db_path, &test_hex_key(1)).unwrap();
    let existing_id = db.insert("git status").unwrap().unwrap();
    assert!(db.toggle_item_pin(existing_id).unwrap());

    let summary = db.import_pinned_commands(&["git status"]).unwrap();
    assert_eq!(summary.already_pinned, 1);
    assert_eq!(summary.added, 0);
    assert_eq!(summary.promoted, 0);

    db.clear().unwrap();
    let items = db.get_recent(10, None).unwrap();
    assert_eq!(items.len(), 1);
    assert_eq!(items[0].id, existing_id);
    assert!(items[0].is_pinned);
}

#[test]
fn test_import_pinned_commands_rolls_back_the_whole_batch_on_failure() {
    let dir = tempdir().unwrap();
    let db_path = dir.path().join("import_pinned_atomic.db");
    let db = Database::open(&db_path, &test_hex_key(1)).unwrap();
    {
        let conn = db.lock_conn();
        conn.execute_batch(
            "CREATE TRIGGER fail_selected_history_import
             BEFORE INSERT ON clipboard_history
             WHEN NEW.content = 'reject this command'
             BEGIN
                 SELECT RAISE(ABORT, 'test import failure');
             END;",
        )
        .unwrap();
    }

    let result = db.import_pinned_commands(&["keep this command", "reject this command"]);
    assert!(result.is_err());
    assert!(db.get_recent(10, None).unwrap().is_empty());
}

#[test]
fn test_import_pinned_commands_rejects_oversized_batches_and_commands() {
    let dir = tempdir().unwrap();
    let db_path = dir.path().join("import_pinned_limits.db");
    let db = Database::open(&db_path, &test_hex_key(1)).unwrap();
    let too_many = vec!["command"; crate::shell_history::MAX_IMPORT_COMMANDS + 1];
    assert!(matches!(
        db.import_pinned_commands(&too_many),
        Err(PinnedImportError::TooManyCommands)
    ));

    let too_large = "x".repeat(crate::shell_history::MAX_COMMAND_BYTES + 1);
    assert!(matches!(
        db.import_pinned_commands(&[too_large.as_str()]),
        Err(PinnedImportError::CommandTooLarge)
    ));
}

#[test]
fn test_set_item_secret_does_not_mutate_pin_state() {
    let dir = tempdir().unwrap();
    let db_path = dir.path().join("secret_pin_decoupled.db");
    let db = Database::open(&db_path, &test_hex_key(1)).unwrap();

    let unpinned_id = db.insert("plain text").unwrap().unwrap();
    db.set_item_secret(unpinned_id, true).unwrap();
    let item = db.get_recent(10, None).unwrap().remove(0);
    assert_eq!(item.kind, ItemKind::Secret);
    assert!(!item.is_pinned, "marking as secret must not auto-pin");

    db.set_item_secret(unpinned_id, false).unwrap();
    let item = db.get_recent(10, None).unwrap().remove(0);
    assert_eq!(item.kind, ItemKind::Text);
    assert!(!item.is_pinned);

    assert!(db.toggle_item_pin(unpinned_id).unwrap());
    db.set_item_secret(unpinned_id, true).unwrap();
    let item = db.get_recent(10, None).unwrap().remove(0);
    assert_eq!(item.kind, ItemKind::Secret);
    assert!(item.is_pinned, "marking as secret must preserve pin state");

    db.set_item_secret(unpinned_id, false).unwrap();
    let item = db.get_recent(10, None).unwrap().remove(0);
    assert_eq!(item.kind, ItemKind::Text);
    assert!(
        item.is_pinned,
        "unmarking as secret must preserve pin state"
    );
}

#[test]
fn test_insert_manual_secret() {
    let dir = tempdir().unwrap();
    let db_path = dir.path().join("manual_secret.db");
    let db = Database::open(&db_path, &test_hex_key(1)).unwrap();

    let id = db
        .insert_manual_secret("s3cret", Some("VPN"), Some("user: admin"), true)
        .unwrap();
    let items = db.get_recent(10, None).unwrap();
    assert_eq!(items.len(), 1);
    assert_eq!(items[0].id, id);
    assert_eq!(items[0].kind, ItemKind::Secret);
    assert_eq!(items[0].label.as_deref(), Some("VPN"));
    assert_eq!(items[0].notes.as_deref(), Some("user: admin"));
    assert!(items[0].is_pinned);
}

#[test]
fn test_recopy_pinned_annotated_text_preserves_metadata() {
    let dir = tempdir().unwrap();
    let db_path = dir.path().join("recopy_text.db");
    let db = Database::open(&db_path, &test_hex_key(1)).unwrap();

    let id = db.insert("keep me").unwrap().unwrap();
    db.set_item_annotation(id, Some("Label"), Some("Notes"))
        .unwrap();
    assert!(db.toggle_item_pin(id).unwrap());

    db.insert("other").unwrap();
    let new_id = db.insert("keep me").unwrap().unwrap();
    assert_ne!(id, new_id);

    let items = db.get_recent(10, None).unwrap();
    let item = items.iter().find(|i| i.content == "keep me").unwrap();
    assert_eq!(item.id, new_id);
    assert_eq!(item.label.as_deref(), Some("Label"));
    assert_eq!(item.notes.as_deref(), Some("Notes"));
    assert!(item.is_pinned);
}

#[test]
fn test_recopy_pinned_annotated_secret_preserves_metadata() {
    let dir = tempdir().unwrap();
    let db_path = dir.path().join("recopy_secret.db");
    let db = Database::open(&db_path, &test_hex_key(1)).unwrap();

    let id = db.insert_secret("api-key").unwrap().unwrap();
    db.set_item_annotation(id, Some("API"), Some("prod"))
        .unwrap();
    assert!(db.toggle_item_pin(id).unwrap());

    db.insert("noise").unwrap();
    let new_id = db.insert_secret("api-key").unwrap().unwrap();
    assert_ne!(id, new_id);

    let items = db.get_recent(10, None).unwrap();
    let item = items
        .iter()
        .find(|i| i.kind == ItemKind::Secret && i.content == "api-key")
        .unwrap();
    assert_eq!(item.id, new_id);
    assert_eq!(item.label.as_deref(), Some("API"));
    assert_eq!(item.notes.as_deref(), Some("prod"));
    assert!(item.is_pinned);
}

#[test]
fn test_recopy_pinned_annotated_image_preserves_metadata() {
    let dir = tempdir().unwrap();
    let db_path = dir.path().join("recopy_image.db");
    let db = Database::open(&db_path, &test_hex_key(1)).unwrap();

    let png = vec![1_u8, 2, 3, 4];
    let id = db.insert_image(2, 2, &png).unwrap().unwrap();
    db.set_item_annotation(id, Some("Shot"), Some("before"))
        .unwrap();
    assert!(db.toggle_item_pin(id).unwrap());

    db.insert("noise").unwrap();
    let new_id = db.insert_image(2, 2, &png).unwrap().unwrap();
    assert_ne!(id, new_id);

    let items = db.get_recent(10, None).unwrap();
    let item = items.iter().find(|i| i.kind == ItemKind::Image).unwrap();
    assert_eq!(item.id, new_id);
    assert_eq!(item.label.as_deref(), Some("Shot"));
    assert_eq!(item.notes.as_deref(), Some("before"));
    assert!(item.is_pinned);
}

#[test]
fn test_insert_manual_secret_merges_older_duplicate_metadata() {
    let dir = tempdir().unwrap();
    let db_path = dir.path().join("manual_merge.db");
    let db = Database::open(&db_path, &test_hex_key(1)).unwrap();

    let id = db.insert_secret("dup-secret").unwrap().unwrap();
    db.set_item_annotation(id, Some("Old"), Some("keep"))
        .unwrap();
    assert!(db.toggle_item_pin(id).unwrap());
    db.insert("noise").unwrap();

    let new_id = db
        .insert_manual_secret("dup-secret", Some("New"), None, false)
        .unwrap();
    assert_ne!(id, new_id);

    let items = db.get_recent(10, None).unwrap();
    let item = items
        .iter()
        .find(|i| i.kind == ItemKind::Secret && i.content == "dup-secret")
        .unwrap();
    assert_eq!(item.id, new_id);
    assert_eq!(item.label.as_deref(), Some("New"));
    assert_eq!(item.notes.as_deref(), Some("keep"));
    assert!(item.is_pinned);
}

#[test]
fn test_export_backup_creates_encrypted_restoreable_copy() {
    let dir = tempdir().unwrap();
    let db_path = dir.path().join("source.db");
    let backup_path = dir.path().join("backup.db");
    let key = test_hex_key(42);
    let db = Database::open(&db_path, &key).unwrap();

    db.insert("hello").unwrap();
    db.insert_secret("top-secret").unwrap();
    db.export_backup(&backup_path, &key).unwrap();

    let backup_db = Database::open(&backup_path, &key).unwrap();
    let items = backup_db.get_recent(10, None).unwrap();
    assert_eq!(items.len(), 2);
    assert!(items.iter().any(|i| i.content == "hello"));
    assert!(items
        .iter()
        .any(|i| i.kind == ItemKind::Secret && i.content == "top-secret"));

    let wrong_key = test_hex_key(43);
    assert!(Database::open(&backup_path, &wrong_key).is_err());
}

#[test]
fn test_validate_backup_file() {
    let dir = tempdir().unwrap();
    let db_path = dir.path().join("source.db");
    let backup_path = dir.path().join("backup.db");
    let key = test_hex_key(42);
    let db = Database::open(&db_path, &key).unwrap();
    db.insert("hello").unwrap();
    db.export_backup(&backup_path, &key).unwrap();

    Database::validate_backup_file(&backup_path, &key).unwrap();

    let wrong_key = test_hex_key(99);
    assert!(Database::validate_backup_file(&backup_path, &wrong_key).is_err());

    let not_a_db = dir.path().join("notadb.db");
    std::fs::write(&not_a_db, b"not a database").unwrap();
    assert!(Database::validate_backup_file(&not_a_db, &key).is_err());
}

#[test]
fn test_unified_skip_capture_target_text_and_image() {
    let dir = tempdir().unwrap();
    let db_path = dir.path().join("skip_capture_test.db");
    let db = Database::open(&db_path, &test_hex_key(77)).unwrap();

    // Text skip matches once and does not match image or different text
    db.skip_next_capture(SkipCaptureTarget::Text(zeroize::Zeroizing::new(
        "secret-payload".to_string(),
    )));
    assert!(!db.take_if_skipped(&SkipCaptureCandidate::Text("other")));
    assert!(!db.take_if_skipped(&SkipCaptureCandidate::Image(12345)));
    assert!(db.take_if_skipped(&SkipCaptureCandidate::Text("secret-payload")));
    // Consumed after match
    assert!(!db.take_if_skipped(&SkipCaptureCandidate::Text("secret-payload")));

    // Image skip matches once and overwrites any previous pending text skip
    db.skip_next_capture(SkipCaptureTarget::Text(zeroize::Zeroizing::new(
        "stale".to_string(),
    )));
    db.skip_next_capture(SkipCaptureTarget::Image(987_654_321));
    assert!(!db.take_if_skipped(&SkipCaptureCandidate::Text("stale")));
    assert!(!db.take_if_skipped(&SkipCaptureCandidate::Image(111)));
    assert!(db.take_if_skipped(&SkipCaptureCandidate::Image(987_654_321)));
    assert!(!db.take_if_skipped(&SkipCaptureCandidate::Image(987_654_321)));

    // clear_skip_capture clears any pending target
    db.skip_next_capture(SkipCaptureTarget::Image(42));
    db.clear_skip_capture();
    assert!(!db.take_if_skipped(&SkipCaptureCandidate::Image(42)));
}

#[test]
fn test_insert_files_dedup_backup_and_no_secret_toggle() {
    let dir = tempdir().unwrap();
    let db_path = dir.path().join("files_test.db");
    let backup_path = dir.path().join("files_backup.db");
    let key = test_hex_key(88);
    let db = Database::open(&db_path, &key).unwrap();

    let urls = vec![
        "file:///Users/alice/report.pdf".to_string(),
        "file:///Users/alice/docs/".to_string(),
        "file:///Users/alice/report.pdf".to_string(),
    ];
    let serialized = crate::files::serialize_file_urls(&urls).unwrap();

    // Invalid payload is rejected
    assert_eq!(db.insert_files("not-json").unwrap(), None);

    // First insert succeeds
    let id1 = db.insert_files(&serialized).unwrap().expect("inserted");
    // Consecutive duplicate is skipped
    assert_eq!(db.insert_files(&serialized).unwrap(), None);

    // Annotate, pin, and verify set_item_secret cannot reclassify Files as Secret
    db.set_item_annotation(id1, Some("Release Bundle"), Some("v1"))
        .unwrap();
    db.toggle_item_pin(id1).unwrap();
    db.set_item_secret(id1, true).unwrap();

    let items = db.get_recent(10, None).unwrap();
    assert_eq!(items.len(), 1);
    assert_eq!(items[0].kind, ItemKind::Files);
    assert!(items[0].is_pinned);
    assert_eq!(items[0].label.as_deref(), Some("Release Bundle"));

    // Intervening text item followed by re-copying the same file list promotes & preserves metadata
    db.insert("ordinary text").unwrap();
    let id2 = db.insert_files(&serialized).unwrap().expect("promoted");
    assert!(id2 > id1);

    // Backup and reopen preserves ItemKind::Files, order, and duplicates
    db.export_backup(&backup_path, &key).unwrap();
    let restored = Database::open(&backup_path, &key).unwrap();
    let restored_items = restored.get_recent(10, None).unwrap();
    assert_eq!(restored_items[0].kind, ItemKind::Files);
    assert!(restored_items[0].is_pinned);
    assert_eq!(restored_items[0].label.as_deref(), Some("Release Bundle"));
    let refs = restored_items[0].file_refs();
    assert_eq!(refs.len(), 3);
    assert_eq!(refs[0].display_name, "report.pdf");
    assert!(!refs[0].is_dir_hint);
    assert_eq!(refs[1].display_name, "docs");
    assert!(refs[1].is_dir_hint);
    assert_eq!(refs[2].url, refs[0].url);
}

#[test]
fn test_files_search_matches_decoded_filenames_and_ignores_hidden_paths() {
    let dir = tempdir().unwrap();
    let db = Database::open(&dir.path().join("files_search.db"), &test_hex_key(89)).unwrap();

    let urls = vec!["file:///Users/alice/Private/My%20Report%20caf%C3%A9.pdf".to_string()];
    let serialized = crate::files::serialize_file_urls(&urls).unwrap();
    let id = db.insert_files(&serialized).unwrap().expect("inserted");
    db.set_item_annotation(id, Some("Q4 Deck"), Some("finance"))
        .unwrap();

    // Decoded spaces and Unicode filenames match
    assert_eq!(db.get_recent(10, Some("My Report")).unwrap().len(), 1);
    assert_eq!(db.get_recent(10, Some("café")).unwrap().len(), 1);
    // Annotations still match
    assert_eq!(db.get_recent(10, Some("Q4 Deck")).unwrap().len(), 1);
    assert_eq!(db.get_recent(10, Some("finance")).unwrap().len(), 1);
    // JSON boilerplate and hidden parent directory names do NOT match
    assert!(db.get_recent(10, Some("files")).unwrap().is_empty());
    assert!(db.get_recent(10, Some("Users")).unwrap().is_empty());
    assert!(db.get_recent(10, Some("alice")).unwrap().is_empty());
    assert!(db.get_recent(10, Some("Private")).unwrap().is_empty());
}

#[test]
fn test_insert_with_excel_persists_and_roundtrips_backup() {
    let dir = tempdir().unwrap();
    let db_path = dir.path().join("excel_test.db");
    let backup_path = dir.path().join("excel_backup.db");
    let key = test_hex_key(91);
    let db = Database::open(&db_path, &key).unwrap();

    db.insert_with_excel("100\n200\n300", true).unwrap();
    db.insert("plain text").unwrap();

    let items = db.get_recent(10, None).unwrap();
    assert_eq!(items.len(), 2);
    assert!(!items[0].is_excel);
    assert!(items[1].is_excel);

    db.export_backup(&backup_path, &key).unwrap();
    let restored = Database::open(&backup_path, &key).unwrap();
    let restored_items = restored.get_recent(10, None).unwrap();
    assert!(!restored_items[0].is_excel);
    assert!(restored_items[1].is_excel);
}

#[test]
fn test_newest_stackable_item_id_skips_files() {
    let dir = tempdir().unwrap();
    let db_path = dir.path().join("newest_stackable.db");
    let key = test_hex_key(92);
    let db = Database::open(&db_path, &key).unwrap();

    assert_eq!(db.newest_stackable_item_id().unwrap(), None);

    let text_id = db.insert("hello").unwrap().unwrap();
    assert_eq!(db.newest_stackable_item_id().unwrap(), Some(text_id));

    let payload = crate::files::serialize_file_urls(&["file:///tmp/demo.txt".to_string()]).unwrap();
    let _files_id = db.insert_files(&payload).unwrap().unwrap();
    // Files entries cannot participate in Paste Next, so the newest stackable ID stays `text_id`.
    assert_eq!(db.newest_stackable_item_id().unwrap(), Some(text_id));

    let newer_text_id = db.insert("world").unwrap().unwrap();
    assert_eq!(db.newest_stackable_item_id().unwrap(), Some(newer_text_id));
}

#[test]
fn test_schema_migration_adds_image_index_columns_and_marks_images_pending() {
    let dir = tempdir().unwrap();
    let db_path = dir.path().join("image_index_migration.db");
    let key = test_hex_key(1);

    {
        let conn = Connection::open(&db_path).unwrap();
        conn.pragma_update(None, "key", &key).unwrap();
        conn.execute_batch(
            "CREATE TABLE clipboard_history (
                id INTEGER PRIMARY KEY AUTOINCREMENT,
                kind TEXT NOT NULL DEFAULT 'text',
                content TEXT NOT NULL,
                image_data BLOB,
                width INTEGER,
                height INTEGER,
                created_at TEXT NOT NULL
            );
            CREATE TABLE app_settings (key TEXT PRIMARY KEY, value TEXT NOT NULL);
            INSERT INTO clipboard_history (kind, content, image_data, width, height, created_at)
            VALUES ('image', '[Image 1x1]', X'89504E47', 1, 1, '2026-01-01 00:00:00');",
        )
        .unwrap();
    }

    let db = Database::open(&db_path, &key).unwrap();
    let items = db.get_recent(10, None).unwrap();
    assert_eq!(items.len(), 1);
    assert_eq!(items[0].ocr_text, None);
    assert_eq!(items[0].qr_payloads, Vec::<String>::new());

    // Existing images default to index_version 0, so they are candidates for backfill.
    assert!(db
        .next_image_to_index(IMAGE_INDEX_VERSION, true, true, 0)
        .unwrap()
        .is_some());
}

#[test]
fn test_image_index_roundtrip_and_search() {
    let dir = tempdir().unwrap();
    let db_path = dir.path().join("image_index_roundtrip.db");
    let db = Database::open(&db_path, &test_hex_key(1)).unwrap();

    let id = db
        .insert_image(2, 2, &[0x89, b'P', b'N', b'G', 1])
        .unwrap()
        .unwrap();
    let payloads = vec![
        "https://example.com/ticket/42".to_string(),
        "Hello QR".to_string(),
    ];
    db.set_image_index(
        id,
        Some("Invoice total 42 EUR"),
        &payloads,
        INDEX_STATE_QR_SETTLED | INDEX_STATE_OCR_SETTLED,
        IMAGE_INDEX_VERSION,
    )
    .unwrap();

    let item = db.get_item(id).unwrap().expect("image should exist");
    assert_eq!(item.ocr_text.as_deref(), Some("Invoice total 42 EUR"));
    assert_eq!(item.qr_payloads, payloads);

    let ocr_match = db.get_recent(10, Some("invoice total")).unwrap();
    assert_eq!(ocr_match.len(), 1);
    assert_eq!(ocr_match[0].id, id);

    let qr_match = db.get_recent(10, Some("hello qr")).unwrap();
    assert_eq!(qr_match.len(), 1);
    assert_eq!(qr_match[0].id, id);

    let since = db.get_since_id(0, 10).unwrap();
    assert_eq!(since.len(), 1);
    assert_eq!(since[0].ocr_text.as_deref(), Some("Invoice total 42 EUR"));
    assert_eq!(since[0].qr_payloads.len(), 2);

    assert!(db.get_item(999).unwrap().is_none());
}

#[test]
fn test_image_dedupe_carries_derived_index() {
    let dir = tempdir().unwrap();
    let db_path = dir.path().join("image_index_dedupe.db");
    let db = Database::open(&db_path, &test_hex_key(1)).unwrap();

    let png_a = vec![0x89, b'P', b'N', b'G', 1];
    let png_b = vec![0x89, b'P', b'N', b'G', 2];
    let first = db.insert_image(2, 2, &png_a).unwrap().unwrap();
    db.set_image_index(
        first,
        Some("carried OCR"),
        &["carried QR".to_string()],
        INDEX_STATE_QR_SETTLED | INDEX_STATE_OCR_SETTLED,
        IMAGE_INDEX_VERSION,
    )
    .unwrap();

    // Intervene with a different image, then re-copy the first to force promotion.
    db.insert_image(2, 2, &png_b).unwrap().unwrap();
    let promoted = db.insert_image(2, 2, &png_a).unwrap().unwrap();
    assert_ne!(promoted, first);

    let item = db.get_item(promoted).unwrap().unwrap();
    assert_eq!(item.ocr_text.as_deref(), Some("carried OCR"));
    assert_eq!(item.qr_payloads, vec!["carried QR".to_string()]);

    let conn = db.lock_conn();
    let (state, version): (i64, i64) = conn
        .query_row(
            "SELECT index_state, index_version FROM clipboard_history WHERE id = ?1",
            params![promoted],
            |row| Ok((row.get(0)?, row.get(1)?)),
        )
        .unwrap();
    assert_eq!(
        state,
        INDEX_STATE_QR_SETTLED | INDEX_STATE_OCR_SETTLED,
        "dedupe must preserve settled engine bits"
    );
    assert_eq!(version, IMAGE_INDEX_VERSION);
}

#[test]
fn test_prune_counts_derived_image_text() {
    let dir = tempdir().unwrap();
    let db_path = dir.path().join("image_index_prune.db");
    let db = Database::open(&db_path, &test_hex_key(1)).unwrap();

    let older = db
        .insert_image(1, 1, &[0x89, b'P', b'N', b'G', 1])
        .unwrap()
        .unwrap();
    let large_ocr = "x".repeat(200);
    db.set_image_index(
        older,
        Some(&large_ocr),
        &[],
        INDEX_STATE_OCR_SETTLED,
        IMAGE_INDEX_VERSION,
    )
    .unwrap();
    assert!(db.derived_bytes_total().unwrap() >= 200);
    let newer = db
        .insert_image(1, 1, &[0x89, b'P', b'N', b'G', 2])
        .unwrap()
        .unwrap();

    // Budget fits the newer image but not the older image plus its derived OCR text.
    let deleted = db.prune_by_size(128).unwrap();
    assert_eq!(deleted, 1);
    let items = db.get_recent(10, None).unwrap();
    assert_eq!(items.len(), 1);
    assert_eq!(items[0].id, newer);
}

#[test]
fn test_next_image_to_index_engine_bits_windows_and_failures() {
    let dir = tempdir().unwrap();
    let db_path = dir.path().join("image_index_scheduler.db");
    let db = Database::open(&db_path, &test_hex_key(1)).unwrap();

    let oldest = db.insert_image(1, 1, &[1]).unwrap().unwrap();
    let middle = db.insert_image(1, 1, &[2]).unwrap().unwrap();
    let newest = db.insert_image(1, 1, &[3]).unwrap().unwrap();

    // Newest-first.
    assert_eq!(
        db.next_image_to_index(IMAGE_INDEX_VERSION, true, false, 0)
            .unwrap(),
        Some(newest)
    );

    db.set_image_index(
        newest,
        None,
        &[],
        INDEX_STATE_QR_SETTLED,
        IMAGE_INDEX_VERSION,
    )
    .unwrap();
    assert_eq!(
        db.next_image_to_index(IMAGE_INDEX_VERSION, true, false, 0)
            .unwrap(),
        Some(middle)
    );

    // Settle all rows for QR only.
    for id in [middle, oldest] {
        db.set_image_index(id, None, &[], INDEX_STATE_QR_SETTLED, IMAGE_INDEX_VERSION)
            .unwrap();
    }
    assert_eq!(
        db.next_image_to_index(IMAGE_INDEX_VERSION, true, false, 0)
            .unwrap(),
        None
    );

    // Enabling OCR re-queues rows without a version bump.
    assert_eq!(
        db.next_image_to_index(IMAGE_INDEX_VERSION, true, true, 0)
            .unwrap(),
        Some(newest)
    );
    assert!(db
        .has_pending_image_index(IMAGE_INDEX_VERSION, true, true, 0)
        .unwrap());

    // Settle OCR for the newest two; the newest-N window hides the oldest pending row.
    for id in [newest, middle] {
        db.set_image_index(id, None, &[], INDEX_STATE_OCR_SETTLED, IMAGE_INDEX_VERSION)
            .unwrap();
    }
    assert_eq!(
        db.next_image_to_index(IMAGE_INDEX_VERSION, true, true, 2)
            .unwrap(),
        None
    );
    assert!(!db
        .has_pending_image_index(IMAGE_INDEX_VERSION, true, true, 2)
        .unwrap());
    assert_eq!(
        db.next_image_to_index(IMAGE_INDEX_VERSION, true, true, 0)
            .unwrap(),
        Some(oldest)
    );

    // Bounded failures stop automatic retries.
    for _ in 0..MAX_INDEX_FAILURES {
        db.record_index_failure(oldest, IMAGE_INDEX_VERSION)
            .unwrap();
    }
    assert_eq!(
        db.next_image_to_index(IMAGE_INDEX_VERSION, true, true, 0)
            .unwrap(),
        None
    );
    assert!(!db
        .has_pending_image_index(IMAGE_INDEX_VERSION, true, true, 0)
        .unwrap());

    // A version bump re-queues even failed rows (verify `oldest` is actually selected).
    let next_version = IMAGE_INDEX_VERSION + 1;
    assert_eq!(
        db.next_image_to_index(next_version, true, true, 0).unwrap(),
        Some(newest)
    );
    for id in [newest, middle] {
        db.set_image_index(
            id,
            None,
            &[],
            INDEX_STATE_QR_SETTLED | INDEX_STATE_OCR_SETTLED,
            next_version,
        )
        .unwrap();
    }
    assert!(db
        .has_pending_image_index(next_version, true, true, 0)
        .unwrap());
    assert_eq!(
        db.next_image_to_index(next_version, true, true, 0).unwrap(),
        Some(oldest)
    );
}

#[test]
fn test_record_index_failure_caps_fresh_and_version_bumped_rows() {
    let dir = tempdir().unwrap();
    let db_path = dir.path().join("image_index_failure_caps.db");
    let db = Database::open(&db_path, &test_hex_key(1)).unwrap();

    // A brand-new (index_version = 0) row must stop retrying after MAX_INDEX_FAILURES.
    let corrupt = db.insert_image(1, 1, &[4]).unwrap().unwrap();
    for attempt in 1..=MAX_INDEX_FAILURES {
        assert_eq!(
            db.next_image_to_index(IMAGE_INDEX_VERSION, true, true, 0)
                .unwrap(),
            Some(corrupt)
        );
        db.record_index_failure(corrupt, IMAGE_INDEX_VERSION)
            .unwrap();
        let expected = (attempt < MAX_INDEX_FAILURES).then_some(corrupt);
        assert_eq!(
            db.next_image_to_index(IMAGE_INDEX_VERSION, true, true, 0)
                .unwrap(),
            expected
        );
    }
    assert!(!db
        .has_pending_image_index(IMAGE_INDEX_VERSION, true, true, 0)
        .unwrap());

    // A version bump re-queues the failed row with a fresh retry budget and then stops again.
    let next_version = IMAGE_INDEX_VERSION + 1;
    assert!(db
        .has_pending_image_index(next_version, true, true, 0)
        .unwrap());
    assert_eq!(
        db.next_image_to_index(next_version, true, true, 0).unwrap(),
        Some(corrupt)
    );
    for attempt in 1..=MAX_INDEX_FAILURES {
        db.record_index_failure(corrupt, next_version).unwrap();
        let expected = (attempt < MAX_INDEX_FAILURES).then_some(corrupt);
        assert_eq!(
            db.next_image_to_index(next_version, true, true, 0).unwrap(),
            expected
        );
    }
    assert!(!db
        .has_pending_image_index(next_version, true, true, 0)
        .unwrap());
}

#[test]
fn test_set_image_index_after_failure_preserves_prior_data_and_counts_failures() {
    let dir = tempdir().unwrap();
    let db_path = dir.path().join("image_index_partial_failure.db");
    let db = Database::open(&db_path, &test_hex_key(1)).unwrap();

    let id = db.insert_image(1, 1, &[10, 20, 30]).unwrap().unwrap();
    // Seed prior OCR data at the current version.
    db.set_image_index(
        id,
        Some("prior OCR"),
        &[],
        INDEX_STATE_OCR_SETTLED,
        IMAGE_INDEX_VERSION,
    )
    .unwrap();

    // Partial failure: QR succeeds while OCR fails. Only the QR bit is settled, so prior OCR
    // data must be preserved, QR data written, state OR-ed, and index_failures incremented.
    db.set_image_index_after_failure(
        id,
        Some("should not overwrite"),
        &["https://example.com/qr".to_string()],
        INDEX_STATE_QR_SETTLED,
        IMAGE_INDEX_VERSION,
    )
    .unwrap();

    let item = db.get_item(id).unwrap().unwrap();
    assert_eq!(item.ocr_text.as_deref(), Some("prior OCR"));
    assert_eq!(item.qr_payloads, vec!["https://example.com/qr".to_string()]);
    let (state, version, failures): (i64, i64, i64) = db
        .lock_conn()
        .query_row(
            "SELECT index_state, index_version, index_failures FROM clipboard_history WHERE id = ?1",
            params![id],
            |row| Ok((row.get(0)?, row.get(1)?, row.get(2)?)),
        )
        .unwrap();
    assert_eq!(state, INDEX_STATE_OCR_SETTLED | INDEX_STATE_QR_SETTLED);
    assert_eq!(version, IMAGE_INDEX_VERSION);
    assert_eq!(failures, 1);

    // Exhaust retries at the current version, then hit a partial failure after a version bump:
    // index_failures must reset to 1 for the new version instead of carrying over >= MAX.
    for _ in 0..MAX_INDEX_FAILURES {
        db.record_index_failure(id, IMAGE_INDEX_VERSION).unwrap();
    }
    let next_version = IMAGE_INDEX_VERSION + 1;
    db.set_image_index_after_failure(
        id,
        None,
        &["https://example.com/qr-v2".to_string()],
        INDEX_STATE_QR_SETTLED,
        next_version,
    )
    .unwrap();

    let updated = db.get_item(id).unwrap().unwrap();
    assert_eq!(updated.ocr_text.as_deref(), Some("prior OCR"));
    assert_eq!(
        updated.qr_payloads,
        vec!["https://example.com/qr-v2".to_string()]
    );
    let (state, version, failures): (i64, i64, i64) = db
        .lock_conn()
        .query_row(
            "SELECT index_state, index_version, index_failures FROM clipboard_history WHERE id = ?1",
            params![id],
            |row| Ok((row.get(0)?, row.get(1)?, row.get(2)?)),
        )
        .unwrap();
    assert_eq!(state, INDEX_STATE_QR_SETTLED);
    assert_eq!(version, next_version);
    assert_eq!(failures, 1);
    assert_eq!(
        db.next_image_to_index(next_version, true, true, 0).unwrap(),
        Some(id)
    );
}

#[test]
fn test_clear_forget_and_reset_image_index() {
    let dir = tempdir().unwrap();
    let db_path = dir.path().join("image_index_clear.db");
    let db = Database::open(&db_path, &test_hex_key(1)).unwrap();

    let id = db.insert_image(1, 1, &[7, 8, 9]).unwrap().unwrap();
    // Only QR is settled; OCR is still unsettled. Forgetting text must mark both engines settled
    // at IMAGE_INDEX_VERSION so background indexing does not immediately re-populate the row.
    db.set_image_index(
        id,
        None,
        &["https://example.com".to_string()],
        INDEX_STATE_QR_SETTLED,
        IMAGE_INDEX_VERSION,
    )
    .unwrap();

    db.forget_image_text(id).unwrap();
    let forgotten = db.get_item(id).unwrap().unwrap();
    assert_eq!(forgotten.ocr_text, None);
    assert_eq!(forgotten.qr_payloads, Vec::<String>::new());
    assert_eq!(
        db.next_image_to_index(IMAGE_INDEX_VERSION, true, true, 0)
            .unwrap(),
        None
    );

    db.set_image_index(
        id,
        Some("again"),
        &["qr".to_string()],
        INDEX_STATE_QR_SETTLED | INDEX_STATE_OCR_SETTLED,
        IMAGE_INDEX_VERSION,
    )
    .unwrap();
    db.reset_image_index(id).unwrap();
    assert_eq!(
        db.next_image_to_index(IMAGE_INDEX_VERSION, true, true, 0)
            .unwrap(),
        Some(id)
    );

    db.set_image_index(
        id,
        Some("again"),
        &["qr".to_string()],
        INDEX_STATE_QR_SETTLED | INDEX_STATE_OCR_SETTLED,
        IMAGE_INDEX_VERSION,
    )
    .unwrap();
    assert_eq!(db.clear_image_index().unwrap(), 1);
    let cleared = db.get_item(id).unwrap().unwrap();
    assert_eq!(cleared.ocr_text, None);
    assert_eq!(cleared.qr_payloads, Vec::<String>::new());
    assert_eq!(
        db.next_image_to_index(IMAGE_INDEX_VERSION, true, true, 0)
            .unwrap(),
        Some(id)
    );
}

#[test]
fn test_clipboard_item_debug_redacts_secret_and_derived_text() {
    let secret = ClipboardItem {
        id: 1,
        ocr_text: Some("sensitive ocr text".to_string()),
        ocr_looks_secret: true,
        qr_payloads: vec!["https://private.example/token".to_string()],
        ..crate::test_support::item(ItemKind::Secret, "super-secret-password-value")
    };
    let rendered = format!("{secret:?}");
    assert!(!rendered.contains("super-secret-password-value"));
    assert!(!rendered.contains("sensitive ocr text"));
    assert!(!rendered.contains("private.example/token"));
    assert!(rendered.contains("[redacted]"));
}

fn slack() -> crate::platform::SourceApp {
    crate::platform::SourceApp {
        name: "Slack".to_string(),
        id: "com.tinyspeck.slackmacgap".to_string(),
    }
}

fn firefox() -> crate::platform::SourceApp {
    crate::platform::SourceApp {
        name: "Firefox".to_string(),
        id: "org.mozilla.firefox".to_string(),
    }
}

#[test]
fn test_source_app_roundtrip_and_search() {
    let dir = tempdir().unwrap();
    let db_path = dir.path().join("source_app_roundtrip.db");
    let db = Database::open(&db_path, &test_hex_key(2)).unwrap();

    let id = db
        .insert_with_excel_source("deploy to prod", false, Some(&slack()), None)
        .unwrap()
        .unwrap();

    let item = db.get_item(id).unwrap().expect("item should exist");
    assert_eq!(item.source_app.as_deref(), Some("Slack"));
    assert_eq!(
        item.source_app_id.as_deref(),
        Some("com.tinyspeck.slackmacgap")
    );

    // Source app is searchable like a label.
    let matches = db.get_recent(10, Some("slack")).unwrap();
    assert_eq!(matches.len(), 1);
    assert_eq!(matches[0].id, id);
    let by_id = db.get_recent(10, Some("TINYSPECK")).unwrap();
    assert_eq!(by_id.len(), 1);

    // Non-matching query still works via content.
    assert_eq!(db.get_recent(10, Some("deploy")).unwrap().len(), 1);
    assert!(db.get_recent(10, Some("chrome")).unwrap().is_empty());
}

#[test]
fn test_source_app_latest_wins_on_text_promotion() {
    let dir = tempdir().unwrap();
    let db_path = dir.path().join("source_app_latest_text.db");
    let db = Database::open(&db_path, &test_hex_key(3)).unwrap();

    let first = db
        .insert_with_excel_source("same content", false, Some(&slack()), None)
        .unwrap()
        .unwrap();
    db.insert("unrelated").unwrap().unwrap();
    // Re-copy the same text from another app: the promoted row gets the latest source.
    let promoted = db
        .insert_with_excel_source("same content", false, Some(&firefox()), None)
        .unwrap()
        .unwrap();
    assert_ne!(promoted, first);

    let item = db.get_item(promoted).unwrap().unwrap();
    assert_eq!(item.source_app.as_deref(), Some("Firefox"));
    assert_eq!(item.source_app_id.as_deref(), Some("org.mozilla.firefox"));
}

#[test]
fn test_formatted_text_roundtrip_and_badge_flag() {
    let dir = tempdir().unwrap();
    let db_path = dir.path().join("formatted_roundtrip.db");
    let db = Database::open(&db_path, &test_hex_key(6)).unwrap();

    let formats = crate::platform::ClipboardFormats {
        rtf: Some(br"{\rtf1\ansi styled text}".to_vec()),
        html: Some(b"<html><body><b>styled text</b></body></html>".to_vec()),
    };
    let id = db
        .insert_with_excel_source("styled text", false, None, Some(&formats))
        .unwrap()
        .unwrap();

    let item = db.get_item(id).unwrap().expect("item should exist");
    assert!(item.has_formatted_text);

    let fetched = db
        .formatted_text_for_item(id)
        .unwrap()
        .expect("formats should exist");
    assert_eq!(fetched, formats);

    // Items inserted without formats fetch None and carry no badge.
    let plain_id = db.insert("plain no formats").unwrap().unwrap();
    let plain = db.get_item(plain_id).unwrap().unwrap();
    assert!(!plain.has_formatted_text);
    assert!(db.formatted_text_for_item(plain_id).unwrap().is_none());
    assert!(db.formatted_text_for_item(999_999).unwrap().is_none());
}

#[test]
fn test_formatted_text_dropped_for_secret_classified_items() {
    let dir = tempdir().unwrap();
    let db_path = dir.path().join("formatted_secret_drop.db");
    let db = Database::open(&db_path, &test_hex_key(7)).unwrap();

    // Dynamically built so secret scanners do not flag a literal fixture.
    let secret_like = ["AKIA", "IOSFODNN7EXAMPLE"].concat();
    let formats = crate::platform::ClipboardFormats {
        rtf: Some(br"{\rtf1\ansi hidden}".to_vec()),
        html: Some(b"<p>hidden</p>".to_vec()),
    };
    let id = db
        .insert_with_excel_source(&secret_like, false, None, Some(&formats))
        .unwrap()
        .unwrap();

    let item = db.get_item(id).unwrap().expect("item should exist");
    assert_eq!(item.kind, ItemKind::Secret);
    assert!(!item.has_formatted_text);
    assert!(db.formatted_text_for_item(id).unwrap().is_none());
}

#[test]
fn test_formatted_text_promotion_replaces_formats() {
    let dir = tempdir().unwrap();
    let db_path = dir.path().join("formatted_promotion.db");
    let db = Database::open(&db_path, &test_hex_key(8)).unwrap();

    let first_formats = crate::platform::ClipboardFormats {
        rtf: Some(br"{\rtf1 v1}".to_vec()),
        html: None,
    };
    let first = db
        .insert_with_excel_source("versioned clip", false, None, Some(&first_formats))
        .unwrap()
        .unwrap();
    db.insert("unrelated filler").unwrap().unwrap();

    let second_formats = crate::platform::ClipboardFormats {
        rtf: None,
        html: Some(b"<p>v2</p>".to_vec()),
    };
    let promoted = db
        .insert_with_excel_source("versioned clip", false, None, Some(&second_formats))
        .unwrap()
        .unwrap();
    assert_ne!(promoted, first);

    let item = db.get_item(promoted).unwrap().unwrap();
    assert!(item.has_formatted_text);
    assert_eq!(
        db.formatted_text_for_item(promoted).unwrap().unwrap(),
        second_formats
    );
    // The old row was deleted by promotion, formats and all.
    assert!(db.get_item(first).unwrap().is_none());
}

#[test]
fn test_schema_migration_adds_formatted_text_columns() {
    let dir = tempdir().unwrap();
    let db_path = dir.path().join("formatted_migration.db");
    let key = test_hex_key(9);

    {
        let conn = Connection::open(&db_path).unwrap();
        conn.pragma_update(None, "key", &key).unwrap();
        conn.execute_batch(
            "CREATE TABLE clipboard_history (
                id INTEGER PRIMARY KEY AUTOINCREMENT,
                kind TEXT NOT NULL DEFAULT 'text',
                content TEXT NOT NULL,
                image_data BLOB,
                width INTEGER,
                height INTEGER,
                created_at TEXT NOT NULL
            );
            CREATE TABLE app_settings (key TEXT PRIMARY KEY, value TEXT NOT NULL);
            INSERT INTO clipboard_history (kind, content, created_at) VALUES ('text', 'legacy', '2026-01-01 00:00:00');",
        )
        .unwrap();
    }

    let db = Database::open(&db_path, &key).unwrap();
    let items = db.get_recent(10, None).unwrap();
    assert_eq!(items.len(), 1);
    assert!(!items[0].has_formatted_text);
    assert!(db.formatted_text_for_item(items[0].id).unwrap().is_none());
}

#[test]
fn test_marking_item_secret_clears_formatted_text_blobs() {
    let dir = tempdir().unwrap();
    let db_path = dir.path().join("formatted_mark_secret.db");
    let db = Database::open(&db_path, &test_hex_key(10)).unwrap();

    let formats = crate::platform::ClipboardFormats {
        rtf: Some(br"{\rtf1\ansi styled}".to_vec()),
        html: Some(b"<a href=\"https://internal.example\">styled</a>".to_vec()),
    };
    let id = db
        .insert_with_excel_source("ordinary text", false, None, Some(&formats))
        .unwrap()
        .unwrap();
    assert!(db.get_item(id).unwrap().unwrap().has_formatted_text);
    assert!(db.formatted_text_for_item(id).unwrap().is_some());

    db.set_item_secret(id, true).unwrap();
    let masked = db.get_item(id).unwrap().unwrap();
    assert_eq!(masked.kind, ItemKind::Secret);
    assert!(!masked.has_formatted_text);
    assert!(db.formatted_text_for_item(id).unwrap().is_none());

    // Unmarking back to text leaves the wiped blobs permanently cleared.
    db.set_item_secret(id, false).unwrap();
    let unmarked = db.get_item(id).unwrap().unwrap();
    assert_eq!(unmarked.kind, ItemKind::Text);
    assert!(!unmarked.has_formatted_text);
    assert!(db.formatted_text_for_item(id).unwrap().is_none());
}

#[test]
fn test_formatted_text_blobs_count_toward_unpinned_budget_and_pruning() {
    let dir = tempdir().unwrap();
    let db_path = dir.path().join("formatted_budget.db");
    let db = Database::open(&db_path, &test_hex_key(11)).unwrap();

    let rtf_blob = {
        let mut v = br"{\rtf1 ".to_vec();
        v.resize(1_000, b'a');
        v.push(b'}');
        v
    };
    let html_blob = vec![b'h'; 1_000];
    let formats = crate::platform::ClipboardFormats {
        rtf: Some(rtf_blob.clone()),
        html: Some(html_blob.clone()),
    };

    // Budget fits one ~2 KiB formatted item, not two.
    db.set_max_db_bytes(3_000);
    let first = db
        .insert_with_excel_source("clip-one", false, None, Some(&formats))
        .unwrap()
        .unwrap();
    let expected_first_bytes = u64::try_from(8 + rtf_blob.len() + html_blob.len()).unwrap();
    assert_eq!(db.unpinned_bytes_total().unwrap(), expected_first_bytes);

    let second = db
        .insert_with_excel_source("clip-two", false, None, Some(&formats))
        .unwrap()
        .unwrap();
    assert!(db.get_item(first).unwrap().is_none());
    assert!(db.get_item(second).unwrap().is_some());
    assert_eq!(db.unpinned_bytes_total().unwrap(), expected_first_bytes);
}

#[test]
fn test_delete_with_snapshot_undo_preserves_formatted_text() {
    let dir = tempdir().unwrap();
    let db_path = dir.path().join("formatted_delete_undo.db");
    let db = Database::open(&db_path, &test_hex_key(12)).unwrap();

    let formats = crate::platform::ClipboardFormats {
        rtf: Some(br"{\rtf1\ansi undo styled}".to_vec()),
        html: Some(b"<p>undo styled</p>".to_vec()),
    };
    let id = db
        .insert_with_excel_source("undo styled", false, None, Some(&formats))
        .unwrap()
        .unwrap();

    let snapshot = db.delete_with_snapshot(id).unwrap().expect("snapshot");
    assert_eq!(snapshot.content_rtf, formats.rtf);
    assert_eq!(snapshot.content_html, formats.html);
    assert!(db.get_item(id).unwrap().is_none());

    db.restore_deleted_snapshot(&snapshot).unwrap();
    let item = db.get_item(id).unwrap().expect("restored");
    assert!(item.has_formatted_text);
    assert_eq!(db.formatted_text_for_item(id).unwrap(), Some(formats));
}

#[test]
fn test_source_app_image_dedupe_carries_and_updates() {
    let dir = tempdir().unwrap();
    let db_path = dir.path().join("source_app_image.db");
    let db = Database::open(&db_path, &test_hex_key(4)).unwrap();

    let png_a = vec![0x89, b'P', b'N', b'G', 1];
    let png_b = vec![0x89, b'P', b'N', b'G', 2];
    db.insert_image_source(2, 2, &png_a, Some(&slack()))
        .unwrap()
        .unwrap();
    db.insert_image(2, 2, &png_b).unwrap().unwrap();
    let promoted = db
        .insert_image_source(2, 2, &png_a, Some(&firefox()))
        .unwrap()
        .unwrap();

    let item = db.get_item(promoted).unwrap().unwrap();
    assert_eq!(item.source_app.as_deref(), Some("Firefox"));
    assert_eq!(item.source_app_id.as_deref(), Some("org.mozilla.firefox"));

    // Without a new source, the carried-over value survives the promotion.
    db.insert_image(2, 2, &png_b).unwrap().unwrap();
    let again = db.insert_image_source(2, 2, &png_a, None).unwrap().unwrap();
    let item = db.get_item(again).unwrap().unwrap();
    assert_eq!(item.source_app.as_deref(), Some("Firefox"));
}

#[test]
fn test_source_app_insert_without_source_stays_null() {
    let dir = tempdir().unwrap();
    let db_path = dir.path().join("source_app_null.db");
    let db = Database::open(&db_path, &test_hex_key(5)).unwrap();

    let id = db.insert("plain").unwrap().unwrap();
    let item = db.get_item(id).unwrap().unwrap();
    assert_eq!(item.source_app, None);
    assert_eq!(item.source_app_id, None);
}

#[test]
fn test_clear_source_apps() {
    let dir = tempdir().unwrap();
    let db_path = dir.path().join("source_app_clear.db");
    let db = Database::open(&db_path, &test_hex_key(6)).unwrap();

    let a = db
        .insert_with_excel_source("one", false, Some(&slack()), None)
        .unwrap()
        .unwrap();
    let b = db
        .insert_with_excel_source("two", false, Some(&firefox()), None)
        .unwrap()
        .unwrap();
    assert_eq!(db.clear_source_apps().unwrap(), 2);

    for id in [a, b] {
        let item = db.get_item(id).unwrap().unwrap();
        assert_eq!(item.source_app, None);
        assert_eq!(item.source_app_id, None);
        assert!(!item.content.is_empty(), "content must survive the clear");
    }
    assert!(db.get_recent(10, Some("slack")).unwrap().is_empty());
}

#[test]
fn test_record_source_app_flag_and_apply_settings() {
    let dir = tempdir().unwrap();
    let db_path = dir.path().join("record_source_app.db");
    let db = Database::open(&db_path, &test_hex_key(7)).unwrap();

    assert!(db.record_source_app(), "recording defaults to enabled");
    db.set_record_source_app(false);
    assert!(!db.record_source_app());

    let settings = crate::settings::AppSettings {
        record_source_app: true,
        ..Default::default()
    };
    db.apply_settings(&settings);
    assert!(db.record_source_app());
}
