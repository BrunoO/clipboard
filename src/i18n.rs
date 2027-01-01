//! Embedded compile-time internationalization (i18n) catalogs and live locale state.
//!
//! Translation JSON files under `locales/` are embedded with `include_str!`, merged over
//! `en.json` for safe English fallback on partial translations, deserialized once into
//! strongly-typed structs, and cached in `OnceLock` for zero per-frame allocations.

use serde::Deserialize;
use std::sync::atomic::{AtomicU8, Ordering};
use std::sync::OnceLock;

const EN_JSON: &str = include_str!("../locales/en.json");
const FR_JSON: &str = include_str!("../locales/fr.json");

/// Concrete resolved UI locale.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash)]
#[repr(u8)]
pub(crate) enum ResolvedLocale {
    En = 0,
    Fr = 1,
}

impl ResolvedLocale {
    #[cfg(test)]
    pub(crate) const ALL: [Self; 2] = [Self::En, Self::Fr];

    #[cfg(test)]
    #[must_use]
    pub(crate) const fn code(self) -> &'static str {
        match self {
            Self::En => "en",
            Self::Fr => "fr",
        }
    }

    const fn from_u8(raw: u8) -> Self {
        match raw {
            1 => Self::Fr,
            _ => Self::En,
        }
    }
}

static ACTIVE_LOCALE: AtomicU8 = AtomicU8::new(ResolvedLocale::En as u8);

/// Updates the process-wide active locale (read by both the UI and background
/// platform helpers such as the Windows native system tray menu).
pub(crate) fn set_active_locale(locale: ResolvedLocale) {
    ACTIVE_LOCALE.store(locale as u8, Ordering::Release);
}

/// Returns the currently active UI locale.
#[must_use]
pub(crate) fn active_locale() -> ResolvedLocale {
    ResolvedLocale::from_u8(ACTIVE_LOCALE.load(Ordering::Acquire))
}

/// Detects the user's OS locale via `sys-locale`, falling back to English.
#[must_use]
pub(crate) fn detect_system_locale() -> ResolvedLocale {
    sys_locale::get_locale().map_or(ResolvedLocale::En, |tag| parse_locale_tag(&tag))
}

/// Maps a BCP-47 / POSIX locale tag (e.g. `"fr-FR"`, `"fr_CA"`, `"en-US"`) to a
/// supported [`ResolvedLocale`], defaulting to [`ResolvedLocale::En`].
#[must_use]
pub(crate) fn parse_locale_tag(tag: &str) -> ResolvedLocale {
    let primary = tag.trim().split(['-', '_', '.']).next().unwrap_or_default();
    if primary.eq_ignore_ascii_case("fr") {
        ResolvedLocale::Fr
    } else {
        ResolvedLocale::En
    }
}

/// Root strongly-typed translation catalog organized into domain sub-structs.
#[derive(Debug, Deserialize)]
#[serde(deny_unknown_fields)]
pub(crate) struct Translations {
    pub(crate) filters: FilterStrings,
    pub(crate) settings_appearance: SettingsAppearanceStrings,
    #[cfg_attr(not(any(target_os = "windows", test)), allow(dead_code))]
    pub(crate) tray: TrayStrings,
    pub(crate) chrome: ChromeStrings,
    pub(crate) history: HistoryStrings,
    pub(crate) card: CardStrings,
    pub(crate) dialogs: DialogStrings,
    pub(crate) settings: SettingsStrings,
    pub(crate) generator: GeneratorStrings,
    pub(crate) shell_history: ShellHistoryStrings,
    pub(crate) ditto_import: DittoImportStrings,
    pub(crate) workbench: WorkbenchStrings,
    pub(crate) transform_categories: TransformCategoryStrings,
    pub(crate) transforms: TransformStrings,
    pub(crate) transform_category_tooltips: TransformCategoryStrings,
    pub(crate) transform_tooltips: TransformTooltipStrings,
    pub(crate) transform_toasts: TransformToastStrings,
    pub(crate) image_transform_categories: ImageTransformCategoryStrings,
    pub(crate) image_transforms: ImageTransformStrings,
    pub(crate) image_transform_tooltips: ImageTransformTooltipStrings,
    pub(crate) toasts: ToastStrings,
    pub(crate) hotkeys: HotkeyStrings,
    pub(crate) changelog: ChangelogStrings,
    pub(crate) quick_look: QuickLookStrings,
}

#[derive(Debug, Deserialize)]
#[serde(deny_unknown_fields)]
pub(crate) struct QuickLookStrings {
    pub(crate) toggle_tooltip: String,
    pub(crate) close_tooltip: String,
    pub(crate) view_table: String,
    pub(crate) view_raw: String,
    pub(crate) table_truncated: String,
    pub(crate) zoom_fit: String,
    pub(crate) ocr_heading: String,
    pub(crate) copy_ocr: String,
    pub(crate) qr_heading: String,
    pub(crate) reveal_secret: String,
    pub(crate) hide_secret: String,
    pub(crate) view_pretty: String,
    pub(crate) wrap_lines: String,
}

#[derive(Debug, Deserialize)]
#[serde(deny_unknown_fields)]
pub(crate) struct FilterStrings {
    pub(crate) all: String,
    pub(crate) text: String,
    pub(crate) links: String,
    pub(crate) code: String,
    pub(crate) colors: String,
    pub(crate) files: String,
    pub(crate) pinned: String,
    pub(crate) images: String,
}

#[derive(Debug, Deserialize)]
#[serde(deny_unknown_fields)]
pub(crate) struct SettingsAppearanceStrings {
    pub(crate) title: String,
    pub(crate) theme_label: String,
    pub(crate) theme_desc: String,
    pub(crate) language_label: String,
    pub(crate) language_desc: String,
    pub(crate) language_system_auto: String,
    pub(crate) ui_mode_label: String,
    pub(crate) ui_mode_desc: String,
    pub(crate) invisibles_label: String,
    pub(crate) theme_system: String,
    pub(crate) theme_dark: String,
    pub(crate) theme_light: String,
    pub(crate) ui_mode_full: String,
    pub(crate) ui_mode_minimal: String,
    pub(crate) invisibles_off: String,
    pub(crate) invisibles_special: String,
    pub(crate) invisibles_all: String,
    pub(crate) invisibles_off_desc: String,
    pub(crate) invisibles_special_desc: String,
    pub(crate) invisibles_all_desc: String,
    pub(crate) font_family_label: String,
    pub(crate) font_family_desc: String,
    pub(crate) font_family_desc_no_tahoma: String,
    pub(crate) font_family_system: String,
    pub(crate) font_family_inter: String,
    pub(crate) font_family_tahoma: String,
    pub(crate) font_weight_label: String,
    pub(crate) font_weight_desc: String,
    pub(crate) font_weight_auto: String,
    pub(crate) font_weight_regular: String,
    pub(crate) font_weight_semibold: String,
    pub(crate) ui_zoom_label: String,
    pub(crate) ui_zoom_desc: String,
    pub(crate) ui_zoom_toast: String,
}

#[derive(Debug, Deserialize)]
#[serde(deny_unknown_fields)]
#[cfg_attr(not(target_os = "windows"), allow(dead_code))]
pub(crate) struct TrayStrings {
    pub(crate) show: String,
    pub(crate) settings: String,
    pub(crate) quit: String,
}

#[derive(Debug, Deserialize)]
#[serde(deny_unknown_fields)]
pub(crate) struct ChromeStrings {
    pub(crate) app_title: String,
    pub(crate) search_hint: String,
    pub(crate) clear_search_tooltip: String,
    pub(crate) match_singular: String,
    pub(crate) match_plural: String,
    pub(crate) hide_window_tooltip: String,
    pub(crate) settings_tooltip: String,
    pub(crate) generator_tooltip: String,
    pub(crate) workbench_tooltip: String,
    pub(crate) new_secret_button: String,
    pub(crate) history_button: String,
    pub(crate) back_to_history_tooltip: String,
    pub(crate) nav_workbench: String,
    pub(crate) nav_generator: String,
    pub(crate) nav_settings: String,
    pub(crate) minimal_switch_full: String,
    pub(crate) minimal_invisibles: String,
    pub(crate) minimal_invisibles_tooltip: String,
    pub(crate) minimal_new_secret: String,
    pub(crate) minimal_password_forge: String,
    pub(crate) minimal_preferences: String,
    pub(crate) minimal_quit: String,
    pub(crate) invisibles_toast: String,
    pub(crate) invisibles_tooltip: String,
    pub(crate) status_entries_encrypted: String,
    pub(crate) status_encryption_tooltip: String,
    pub(crate) status_entries_local_key: String,
    pub(crate) status_entries_degraded_key: String,
    pub(crate) nav_hint_workbench: String,
    pub(crate) nav_hint_settings: String,
    pub(crate) nav_hint_generator: String,
    pub(crate) paste_next_hidden_suffix: String,
    pub(crate) paste_next_tooltip_hidden: String,
    pub(crate) paste_next_tooltip: String,
}

#[derive(Debug, Deserialize)]
#[serde(deny_unknown_fields)]
pub(crate) struct HistoryStrings {
    pub(crate) empty_all_title: String,
    pub(crate) empty_all_hint: String,
    pub(crate) empty_text_title: String,
    pub(crate) empty_text_hint: String,
    pub(crate) empty_links_title: String,
    pub(crate) empty_links_hint: String,
    pub(crate) empty_code_title: String,
    pub(crate) empty_code_hint: String,
    pub(crate) empty_colors_title: String,
    pub(crate) empty_colors_hint: String,
    pub(crate) empty_files_title: String,
    pub(crate) empty_files_hint: String,
    pub(crate) empty_pinned_title: String,
    pub(crate) empty_pinned_hint: String,
    pub(crate) empty_images_title: String,
    pub(crate) empty_images_hint: String,
    pub(crate) pin_from_shell_cta: String,
    pub(crate) tip_capture: String,
    pub(crate) tip_paste: String,
    pub(crate) show_more: String,
    pub(crate) time_just_now: String,
    pub(crate) time_minute_one: String,
    pub(crate) time_minutes_ago: String,
    pub(crate) time_hour_one: String,
    pub(crate) time_hours_ago: String,
    pub(crate) time_day_one: String,
    pub(crate) time_days_ago: String,
    pub(crate) time_month_one: String,
    pub(crate) time_months_ago: String,
    pub(crate) time_year_one: String,
    pub(crate) time_years_ago: String,
    pub(crate) section_today: String,
    pub(crate) section_yesterday: String,
    pub(crate) section_this_week: String,
    pub(crate) section_this_month: String,
    pub(crate) section_older: String,
    pub(crate) minimal_empty_title: String,
    pub(crate) minimal_no_matches_title: String,
    pub(crate) minimal_empty_hint: String,
    pub(crate) form_empty_cell: String,
    pub(crate) form_next: String,
    pub(crate) form_exit_tooltip: String,
    pub(crate) form_reset: String,
    pub(crate) form_reset_tooltip: String,
    pub(crate) form_skip: String,
    pub(crate) form_skip_tooltip: String,
    pub(crate) search_shell_history_tooltip: String,
    pub(crate) copied_color: String,
    pub(crate) item_pinned: String,
    pub(crate) item_unpinned: String,
    pub(crate) entry_deleted: String,
    pub(crate) undo_delete: String,
    pub(crate) entry_restored: String,
    pub(crate) marked_secret: String,
    pub(crate) unmarked_secret: String,
    pub(crate) blocked_url: String,
    pub(crate) failed_open_browser: String,
    pub(crate) opened_browser: String,
}

#[derive(Debug, Deserialize)]
#[serde(deny_unknown_fields)]
pub(crate) struct CardStrings {
    pub(crate) kind_text: String,
    pub(crate) kind_table: String,
    pub(crate) kind_link: String,
    pub(crate) kind_color: String,
    pub(crate) kind_files: String,
    pub(crate) kind_secret: String,
    pub(crate) kind_image: String,
    pub(crate) meta_color_one: String,
    pub(crate) meta_color_other: String,
    pub(crate) meta_lines: String,
    pub(crate) meta_item_one: String,
    pub(crate) meta_item_other: String,
    pub(crate) copy: String,
    pub(crate) open: String,
    pub(crate) copy_tooltip: String,
    pub(crate) pin_tooltip: String,
    pub(crate) unpin_tooltip: String,
    pub(crate) edit_annotation_tooltip: String,
    pub(crate) delete_tooltip: String,
    pub(crate) pinned_icon_tooltip: String,
    pub(crate) masked_secret_tooltip: String,
    pub(crate) identical: String,
    pub(crate) identical_count: String,
    pub(crate) identical_tooltip: String,
    pub(crate) hidden_chars: String,
    pub(crate) formatted: String,
    pub(crate) formatted_tooltip: String,
    pub(crate) open_workbench: String,
    pub(crate) open_workbench_tooltip: String,
    pub(crate) extract_text: String,
    pub(crate) extract_text_tooltip: String,
    pub(crate) scan_qr: String,
    pub(crate) scan_qr_tooltip: String,
    pub(crate) reindex_image: String,
    pub(crate) reindex_image_tooltip: String,
    pub(crate) forget_image_text: String,
    pub(crate) forget_image_text_tooltip: String,
    pub(crate) image_scripts: String,
    pub(crate) image_transforms: String,
    pub(crate) menu_transforms: String,
    pub(crate) menu_paste_next_here: String,
    pub(crate) menu_form_queue: String,
    pub(crate) menu_form_queue_tooltip: String,
    pub(crate) hidden_chars_tooltip: String,
    pub(crate) next_marker_up_tooltip: String,
    pub(crate) next_marker_down_tooltip: String,
    pub(crate) paste_here_lifo_tooltip: String,
    pub(crate) paste_here_fifo_tooltip: String,
    pub(crate) secret_mask_tooltip: String,
    pub(crate) secret_reveal_tooltip: String,
    pub(crate) unmark_secret_tooltip: String,
    pub(crate) mark_secret_tooltip: String,
    pub(crate) open_link_tooltip: String,
    pub(crate) prettify: String,
    pub(crate) prettify_json_tooltip: String,
    pub(crate) prettify_dax_tooltip: String,
    pub(crate) prettify_pq_tooltip: String,
    pub(crate) toast_json_copied: String,
    pub(crate) raw: String,
    pub(crate) raw_tooltip: String,
    pub(crate) toast_raw_copied: String,
    pub(crate) sensitive: String,
    pub(crate) double_click_copy: String,
    pub(crate) encrypted_entry_hint: String,
    pub(crate) argb_tooltip: String,
    pub(crate) colors_heading: String,
    pub(crate) more_colors: String,
    pub(crate) qr_scanning: String,
    pub(crate) qr_none: String,
    pub(crate) qr_failed: String,
    pub(crate) image_preview_failed: String,
    pub(crate) invalid_file_ref: String,
    pub(crate) possible_secret_ocr: String,
    pub(crate) searchable_text: String,
    pub(crate) preview_secret_hidden: String,
    pub(crate) preview_large_omitted: String,
    pub(crate) script_origin: String,
    pub(crate) image_script_origin: String,
    pub(crate) script_error: String,
    pub(crate) transform_failed: String,
    pub(crate) menu_unmark_secret: String,
    pub(crate) menu_mark_secret: String,
    pub(crate) menu_mask_content: String,
    pub(crate) menu_reveal_content: String,
    pub(crate) menu_unpin: String,
    pub(crate) menu_pin: String,
    pub(crate) menu_edit_annotation: String,
    pub(crate) menu_copy: String,
    pub(crate) menu_delete: String,
    pub(crate) form_progress: String,
    pub(crate) form_mode_active_tooltip: String,
    pub(crate) copy_value: String,
    pub(crate) color_label: String,
    pub(crate) rgb_label: String,
    pub(crate) hsl_label: String,
    pub(crate) opaque_left_label: String,
    pub(crate) opacity_right_label: String,
    pub(crate) rgba_label: String,
    pub(crate) hsla_label: String,
    pub(crate) dimensions_px: String,
    pub(crate) and_more: String,
    pub(crate) stat_sum: String,
    pub(crate) stat_avg: String,
    pub(crate) stat_min: String,
    pub(crate) stat_max: String,
    pub(crate) stat_median: String,
    pub(crate) stat_count: String,
    pub(crate) stat_copy_tooltip: String,
    pub(crate) stat_copied_toast: String,
    pub(crate) stat_numeric_cols: String,
}

#[derive(Debug, Deserialize)]
#[serde(deny_unknown_fields)]
pub(crate) struct DialogStrings {
    pub(crate) cancel: String,
    pub(crate) clear: String,
    pub(crate) clear_all: String,
    pub(crate) clear_history_title: String,
    pub(crate) clear_history_heading: String,
    pub(crate) clear_history_body: String,
    pub(crate) clear_history_toast: String,
    pub(crate) clear_image_index_title: String,
    pub(crate) clear_image_index_heading: String,
    pub(crate) clear_image_index_body: String,
    pub(crate) clear_image_index_toast: String,
    pub(crate) clear_source_apps_title: String,
    pub(crate) clear_source_apps_heading: String,
    pub(crate) clear_source_apps_body: String,
    pub(crate) clear_source_apps_toast: String,
    pub(crate) got_it: String,
    pub(crate) cancel_esc: String,
    pub(crate) save: String,
    pub(crate) edit_annotation_title: String,
    pub(crate) annotation_label: String,
    pub(crate) annotation_label_hint: String,
    pub(crate) annotation_notes: String,
    pub(crate) annotation_notes_hint: String,
    pub(crate) annotation_saved_toast: String,
    pub(crate) new_secret_title: String,
    pub(crate) new_secret_label: String,
    pub(crate) new_secret_label_hint: String,
    pub(crate) new_secret_value: String,
    pub(crate) new_secret_value_hint: String,
    pub(crate) new_secret_reveal: String,
    pub(crate) new_secret_hide: String,
    pub(crate) new_secret_notes: String,
    pub(crate) new_secret_notes_hint: String,
    pub(crate) new_secret_save: String,
    pub(crate) new_secret_save_tooltip: String,
    pub(crate) new_secret_saved_toast: String,
    pub(crate) keyring_os_title: String,
    pub(crate) keyring_os_heading: String,
    pub(crate) keyring_os_body: String,
    pub(crate) keyring_fallback_title: String,
    pub(crate) keyring_fallback_heading: String,
    pub(crate) keyring_fallback_body: String,
    pub(crate) keyring_degraded_title: String,
    pub(crate) keyring_degraded_heading: String,
    pub(crate) keyring_degraded_body: String,
    pub(crate) clear_history_compaction_failed: String,
}

#[derive(Debug, Deserialize)]
#[serde(deny_unknown_fields)]
pub(crate) struct SettingsStrings {
    pub(crate) preferences_title: String,
    pub(crate) filter_hint: String,
    pub(crate) filter_no_matches: String,
    pub(crate) section_general: String,
    pub(crate) section_shortcuts: String,
    pub(crate) section_security: String,
    pub(crate) section_developer: String,
    pub(crate) section_diagnostics: String,
    pub(crate) short_general: String,
    pub(crate) short_shortcuts: String,
    pub(crate) short_security: String,
    pub(crate) short_developer: String,
    pub(crate) short_diagnostics: String,
    pub(crate) behavior_title: String,
    pub(crate) close_after_copy_label: String,
    pub(crate) close_after_copy_desc: String,
    pub(crate) dismiss_blur_label: String,
    pub(crate) dismiss_blur_desc: String,
    pub(crate) taskbar_label: String,
    pub(crate) taskbar_desc: String,
    pub(crate) restore_focus_label: String,
    pub(crate) restore_focus_desc: String,
    pub(crate) auto_paste_label: String,
    pub(crate) auto_paste_desc: String,
    pub(crate) preserve_formatting_label: String,
    pub(crate) preserve_formatting_desc: String,
    pub(crate) open_at_cursor_label: String,
    pub(crate) open_at_cursor_desc: String,
    pub(crate) autostart_label: String,
    pub(crate) autostart_desc: String,
    pub(crate) shortcuts_title: String,
    pub(crate) shortcuts_desc: String,
    pub(crate) toggle_window_label: String,
    pub(crate) toggle_window_desc: String,
    pub(crate) paste_next_label: String,
    pub(crate) paste_next_desc: String,
    pub(crate) shortcut_cancel: String,
    pub(crate) shortcut_save: String,
    pub(crate) shortcut_clear: String,
    pub(crate) shortcut_reset: String,
    pub(crate) shortcut_type: String,
    pub(crate) security_title: String,
    pub(crate) security_subtitle: String,
    pub(crate) ignore_concealed_label: String,
    pub(crate) ignore_concealed_desc: String,
    pub(crate) allow_rdp_label: String,
    pub(crate) allow_rdp_desc: String,
    pub(crate) auto_detect_secrets_label: String,
    pub(crate) auto_detect_secrets_desc: String,
    pub(crate) auto_clear_secret_label: String,
    pub(crate) auto_clear_secret_desc: String,
    pub(crate) image_index_title: String,
    pub(crate) image_index_desc: String,
    pub(crate) index_qr_label: String,
    pub(crate) index_qr_desc: String,
    pub(crate) index_ocr_label: String,
    pub(crate) index_ocr_desc: String,
    pub(crate) index_all_label: String,
    pub(crate) index_all_desc: String,
    pub(crate) clear_image_index_btn: String,
    pub(crate) source_app_title: String,
    pub(crate) record_source_app_label: String,
    pub(crate) record_source_app_desc: String,
    pub(crate) show_source_app_label: String,
    pub(crate) show_source_app_desc: String,
    pub(crate) clear_source_apps_btn: String,
    pub(crate) vault_storage_title: String,
    pub(crate) vault_limit_label: String,
    pub(crate) vault_limit_desc: String,
    pub(crate) export_backup_label: String,
    pub(crate) export_backup_desc: String,
    pub(crate) export_btn: String,
    pub(crate) restore_backup_label: String,
    pub(crate) restore_backup_desc: String,
    pub(crate) restore_btn: String,
    pub(crate) keyring_label: String,
    pub(crate) keyring_info_btn: String,
    pub(crate) clear_history_label: String,
    pub(crate) clear_history_desc: String,
    pub(crate) clear_all_btn: String,
    pub(crate) scripts_title: String,
    pub(crate) scripts_desc: String,
    pub(crate) scripts_reload: String,
    pub(crate) scripts_restore_demo: String,
    pub(crate) open_folder: String,
    pub(crate) copy_folder_path: String,
    pub(crate) copy_path: String,
    pub(crate) shell_history_title: String,
    pub(crate) shell_history_desc: String,
    pub(crate) shell_history_open_picker: String,
    pub(crate) diagnostics_title: String,
    pub(crate) diagnostics_desc: String,
    pub(crate) log_file_path: String,
    pub(crate) about_title: String,
    pub(crate) about_source_code: String,
    pub(crate) off: String,
    pub(crate) unlimited: String,
    pub(crate) quick_transform_label: String,
    pub(crate) quick_transform_desc: String,
    pub(crate) quick_transform_text_label: String,
    pub(crate) quick_transform_text_desc: String,
    pub(crate) quick_transform_image_label: String,
    pub(crate) quick_transform_image_desc: String,
    pub(crate) quick_transform_none: String,
    pub(crate) quick_transform_image_none: String,
    pub(crate) quick_transform_custom_scripts: String,
    pub(crate) hotkey_format_hint: String,
    pub(crate) hotkey_press: String,
    pub(crate) hotkey_disabled: String,
    pub(crate) hotkey_reset_tooltip: String,
    pub(crate) hotkey_manual_tooltip: String,
    pub(crate) registration_status: String,
    pub(crate) permission_prompt: String,
    pub(crate) permission_open_settings: String,
    pub(crate) clear_source_apps_tooltip: String,
    pub(crate) clear_image_index_tooltip: String,
    pub(crate) open_log_folder_tooltip: String,
    pub(crate) copy_log_path_tooltip: String,
    pub(crate) folder_label: String,
    pub(crate) reload_scripts_tooltip: String,
    pub(crate) open_transforms_folder_tooltip: String,
    pub(crate) copy_transforms_folder_tooltip: String,
    pub(crate) github_button: String,
    pub(crate) theme_changed: String,
    pub(crate) ui_mode_changed: String,
    pub(crate) invisible_chars_changed: String,
    pub(crate) collision_paste_next: String,
    pub(crate) collision_quick_transform: String,
    pub(crate) text_transform_unavailable: String,
    pub(crate) quick_transform_text_set: String,
    pub(crate) image_script_unavailable: String,
    pub(crate) quick_transform_image_set: String,
    pub(crate) manual_hotkey_hint_toggle: String,
    pub(crate) manual_hotkey_hint_paste_next: String,
    pub(crate) manual_hotkey_hint_quick_transform: String,
    pub(crate) listening_for_keys: String,
    pub(crate) click_to_record_new: String,
    pub(crate) esc_to_cancel: String,
    pub(crate) click_box_to_record: String,
    pub(crate) shortcut_not_saved: String,
    pub(crate) shortcut_registration_failed: String,
    pub(crate) shortcut_set: String,
    pub(crate) paste_next_shortcut_set: String,
    pub(crate) quick_transform_shortcut_set: String,
    pub(crate) autostart_enabled: String,
    pub(crate) autostart_disabled: String,
    pub(crate) autostart_error: String,
    pub(crate) autostart_disabled_in_os: String,
    pub(crate) global_shortcuts_unavailable: String,
    pub(crate) registration_entry: String,
    pub(crate) pruned_items: String,
    pub(crate) pruned_no_compact: String,
    pub(crate) vault_summary: String,
    pub(crate) scripts_loaded_with_errors: String,
    pub(crate) scripts_reloaded: String,
    pub(crate) scripts_demo_restored: String,
    pub(crate) scripts_demo_restore_failed: String,
    pub(crate) scripts_loaded: String,
    pub(crate) scripts_error_suffix: String,
    pub(crate) script_target_image: String,
    pub(crate) restore_demo_tooltip: String,
    pub(crate) copied_transforms_path: String,
    pub(crate) copied_log_path: String,
    pub(crate) macos_accessibility_note: String,
    pub(crate) pin_from_history_title: String,
    pub(crate) shell_picker_tooltip: String,
    pub(crate) quick_transform_script_label: String,
    pub(crate) quick_transform_unknown_spec: String,
    pub(crate) quick_transform_unknown_transform: String,
    pub(crate) quick_transform_missing_script: String,
    pub(crate) source_app_blurb: String,
    pub(crate) ocr_unavailable_note: String,
    pub(crate) keyring_service_account: String,
    pub(crate) keyring_fallback_degraded: String,
    pub(crate) keyring_fallback_active: String,
    pub(crate) about_subtitle: String,
    pub(crate) export_backup_tooltip: String,
    pub(crate) restore_backup_tooltip: String,
    pub(crate) import_ditto_label: String,
    pub(crate) import_ditto_desc: String,
    pub(crate) import_ditto_btn: String,
    pub(crate) import_ditto_tooltip: String,
}

#[derive(Debug, Deserialize)]
#[serde(deny_unknown_fields)]
pub(crate) struct GeneratorStrings {
    pub(crate) title: String,
    pub(crate) copy_and_paste: String,
    pub(crate) copy_and_dismiss: String,
    pub(crate) copy: String,
    pub(crate) regenerate: String,
    pub(crate) regenerate_tooltip: String,
    pub(crate) save_secret: String,
    pub(crate) save_secret_tooltip: String,
    pub(crate) reveal_tooltip: String,
    pub(crate) hide_tooltip: String,
    pub(crate) skip_history_label: String,
    pub(crate) skip_history_desc: String,
    pub(crate) mode_password: String,
    pub(crate) mode_passphrase: String,
    pub(crate) length: String,
    pub(crate) chars_suffix: String,
    pub(crate) uppercase_label: String,
    pub(crate) uppercase_desc: String,
    pub(crate) lowercase_label: String,
    pub(crate) lowercase_desc: String,
    pub(crate) numbers_label: String,
    pub(crate) numbers_desc: String,
    pub(crate) symbols_label: String,
    pub(crate) symbols_desc: String,
    pub(crate) ambiguous_label: String,
    pub(crate) ambiguous_desc: String,
    pub(crate) words: String,
    pub(crate) words_suffix: String,
    pub(crate) separator: String,
    pub(crate) sep_dash: String,
    pub(crate) sep_underscore: String,
    pub(crate) sep_space: String,
    pub(crate) sep_dot: String,
    pub(crate) capitalize_label: String,
    pub(crate) capitalize_desc: String,
    pub(crate) include_number_label: String,
    pub(crate) include_number_desc: String,
    pub(crate) strength_weak: String,
    pub(crate) strength_fair: String,
    pub(crate) strength_strong: String,
    pub(crate) strength_very_strong: String,
}

#[derive(Debug, Deserialize)]
#[serde(deny_unknown_fields)]
pub(crate) struct DittoImportStrings {
    pub(crate) modal_title: String,
    pub(crate) file_dialog_title: String,
    pub(crate) file_dialog_filter: String,
    pub(crate) idle_description: String,
    pub(crate) choose_file_btn: String,
    pub(crate) change_file_btn: String,
    pub(crate) scanning_label: String,
    pub(crate) importing_label: String,
    pub(crate) progress_fmt: String,
    pub(crate) scan_summary_fmt: String,
    pub(crate) scan_images_fmt: String,
    pub(crate) scope_heading: String,
    pub(crate) scope_sticky_grouped: String,
    pub(crate) scope_last_500: String,
    pub(crate) scope_last_2000: String,
    pub(crate) scope_all: String,
    pub(crate) opt_include_text: String,
    pub(crate) opt_include_images: String,
    pub(crate) opt_pin_sticky: String,
    pub(crate) opt_preserve_metadata: String,
    pub(crate) budget_warning_fmt: String,
    pub(crate) import_btn_fmt: String,
    pub(crate) done_heading: String,
    pub(crate) stat_imported_fmt: String,
    pub(crate) stat_duplicates_fmt: String,
    pub(crate) stat_secrets_fmt: String,
    pub(crate) stat_skipped_fmt: String,
    pub(crate) plaintext_reminder: String,
    pub(crate) done_close_btn: String,
    pub(crate) err_not_found: String,
    pub(crate) err_locked: String,
    pub(crate) err_not_sqlite: String,
    pub(crate) err_unsupported_schema: String,
    pub(crate) err_read_failed: String,
    pub(crate) err_write_failed: String,
}

#[derive(Debug, Deserialize)]
#[serde(deny_unknown_fields)]
pub(crate) struct ShellHistoryStrings {
    pub(crate) title: String,
    pub(crate) browse: String,
    pub(crate) browse_file: String,
    pub(crate) choose_history: String,
    pub(crate) filter_useful: String,
    pub(crate) filter_all: String,
    pub(crate) filter_repeated: String,
    pub(crate) filter_multiline: String,
    pub(crate) search_hint: String,
    pub(crate) clear_search: String,
    pub(crate) no_matches: String,
    pub(crate) search_in_all: String,
    pub(crate) show_more: String,
    pub(crate) collapse: String,
    pub(crate) show_full: String,
    pub(crate) sensitive_prompt: String,
    pub(crate) confirm_pin: String,
    pub(crate) cancel: String,
    pub(crate) footer_idle: String,
    pub(crate) footer_pinned_one: String,
    pub(crate) footer_pinned_other: String,
    pub(crate) done: String,
    pub(crate) close: String,
    pub(crate) toast_pinned: String,
    pub(crate) toast_already_pinned: String,
    pub(crate) select_history_file: String,
    pub(crate) open_custom_history_tooltip: String,
    pub(crate) empty_no_history_title: String,
    pub(crate) empty_no_commands_title: String,
    pub(crate) empty_browse_body: String,
    pub(crate) empty_no_readable_commands: String,
    pub(crate) sensitive_badge: String,
    pub(crate) pinned_badge: String,
    pub(crate) pin_button: String,
    pub(crate) pin_button_warning: String,
    pub(crate) default_file_name: String,
    pub(crate) default_custom_name: String,
    pub(crate) import_error_io: String,
    pub(crate) import_error_too_large: String,
    pub(crate) import_error_too_many: String,
    pub(crate) import_error_command_too_large: String,
    pub(crate) import_error_invalid: String,
    pub(crate) skipped_suffix: String,
    pub(crate) skipped_tooltip: String,
    pub(crate) formats_unix: String,
    pub(crate) formats_windows: String,
}

#[derive(Debug, Deserialize)]
#[serde(deny_unknown_fields)]
pub(crate) struct WorkbenchStrings {
    pub(crate) title: String,
    pub(crate) copy: String,
    pub(crate) copy_tooltip: String,
    pub(crate) copy_stay_open: String,
    pub(crate) copy_and_close: String,
    pub(crate) save_as_new: String,
    pub(crate) reset: String,
    pub(crate) reset_tooltip: String,
    pub(crate) confirm_reset: String,
    pub(crate) cancel: String,
    pub(crate) undo: String,
    pub(crate) undo_tooltip: String,
    pub(crate) redo: String,
    pub(crate) redo_tooltip: String,
    pub(crate) source_label: String,
    pub(crate) secret_concealed: String,
    pub(crate) reveal: String,
    pub(crate) hide: String,
    pub(crate) new_empty: String,
    pub(crate) new_empty_tooltip: String,
    pub(crate) reload_original: String,
    pub(crate) reload_original_tooltip: String,
    pub(crate) filter_hint: String,
    pub(crate) show_all: String,
    pub(crate) no_matching_transforms: String,
    pub(crate) output_buffer: String,
    pub(crate) uncommitted_edit: String,
    pub(crate) step_current: String,
    pub(crate) step_go: String,
    pub(crate) saved_secret: String,
    pub(crate) saved_entry: String,
    pub(crate) already_most_recent_entry: String,
    pub(crate) already_in_history_moved_top: String,
    pub(crate) status_ready: String,
    pub(crate) status_ocr_running: String,
    pub(crate) step_source_snapshot: String,
    pub(crate) step_source_image: String,
    pub(crate) step_manual_edit: String,
    pub(crate) step_ocr: String,
    pub(crate) summary_empty_adhoc: String,
    pub(crate) summary_awaiting_ocr: String,
    pub(crate) summary_detached: String,
    pub(crate) summary_manual_edit: String,
    pub(crate) summary_rhai: String,
    pub(crate) summary_ocr: String,
    pub(crate) summary_text_chars: String,
    pub(crate) status_image_loaded: String,
    pub(crate) status_detached_loaded: String,
    pub(crate) status_empty_ready: String,
    pub(crate) status_run_ocr_first: String,
    pub(crate) status_applied: String,
    pub(crate) status_applied_summary: String,
    pub(crate) status_no_changes: String,
    pub(crate) status_script_applied: String,
    pub(crate) status_script_no_changes: String,
    pub(crate) status_script_failed: String,
    pub(crate) status_no_text: String,
    pub(crate) status_ocr_failed: String,
    pub(crate) status_undid: String,
    pub(crate) status_redid: String,
    pub(crate) status_jumped: String,
    pub(crate) status_reset: String,
    pub(crate) badge_adhoc: String,
    pub(crate) steps_title: String,
    pub(crate) steps_summary_one: String,
    pub(crate) steps_summary_other: String,
    pub(crate) mono: String,
    pub(crate) wrap: String,
    pub(crate) metrics: String,
    pub(crate) secret_masked_title: String,
    pub(crate) secret_masked_desc: String,
    pub(crate) ocr_unavailable: String,
    pub(crate) ocr_extracting: String,
    pub(crate) ocr_extract_button: String,
    pub(crate) not_auto_text: String,
    pub(crate) not_auto_image: String,
    pub(crate) image_script_preview_tooltip: String,
    pub(crate) image_preview_transformed: String,
    pub(crate) image_preview_show_transformed: String,
    pub(crate) image_preview_show_original: String,
    pub(crate) image_preview_clear: String,
    pub(crate) image_preview_unavailable: String,
    pub(crate) status_image_preview: String,
    pub(crate) saved_image_entry: String,
    pub(crate) image_scripts_heading: String,
    pub(crate) image_transforms_heading: String,
    pub(crate) custom_scripts_heading: String,
    pub(crate) reloaded_toast: String,
    pub(crate) original_unavailable: String,
    pub(crate) toast_copied_secret_autoclear: String,
    pub(crate) toast_copied_secret: String,
    pub(crate) toast_copied_output: String,
    pub(crate) step_find_replace: String,
    pub(crate) summary_find_replace_one: String,
    pub(crate) summary_find_replace_many: String,
    pub(crate) find_replace_btn: String,
    pub(crate) find_replace_tooltip: String,
    pub(crate) find_placeholder: String,
    pub(crate) replace_placeholder: String,
    pub(crate) find_special_btn: String,
    pub(crate) find_special_tooltip: String,
    pub(crate) find_match_case_tooltip: String,
    pub(crate) find_escapes_tooltip: String,
    pub(crate) find_no_matches: String,
    pub(crate) find_prev_tooltip: String,
    pub(crate) find_next_tooltip: String,
    pub(crate) find_close_tooltip: String,
    pub(crate) find_swap_tooltip: String,
    pub(crate) replace_one_btn: String,
    pub(crate) replace_all_btn: String,
    pub(crate) find_detected_label: String,
    pub(crate) find_detected_chip_tooltip: String,
    pub(crate) special_newline: String,
    pub(crate) special_crlf: String,
    pub(crate) special_tab: String,
    pub(crate) special_nbsp: String,
    pub(crate) special_narrow_nbsp: String,
    pub(crate) special_zwsp: String,
    pub(crate) special_zwnj: String,
    pub(crate) special_zwj: String,
    pub(crate) special_bom: String,
    pub(crate) special_soft_hyphen: String,
    pub(crate) special_cr: String,
}

#[derive(Debug, Deserialize)]
#[serde(deny_unknown_fields)]
pub(crate) struct TransformCategoryStrings {
    pub(crate) ai_prompt: String,
    pub(crate) excel: String,
    pub(crate) power_bi: String,
    pub(crate) cleanup: String,
    pub(crate) case: String,
    pub(crate) lines: String,
    pub(crate) developer: String,
    pub(crate) url: String,
    pub(crate) custom: String,
}

macro_rules! define_transform_strings {
    ($name:ident { $($extra:ident),* $(,)? }) => {
        #[derive(Debug, Deserialize)]
        #[serde(deny_unknown_fields)]
        pub(crate) struct $name {
            pub(crate) prepare_code_for_ai: String,
            pub(crate) prepare_log_for_ai: String,
            pub(crate) prepare_table_for_ai: String,
            pub(crate) add_line_numbers: String,
            pub(crate) excel_transpose: String,
            pub(crate) excel_trim_clean_cells: String,
            pub(crate) excel_deduplicate_rows: String,
            pub(crate) list_to_excel_column: String,
            pub(crate) list_to_excel_row: String,
            pub(crate) markdown_table_to_excel: String,
            pub(crate) excel_to_power_query_table: String,
            pub(crate) dax_prettify: String,
            pub(crate) dax_extract_refs: String,
            pub(crate) dax_wrap_define_evaluate: String,
            pub(crate) power_query_prettify: String,
            pub(crate) power_query_sanitize_sources: String,
            pub(crate) power_query_step_outline: String,
            pub(crate) strip_formatting: String,
            pub(crate) unwrap_lines: String,
            pub(crate) collapse_whitespace: String,
            pub(crate) trim_each_line: String,
            pub(crate) straighten_quotes: String,
            pub(crate) uppercase: String,
            pub(crate) lowercase: String,
            pub(crate) title_case: String,
            pub(crate) sentence_case: String,
            pub(crate) camel_case: String,
            pub(crate) pascal_case: String,
            pub(crate) snake_case: String,
            pub(crate) screaming_snake_case: String,
            pub(crate) kebab_case: String,
            pub(crate) sort_lines_asc: String,
            pub(crate) sort_lines_desc: String,
            pub(crate) reverse_lines: String,
            pub(crate) deduplicate_lines: String,
            pub(crate) remove_empty_lines: String,
            pub(crate) join_with_comma: String,
            pub(crate) join_with_semicolon: String,
            pub(crate) split_to_lines: String,
            pub(crate) list_to_sql_in: String,
            pub(crate) extract_emails: String,
            pub(crate) json_prettify: String,
            pub(crate) json_minify: String,
            pub(crate) json_sort_keys: String,
            pub(crate) json_escape: String,
            pub(crate) json_unescape: String,
            pub(crate) html_encode: String,
            pub(crate) html_decode: String,
            pub(crate) base64_encode: String,
            pub(crate) base64_decode: String,
            pub(crate) sha256_hash: String,
            pub(crate) unix_timestamp_to_iso: String,
            pub(crate) iso_to_unix_timestamp: String,
            pub(crate) extract_urls: String,
            pub(crate) strip_tracking_params: String,
            pub(crate) url_encode: String,
            pub(crate) url_decode: String,
            $(pub(crate) $extra: String,)*
        }
    };
}

define_transform_strings!(TransformStrings {
    quote_path_for_shell,
});

define_transform_strings!(TransformTooltipStrings {
    quote_path_for_shell_posix,
    quote_path_for_shell_windows,
});

define_transform_strings!(TransformToastStrings {
    copied_template,
    copied_summary_template,
    quote_path_for_shell,
});

#[derive(Debug, Deserialize)]
#[serde(deny_unknown_fields)]
pub(crate) struct ImageTransformCategoryStrings {
    pub(crate) resize_optimize: String,
    pub(crate) cleanup_framing: String,
    pub(crate) orientation: String,
    pub(crate) accessibility: String,
    pub(crate) developer_export: String,
}

macro_rules! define_image_transform_strings {
    ($name:ident) => {
        #[derive(Debug, Deserialize)]
        #[serde(deny_unknown_fields)]
        pub(crate) struct $name {
            pub(crate) downscale_retina_50: String,
            pub(crate) fit_max_1280: String,
            pub(crate) fit_max_800: String,
            pub(crate) auto_trim_borders: String,
            pub(crate) presentation_frame: String,
            pub(crate) flatten_white: String,
            pub(crate) flatten_dark: String,
            pub(crate) rotate_90_cw: String,
            pub(crate) rotate_90_ccw: String,
            pub(crate) flip_horizontal: String,
            pub(crate) grayscale: String,
            pub(crate) whiteboard_bw: String,
            pub(crate) invert_colors: String,
            pub(crate) simulate_deuteranopia: String,
            pub(crate) simulate_protanopia: String,
            pub(crate) simulate_tritanopia: String,
            pub(crate) daltonize_deuteranopia: String,
            pub(crate) daltonize_protanopia: String,
            pub(crate) daltonize_tritanopia: String,
            pub(crate) copy_base64_data_uri: String,
        }
    };
}

define_image_transform_strings!(ImageTransformStrings);
define_image_transform_strings!(ImageTransformTooltipStrings);

#[derive(Debug, Deserialize)]
#[serde(deny_unknown_fields)]
pub(crate) struct ToastStrings {
    pub(crate) error_generic: String,
    pub(crate) image_reindex_queued: String,
    pub(crate) image_text_removed: String,
    pub(crate) no_qr_found: String,
    pub(crate) qr_found_one: String,
    pub(crate) qr_found_other: String,
    pub(crate) qr_scan_failed: String,
    pub(crate) no_text_detected: String,
    pub(crate) ocr_extracted_workbench: String,
    pub(crate) error_clear_history: String,
    pub(crate) error_clear_image_index: String,
    pub(crate) error_clear_source_apps: String,
    pub(crate) error_update_pin: String,
    pub(crate) error_delete_entry: String,
    pub(crate) error_mark_secret: String,
    pub(crate) error_unmark_secret: String,
    pub(crate) error_save_annotation: String,
    pub(crate) error_save_pinned_secret: String,
    pub(crate) error_save_workbench: String,
    pub(crate) error_prune_history: String,
    pub(crate) error_pin_history_command: String,
    pub(crate) error_queue_image: String,
    pub(crate) error_forget_image_text: String,
    pub(crate) copied_text: String,
    pub(crate) clipboard_unavailable: String,
    pub(crate) failed_copy_text: String,
    pub(crate) failed_copy_generic: String,
    pub(crate) copied_secret_autoclear: String,
    pub(crate) copied_secret: String,
    pub(crate) failed_copy_secret: String,
    pub(crate) failed_copy_password: String,
    pub(crate) copied_password_not_saved: String,
    pub(crate) copied_password_saved: String,
    pub(crate) failed_save_password: String,
    pub(crate) copied_image: String,
    pub(crate) failed_decode_image: String,
    pub(crate) failed_copy_image: String,
    pub(crate) copied_raw_text: String,
    pub(crate) copied_script_result: String,
    pub(crate) copied_files_one: String,
    pub(crate) copied_files_plural: String,
    pub(crate) image_missing: String,
    pub(crate) failed_load_image_drag: String,
    pub(crate) drag_unavailable: String,
    pub(crate) drag_failed: String,
    pub(crate) failed_load_image: String,
    pub(crate) files_invalid: String,
    pub(crate) script_unloaded: String,
    pub(crate) files_workbench_unsupported: String,
    pub(crate) ocr_unsupported: String,
    pub(crate) failed_start_ocr: String,
    pub(crate) ocr_extracting: String,
    pub(crate) ocr_busy: String,
    pub(crate) ocr_stopped: String,
    pub(crate) failed_start_qr: String,
    pub(crate) qr_scanning: String,
    pub(crate) qr_busy: String,
    pub(crate) qr_stopped: String,
    pub(crate) ocr_failed: String,
    pub(crate) extracted_chars: String,
    pub(crate) export_backup_dialog_title: String,
    pub(crate) restore_backup_dialog_title: String,
    pub(crate) backup_file_filter: String,
    pub(crate) backup_export_failed: String,
    pub(crate) backup_exported: String,
    pub(crate) restore_failed_stage: String,
    pub(crate) restore_failed_permissions: String,
    pub(crate) restore_failed_mark: String,
    pub(crate) restore_staged: String,
    pub(crate) hotkey_unavailable: String,
    pub(crate) failed_load_history_detail: String,
    pub(crate) failed_load_history: String,
    pub(crate) failed_save_settings: String,
    pub(crate) qt_secret_disabled: String,
    pub(crate) qt_files_unsupported: String,
    pub(crate) qt_unknown_builtin: String,
    pub(crate) qt_transform_failed: String,
    pub(crate) qt_script_missing: String,
    pub(crate) qt_script_failed: String,
    pub(crate) qt_text_not_configured: String,
    pub(crate) qt_output_too_large: String,
    pub(crate) qt_image_not_configured: String,
    pub(crate) qt_image_script_missing: String,
    pub(crate) qt_image_script_failed: String,
    pub(crate) qt_skipped_empty: String,
    pub(crate) qt_permission_missing: String,
    pub(crate) qt_elevated: String,
    pub(crate) qt_failed: String,
    pub(crate) paste_next_permission_missing: String,
    pub(crate) paste_next_elevated: String,
    pub(crate) paste_next_failed: String,
    pub(crate) paste_next_skipped_image: String,
    pub(crate) paste_next_skipped_text: String,
    pub(crate) paste_next_skipped_cell: String,
    pub(crate) paste_next_files_excluded: String,
    pub(crate) paste_next_marker_set: String,
    pub(crate) form_mode_no_cells: String,
    pub(crate) form_mode_ready: String,
}

impl ToastStrings {
    /// Returns the localized failure toast for a database write `operation`.
    #[must_use]
    pub(crate) fn db_write_failure(&self, operation: &str) -> &str {
        match operation {
            "clear history" => &self.error_clear_history,
            "clear the image index" => &self.error_clear_image_index,
            "clear stored source apps" => &self.error_clear_source_apps,
            "update pin state" => &self.error_update_pin,
            "delete entry" => &self.error_delete_entry,
            "mark entry as secret" => &self.error_mark_secret,
            "unmark entry as secret" => &self.error_unmark_secret,
            "save annotation" => &self.error_save_annotation,
            "save pinned secret" => &self.error_save_pinned_secret,
            "save workbench entry" => &self.error_save_workbench,
            "prune history" => &self.error_prune_history,
            "pin shell history command" => &self.error_pin_history_command,
            "queue the image for re-indexing" => &self.error_queue_image,
            "forget the extracted image text" => &self.error_forget_image_text,
            _ => &self.error_generic,
        }
    }
}

#[derive(Debug, Deserialize)]
#[serde(deny_unknown_fields)]
pub(crate) struct HotkeyStrings {
    pub(crate) action_toggle_window: String,
    pub(crate) action_paste_next: String,
    pub(crate) action_quick_transform: String,
    pub(crate) validation_missing_modifier: String,
    pub(crate) validation_reserved_paste: String,
    pub(crate) validation_conflicts: String,
    pub(crate) parse_invalid_format: String,
    pub(crate) parse_requires_altgr: String,
    pub(crate) parse_unsupported_key: String,
    pub(crate) warn_shadows_shortcut: String,
    pub(crate) warn_shadows_navigation: String,
    pub(crate) warn_shadows_paste_next: String,
    pub(crate) recording_need_modifier: String,
    pub(crate) recording_unsupported_key: String,
    pub(crate) warn_spotlight: String,
}

#[derive(Debug, Deserialize)]
#[serde(deny_unknown_fields)]
pub(crate) struct ChangelogStrings {
    pub(crate) title: String,
    pub(crate) subtitle: String,
}

fn merge_json_overlay(base: &mut serde_json::Value, overlay: serde_json::Value) {
    if let (serde_json::Value::Object(base_map), serde_json::Value::Object(overlay_map)) =
        (base, overlay)
    {
        for (k, v) in overlay_map {
            match base_map.get_mut(&k) {
                Some(existing) if existing.is_object() && v.is_object() => {
                    merge_json_overlay(existing, v);
                }
                _ => {
                    base_map.insert(k, v);
                }
            }
        }
    }
}

fn parse_with_english_fallback(overlay_json: Option<&str>) -> Translations {
    let mut base: serde_json::Value =
        serde_json::from_str(EN_JSON).expect("embedded locales/en.json must be valid JSON");
    if let Some(raw) = overlay_json {
        if let Ok(overlay) = serde_json::from_str::<serde_json::Value>(raw) {
            merge_json_overlay(&mut base, overlay);
        }
    }
    serde_json::from_value(base).expect("merged embedded locale catalog must match Translations")
}

/// Returns the cached translation catalog for `locale` (zero per-frame allocations).
#[must_use]
pub(crate) fn tr(locale: ResolvedLocale) -> &'static Translations {
    static EN: OnceLock<Translations> = OnceLock::new();
    static FR: OnceLock<Translations> = OnceLock::new();

    match locale {
        ResolvedLocale::En => EN.get_or_init(|| parse_with_english_fallback(None)),
        ResolvedLocale::Fr => FR.get_or_init(|| parse_with_english_fallback(Some(FR_JSON))),
    }
}

/// Returns the cached translation catalog for the currently active locale.
#[must_use]
pub(crate) fn current() -> &'static Translations {
    tr(active_locale())
}

/// Replaces `{0}` in a localized template with `value`.
#[must_use]
pub(crate) fn fmt1(template: &str, value: impl std::fmt::Display) -> String {
    template.replace("{0}", &value.to_string())
}

/// Replaces `{0}` and `{1}` in a localized template with `first` and `second`.
#[must_use]
pub(crate) fn fmt2(
    template: &str,
    first: impl std::fmt::Display,
    second: impl std::fmt::Display,
) -> String {
    template
        .replace("{0}", &first.to_string())
        .replace("{1}", &second.to_string())
}

/// Replaces `{0}`, `{1}`, and `{2}` in a localized template.
#[must_use]
pub(crate) fn fmt3(
    template: &str,
    first: impl std::fmt::Display,
    second: impl std::fmt::Display,
    third: impl std::fmt::Display,
) -> String {
    template
        .replace("{0}", &first.to_string())
        .replace("{1}", &second.to_string())
        .replace("{2}", &third.to_string())
}

/// Selects singular (`count == 1`) or plural (`count != 1`) template.
#[must_use]
pub(crate) const fn plural<'a>(count: usize, one: &'a str, other: &'a str) -> &'a str {
    if count == 1 {
        one
    } else {
        other
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use std::collections::BTreeMap;

    fn flatten_json_strings(
        value: &serde_json::Value,
        prefix: &str,
        out: &mut BTreeMap<String, String>,
    ) {
        match value {
            serde_json::Value::Object(map) => {
                for (key, child) in map {
                    let next = if prefix.is_empty() {
                        key.clone()
                    } else {
                        format!("{prefix}.{key}")
                    };
                    flatten_json_strings(child, &next, out);
                }
            }
            serde_json::Value::String(text) => {
                out.insert(prefix.to_string(), text.clone());
            }
            other => panic!("unexpected non-string leaf at {prefix}: {other}"),
        }
    }

    fn extract_placeholders(text: &str) -> Vec<String> {
        let mut placeholders = Vec::new();
        let mut rest = text;
        while let Some(open) = rest.find('{') {
            let after_open = &rest[open + 1..];
            if let Some(close) = after_open.find('}') {
                placeholders.push(after_open[..close].to_string());
                rest = &after_open[close + 1..];
            } else {
                break;
            }
        }
        placeholders.sort();
        placeholders
    }

    #[test]
    fn test_parse_locale_tag_handles_variants_and_fallback() {
        assert_eq!(parse_locale_tag("fr"), ResolvedLocale::Fr);
        assert_eq!(parse_locale_tag("fr-FR"), ResolvedLocale::Fr);
        assert_eq!(parse_locale_tag("FR_CA.UTF-8"), ResolvedLocale::Fr);
        assert_eq!(parse_locale_tag("en-US"), ResolvedLocale::En);
        assert_eq!(parse_locale_tag("de-DE"), ResolvedLocale::En);
        assert_eq!(parse_locale_tag(""), ResolvedLocale::En);
    }

    fn assert_locale_matches_en(code: &str, raw: &str, en_keys: &BTreeMap<String, String>) {
        // Strict deserialization guarantees no unknown keys and no missing keys.
        let _: Translations = serde_json::from_str(raw)
            .unwrap_or_else(|e| panic!("locales/{code}.json failed strict schema check: {e}"));

        let val: serde_json::Value = serde_json::from_str(raw).unwrap();
        let mut keys = BTreeMap::new();
        flatten_json_strings(&val, "", &mut keys);
        assert_eq!(
            keys.keys().collect::<Vec<_>>(),
            en_keys.keys().collect::<Vec<_>>(),
            "locales/{code}.json key set differs from locales/en.json"
        );

        for (key, en_text) in en_keys {
            let loc_text = &keys[key];
            assert!(
                !loc_text.trim().is_empty(),
                "locales/{code}.json has empty translation for {key}"
            );
            assert_eq!(
                extract_placeholders(loc_text),
                extract_placeholders(en_text),
                "locales/{code}.json placeholder mismatch for {key}"
            );
        }
    }

    #[test]
    fn test_all_locales_parse_and_have_exact_key_and_placeholder_parity() {
        let en_val: serde_json::Value = serde_json::from_str(EN_JSON).unwrap();
        let mut en_keys = BTreeMap::new();
        flatten_json_strings(&en_val, "", &mut en_keys);
        assert_ne!(en_keys.len(), 0);

        // Strict deserialization of EN itself (catches unknown/missing fields).
        let _: Translations = serde_json::from_str(EN_JSON).unwrap();

        assert_locale_matches_en("fr", FR_JSON, &en_keys);

        // Verify cached runtime lookup works for every locale.
        for locale in ResolvedLocale::ALL {
            let catalog = tr(locale);
            assert_ne!(catalog.filters.all, "");
            assert_ne!(catalog.settings_appearance.language_label, "");
            assert_ne!(catalog.tray.quit, "");
        }
    }

    #[test]
    fn test_merge_json_overlay_falls_back_to_english_for_missing_keys() {
        let partial = r#"{ "filters": { "all": "Alles" } }"#;
        let merged = parse_with_english_fallback(Some(partial));
        assert_eq!(merged.filters.all, "Alles");
        assert_eq!(merged.filters.text, "Text");
        assert_eq!(merged.tray.quit, "Quit CipherClipboard");
    }

    #[test]
    fn test_locale_lookup_and_formatting_helpers() {
        assert_eq!(ResolvedLocale::from_u8(0), ResolvedLocale::En);
        assert_eq!(ResolvedLocale::from_u8(1), ResolvedLocale::Fr);
        assert_eq!(ResolvedLocale::from_u8(99), ResolvedLocale::En);
        assert_eq!(tr(ResolvedLocale::En).filters.all, "All");
        assert_eq!(tr(ResolvedLocale::Fr).filters.all, "Tout");
        assert_eq!(tr(ResolvedLocale::Fr).card.copy, "Copier");
        assert_eq!(tr(ResolvedLocale::Fr).dialogs.cancel, "Annuler");
        assert_eq!(
            tr(ResolvedLocale::Fr).generator.title,
            "Forge de mots de passe"
        );

        assert_eq!(fmt1("{0} matches", 3), "3 matches");
        assert_eq!(fmt2("{0} · {1}", "a", "b"), "a · b");
        assert_eq!(fmt3("{0}/{1} — {2}", 1, 4, "x"), "1/4 — x");
        assert_eq!(plural(1, "1 match", "{0} matches"), "1 match");
        assert_eq!(plural(2, "1 match", "{0} matches"), "{0} matches");
    }
}
