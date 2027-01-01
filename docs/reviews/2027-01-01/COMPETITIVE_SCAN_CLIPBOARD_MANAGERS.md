# Competitive Scan — Open-Source macOS Clipboard Managers

- **Date:** 2027-01-01
- **Scope:** CipherClipboard vs. dedicated open-source macOS clipboard managers listed in `zach0028/open-source-mac-os-apps` (fork of the deleted `sindresorhus/open-source-mac-os-apps`, 1,453 apps).
- **Sources:** fork's `applications.json` / `archived-applications.json` / `repo-stats.json`; live GitHub API metadata (stars, license) fetched 2027-01-01; all 33 manager READMEs (fetched branch-agnostically via the API readme endpoint).
- **Verification:** every "we lack X" claim below was checked against `dev/clipboard/src` (feature greps; zero hits = gap). Quick wins cross-checked against `docs/FEATURE_IDEAS_ROADMAP.md` and `docs/IMPLEMENTATION_PLAN_SNIPPETS.md`. The fork's own stats file is partial (recently-active repos only); stars for Maccy/CopyQ/Clipy/Flycut et al. were cross-checked via the API.

---

## 1. The list's macOS clipboard managers

The list has no dedicated "Clipboard" category — managers are scattered across `productivity` / `utilities` / `menubar` / `security`. Star counts as fetched 2027-01-01.

### Established classics

| App | ★ | Stack | License | Positioning |
|---|---|---|---|---|
| Maccy | 22,846 | Swift | MIT | Lightweight, keyboard-first, native. The reference for "fast & native"; text recognition in images, no encryption/snippets |
| CopyQ | 12,920 | C++/Qt | GPL-3.0 | Cross-platform power tool: tabs, notes+tags, ignore rules (windows/text), full CLI + scripting, Vim-like editor |
| Clipy | 9,058 | Swift | MIT | Menu-bar history + snippets (⌘⇧V / ⇧⌘B); revived 2026 with Apple Silicon support; no OCR/encryption |
| Slack Clipboard | 5,965 | C++ | GPL-3.0 | Terminal-first, CLI-driven (`cb paste69`, regex remove), works across all terminals |
| Flycut | 2,704 | ObjC | MIT | Minimal Jumpcut fork "for developers" |
| Yippy | 401 | Swift | MIT | Simple history; dormant since 2024 |

### Privacy / encryption-first — direct competitors

| App | ★ | Stack | License | Positioning |
|---|---|---|---|---|
| Nimclip | 76 | Swift | Apache-2.0 | Menu bar, Vision OCR index, **built-in on-device translation** (Apple Translation framework) |
| CoPanda | 42 | Rust/TS | GPL-3.0 | Offline OCR; `#link`/`#image` filters + auto-rule tags; per-type retention ("links for months, pictures for a day, one app never"); paste-as Markdown/JSON/`rgb()`/curl |
| SaneClip | 36 | Swift | PolyForm Shield ⚠️ | Touch ID biometric lock w/ grace period, AES-256-GCM, optional iCloud, password detection (source-available, $14.99 — borderline for an OSS list) |
| Clipsa | 14 | Rust/TS | MIT | AES-256-GCM + Keychain, **Touch ID lock**, ⌘1–9, app exclusions, count+age limits, tray pause |
| Tameo | 11 | Swift | MIT | Clipy-style clean-room: **always-on AES-GCM** (Keychain key, no off switch), Vision OCR search, snippet folders + Clipy import, app exclusions, 1–0 paste, ⌥ plain / ⌃ transform paste, Sparkle updates, signed+notarized, zero telemetry |
| Mimer | 9 | Swift | MIT | Dev-focused: type-aware cards, ⌘K transforms w/ live preview, scoped search (`type:` `app:` `is:fav` `/regex/`), paste stack, ⌘O open commit/issue/`file:line`, encrypted at rest |
| Recall | 10 | Swift | GPL-3.0 | **On-device semantic search**, self-deleting credentials, 2FA codes, opt-in link enrichment; "built as if it were a credential thief" |
| Clipward | 7 | Swift | MIT | AES-256, auto-clearing clipboard, every data type kept, macOS 10.13+, zero network |
| SmartClip | 10 | Swift | MIT | AES-GCM + Keychain, sensitive-content masking + **per-entry retention**, nearby-Mac sharing w/ 6-digit code approval, encrypted notes, QR/image-text recognition |
| Offsend | — | Swift | — | Prepares projects/files/clipboard **for AI tools** by masking sensitive data (direct rival to our AI prompt prep) |

### Modern UX / feature-rich

| App | ★ | Stack | License | Positioning |
|---|---|---|---|---|
| PasteFerry | 228 | Dart/Go | AGPL-3.0 | P2P end-to-end-encrypted clipboard + file/folder sync: Mac↔Win↔Linux↔Android, no server |
| Clipbara | 288 | Swift | GPL-3.0 | All types incl. HTML, iCloud + iPhone app, pinboards, **editable Quick Look**, link previews, **URL schemes** (`clipbara://toggle\|queue`), JSON import/export, 4 locales |
| Pesty | 222 | Swift | MIT | Faithful Paste.app clone: slide-up strip, **color-coded cards per source app**, pinboards w/ colors, card rename, iCloud sync, ⌘1–9, count/age limits, signed+notarized |
| Whisk | 39 | Swift | GPL-3.0 | Liquid Glass panel **at pointer position**, per-app icon+tint cards, operators `app:` `type:` `pinned`, app+category chips, 20-step undo, retention 24h/7d/30d, pause + app exclusions, link previews, **layout-aware hotkeys** (AZERTY/Dvorak live) |
| Zapthen | 19 | Swift | MIT | All-in-one (PopClip-style bar, launcher, history, menu-bar hiding) + **`zapthen-mcp`** bridge so Claude Code/Desktop can query history |
| yabbistir | 17 | Swift | MIT | Panel **under the text caret**; JS extension ecosystem (36 extensions, signed catalog, permission prompts); 9 languages |
| ClipboardRouter | 14 | Swift | MIT | Search by content/app/domain/type/date/folder/tag; Smart Views; nested folders + tags; auto-organize rules; reviewed custom actions; vault + public-key encrypt-to-share |
| ClipFlow | 13 | Swift | — | Terminal-style ↑↓ navigation, **cursor-following popup**, non-focusable, multi-monitor |
| Clipnest | 13 | Go/TS | MIT | Keyboard-first ⌘K panel, 1–9 paste, sequential paste, pinned panel, OCR (Vision + WinRT), snippet global hotkeys, ZIP export/import, notarized |
| Kopi | 11 | Rust/TS/Swift | MIT | Menu bar, all types, OCR, pinboards, **snippets with placeholders** (date/newest-clip/blank), count/age/size limits, **E2E-encrypted LAN sync**, macOS+Windows |
| encore | 13 | Swift | MIT | Collections, retention rules by size+type, memory-only mode, hidden from screen sharing, timed pause, per-app retention, per-app plain-text paste, E2E Mac-to-Mac |
| PasteIt | 11 | Swift | MIT | Visual timeline, OCR search, **preview→edit→paste**, pins in folders, paste stack, **read-only local MCP server** |
| clip'M | 9 | Swift | MIT-ish | ClipMenu port: snippet folders, image-only search, hover previews, user-programmed actions, Homebrew cask |
| WolfClip | 8 | Swift/GTK4 | Apache-2.0 | Win+V style, instant paste, ⌘1–9, macOS+Linux |
| Tietie | 7 | Swift/.NET | MIT | Chinese-first, Mac+Windows, number-key paste, image-text search |
| Kurenai | 6 | Swift | MIT | ⌘; history / ⌘I saved lists, paste queue, ⇧⌘C column→queue, **keyboard-layout typo auto-fix** (ghbdtn→привет) |
| Copia | 5 | Swift | MIT | Multi-select paste in chosen reading order |

### Cross-device sync

- **PasteFerry** (228★, above): P2P E2E clipboard + file sync across four platforms.
- **Clipy XPlatform** (JunWeiUp, 136★, Swift/Dart/TS): LAN clipboard + files (up to 1 GiB) + screenshots + OCR + Android notification mirroring across macOS/Windows/Android.
- Sync features inside otherwise-dedicated apps: Pesty / Clipbara / SaneClip (iCloud), Kopi / encore (E2E LAN), SmartClip (nearby Macs with code approval).

### Context: clipboard history is commoditizing

Bundled into all-in-one tools (mentioned for context, not compared as peers): Fenestra, Hop, MeowOut, Sysbar, OmniMac, Whoprrr, Menew; notch/Dynamic-Island apps FunNotch, GravityNotch, Vortex, Çentik, Polka; launchers Foundry, Keylane, Lodestar, Lumio, Volant. Adjacent utilities (not managers): TRex, Pixlift, Snap2Link, CaptuocrToy (OCR capture), Pasteboard Viewer (inspector), Soduto (KDE Connect sharing), WhisPaste (dictation).

---

## 2. CipherClipboard vs. the field

### Where we lead (keep defending these)

- **Multi-step Transform Workbench** with per-step undo + sandboxed Rhai (text *and* image) scripts — every competitor has at most one-shot transforms (Mimer ⌘K, Whisk paste-as, Tameo ⌃-paste, ClipboardRouter deterministic actions). Nobody has a staging canvas.
- **Excel/Power BI niche:** Form Mode (cell-by-cell Paste Next), transpose/clean/dedup, DAX & Power Query formatters/sanitizers. Zero overlap with the field.
- **Total-recall imports:** shell history curation (Zsh/Bash/PSReadLine) and **Ditto.db import** are unique; file-clipboard history is shared with ~10 others.
- **Storage:** byte-based budget with live encrypted-DB tracking is unique (others use count/age); OCR **and** QR indexing (QR is unique); AI prompt sanitization (only Offsend competes).
- **Security depth:** whole-DB SQLCipher covering images/OCR/annotations, fail-closed keyring, secret detection/masking, password-manager concealment respect, direct secret entry, drag-out block for secrets.
- **Formatted text:** RTF *and* HTML captured, re-published on copy/paste/drag-out (Whisk/Clipbara/Tameo capture RTF; none mention HTML republish + drag-out).
- **Cross-platform:** macOS+Windows+Linux with shared shortcuts — only CopyQ, Kopi, WolfClip, Tietie, Clipnest, PasteFerry, Clipy XPlatform overlap, and none match our feature set on all three.
- Delete-undo, i18n parity tests, WCAG themes, starter cards — solid hygiene most lack.

### Where we trail (gaps, verified in code)

- **No macOS menu-bar item** — `tray.rs` is Windows-only (`NSStatusItem`: 0 hits); every native competitor lives in the menu bar.
- **⌘1–⌘9 shortcuts are slot-based, not pin-stable** — we already have `Cmd/Ctrl+1..9` quick-copy for the first nine visible rows (`src/app/keyboard.rs`), but unlike Maccy-style permanent pin shortcuts, an item's number changes as history reorders.
- **Window doesn't open at the cursor/caret** (0 hits) — yabbistir, Tameo, Whisk, ClipFlow all do.
- **No per-app exclusion list or capture pause** (0 hits) — Whisk, Tameo, Clipsa, encore, SmartClip, ClipboardRouter, Kopi, Tameo all have both. We only auto-respect password-manager concealed markers.
- **No age-based retention** — only `auto_clear_secret_secs` (secrets) + byte budget. Whisk/Pesty/Kopi/encore/SmartClip/CoPanda all expire by age.
- **No snippets** — only pins. (Kopi/Clipy/ClipM/Tameo/Clipnest have them; deferred design doc exists — see quick win #8.)
- **No tags/folders/pinboards** — flat Pinned view only (ClipboardRouter nested folders+tags, Pesty/Clipbara/Kopi/ClipM pinboards, PasteIt folders, CoPanda auto-rule tags).
- **No search operators or regex** (0 hits) — Mimer (`type:`/`app:`/`/regex/`), Whisk (`app:`/`type:`/`pinned`), ClipboardRouter (domain/type/date/tag/folder).
- **No Touch ID/biometric lock** (0 hits) — SaneClip, Clipsa.
- **No URL scheme / AppleScript / Shortcuts** (0 hits) — Clipbara, encore.
- **No CLI, no MCP** — CopyQ's CLI+scripting is legendary; Zapthen and PasteIt ship MCP servers.
- **No source-app icons** — we track `via <app>` as text only; Whisk/Pesty color-code cards per app.
- **Ad-hoc signed, unnotarized macOS builds** — the README documents the `xattr -dr com.apple.quarantine` ritual and Accessibility re-grant on every upgrade. Pesty/Tameo/Clipnest/Kopi are signed+notarized; clip'M ships a Homebrew cask. **This is our single biggest adoption friction.**
- **No update check** (0 hits) — Nimclip/Tameo/Clipnest/Kopi all notify.
- Minor: no link previews (Whisk/Clipbara/Recall), no inline edit-in-preview (PasteIt/Clipbara), no extension ecosystem (yabbistir), no sync, no semantic search (Recall).

### Strategic read

"Encrypted clipboard" and "OCR search" are now table stakes (8+ each) — no longer differentiators. The real moat remains the Workbench, the Excel/Power BI tooling, total-recall imports, AI prep, and cross-platform parity. The field's frontier is **native macOS ergonomics + trust/distribution**. Quick wins should target exactly that.

---

## 3. Quick wins (ordered by value ÷ effort)

### Tier 1 — days of work, high visibility

1. **Pin-stable ⌘1–⌘9 shortcuts** — we already have slot-based `Cmd/Ctrl+1..9` quick-copy for the first nine visible rows; upgrade pinned items to permanent shortcuts that follow the item (Maccy-style) instead of its position. Every serious competitor has some form of number-key paste (Pesty, Kurenai, Kopi, Tameo, Clipsa, Clipward, WolfClip, Clipnest).
2. **macOS menu-bar item** (`NSStatusItem` in `src/platform/macos.rs`, mirroring `tray.rs`): recent/pinned submenu, Pause capture, Toggle window, Quit. Converts a "window app" into an ambient utility; matches ~all native competitors.
3. **Open the toggle window at the cursor** (and on the monitor under it) in `platform/macos.rs` window placement + `window_state.rs`. yabbistir ("under the caret, never on top"), Tameo, Whisk, ClipFlow. Big perceived-speed win for a hotkey-driven app.
4. **Per-app capture exclusion + pause capture.** We already record source-app bundle IDs (`record_source_app`) — add an exclusion list UI in `settings_view/security.rs` + a filter in `monitor.rs`, and a pause toggle in settings/menu bar. Whisk/Tameo/Clipsa/encore/SmartClip/ClipboardRouter/Kopi all ship this; it's the #1 privacy-control ask after password-manager handling.
5. **Age-based retention** (24h / 7d / 30d / never) alongside the byte budget — extend the existing pruning SQL in `db/mod.rs` + Vault & Security settings. Whisk, Pesty, Kopi, encore (per-type), SmartClip (per-entry), CoPanda.
6. **Source-app icons on cards** — `NSWorkspace iconForFile` per recorded bundle ID in `card_view/meta.rs`; optionally tint by app. Whisk/Pesty.

### Tier 2 — 1–2 weeks each

7. **Search operators + regex** — `is:pinned`, `has:ocr`, `has:qr`, `from:<app>`, `type:`… `FEATURE_IDEAS_ROADMAP.md` #6 already proposes this; Mimer/Whisk/ClipboardRouter validate it. Regex unlocks power users (CopyQ-style).
8. **Ship the snippets plan** — `docs/IMPLEMENTATION_PLAN_SNIPPETS.md` already designs `{{clipboard}}`/`{{date}}`/`{{datetime}}` placeholders with file-based storage and secret-hygiene rules. Kopi/Clipy/ClipM/Tameo prove demand; converts pins into a real snippet library with near-zero design risk. *Already designed, ship it.*
9. **Notarized Developer ID signing + Homebrew cask** — update `scripts/package-macos.sh`/CI. Kills the quarantine/xattr ritual *and* the Accessibility re-grant-on-every-upgrade problem documented in the README. Cheapest trust upgrade available ($99/yr).
10. **URL scheme + AppleScript/Shortcuts support** — `cipherclipboard://toggle|paste|clear` via `CFBundleURLTypes` + an open-URL handler; optionally an `osascript` dictionary. Clipbara (`clipbara://toggle|queue`), encore. Unlocks Raycast/Alfred/Shortcuts/automation users.
11. **Opt-in update check** against GitHub Releases (we already publish releases + embedded changelog). Nimclip/Tameo/Clipnest/Kopi all do it; we currently have zero update awareness.
12. **Small CLI** (`cipherclipboard search|copy|paste|list`) behind a Developer Tools setting — CopyQ's CLI/scripting is its killer feature; Slack Clipboard is CLI-first. Also the prerequisite for…
13. **Read-only local MCP server** — Zapthen (`zapthen-mcp`) and PasteIt both ship one; extends our AI-prompt-prep positioning into "your AI agents can safely query your encrypted history (secrets masked)". Medium effort, high differentiation.

### Tier 3 — cheap-ish, compounds the privacy brand

14. **Touch ID app lock** — `objc2`'s LocalAuthentication (objc2 already in-tree for Vision): optional biometric unlock of the window/vault. SaneClip, Clipsa. Pairs with the fail-closed keyring story.
15. **Tags** (one label per item + filter chip) as a stepping stone to folders — CoPanda's auto-rule tags ("every copy from Slack gets #work") are a nice twist; ClipboardRouter's nested folders are the endgame.
16. **Opt-in link previews** (title/favicon/lead image, cached, never for secrets) — Whisk, Clipbara, Recall (opt-out enrichment).
17. **Render stored HTML in Quick Look** — we already capture HTML opaquely; a read-only preview closes the loop with Clipbara/PasteIt. (Heavier: egui has no HTML layout — consider later.)

### Not quick wins (longer-term, pick strategically)

E2E sync (CloudKit/iCloud the macOS-native path — Pesty/Clipbara/SaneClip; or LAN/P2P — Kopi/PasteFerry), on-device semantic search (Recall), JS/Wasm extension ecosystem (yabbistir/Zapthen packs), iPhone companion (Clipbara), on-device translation (Nimclip).