# Image Transformations & Rhai Image Scripting

CipherClipboard supports sandboxed Rhai scripts for copied images alongside text scripts. Image scripts live in `<app_data>/transforms/*.rhai`, define `fn transform_image(img)` (and optionally `fn applies_to(width, height)`), and operate on a sandboxed `Image` handle backed by native Rust pixel/geometry operations bounded by `MAX_IMAGE_PIXELS` (40 MP).

A bundled demo script (`black_and_white.rhai`) is seeded on first run and can be restored from **Settings → Restore Demo Scripts**.

**Status:** Implemented. Built-in image actions (resize/downscale/fit, auto-trim, presentation frame, flatten white/dark, rotate/flip, grayscale, whiteboard B&W, invert, color-blindness simulation and daltonization presets, and Copy as Base64 Data URI), the Rhai image API, script runner, and bundled demo are available.

- **Where to use them:** image card `⋯`/context menus, Quick Look, the Transform Workbench image catalog (chainable image steps with Undo/Redo), and the **Quick Transform (image)** setting in **Settings → Global Shortcuts** (`builtin:<id>` or `script:<filename>`).
- **Text-output action:** `Copy as Base64 Data URI` produces a `data:image/png;base64,...` text payload; in the Workbench it pushes a text step and switches to the text stage.
- The remaining catalog entries below are ideas for additional built-ins or custom Rhai scripts, not claims that every listed pipeline is built in.

---

## Available Rhai `Image` API

| Category | Methods |
| :--- | :--- |
| **Inspection** | `img.width()`, `img.height()`, `img.get_pixel(x, y)` |
| **Color & Tone** | `img.grayscale()`, `img.threshold(level)`, `img.invert()`, `img.brighten(v)`, `img.contrast(v)`, `img.hue_rotate(deg)`, `img.color_matrix(m)` (3×3 or 3×4), `img.flatten(r, g, b)` |
| **Geometry** | `img.flip_horizontal()`, `img.flip_vertical()`, `img.rotate90()`, `img.rotate180()`, `img.rotate270()`, `img.resize(w, h)`, `img.resize_to_fit(max_w, max_h)`, `img.scale(factor)`, `img.crop(x, y, w, h)` |
| **Layout** | `img.pad(px, r, g, b, a)`, `img.auto_crop(tolerance)`, `img.round_corners(radius)` |
| **Filters & Privacy** | `img.blur(sigma)`, `img.sharpen(sigma, threshold)`, `img.pixelate(block_size)`, `img.pixelate_rect(x, y, w, h, block_size)`, `img.fill_rect(x, y, w, h, r, g, b, a)` |

---

## Built-In App Features vs. Rhai Scripts

> [!NOTE]
> While Rhai scripts make it easy to prototype and customize image workflows, many broadly useful actions are shipped directly in CipherClipboard as built-in image actions (no scripting required). Future candidates are marked below.

### Shipped Built-In Actions
- **Accessibility & Vision Presets:** Grayscale, Whiteboard B&W, Invert Colors, Color-Blindness Simulation (deuteranopia/protanopia/tritanopia), and Daltonization correction presets.
- **Retina / HiDPI Downscale (50%) & Max-Width Resize:** Downscale Retina (50%), Fit to Max 1280 px, and Fit to Max 800 px for screenshots and docs/PR pastes.
- **Quick Orientation Fixes:** Rotate 90° CW/CCW and Flip Horizontal.
- **Cleanup & Framing:** Auto-Trim Borders, Presentation Frame, and Flatten White/Dark.
- **Developer Export:** Copy as Base64 Data URI (`data:image/png;base64,...`) to the text clipboard.
- **Interactive Redaction & Crop** *(future, requires UI)*: Dragging a rectangle to blur/pixelate/crop sensitive regions is still a candidate for native UI controls.

### Best Kept as Custom Rhai Scripts
These are niche, subjective, or workflow-specific pipelines where user customization shines:

- Team- or project-specific fixed crop dimensions (e.g., stripping a specific app's toolbar or browser chrome height).
- Custom aspect-ratio presets (1:1 avatar, 16:9 slide deck, social media banners).
- Artistic or stylistic color matrices (sepia, warm/cool brand tints, custom B&W channel weights, hue shifts).
- Chained personal workflows (e.g., `crop` → `scale(0.5)` → `grayscale()` → `contrast(20.0)`).

---

## Catalog of Useful Image Script Ideas

### 1. Accessibility & Vision

- **Color-Blindness Enhancement (Deuteranopia / Protanopia / Tritanopia Daltonization)** *(Shipped built-in preset)*
  Remaps red/green channel differences into luminance and blue-channel separation via `color_matrix(...)` so red/green charts, git diffs, status badges, and heatmaps become distinguishable.
- **Color-Blindness Simulator (Deuteranopia / Protanopia / Tritanopia)** *(Shipped built-in preset)*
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
- **High-Contrast Dark/Light Inversion** *(Shipped built-in: Invert Colors)*
  `img.invert().contrast(20.0)` — flips bright white screenshots (PDFs, whiteboards, legacy tools) into dark-mode-friendly images before pasting into dark docs or slide decks.
- **Low-Vision High-Contrast Boost** *(Future candidate)*
  `img.contrast(35.0).brighten(10)` — boosts contrast on faint UI text, pale diagrams, or low-contrast scans.
- **Blue-Light / Warm Comfort Tint**
  Reduces the blue channel via `img.color_matrix([1.0, 0.0, 0.0, 0.0, 0.92, 0.0, 0.0, 0.0, 0.78])` for late-night reading or softer presentation visuals.

### 2. Developers, QA & Technical Writers

- **Retina / HiDPI Downscale (50%)** *(Shipped built-in: Downscale Retina 50%)*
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
- **Print-Friendly / Ink-Saver Diagram** *(Future candidate)*
  `img.grayscale().contrast(30.0).brighten(15)` — converts dark-theme IDE or terminal screenshots into crisp monochrome diagrams suitable for papers and printing.
- **Pure 1-Bit Whiteboard / Receipt Scan** *(Shipped built-in: Whiteboard B&W)*
  `img.contrast(25.0).threshold(150)` — turns photographed whiteboards, receipts, or handwritten notes into clean black-on-white scans.

### 3. Privacy & Redaction

- **Full-Image Pixelate (Spoiler / Teaser Preview)**
  `img.pixelate(16)` — obscures an entire screenshot for safe teaser previews or spoiler-free sharing.
- **Soft Gaussian Blur**
  `img.blur(12.0)` — produces blurred background plates or obscures sensitive details in quick mockups.
- **Auto-Crop OS / Browser Chrome**
  Strips a fixed top bar height (e.g., menu bar or browser tabs with personal bookmarks) when taking repeated app captures: `img.crop(0, 80, img.width(), img.height() - 80)`.

### 4. Everyday Productivity, Design & Social Media

- **Quick Orientation Fixes** *(Shipped built-in: Rotate 90° CW/CCW and Flip Horizontal)*
  One-click `rotate90()`, `rotate270()`, and `flip_horizontal()` (un-mirroring webcam snapshots); `flip_vertical()` remains available through Rhai scripts.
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

## Future `Image` API Extensions

The layout/filter primitives previously listed here (`pad`, `sharpen`) are now implemented and exposed to Rhai scripts (see the API table above). Additional ideas such as interactive redaction regions or UI-driven crop overlays would require native UI rather than scripting primitives.
