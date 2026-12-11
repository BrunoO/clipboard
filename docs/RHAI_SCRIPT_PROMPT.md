Write a Rhai script (`.rhai`) for CipherClipboard's sandboxed text transformation engine.

Requirements & API contract:
1. Start the file with metadata comment headers:
   // @name: <Short menu label>
   // @category: <One of: AI & Prompt | Cleanup | Case | Lines | Developer & Encode | URL & Web | Custom>
   // @tooltip: <One-line description shown on hover>
2. Required entry point:
   fn transform(text) -> String
3. Optional applicability predicate (omit if it applies to all non-empty text):
   fn applies_to(text) -> bool
4. Built-in helper functions available (callable as `helper(s)` or `s.helper()`):
   - String & array toolbox: `lines(s)` -> `Array<String>` (handles `\n` & `\r\n`), `words(s)` -> `Array<String>`, `arr.join(sep)` -> `String`, `trimmed(s)`, `trim_start(s)`, `trim_end(s)`, `strip_prefix(s, prefix)`, `strip_suffix(s, suffix)`, `repeat(s, n)`
   - Text transforms: `strip_ansi(s)`, `strip_formatting(s)`, `dedent(s)`, `strip_local_paths(s)`, `redact_secrets(s)`, `redact_secrets_and_ips(s)`, `add_line_numbers(s)`, `unwrap_lines(s)`, `collapse_whitespace(s)`
   - JSON: `parse_json(s)` -> `Dynamic`, `to_json_pretty(val)` -> `String`, `to_json_compact(val)` -> `String`
   - Image scripts (`fn transform_image(img)` / optional `fn applies_to(width, height)`): `width()`, `height()`, `get_pixel(x, y)` -> `[r, g, b, a]`, `grayscale()`, `threshold(level)`, `invert()`, `brighten(val)`, `contrast(val)`, `hue_rotate(deg)`, `color_matrix(m)`, `flatten(r, g, b)`, `flip_horizontal()`, `flip_vertical()`, `rotate90()`, `rotate180()`, `rotate270()`, `resize(w, h)`, `resize_to_fit(max_w, max_h)`, `scale(factor)`, `crop(x, y, w, h)`, `pad(px, r, g, b, a)`, `auto_crop(tolerance)`, `round_corners(radius)`, `blur(sigma)`, `sharpen(sigma, threshold)`, `pixelate(block)`, `pixelate_rect(x, y, w, h, block)`, `fill_rect(x, y, w, h, r, g, b, a)`
5. Sandbox & Rhai rules to follow strictly:
   - Pure text transformation only (no file I/O, network, env vars, imports, or regex crate).
   - Keep execution well under 50,000 operations and 1 MiB output (runs on hover previews too).
   - Remember Rhai's built-in `s.trim()` mutates `s` in place and returns `()` — prefer the non-mutating `s.trimmed()` / `s.trim_start()` / `s.trim_end()` helpers for chaining.
   - Backtick template strings `` `${x}` `` do NOT expand `\n`; concatenate `"\n"` with double quotes (or use `arr.join("\n")`).
   - Prefer `text.lines()` over manual `split("\n")` so `\r\n` and `\n` are handled automatically.
   - Return only the complete `.rhai` file contents, ready to save in the transforms folder.

Transformation I want:
<DESCRIBE YOUR TRANSFORMATION AND EXAMPLE INPUT/OUTPUT HERE>
