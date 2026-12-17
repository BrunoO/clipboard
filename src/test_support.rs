//! Shared test-only builders for `ClipboardItem` fixtures.

use crate::db::{ClipboardItem, ItemKind};

pub(crate) const TEST_CREATED_AT: &str = "2026-01-01";

/// Builds a text-backed item with default metadata for tests.
pub(crate) fn item(kind: ItemKind, content: &str) -> ClipboardItem {
    ClipboardItem {
        kind,
        content: content.to_string(),
        created_at: TEST_CREATED_AT.to_string(),
        ..Default::default()
    }
}

/// Builds a plain text item for tests.
pub(crate) fn text_item(content: &str) -> ClipboardItem {
    item(ItemKind::Text, content)
}

/// Builds a text item with the given Excel flag.
pub(crate) fn excel_item(content: &str, is_excel: bool) -> ClipboardItem {
    ClipboardItem {
        is_excel,
        ..text_item(content)
    }
}

/// Builds an image item with dimensions and the placeholder content used in tests.
pub(crate) fn image_item(width: u32, height: u32) -> ClipboardItem {
    ClipboardItem {
        kind: ItemKind::Image,
        content: format!("[Image {width}x{height}]"),
        width: Some(width),
        height: Some(height),
        created_at: TEST_CREATED_AT.to_string(),
        ..Default::default()
    }
}
