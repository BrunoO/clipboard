# CipherClipboard Quick Start

Welcome! CipherClipboard quietly remembers the things you copy, so you can find
and reuse them later. Your history is stored in an encrypted local vault.

## 1. Start with the basics

1. Copy some text, a link, a code snippet, a color, or an image in any app.
2. Open CipherClipboard. The copied item should appear at the top of the list.
3. Use the search box to find an older item. Space-separated terms match
   entries containing all terms across content, labels, notes, and source apps
   (for example, `chrome invoice`), and `"quoted phrases"` match exact text.
   The tabs narrow the list to types such as **Text**, **Links**, **Code**,
   **Colors**, **Images**, and **Pinned**.
4. Select an item or use its **Copy** button to put it back on the clipboard.
   Paste it into the app you are working in. Items marked **Formatted** keep
   their original styling in rich-text apps; `Shift+Enter` always copies plain
   text (you can turn formatting off in **Settings → General → Behavior**).

CipherClipboard runs in the background. Use the **Toggle Window** shortcut to
show or hide it: `⌘⇧V` on macOS, or `Ctrl+Shift+V` on Windows/Linux. By
default the window appears next to your pointer, on the monitor you are working
on — turn **Open at cursor position** off in **Settings → General → Behavior**
to keep its last position instead. You can
change or disable shortcuts in **Settings → Global Shortcuts**, and enable
**Start at logon** in **Settings → General** to launch quietly in the background
when you sign in. See the pinned **Keyboard Shortcuts** card for the full
shortcut list.

## 2. Keep useful items

- **Pin** an item from its card controls or `⋯` menu. Pinned items are kept out
  of automatic pruning and **Clear All**. Find them any time in the **Pinned**
  tab.
- Add a **label** or **notes** from the card menu to make an item easier to find.
- Delete a single item from its card, or select it and press `Delete`. A
  5-second **Undo** toast (or `⌘/Ctrl+Z` when the search box is empty) restores
  an accidentally deleted entry with its original metadata; unpinning only
  makes an item eligible for normal cleanup again.
- **Quick Look / Split Preview:** Widen the window (`≥ 720 px`) to inspect the
  selected clip side by side, or press `Space` (when not typing in search) or
  click the header eye icon to toggle Quick Look for full syntax-highlighted
  code, rendered Excel/TSV tables, and zoomable screenshots with selectable OCR
  text.

This Quick Start card is itself pinned. Keep it as a reminder, or delete it
when you no longer need it; it will not be added again.

## 3. Use the handy tools

- **Links:** Copy a web address to save it, then use its open button to visit it.
- **Source app:** Cards show `via <app>` when the app you copied from is known
  (macOS, Windows, X11 — not Wayland). Type the app name in search to filter,
  or toggle it in **Settings → Vault & Security**.
- **Images:** Open an image card’s `⋯` menu (or Quick Look) to apply built-in
  image actions or custom image scripts—such as resizing, rotating, grayscale,
  color-blindness presets, or **Copy as Base64 Data URI**—without overwriting
  the stored original. Choose **Scan QR** to display detected contents; web
  links include explicit **Open** and **Copy** buttons. Image text and QR
  payloads are also indexed in the background so search can find screenshots by
  their contents; use **Re-index image** or **Forget extracted text** in the
  same menu, or configure the index in **Settings → Vault & Security**.
- **Code and text:** Open the `⋯` menu for tools such as formatting cleanup,
  case changes, line operations, JSON/DAX/Power Query formatting, Base64, URL
  cleanup, or **Prepare for AI**. Use the **`¶`** toolbar button (or **Settings
  → General**) to reveal tabs, line endings, and hidden characters like NBSP or
  zero-width spaces without changing what gets copied. These transforms make a
  copy of the transformed text; the saved original stays unchanged. You can also
  bind a **Quick Transform** global shortcut in **Settings → Global Shortcuts**
  (defaults to **Prepare Code for AI** for text, with an optional built-in
  image action or image script for images) to transform and auto-paste in one
  step.
- **Colors:** Copy a color value such as `#4f46e5` to see its color preview and
  related color values.
- **Secrets:** Possible passwords and tokens are masked automatically. Reveal
  them only when needed. Use **Settings → Vault & Security** to review privacy
  options.
- **Password generator:** Open the generator from the toolbar to create a
  password or passphrase. Review its settings before using a generated value.

## 4. Paste several saved items in sequence

Use **Paste Next** to move through clipboard history without opening the
window. The default shortcut is `⌘⌥V` on macOS or `Ctrl+Alt+V` on
Windows/Linux. By default it starts with the newest item; you can set a starting
item with the **Next** control on a card. You can change this shortcut in
**Settings → Global Shortcuts**.

To paste a multi-line text entry line by line, open its `⋯` menu and choose
**Form Mode: Queue N values for Paste Next**. Each line is queued in order;
blank lines advance the sequence without pasting. The same mode also works with
spreadsheet cells and tabular entries.

## 5. Explore when you are ready

- **Minimal Mode** gives you a compact search-and-paste window.
- **Shell History** (macOS and Windows) lets you search past terminal commands
  and pin useful ones. Find it in **Settings → Developer Tools**, or in the
  empty **Pinned** view.
- **Rhai scripts:** Copy the pinned **Rhai Script Generation Prompt** into an
  AI assistant, replace its final placeholder, then save the generated `.rhai`
  file in `<app_data>/transforms/`. Browse or share community scripts in
  [`contrib/rhai-scripts/`](../contrib/rhai-scripts/).
- **Workbench** lets you transform text in steps, chain built-in image actions
  or image scripts on an image stage (with Undo/Redo), run Find & Replace
  (`⌘/Ctrl+H`) with one-click special and invisible character chips (NBSP, tabs,
  CRLF, zero-width chars), and run on-device OCR on supported platforms. Copy
  as Base64 Data URI turns a staged image into a text step.
- **Settings → Vault & Security** lets you adjust the unpinned storage limit,
  choose whether images are indexed for search (QR and OCR), record or display
  the source application of copied items, clear the image index or the stored
  source apps, import history from a **Ditto (`Ditto.db`)** database, and export
  or restore an encrypted backup. Keep the encryption key safe: without it, a
  backup cannot be opened.

### A small privacy reminder

Avoid copying sensitive information on a shared device. Although the vault is
encrypted, anyone with access to your unlocked account and app can use its
contents. You can delete sensitive entries at any time, and the app respects
concealed-copy signals from supported password managers.
