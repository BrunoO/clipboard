# Image Transformations & Rhai Image Scripting Ideas

CipherClipboard supports sandboxed Rhai scripts for copied images alongside text scripts. Image scripts live in `<app_data>/transforms/*.rhai`, define `fn transform_image(img)` (and optionally `fn applies_to(width, height)`), and operate on a sandboxed `Image` handle backed by native Rust pixel/geometry operations bounded by `MAX_IMAGE_PIXELS` (40 MP).

A bundled demo script (`black_and_white.rhai`) is seeded on first run and can be restored from **Settings → Restore Demo Scripts**.

**Status:** The Rhai image API, script runner, and bundled demo are implemented. The built-in actions proposed below and the API extensions in “Potential Future `Image` API Extensions” are ideas, not shipped features.

---

## Available Rhai `Image` API

| Category | Methods |
| :--- | :--- |
| **Inspection** | `img.width()`, `img.height()` |
| **Color & Tone** | `img.grayscale()`, `img.threshold(level)`, `img.invert()`, `img.brighten(v)`, `img.contrast(v)`, `img.hue_rotate(deg)`, `img.color_matrix(m)` (3×3 or 3×4) |
| **Geometry** | `img.flip_horizontal()`, `img.flip_vertical()`, `img.rotate90()`, `img.rotate180()`, `img.rotate270()`, `img.resize(w, h)`, `img.scale(factor)`, `img.crop(x, y, w, h)` |
| **Filters & Privacy** | `img.blur(sigma)`, `img.pixelate(block_size)` |

---

## Built-In App Features vs. Rhai Scripts

> [!NOTE]
> While Rhai scripts make it easy to prototype and customize image workflows, **several of the ideas below should probably be implemented directly into CipherClipboard as built-in image actions (no scripting required)**.

### Strong Candidates for Built-In Implementation
These are broadly useful, discoverable, or benefit from native UI controls rather than asking users to manage `.rhai` files:

- **Accessibility & Vision Presets**: Color-blindness enhancement (Deuteranopia / Protanopia / Tritanopia daltonization), color-blindness preview simulation, and high-contrast dark/light inversion. Built-in presets ensure accessibility works out of the box without setup.
- **Retina / HiDPI Downscale (50%) & Max-Width Resize**: Everyday screenshot workflow for developers and writers pasting into PRs, tickets, and chat.
- **Quick Orientation Fixes**: Rotate 90° CW/CCW and flip horizontal/vertical.
- **Black & White / Whiteboard Scan**: Grayscale and high-contrast 1-bit document/whiteboard cleanup.
- **Interactive Redaction & Crop** *(requires UI)*: Dragging a rectangle to blur/pixelate sensitive regions or crop a screenshot cannot be expressed ergonomically in a non-interactive script and belongs natively in the app.

### Best Kept as Custom Rhai Scripts
These are niche, subjective, or workflow-specific pipelines where user customization shines:

- Team- or project-specific fixed crop dimensions (e.g., stripping a specific app's toolbar or browser chrome height).
- Custom aspect-ratio presets (1:1 avatar, 16:9 slide deck, social media banners).
- Artistic or stylistic color matrices (sepia, warm/cool brand tints, custom B&W channel weights, hue shifts).
- Chained personal workflows (e.g., `crop` → `scale(0.5)` → `grayscale()` → `contrast(20.0)`).

---

## Catalog of Useful Image Script Ideas

### 1. Accessibility & Vision

- **Color-Blindness Enhancement (Deuteranopia / Protanopia Daltonization)** *(Built-in candidate)*
  Remaps red/green channel differences into luminance and blue-channel separation via `color_matrix(...)` so red/green charts, git diffs, status badges, and heatmaps become distinguishable.
- **Color-Blindness Simulator (Deuteranopia / Protanopia / Tritanopia)** *(Built-in candidate)*
  Applies Brettel/Viénot simulation matrices via `color_matrix(...)` so designers and engineers can immediately verify whether a copied UI mockup or chart is readable for color-blind users.
  ```rhai
  // @name: Simulate Deuteranopia
  // @tooltip: Preview how a copied image appears with red-green (deuteranopia) color blindness

  fn transform_image(img) {
      img.color_matrix([
          0.625, 0.375, 0.0,
          0.700, 0.300, 0.0,
          0.0,   0.300, 0.700
      ])
  }
  ```
- **High-Contrast Dark/Light Inversion** *(Built-in candidate)*
  `img.invert().contrast(20.0)` — flips bright white screenshots (PDFs, whiteboards, legacy tools) into dark-mode-friendly images before pasting into dark docs or slide decks.
- **Low-Vision High-Contrast Boost** *(Built-in candidate)*
  `img.contrast(35.0).brighten(10)` — boosts contrast on faint UI text, pale diagrams, or low-contrast scans.
- **Blue-Light / Warm Comfort Tint**
  Reduces the blue channel via `img.color_matrix([1.0, 0.0, 0.0, 0.0, 0.92, 0.0, 0.0, 0.0, 0.78])` for late-night reading or softer presentation visuals.

### 2. Developers, QA & Technical Writers

- **Retina / HiDPI Downscale (50%)** *(Built-in candidate)*
  Shrinks 2× macOS/Windows HiDPI screenshots before pasting into GitHub PRs, Jira, or Slack.
  ```rhai
  // @name: Downscale Retina (50%)
  // @tooltip: Halve dimensions of large HiDPI screenshots (>= 1600px wide)

  fn applies_to(w, h) {
      w >= 1600
  }

  fn transform_image(img) {
      img.scale(0.5)
  }
  ```
- **PR / Docs Standard Width (Max 1024px)**
  Proportionally downscales wide 4K captures to a consistent documentation width (`factor = 1024.0 / img.width()`).
- **Print-Friendly / Ink-Saver Diagram** *(Built-in candidate)*
  `img.grayscale().contrast(30.0).brighten(15)` — converts dark-theme IDE or terminal screenshots into crisp monochrome diagrams suitable for papers and printing.
- **Pure 1-Bit Whiteboard / Receipt Scan** *(Built-in candidate)*
  `img.contrast(25.0).threshold(150)` — turns photographed whiteboards, receipts, or handwritten notes into clean black-on-white scans.

### 3. Privacy & Redaction

- **Full-Image Pixelate (Spoiler / Teaser Preview)**
  `img.pixelate(16)` — obscures an entire screenshot for safe teaser previews or spoiler-free sharing.
- **Soft Gaussian Blur**
  `img.blur(12.0)` — produces blurred background plates or obscures sensitive details in quick mockups.
- **Auto-Crop OS / Browser Chrome**
  Strips a fixed top bar height (e.g., menu bar or browser tabs with personal bookmarks) when taking repeated app captures: `img.crop(0, 80, img.width(), img.height() - 80)`.

### 4. Everyday Productivity, Design & Social Media

- **Quick Orientation Fixes** *(Built-in candidate)*
  One-click `rotate90()`, `rotate270()`, `flip_horizontal()` (un-mirroring webcam snapshots), and `flip_vertical()`.
- **Center Square Crop (1:1 Avatar / Icon)**
  Crops the largest centered square (`side = min(w, h)`) for profile pictures, thumbnails, or icons.
- **16:9 Slide Crop**
  Center-crops tall or ultrawide screenshots to 16:9 before dropping them into presentation decks.
- **Sepia / Warm Vintage Tone**
  Classic 3×3 sepia matrix:
  `img.color_matrix([0.393, 0.769, 0.189, 0.349, 0.686, 0.168, 0.272, 0.534, 0.131])`.
- **Hue Shift / Theme Recolor**
  `img.hue_rotate(180)` — quickly recolors icons, badges, or simple illustrations to match a slide or UI theme.

---

## Potential Future `Image` API Extensions

If image scripting is expanded further, a few additional native primitives would unlock more workflows while keeping scripts fast and sandboxed:

- `pad(px, r, g, b, a)` — add uniform padding/margins around tight screenshots before sharing.
- `sharpen()` — crisp up text after downscaling HiDPI screenshots.
- `auto_trim(tolerance)` — automatically trim uniform solid-color borders around cropped UI elements.
