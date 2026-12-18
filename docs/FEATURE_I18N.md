# Feature Design: Internationalization (i18n) & Multi-Language Support

**Status:** Research & Design (not yet implemented)  
**Target:** CipherClipboard (`eframe` / `egui` desktop app on macOS, Windows, and Linux)

---

## 1. Goals & Constraints

- **Live language switching without restart:** Because `egui` is immediate-mode and redraws the entire UI from state each frame, switching languages in **Settings → General → Appearance** should take effect immediately on the next frame.
- **Single self-contained binary:** Translation catalogs must be embedded at compile time (no external runtime files that could go missing in `.app`, `.dmg`, Inno Setup, or portable binaries).
- **Automatic OS locale detection:** Support `System (Auto)` (default), mirroring `AppThemeMode::System`, with graceful fallback to English (`en`).
- **Dependency hygiene (per `AGENTS.md`):** Keep compile time, binary size, and transitive crate count minimal; reuse crates already present in `Cargo.lock` where practical.
- **Zero breakage of persisted data:** Machine identifiers stored in SQLite or `settings.json` must remain language-independent English tokens.

---

## 2. Evaluation of Rust i18n Approaches

### Option A — `rust-i18n` (Compile-time YAML/JSON/TOML + `t!()` macro)
- **How it works:** Translations live in `locales/en.yml`, `locales/fr.yml`, etc. A proc-macro embeds them into the binary at compile time. Call `t!("card.copy")` or `t!("card.lines", count = n)`; switch live via `rust_i18n::set_locale("fr")`.
- **Pros:**
  - Very ergonomic call sites (`t!("...")`) and familiar YAML/JSON format for translators.
  - Built-in interpolation and locale fallback to `en`.
  - Zero runtime file I/O.
- **Cons:**
  - Adds a proc-macro crate + transitive build/runtime dependencies.
  - Keys are string literals (missing keys/typos are caught by a unit test rather than `rustc`, unless wrapped).

### Option B — Mozilla Fluent (`fluent-bundle` / `i18n-embed-fl`)
- **How it works:** Uses `.ftl` files with first-class support for complex grammatical rules (multi-form Slavic/Arabic plurals, gender, cases).
- **Pros:**
  - Industry gold standard for large apps supporting 20+ languages with complex grammar.
- **Cons:**
  - Heaviest dependency tree (~15–25 transitive crates) and most boilerplate.
  - Overkill for an initial set of Western European languages (`en`, `fr`, `de`, `es`, `it`, `pt`).

### Option C — Zero-Dependency In-Tree Catalog (`src/i18n.rs`) *(Recommended for CipherClipboard)*
Two clean sub-variants exist, both requiring **zero new crates**:

1. **Embedded JSON catalogs (`locales/en.json`, `locales/fr.json`, …) via `include_str!` + existing `serde_json`:**
   - Organize `Translations` into nested sub-structs (`chrome`, `card`, `dialogs`, `settings`, `transforms`, `tray`) so Phases 1–3 can add one domain at a time without creating a single 500-field flat struct.
   - Load `en.json` as a `serde_json::Value`, recursively overlay `<lang>.json` on top, and deserialize the merged result into `Translations` with `#[serde(deny_unknown_fields)]`. This gives **true English fallback at runtime** (avoiding `#[serde(default)]` empty strings), **compile-time typo safety** at call sites (`tr.card.copy`), and **100% key/placeholder parity validation** in unit tests.
   - Cache each parsed `Translations` in a `OnceLock` (zero per-frame allocations in immediate-mode `egui`).
2. **Pure Rust `const` structs / `match`:**
   - Compiler enforces 100% completeness at compile time with zero runtime parsing and zero allocations, though slightly less friendly for non-Rust translators than JSON.

### OS Locale Detection (Zero Marginal Cost)
`sys-locale` (`0.3.2`) is **already in `Cargo.lock`** as a transitive dependency. Promoting it to a direct dependency (or reading `sys_locale::get_locale()`) enables `AppLanguage::System` auto-detection on macOS, Windows, and Linux at zero new crate cost.

---

## 3. Recommended Architecture

### 3.1 Persisted Setting (`src/settings.rs`)
```rust
#[derive(Debug, Clone, Copy, PartialEq, Eq, Default, Serialize, Deserialize)]
pub(crate) enum AppLanguage {
    #[default]
    System,
    En,
    Fr,
    // De, Es, ...
}
```
- Persisted as `#[serde(default)] pub(crate) language: AppLanguage` on `AppSettings`.
- `AppLanguage::resolve(self) -> ResolvedLocale` resolves `System` via `sys_locale::get_locale()` (matching prefix `"fr"` → `Fr`, etc., falling back to `En`).
- Expose a dropdown in **Settings → General → Appearance** right alongside **Theme** and **Interface mode**.

### 3.2 Translation Catalog (`src/i18n.rs` + `locales/*.json`)
- Store catalogs in `locales/en.json`, `locales/fr.json`, etc., embedded with `include_str!`.
- Store the currently active `ResolvedLocale` in a lightweight `AtomicU8` (`i18n::set_active_locale` / `i18n::active_locale`) so background Win32 threads (like `WindowsTray` popup menus) pick up live language switches automatically without restarting.
- Provide concise helpers:
  - `tr(locale)` / `current()` returning `&'static Translations` (cached in `OnceLock` per locale, zero per-frame allocations).
  - `fmt1(template, value)` / `plural(n, one, other)` for dynamic counts and relative timestamps (`"{n} lines"`, `"{n} matches"`, `"Just now"`, `"{n}h ago"`).
- Add unit tests verifying:
  - Every `locales/*.json` parses cleanly with no unknown keys.
  - Every non-English locale contains 100% of English keys (and matching `{placeholder}` tokens).

### 3.3 Never Translate Persisted or Machine Identifiers
Keep the following strictly in English regardless of UI language:
- SQLite `kind` column values (`"text"`, `"code"`, `"url"`, `"color"`, `"secret"`, `"image"`, `"files"`).
- `TextTransform::id()` and `ImageTransform::id()` values (`"prepare_code_for_ai"`, `"dax_prettify"`, `"copy_base64_data_uri"`, etc.) used by Quick Transform settings and serialization.
- `settings.json` field names and `AppSettings` serde tags.
- Code language technical names (`Rust`, `C++`, `SQL`, `DAX`, `Power Query`, `JSON`, `YAML`, `TOML`) and file extensions.

---

## 4. CipherClipboard-Specific Gotchas

### 4.1 Text Expansion & Layout Widths
French and German labels are typically **20–35% longer** than English:
- **Quick-filter tabs (`All`, `Text`, `Links`, `Code`, `Colors`, `Files`, `Pinned`, `Images`):** Parameterize the existing `test_quick_filters_fit_on_single_row_at_initial_width` test in `src/main.rs` to run across **every supported `ResolvedLocale`** so a long translation can never silently cause tab wrapping or clipping.
- **Fixed layout reserves:** Audit `control_reserve` and `ComboBox::width(...)` in `src/app/settings_view.rs`, `right_reserve` in `src/app/chrome_view.rs`, and card header action buttons in `src/app/card_view.rs`.

### 4.2 Fonts & Scripts
- **Latin / European languages (`en`, `fr`, `de`, `es`, `it`, `pt`, `nl`):** Supported out of the box by the existing system fonts on macOS, Windows, and Linux.
- **CJK (`ja`, `zh`, `ko`):** Requires verifying CJK fallback font registration in `egui` (especially on Linux/Windows).
- **RTL (`ar`, `he`):** `egui` has limited built-in RTL layout and bidi shaping support; defer RTL until `egui` supports it cleanly.

### 4.3 Starter Cards, Embedded Changelog & Rhai Scripts
- **Starter cards (`docs/QUICK_START.md`, `docs/KEYBOARD_SHORTCUTS.md`, `docs/RHAI_SCRIPT_PROMPT.md`):** Seeded once into SQLite on first run. Ship optional localized versions under `docs/locales/<lang>/` (falling back to English when absent). Note: `docs/RHAI_SCRIPT_PROMPT.md` can stay English or be localized since AI assistants handle both.
- **Embedded `CHANGELOG.md` in Settings → About:** Keep `CHANGELOG.md` release notes in English and only translate the surrounding About/Changelog UI chrome so shipping releases never blocks on translating release notes.
- **Custom Rhai scripts:** User-authored `// @name:` and `// @tooltip:` metadata stay user-defined; built-in demo script (`filter_errors.rhai`) can stay English or select a localized header at seed time.

### 4.4 Approximate String Inventory (~400–550 strings)
| Area | Primary Files | Approx. Strings |
|---|---|---|
| Chrome, toolbar, filter tabs, Minimal menu, Windows tray | `src/app/chrome_view.rs`, `src/app/history_view.rs`, `src/platform/windows/tray.rs` | ~65 |
| Cards, badges, context menu, Paste Stack | `src/app/card_view.rs`, `src/app/card_menu.rs`, `src/app/paste_stack.rs` | ~110 |
| Dialogs & Password Generator | `src/app/dialogs.rs`, `src/app/generator_view.rs`, `src/app/shell_history_import.rs` | ~80 |
| Settings & Preferences | `src/app/settings_view.rs`, `src/settings.rs` | ~150 |
| Transforms & Workbench | `src/transform/mod.rs`, `src/app/workbench_view.rs`, `src/app/workbench.rs` | ~120 |

---

## 5. Recommended Phased Rollout

Implementing i18n incrementally avoids a massive, hard-to-review PR:

### Phase 1 — Foundation + First Target Language (e.g. French)
- Add `AppLanguage` (`System`, `En`, `Fr`) to `src/settings.rs` with OS auto-detection via `sys-locale`.
- Create `src/i18n.rs` and `locales/en.json` + `locales/fr.json` (embedded via `include_str!`).
- Add the **Language** dropdown under **Settings → General → Appearance**.
- Add automated unit tests:
  - JSON schema & 100% key/placeholder parity across all locales.
  - Multi-locale run of `test_quick_filters_fit_on_single_row_at_initial_width`.

### Phase 2 — Core Daily UI
- Migrate History view, search bar placeholders, quick-filter tabs, toolbar buttons, Minimal mode menu, card badges/actions/menus, dialogs, and Password Generator to `i18n`.
- Visually verify Dark/Light + Full/Minimal modes in both `en` and `fr` for truncation or wrapping issues.

### Phase 3 — Settings, Transforms, Workbench & Starter Cards
- Migrate `src/app/settings_view.rs`, `src/transform/mod.rs` (labels, tooltips, toasts, category names), `src/app/workbench_view.rs`, and `src/app/shell_history_import.rs`.
- Add localized starter cards under `docs/locales/fr/` (with English fallback).

### Phase 4 — Additional Languages & Maintenance
- Add new languages (`de`, `es`, etc.) by dropping in `locales/<lang>.json` and adding an `AppLanguage` variant — the parity & layout tests automatically validate completeness and UI fit in CI.
- Document the translation checklist in `CONTRIBUTING.md` / `AGENTS.md` so new features add keys to `locales/en.json` and all active locales together.
