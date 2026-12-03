# Performance Review - 2026-12-02

## Executive Summary
- **Health Score**: 8/10
- **Critical Issues**: 0
- **High Issues**: 1
- **Total Findings**: 7 (0 Critical, 1 High, 3 Medium, 3 Low)
- **Estimated Remediation Effort**: 8–12 hours
- **Evidence Commands Run**:
  - `grep -RInE 'recv_timeout|try_recv|request_repaint|changeCount|GetClipboardSequenceNumber|transaction\(|VACUUM|wal_checkpoint' src`
  - `grep -RInE 'syntect|CodeTheme|highlight|embedded_colors|file_refs|parse_file_list' src/app src/db`
  - `grep -RInE 'detect_code_language|parse_color|extract_colors|is_likely_secret|format_display_preview|get_filtered_indices' src/app`
  - Baseline verification from `baseline_evidence.txt` (HEAD `16fd0e4`, `rustc 1.100.0`, `cargo check` / `cargo clippy` / `cargo test` all exit 0; release benchmarks/flamegraphs not run).

## Measurement Summary
No performance measurements available. Release builds (`cargo build --release --locked --timings`), microbenchmarks (`cargo bench`), and CPU profiles (`cargo flamegraph` / `samply`) were not executed during this static audit. All cost estimates below are marked `[Inferred]` and grounded in exact source call sites and trigger frequencies.

The release profile in `Cargo.toml:158-163` is configured for maximum runtime throughput and compact binary size (`opt-level = 3`, `lto = "thin"`, `codegen-units = 1`, `panic = "abort"`, `strip = true`), and core invariants from `docs/CONCURRENCY_AND_PERF_LESSONS.md` are well preserved:
- OS change counters (`NSPasteboard.changeCount`, `GetClipboardSequenceNumber`) gate clipboard payload reads (`src/monitor.rs:50-53`, `src/platform/macos.rs:429`, `src/platform/windows/clipboard.rs:58`).
- Event-driven blocking (`crossbeam_channel::select!` in `src/hotkey.rs:143-190`; blocking `rx.recv()` when idle in `src/platform/linux.rs:712-717`) eliminates idle wakeups.
- `App::logic()` (`src/app/mod.rs:1989-2037`) handles hidden-window events with exact-deadline `request_repaint_after` for secret auto-clear and zero unconditional hidden polling.
- Image BLOBs are loaded lazily on demand (`src/db/mod.rs:1198`), cached in a 24-entry LRU `ImageTextureCache` (`src/app/mod.rs:38-127`), and gated by viewport visibility and a 2-image-per-frame decode budget (`src/app/history_view.rs:431`, `src/app/card_view.rs:1630-1659`).

---

## Findings

### Critical
No findings in this category.

### High

#### PERF-01: Per-frame full JSON parsing, pretty-printing, language re-detection, and full line counting on every code card
1. **Hot path**: Visible UI frame rendering (`ClipboardApp::ui` → `render_items_scroll_area` → `render_code_content` / `render_code_header_bar`), executing on every repaint for every `ItemKind::Code` card in the `visible_limit` batch (default 150 items, including offscreen cards inside the scroll area).
2. **Severity**: High
3. **Evidence**:
   - `src/app/card_view.rs:1066-1069` re-runs language heuristics every frame:
     ```rust
     fn render_code_content(ui: &mut egui::Ui, item: &ClipboardItem, is_dark: bool) -> ItemAction {
         let lang = item
             .code_language()
             .unwrap_or(crate::code::CodeLanguage::Rust);
     ```
   - `src/db/mod.rs:75-83` calls `detect_code_language(&self.content)` without caching; `src/code.rs:127-131` parses the entire payload with `serde_json`:
     ```rust
     fn is_json_snippet(trimmed: &str) -> bool {
         let is_bracketed = (trimmed.starts_with('{') && trimmed.ends_with('}'))
             || (trimmed.starts_with('[') && trimmed.ends_with(']'));
         is_bracketed && serde_json::from_str::<serde_json::Value>(trimmed).is_ok()
     }
     ```
   - `src/app/card_view.rs:1042-1051` then parses and pretty-prints the entire JSON payload a **second** time every frame just to render the `"Prettify"` button:
     ```rust
     if lang == crate::code::CodeLanguage::Json {
         if let Some(pretty) = crate::code::format_json(&item.content) {
             ui.with_layout(egui::Layout::right_to_left(egui::Align::Center), |ui| {
                 if ui
                     .small_button(format!("{} Prettify", icons::BRACKETS_CURLY))
                     .on_hover_text("Copy formatted JSON with indentation")
                     .clicked()
                 {
                     action = ItemAction::CopyTransformed {
                         content: pretty,
     ```
   - `src/code.rs:412-415`:
     ```rust
     pub(crate) fn format_json(text: &str) -> Option<String> {
         let val: serde_json::Value = serde_json::from_str(text.trim()).ok()?;
         serde_json::to_string_pretty(&val).ok()
     }
     ```
   - `src/app/card_view.rs:1110-1116` also scans all lines of `item.content` (up to `MAX_TEXT_LENGTH = 500_000` bytes) and allocates `preview: String` + `Vec<&str>` *before* checking `ui.is_rect_visible(approx_rect)` at line 1129:
     ```rust
     let preview: String = item
         .content
         .lines()
         .take(8)
         .collect::<Vec<&str>>()
         .join("\n");
     let has_more = item.content.lines().count() > 8;
     ```
4. **Observed/expected cost**: `[Inferred]` For a history containing several 50–500 KB JSON or code payloads (common for API responses/logs), each visible frame performs 2× full `serde_json::Value` DOM deserialization, 1× full pretty-print `String` allocation, and a full-buffer line count per code card — easily adding tens of milliseconds per frame and causing visible scroll/typing jank.
5. **Impact**: UI jank, high main-thread CPU spikes, and transient heap churn during scrolling, hovering, or typing in the search bar.
6. **Recommendation**:
   - Precompute `code_language: Option<CodeLanguage>` once on `ClipboardItem` inside `Database::classify_raw_rows` (`src/db/mod.rs:1090`), matching how `embedded_colors` and `file_refs` are already precomputed.
   - Render the `"Prettify"` button unconditionally when `lang == CodeLanguage::Json`, and invoke `crate::code::format_json(&item.content)` lazily only inside `if ui.small_button(...).clicked()`.
   - Replace `item.content.lines().count() > 8` with `item.content.lines().nth(8).is_some()` (or collect up to 9 lines in one pass without intermediate `Vec`).
   - **Verification**: Profile a history with 20 × 200 KB JSON clips while scrolling using `cargo flamegraph --bin CipherClipboard` (release build) and confirm `serde_json` disappears from the render loop.

---

### Medium

#### PERF-02: Unindexed full-table scans on every clipboard insert for duplicate lookup and byte-budget pruning
1. **Hot path**: Background clipboard capture (`monitor.rs` → `Database::insert_with_excel`, `insert_secret`, `insert_files`, `insert_image`), executing inside the SQLite `Mutex` + transaction on every new clipboard item.
2. **Severity**: Medium
3. **Evidence**:
   - Schema indexes in `src/db/mod.rs:358-359, 393` cover only `(id DESC)`, `(kind, id DESC)`, and `(is_pinned, id DESC)`.
   - `src/db/mod.rs:635-639` and `718-722` scan `content = ?1` twice per text insert without a content/hash index:
     ```rust
     "SELECT label, notes, is_pinned
      FROM clipboard_history
      WHERE content = ?1 AND kind IN ('text', 'url', 'code', 'color', 'secret')
      ORDER BY id DESC LIMIT 1"
     ```
     ```rust
     "DELETE FROM clipboard_history
      WHERE content = ?1 AND kind IN ('text', 'url', 'code', 'color', 'secret')"
     ```
   - `src/db/mod.rs:665-669` and `967-971` compare full `image_data` BLOBs twice per image insert:
     ```rust
     "DELETE FROM clipboard_history
      WHERE kind = 'image' AND width = ?1 AND height = ?2 AND image_data = ?3"
     ```
   - `src/db/mod.rs:541-550` runs a full unpinned table scan on **every** insert to sum payload lengths:
     ```rust
     let total_bytes: u64 = tx
         .query_row(
             "SELECT COALESCE(SUM(LENGTH(CAST(content AS BLOB)) + COALESCE(LENGTH(image_data), 0)), 0)
              FROM clipboard_history
              WHERE is_pinned = 0",
     ```
4. **Observed/expected cost**: `[Inferred]` Under SQLCipher (where every 4 KB page read requires AES-256 decryption + HMAC verification), computing `LENGTH(image_data)` and comparing `content`/`image_data` across thousands of rows and multi-MB PNGs forces SQLite to decrypt large portions of the database on every insert while holding `DatabaseInner::conn` (`Mutex<Connection>`), blocking UI `get_recent` / `get_image_data` calls.
5. **Impact**: DB write latency, SQLCipher CPU overhead, and occasional UI stutter when a clipboard capture overlaps with a UI query on large vaults (100+ MB / 10k+ rows).
6. **Recommendation**:
   - Add indexed `content_hash INTEGER` (64-bit hash computed outside the `Mutex`) and `byte_len INTEGER` columns via schema migration, with an index on `(kind, content_hash)` and `(is_pinned, id DESC, byte_len)`.
   - Narrow duplicate queries with `content_hash = ? AND content = ?` (and `image_data = ?` only on hash hit) and sum `byte_len` from the covering index without touching overflow pages.
   - **Verification**: Add a release `criterion` benchmark inserting 1,000 items (including 50 × 2 MB PNGs) into an encrypted DB and compare p99 insert latency before/after.

#### PERF-03: Detached per-action OCR worker threads without concurrency cap or shutdown join
1. **Hot path**: User-triggered image OCR (`ClipboardApp::start_image_ocr`), invoked from card actions/context menus.
2. **Severity**: Medium
3. **Evidence**: `src/app/mod.rs:1326-1342`:
   ```rust
   let ocr_tx = self.services.ocr_tx.clone();
   let ctx_clone = ctx.clone();
   let thread_name = format!("image-ocr-worker-{id}");
   let spawn_res = std::thread::Builder::new()
       .name(thread_name)
       .spawn(move || {
           let res = crate::platform::extract_text_from_png(&png_bytes)
               .map(|text| (id, text))
               .map_err(|err| (id, err));
           let _ = ocr_tx.send(res);
           ctx_clone.request_repaint();
       });
   ```
   The returned `JoinHandle` is dropped immediately and not tracked in `AppServices::shutdown()` (`src/app/mod.rs:219-227`).
4. **Observed/expected cost**: `[Inferred]` Violates `docs/CONCURRENCY_AND_PERF_LESSONS.md` §1 ("join owned workers on shutdown" and "Serialize OS side effects with a single worker instead of detached per-action threads"). Rapid OCR requests spawn concurrent native Vision/WinRT OCR jobs that compete for CPU/RAM and can finish out of order, overwriting the user's clipboard with a stale result.
5. **Impact**: CPU/memory spikes on rapid triggers, out-of-order clipboard races, and unjoined OS threads during shutdown.
6. **Recommendation**:
   - Replace per-action thread spawning with a single persistent `image-ocr-worker` thread (started lazily or in `AppServices`) fed by a bounded channel, coalescing or serializing requests and joining cleanly on `AppServices::shutdown()`.
   - **Verification**: Trigger OCR on two images back-to-back and verify only one worker thread exists and exits cleanly on app quit.

#### PERF-04: `get_filtered_indices()` allocates and scans `self.items` up to 3 times per visible UI frame
1. **Hot path**: Every visible frame in `ActiveView::History`.
2. **Severity**: Medium
3. **Evidence**:
   - `src/app/mod.rs:1909-1934` allocates a new `Vec<usize>` scanning all `self.items` (up to `MAX_LOADED_HISTORY_ROWS = 25_000` at `src/app/mod.rs:233`):
     ```rust
     fn get_filtered_indices(&self) -> Vec<usize> {
         let filter = self.content_filter;
         self.items
             .iter()
             .enumerate()
             .filter_map(|(idx, item)| { ... })
             .collect()
     }
     ```
   - Called 3 times in a single `ClipboardApp::ui()` frame:
     1. `src/app/mod.rs:1055` (`handle_keyboard_navigation`)
     2. `src/app/chrome_view.rs:281` (`render_paste_stack_mode_chip`, whenever Paste Next is active)
     3. `src/app/history_view.rs:43` (`render_central_panel`)
4. **Observed/expected cost**: `[Inferred]` With 25,000 loaded rows, 3× `Vec<usize>` allocations (~200 KB each) and 75,000 item checks occur on every single mouse move or scroll frame (60–120 FPS).
5. **Impact**: Avoidable main-thread CPU and allocator churn at high history sizes.
6. **Recommendation**:
   - Cache `filtered_indices: Vec<usize>` on `ClipboardApp` and recompute it only in `refresh_items()` and when `self.content_filter` changes (parallel to `self.filter_counts`), borrowing `&[usize]` across keyboard navigation, top chrome, and the central panel.
   - **Verification**: Unit test that switching `content_filter` or calling `refresh_items()` updates cached indices identically to `get_filtered_indices()`, and verify zero per-frame `Vec<usize>` allocations in a profiler.

---

### Low

#### PERF-05: Continuous 60–120 FPS repaints during static (non-animating) phases of toast and copy-pulse overlays
1. **Hot path**: Visible UI frame rendering whenever a toast (2.5s) or copy pulse (0.6s) is active.
2. **Severity**: Low
3. **Evidence**:
   - `src/app/chrome_view.rs:532-543`:
     ```rust
     let elapsed = toast.shown_at.elapsed();
     if elapsed >= Duration::from_millis(2500) {
         self.toast = None;
         return true;
     }

     ui.ctx().request_repaint();
     let alpha_factor = if elapsed < Duration::from_millis(1800) {
         1.0_f32
     } else {
         (1.0_f32 - ((elapsed.as_millis() as f32) - 1800.0) / 700.0).clamp(0.0, 1.0)
     };
     ```
   - `src/app/card_view.rs:197-205` draws a constant-alpha border for 600ms (`src/app/history_view.rs:467-469`) yet requests an immediate repaint every frame:
     ```rust
     if state.is_pulse {
         ui.painter().rect_stroke(
             card_rect,
             rounding,
             egui::Stroke::new(2.0, crate::theme::success_color(state.is_dark)),
             egui::StrokeKind::Inside,
         );
         ui.ctx().request_repaint();
     }
     ```
4. **Observed/expected cost**: `[Inferred]` For every toast, the first 1.8s triggers ~108–216 full-window GPU/CPU repaints where nothing changes on screen; for every copy pulse, 0.6s triggers ~36–72 static repaints.
5. **Impact**: Unnecessary GPU/CPU wakeups and battery drain on laptops during routine copy/toast interactions.
6. **Recommendation**:
   - In `render_toast`, call `ui.ctx().request_repaint_after(Duration::from_millis(1800).saturating_sub(elapsed))` while `elapsed < 1800ms`, and only call `request_repaint()` during the 700ms fade-out window.
   - In `paint_card_overlays` (or `render_items_scroll_area`), schedule a single `ctx.request_repaint_after(Duration::from_millis(600).saturating_sub(at.elapsed()))` to clear the static pulse border when it expires.
   - **Verification**: Log frame counts during a 3-second idle window after triggering a toast and confirm frame count drops from ~150+ to ~45 (fade-out only).

#### PERF-06: `rgba_to_png` clones the entire RGBA buffer instead of encoding from the borrowed slice
1. **Hot path**: Clipboard image capture (`monitor.rs:269` → `media::rgba_to_png`), executed once per newly copied image.
2. **Severity**: Low
3. **Evidence**: `src/media.rs:82-95`:
   ```rust
   pub(crate) fn rgba_to_png(width: usize, height: usize, rgba: &[u8]) -> Result<Vec<u8>, MediaError> {
       ...
       let img: RgbaImage = ImageBuffer::from_raw(width_u32, height_u32, rgba.to_vec())
           .ok_or(MediaError::InvalidBufferLength)?;

       let mut png_bytes = Vec::new();
       img.write_to(&mut Cursor::new(&mut png_bytes), image::ImageFormat::Png)?;
       Ok(png_bytes)
   }
   ```
4. **Observed/expected cost**: `[Inferred]` For a 4K/Retina screenshot (e.g., 3840×2160×4 ≈ 33.2 MB), `rgba.to_vec()` allocates and memcpys an extra 33.2 MB buffer solely to satisfy `ImageBuffer<Rgba<u8>, Vec<u8>>`.
5. **Impact**: Peak RSS spike and extra memory bandwidth during large screenshot captures.
6. **Recommendation**:
   - Validate `rgba.len() == expected_len` and encode directly from the borrowed `&[u8]` slice using `image::codecs::png::PngEncoder::new(&mut png_bytes).write_image(rgba, width_u32, height_u32, image::ExtendedColorType::Rgba8)?`.
   - **Verification**: Run existing `media::tests::test_png_roundtrip` and verify peak allocation drops by 1× RGBA buffer size.

#### PERF-07: `is_sql_snippet` allocates an uppercased copy of the entire string to match short ASCII prefixes
1. **Hot path**: Text classification on insert (`db/mod.rs:524`) and currently per-frame via `item.code_language()` (`src/app/card_view.rs:1067`).
2. **Severity**: Low
3. **Evidence**: `src/code.rs:138-150`:
   ```rust
   fn is_sql_snippet(trimmed: &str) -> bool {
       const SQL_PREFIXES: &[&str] = &[
           "SELECT ",
           "INSERT INTO ",
           "UPDATE ",
           "DELETE FROM ",
           "CREATE TABLE ",
           "ALTER TABLE ",
           "DROP TABLE ",
       ];
       let upper = trimmed.to_uppercase();
       SQL_PREFIXES.iter().any(|p| upper.starts_with(p))
   }
   ```
4. **Observed/expected cost**: `[Inferred]` Allocates up to 500 KB (`MAX_TEXT_LENGTH`) on the heap just to test prefixes of at most 13 ASCII bytes (`"CREATE TABLE "`).
5. **Impact**: Unnecessary heap allocation during classification of large non-JSON/HTML/Shell text clips.
6. **Recommendation**:
   - Use zero-allocation ASCII prefix comparison: `SQL_PREFIXES.iter().any(|p| trimmed.get(..p.len()).is_some_and(|head| head.eq_ignore_ascii_case(p)))`.
   - **Verification**: Existing `code::tests::test_detect_sql` passes with zero heap allocations.

---

## Quick Wins
1. **Lazy JSON prettify + `nth(8)` line check (`PERF-01`)** — ~15 lines in `src/app/card_view.rs:1042-1116`; eliminates per-frame `serde_json::to_string_pretty` and full-string line scans immediately.
2. **Exact-deadline repaint for toast static phase & copy pulse (`PERF-05`)** — ~10 lines in `src/app/chrome_view.rs:538` and `src/app/card_view.rs:204`; eliminates >100 idle repaints per toast.
3. **Zero-allocation `is_sql_snippet` prefix check (`PERF-07`)** — 3-line change in `src/code.rs:148-149`.
4. **Zero-copy `PngEncoder::write_image` in `rgba_to_png` (`PERF-06`)** — ~8-line change in `src/media.rs:89-93`.

## Recommended Actions
1. **Immediate (Next PR — UI Frame Latency)**: Fix `PERF-01` (precompute `code_language` on `ClipboardItem`, make JSON prettify lazy on button click, use `lines().nth(8).is_some()`) and `PERF-04` (cache `filtered_indices` on `ClipboardApp`).
2. **Short-Term (Concurrency & Polish)**: Fix `PERF-03` (replace detached OCR threads with a single joined `image-ocr-worker`), `PERF-05` (exact-deadline toast/pulse repaints), `PERF-06` (zero-copy PNG encode), and `PERF-07` (`eq_ignore_ascii_case` SQL prefix check).
3. **Medium-Term (Scale & Benchmarking)**: Fix `PERF-02` (add `content_hash` + `byte_len` indexed columns for O(log N) dedup and overflow-page-free `prune_in_tx`) and add a small `criterion` benchmark suite for DB insert/prune and text classification to establish a repeatable release baseline.

---

## Coverage
- **1. Measurement Baseline**: Reviewed (`Cargo.toml` release profile verified; no release benchmarks/flamegraphs run — explicitly marked as absent).
- **2. Clipboard and Image Path**: Reviewed (`src/monitor.rs`, `src/media.rs`, `src/platform/macos.rs`, `src/platform/windows/clipboard.rs`) — 1 Low finding (`PERF-06`).
- **3. Database and Keyring**: Reviewed (`src/db/mod.rs`, `src/crypto.rs`) — 1 Medium finding (`PERF-02`); keyring is read once at startup and `VACUUM`/WAL checkpoint is isolated to explicit full clear (`src/db/mod.rs:1378-1380`).
- **4. Concurrency and Wakeups**: Reviewed (`src/hotkey.rs`, `src/monitor.rs`, `src/platform/mod.rs`, `src/platform/linux.rs`, `src/app/mod.rs`) — 1 Medium finding (`PERF-03`).
- **5. UI Frame Work (`eframe`/`egui`)**: Reviewed (`src/app/mod.rs`, `src/app/history_view.rs`, `src/app/card_view.rs`, `src/app/chrome_view.rs`, `src/app/settings_view.rs`) — 1 High (`PERF-01`), 1 Medium (`PERF-04`), 1 Low (`PERF-05`).
- **6. Allocation, Clone, and Type Choices**: Reviewed (`src/code.rs`, `src/media.rs`, `src/app/card_view.rs`, `src/app/mod.rs`) — covered in `PERF-01`, `PERF-04`, `PERF-06`, `PERF-07`.
- **7. Build/Release Tradeoffs**: No findings in this category (`Cargo.toml:158-163` has `opt-level = 3`, `lto = "thin"`, `codegen-units = 1`, `panic = "abort"`, `strip = true`, and debug logging in `src/monitor.rs:281-320` and `src/crypto.rs:113-215` is properly `#[cfg(debug_assertions)]`-gated).
