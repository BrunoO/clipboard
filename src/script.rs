//! Sandboxed Rhai scripting engine for user-defined clipboard text and image transformations.
//!
//! Scripts live as `*.rhai` files inside `<app_data>/transforms/` (owner-only permissions).
//!
//! - **Text scripts** define `fn transform(text)` and optionally `fn applies_to(text)`.
//! - **Image scripts** define `fn transform_image(img)` and optionally `fn applies_to(width, height)`.
//!
//! Optional header comments customize menu presentation:
//!
//! ```rhai
//! // @name: Filter Errors (±2 lines)
//! // @category: AI & Prompt
//! // @tooltip: Keep only ERROR/WARN/PANIC lines with 2 lines of surrounding context
//! ```
//!
//! Execution is strictly sandboxed: no filesystem, network, or environment access,
//! bounded operation count, bounded call/expression depth, bounded string/collection sizes,
//! and bounded image dimensions (`<= MAX_IMAGE_PIXELS`).

use crate::db::{ClipboardItem, ItemKind};
use crate::icons;
#[cfg(test)]
use crate::media;
use crate::transform::TransformCategory;
use rhai::{Array, Dynamic, Engine, EvalAltResult, OptimizationLevel, Scope, AST};
use std::fs;
use std::path::{Path, PathBuf};

/// Subdirectory under the app data directory where user `.rhai` scripts are stored.
pub(crate) const TRANSFORMS_SUBDIR: &str = "transforms";

/// Filename of the bundled text demo script seeded on first run.
pub(crate) const DEMO_SCRIPT_FILENAME: &str = "filter_errors.rhai";

/// Filename of the bundled image demo script seeded on first run.
pub(crate) const DEMO_IMAGE_SCRIPT_FILENAME: &str = "black_and_white.rhai";

/// Maximum byte size of a single `.rhai` script file loaded from disk.
const MAX_SCRIPT_FILE_BYTES: u64 = 64 * 1024;

/// Maximum number of `.rhai` scripts loaded from the transforms directory.
const MAX_LOADED_SCRIPTS: usize = 64;

/// Maximum input bytes passed to `applies_to` to keep menu opening instantaneous.
const MAX_APPLIES_TO_INPUT_BYTES: usize = 32 * 1024;

/// Hard Rhai execution caps to prevent accidental infinite loops or memory exhaustion.
const MAX_RHAI_OPERATIONS: u64 = 50_000;
const MAX_RHAI_STRING_BYTES: usize = 1_048_576;
const MAX_RHAI_COLLECTION_LEN: usize = 10_000;
const MAX_RHAI_CALL_LEVELS: usize = 32;

/// Bundled text demo Rhai script: extracts ERROR / WARN / PANIC / EXCEPTION lines with ±2 lines of context.
pub(crate) const DEMO_FILTER_ERRORS_SCRIPT: &str = r#"// @name: Filter Errors (±2 lines)
// @category: AI & Prompt
// @tooltip: Keep only ERROR/WARN/PANIC lines with 2 lines of surrounding context

fn applies_to(text) {
    if !text.contains("\n") {
        return false;
    }
    let u = text.to_upper();
    u.contains("ERROR") || u.contains("WARN") || u.contains("PANIC") || u.contains("EXCEPTION")
}

fn transform(text) {
    let lines = text.strip_ansi().split("\n");
    let total = lines.len();
    let keep = #{};

    for i in 0..total {
        let u = lines[i].to_upper();
        if u.contains("ERROR") || u.contains("WARN") || u.contains("PANIC") || u.contains("EXCEPTION") {
            let start = if i >= 2 { i - 2 } else { 0 };
            let end = if i + 2 < total { i + 2 } else { total - 1 };
            for j in start..=end {
                keep[j.to_string()] = true;
            }
        }
    }

    let out = "";
    let prev_idx = -2;
    for i in 0..total {
        if i.to_string() in keep {
            if prev_idx >= 0 && i > prev_idx + 1 {
                out += "...\n";
            }
            out += `${i + 1}: ${lines[i]}` + "\n";
            prev_idx = i;
        }
    }

    if out.is_empty() {
        text
    } else {
        out.trim();
        out
    }
}
"#;

/// Bundled image demo Rhai script: converts a copied image to black & white (grayscale).
pub(crate) const DEMO_BLACK_AND_WHITE_SCRIPT: &str = r"// @name: Black & White
// @category: Custom
// @tooltip: Convert a copied image to black & white (grayscale)

fn transform_image(img) {
    img.grayscale()
}
";

/// Whether a custom Rhai script transforms clipboard text or clipboard images.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub(crate) enum ScriptTarget {
    Text,
    Image,
}

/// Sandboxed RGBA image handle exposed to Rhai image scripts.
pub(crate) use crate::image_transform::TransformImage as ScriptImage;

/// A compiled user-defined Rhai transformation script.
pub(crate) struct CustomScript {
    pub(crate) filename: String,
    pub(crate) name: String,
    pub(crate) category: TransformCategory,
    pub(crate) tooltip: String,
    pub(crate) target: ScriptTarget,
    has_applies_to: bool,
    ast: AST,
}

impl std::fmt::Debug for CustomScript {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        f.debug_struct("CustomScript")
            .field("filename", &self.filename)
            .field("name", &self.name)
            .field("category", &self.category)
            .field("target", &self.target)
            .field("has_applies_to", &self.has_applies_to)
            .finish_non_exhaustive()
    }
}

impl CustomScript {
    /// Confirmation toast shown after copying this script's output.
    #[must_use]
    pub(crate) fn toast_success(&self) -> String {
        format!(
            "{} {}",
            icons::CHECK,
            crate::i18n::fmt1(
                &crate::i18n::current().toasts.copied_script_result,
                &self.name
            )
        )
    }
}

/// Non-fatal script loading or compilation diagnostic shown in Settings.
#[derive(Debug, Clone, PartialEq, Eq)]
pub(crate) struct ScriptLoadError {
    pub(crate) filename: String,
    pub(crate) message: String,
}

/// Registry holding the sandboxed Rhai engine and all compiled user transformation scripts.
pub(crate) struct ScriptRegistry {
    engine: Engine,
    scripts_dir: PathBuf,
    scripts: Vec<CustomScript>,
    errors: Vec<ScriptLoadError>,
}

impl std::fmt::Debug for ScriptRegistry {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        f.debug_struct("ScriptRegistry")
            .field("scripts_dir", &self.scripts_dir)
            .field("scripts_len", &self.scripts.len())
            .field("errors_len", &self.errors.len())
            .finish_non_exhaustive()
    }
}

impl ScriptRegistry {
    /// Initializes the registry from `<data_dir>/transforms/`.
    ///
    /// If the directory does not exist yet, creates it with owner-only permissions and seeds
    /// the bundled demo script (`filter_errors.rhai`).
    #[must_use]
    pub(crate) fn load_from_data_dir(data_dir: &Path) -> Self {
        let scripts_dir = data_dir.join(TRANSFORMS_SUBDIR);
        let engine = build_sandboxed_engine();
        let mut registry = Self {
            engine,
            scripts_dir,
            scripts: Vec::new(),
            errors: Vec::new(),
        };
        registry.ensure_dir_and_seed_demo();
        registry.reload();
        registry
    }

    /// Initializes an empty in-memory registry for unit tests without touching disk.
    #[cfg(test)]
    #[must_use]
    pub(crate) fn empty_for_tests() -> Self {
        Self {
            engine: build_sandboxed_engine(),
            scripts_dir: PathBuf::new(),
            scripts: Vec::new(),
            errors: Vec::new(),
        }
    }

    /// Directory path where user `.rhai` scripts live.
    #[must_use]
    pub(crate) fn scripts_dir(&self) -> &Path {
        &self.scripts_dir
    }

    /// All successfully compiled custom scripts, sorted by name.
    #[must_use]
    pub(crate) fn scripts(&self) -> &[CustomScript] {
        &self.scripts
    }

    /// Non-fatal errors encountered while loading or compiling scripts.
    #[must_use]
    pub(crate) fn errors(&self) -> &[ScriptLoadError] {
        &self.errors
    }

    /// Writes (or restores) the bundled demo scripts (`filter_errors.rhai` and
    /// `black_and_white.rhai`) and reloads scripts.
    pub(crate) fn restore_demo_script(&mut self) -> Result<PathBuf, std::io::Error> {
        fs::create_dir_all(&self.scripts_dir)?;
        crate::platform::fs_security::set_restricted_dir_permissions(&self.scripts_dir);
        for (filename, content) in [
            (DEMO_SCRIPT_FILENAME, DEMO_FILTER_ERRORS_SCRIPT),
            (DEMO_IMAGE_SCRIPT_FILENAME, DEMO_BLACK_AND_WHITE_SCRIPT),
        ] {
            let path = self.scripts_dir.join(filename);
            fs::write(&path, content)?;
            crate::platform::fs_security::set_restricted_permissions(&path);
        }
        self.reload();
        Ok(self.scripts_dir.join(DEMO_SCRIPT_FILENAME))
    }

    /// Re-scans `<data_dir>/transforms/*.rhai` and recompiles all scripts.
    pub(crate) fn reload(&mut self) {
        self.scripts.clear();
        self.errors.clear();

        let entries = match fs::read_dir(&self.scripts_dir) {
            Ok(rd) => rd,
            Err(e) => {
                if e.kind() != std::io::ErrorKind::NotFound {
                    self.errors.push(ScriptLoadError {
                        filename: TRANSFORMS_SUBDIR.to_string(),
                        message: format!("Failed to read scripts directory: {e}"),
                    });
                }
                return;
            }
        };

        let mut rhai_paths: Vec<PathBuf> = entries
            .filter_map(Result::ok)
            .map(|entry| entry.path())
            .filter(|path| {
                path.is_file()
                    && path
                        .extension()
                        .and_then(std::ffi::OsStr::to_str)
                        .is_some_and(|ext| ext.eq_ignore_ascii_case("rhai"))
            })
            .collect();
        rhai_paths.sort();

        for path in rhai_paths.into_iter().take(MAX_LOADED_SCRIPTS) {
            let filename = path
                .file_name()
                .and_then(std::ffi::OsStr::to_str)
                .unwrap_or("script.rhai")
                .to_string();

            match self.load_single_script(&path, &filename) {
                Ok(script) => self.scripts.push(script),
                Err(message) => self.errors.push(ScriptLoadError { filename, message }),
            }
        }

        self.scripts.sort_by_key(|a| a.name.to_lowercase());
    }

    /// Evaluates whether `script` applies to `item`.
    ///
    /// Image scripts never decode image BLOBs here — optional `applies_to(width, height)`
    /// receives only the stored dimension metadata.
    ///
    /// `is_revealed` guards the masked-secret boundary: a text `applies_to(text)` probe is
    /// never evaluated against a secret's plaintext until the user reveals it. Scripts without
    /// an `applies_to` function do not inspect content, so they remain applicable.
    #[must_use]
    pub(crate) fn applies_to(
        &self,
        script: &CustomScript,
        item: &ClipboardItem,
        is_revealed: bool,
    ) -> bool {
        match script.target {
            ScriptTarget::Text => {
                if item.kind == ItemKind::Image || item.content.trim().is_empty() {
                    return false;
                }
                if !script.has_applies_to {
                    return true;
                }
                if item.kind == ItemKind::Secret && !is_revealed {
                    return false;
                }
                let sample = truncate_utf8(&item.content, MAX_APPLIES_TO_INPUT_BYTES);
                let mut scope = Scope::new();
                self.engine
                    .call_fn::<bool>(&mut scope, &script.ast, "applies_to", (sample.to_string(),))
                    .unwrap_or(false)
            }
            ScriptTarget::Image => {
                if item.kind != ItemKind::Image {
                    return false;
                }
                if !script.has_applies_to {
                    return true;
                }
                let w = i64::from(item.width.unwrap_or(0));
                let h = i64::from(item.height.unwrap_or(0));
                let mut scope = Scope::new();
                self.engine
                    .call_fn::<bool>(&mut scope, &script.ast, "applies_to", (w, h))
                    .unwrap_or(false)
            }
        }
    }

    /// Executes a text `script`'s `transform(text)` function inside the sandbox.
    pub(crate) fn execute(&self, script: &CustomScript, input: &str) -> Result<String, String> {
        if script.target != ScriptTarget::Text {
            return Err("Script targets images, not text".to_string());
        }
        let mut scope = Scope::new();
        self.engine
            .call_fn::<String>(&mut scope, &script.ast, "transform", (input.to_string(),))
            .map_err(|e| format_rhai_error(&e))
    }

    /// Executes an image `script`'s `transform_image(img)` function inside the sandbox,
    /// returning `(width, height, rgba_bytes)` ready to copy to the clipboard.
    pub(crate) fn execute_image_rgba(
        &self,
        script: &CustomScript,
        png_bytes: &[u8],
    ) -> Result<(usize, usize, Vec<u8>), String> {
        if script.target != ScriptTarget::Image {
            return Err("Script targets text, not images".to_string());
        }
        let img = ScriptImage::from_png(png_bytes)?;
        let mut scope = Scope::new();
        let out = self
            .engine
            .call_fn::<ScriptImage>(&mut scope, &script.ast, "transform_image", (img,))
            .map_err(|e| format_rhai_error(&e))?;
        Ok(out.into_rgba_parts())
    }

    fn ensure_dir_and_seed_demo(&self) {
        if self.scripts_dir.exists() {
            return;
        }
        if fs::create_dir_all(&self.scripts_dir).is_ok() {
            crate::platform::fs_security::set_restricted_dir_permissions(&self.scripts_dir);
            for (filename, content) in [
                (DEMO_SCRIPT_FILENAME, DEMO_FILTER_ERRORS_SCRIPT),
                (DEMO_IMAGE_SCRIPT_FILENAME, DEMO_BLACK_AND_WHITE_SCRIPT),
            ] {
                let demo_path = self.scripts_dir.join(filename);
                if fs::write(&demo_path, content).is_ok() {
                    crate::platform::fs_security::set_restricted_permissions(&demo_path);
                }
            }
        }
    }

    fn load_single_script(&self, path: &Path, filename: &str) -> Result<CustomScript, String> {
        let meta = fs::metadata(path).map_err(|e| format!("Cannot read metadata: {e}"))?;
        if meta.len() > MAX_SCRIPT_FILE_BYTES {
            return Err(format!(
                "Script exceeds maximum size ({MAX_SCRIPT_FILE_BYTES} bytes)"
            ));
        }

        let source = fs::read_to_string(path).map_err(|e| format!("Cannot read file: {e}"))?;
        let ast = self
            .engine
            .compile(&source)
            .map_err(|e| format!("Compile error: {e}"))?;

        let has_transform_image = ast
            .iter_functions()
            .any(|f| f.name == "transform_image" && f.params.len() == 1);
        let has_transform_text = ast
            .iter_functions()
            .any(|f| f.name == "transform" && f.params.len() == 1);

        let (target, has_applies_to) = if has_transform_image {
            let applies = ast
                .iter_functions()
                .any(|f| f.name == "applies_to" && f.params.len() == 2);
            (ScriptTarget::Image, applies)
        } else if has_transform_text {
            let applies = ast
                .iter_functions()
                .any(|f| f.name == "applies_to" && f.params.len() == 1);
            (ScriptTarget::Text, applies)
        } else {
            return Err(
                "Missing required `fn transform(text)` or `fn transform_image(img)` function"
                    .to_string(),
            );
        };

        let headers = parse_script_headers(&source, filename);
        Ok(CustomScript {
            filename: filename.to_string(),
            name: headers.name,
            category: headers.category,
            tooltip: headers.tooltip,
            target,
            has_applies_to,
            ast,
        })
    }
}

/// Builds a strictly sandboxed Rhai engine with `CipherClipboard` text and image helpers registered.
fn build_sandboxed_engine() -> Engine {
    let mut engine = Engine::new();
    engine.set_max_operations(MAX_RHAI_OPERATIONS);
    engine.set_max_string_size(MAX_RHAI_STRING_BYTES);
    engine.set_max_array_size(MAX_RHAI_COLLECTION_LEN);
    engine.set_max_map_size(MAX_RHAI_COLLECTION_LEN);
    engine.set_max_call_levels(MAX_RHAI_CALL_LEVELS);
    engine.set_max_expr_depths(64, 32);
    engine.set_optimization_level(OptimizationLevel::Simple);

    // Silence stdout/stderr hooks so user scripts cannot leak clipboard data to console logs.
    engine.on_print(|_| {});
    engine.on_debug(|_, _, _| {});

    // Register CipherClipboard's built-in text helpers (callable both as `f(text)` and `text.f()`).
    engine.register_fn("strip_ansi", crate::transform::strip_ansi);
    engine.register_fn(
        "strip_formatting",
        crate::transform::strip_source_formatting,
    );
    engine.register_fn("dedent", crate::transform::dedent);
    engine.register_fn("strip_local_paths", crate::transform::strip_local_paths);
    engine.register_fn("redact_secrets", |s: &str| {
        crate::transform::redact_secrets(s, false)
    });
    engine.register_fn("redact_secrets_and_ips", |s: &str| {
        crate::transform::redact_secrets(s, true)
    });
    engine.register_fn("add_line_numbers", crate::transform::add_line_numbers);
    engine.register_fn("unwrap_lines", crate::transform::unwrap_lines);
    engine.register_fn("collapse_whitespace", crate::transform::collapse_whitespace);
    register_text_toolbox_api(&mut engine);

    engine.register_fn(
        "parse_json",
        |text: &str| -> Result<Dynamic, Box<EvalAltResult>> {
            let val: serde_json::Value = serde_json::from_str(text)
                .map_err(|e| Box::new(EvalAltResult::from(format!("Invalid JSON: {e}"))))?;
            rhai::serde::to_dynamic(&val)
                .map_err(|e| Box::new(EvalAltResult::from(format!("JSON conversion failed: {e}"))))
        },
    );
    engine.register_fn(
        "to_json_pretty",
        |val: Dynamic| -> Result<String, Box<EvalAltResult>> {
            let json_val: serde_json::Value = rhai::serde::from_dynamic(&val).map_err(|e| {
                Box::new(EvalAltResult::from(format!("Cannot serialize value: {e}")))
            })?;
            serde_json::to_string_pretty(&json_val)
                .map_err(|e| Box::new(EvalAltResult::from(format!("JSON format failed: {e}"))))
        },
    );
    engine.register_fn(
        "to_json_compact",
        |val: Dynamic| -> Result<String, Box<EvalAltResult>> {
            let json_val: serde_json::Value = rhai::serde::from_dynamic(&val).map_err(|e| {
                Box::new(EvalAltResult::from(format!("Cannot serialize value: {e}")))
            })?;
            serde_json::to_string(&json_val)
                .map_err(|e| Box::new(EvalAltResult::from(format!("JSON format failed: {e}"))))
        },
    );

    register_image_api(&mut engine);

    engine
}

/// Registers sandbox-bounded general string/array helpers missing from Rhai's standard library.
fn register_text_toolbox_api(engine: &mut Engine) {
    engine.register_fn("lines", |s: &str| -> Result<Array, Box<EvalAltResult>> {
        let mut out = Array::new();
        for line in s.lines() {
            if out.len() >= MAX_RHAI_COLLECTION_LEN {
                return Err(Box::new(EvalAltResult::from(format!(
                    "Line count exceeds maximum collection size ({MAX_RHAI_COLLECTION_LEN})"
                ))));
            }
            out.push(Dynamic::from(line.to_string()));
        }
        Ok(out)
    });

    engine.register_fn("words", |s: &str| -> Result<Array, Box<EvalAltResult>> {
        let mut out = Array::new();
        for word in s.split_whitespace() {
            if out.len() >= MAX_RHAI_COLLECTION_LEN {
                return Err(Box::new(EvalAltResult::from(format!(
                    "Word count exceeds maximum collection size ({MAX_RHAI_COLLECTION_LEN})"
                ))));
            }
            out.push(Dynamic::from(word.to_string()));
        }
        Ok(out)
    });

    engine.register_fn(
        "join",
        |arr: Array, sep: &str| -> Result<String, Box<EvalAltResult>> {
            let mut out = String::new();
            for (idx, item) in arr.into_iter().enumerate() {
                let piece = item.to_string();
                let extra = if idx > 0 { sep.len() } else { 0 }.saturating_add(piece.len());
                if out.len().saturating_add(extra) > MAX_RHAI_STRING_BYTES {
                    return Err(Box::new(EvalAltResult::from(format!(
                        "Joined string exceeds maximum size ({MAX_RHAI_STRING_BYTES} bytes)"
                    ))));
                }
                if idx > 0 {
                    out.push_str(sep);
                }
                out.push_str(&piece);
            }
            Ok(out)
        },
    );

    engine.register_fn("trimmed", |s: &str| s.trim().to_string());
    engine.register_fn("trim_start", |s: &str| s.trim_start().to_string());
    engine.register_fn("trim_end", |s: &str| s.trim_end().to_string());
    engine.register_fn("strip_prefix", |s: &str, prefix: &str| {
        s.strip_prefix(prefix).unwrap_or(s).to_string()
    });
    engine.register_fn("strip_suffix", |s: &str, suffix: &str| {
        s.strip_suffix(suffix).unwrap_or(s).to_string()
    });

    engine.register_fn(
        "repeat",
        |s: &str, count: i64| -> Result<String, Box<EvalAltResult>> {
            if count <= 0 || s.is_empty() {
                return Ok(String::new());
            }
            let n = usize::try_from(count).map_err(|_| {
                Box::new(EvalAltResult::from(format!(
                    "Repeated string exceeds maximum size ({MAX_RHAI_STRING_BYTES} bytes)"
                )))
            })?;
            let total = s.len().checked_mul(n);
            if total.is_none_or(|len| len > MAX_RHAI_STRING_BYTES) {
                return Err(Box::new(EvalAltResult::from(format!(
                    "Repeated string exceeds maximum size ({MAX_RHAI_STRING_BYTES} bytes)"
                ))));
            }
            Ok(s.repeat(n))
        },
    );
}

/// Registers the sandboxed `Image` custom type and native pixel/geometry operations.
fn register_image_api(engine: &mut Engine) {
    engine.register_type_with_name::<ScriptImage>("Image");
    engine.register_fn("width", |img: &mut ScriptImage| i64::from(img.width()));
    engine.register_fn("height", |img: &mut ScriptImage| i64::from(img.height()));
    engine.register_fn(
        "get_pixel",
        |img: &mut ScriptImage, x: i64, y: i64| -> Result<Array, Box<EvalAltResult>> {
            let px = img
                .get_pixel(x, y)
                .map_err(|e| Box::new(EvalAltResult::from(e)))?;
            Ok(px
                .into_iter()
                .map(|c| Dynamic::from(i64::from(c)))
                .collect())
        },
    );

    register_image_color_api(engine);
    register_image_geometry_api(engine);
    register_image_layout_api(engine);
    register_image_filter_api(engine);
}

fn register_image_color_api(engine: &mut Engine) {
    engine.register_fn("grayscale", |mut img: ScriptImage| {
        img.grayscale();
        img
    });
    engine.register_fn("threshold", |mut img: ScriptImage, level: i64| {
        img.threshold(level);
        img
    });
    engine.register_fn("invert", |mut img: ScriptImage| {
        img.invert();
        img
    });
    engine.register_fn("brighten", |mut img: ScriptImage, value: i64| {
        img.brighten(value);
        img
    });
    engine.register_fn("contrast", |mut img: ScriptImage, value: f64| {
        img.contrast(value);
        img
    });
    engine.register_fn("hue_rotate", |mut img: ScriptImage, degrees: i64| {
        img.hue_rotate(degrees);
        img
    });
    engine.register_fn("flatten", |mut img: ScriptImage, r: i64, g: i64, b: i64| {
        img.flatten(r, g, b);
        img
    });
    engine.register_fn(
        "color_matrix",
        |mut img: ScriptImage, matrix: Array| -> Result<ScriptImage, Box<EvalAltResult>> {
            let mut values = Vec::with_capacity(matrix.len());
            for val in &matrix {
                let n = if let Some(f) = val.clone().try_cast::<f64>() {
                    f
                } else if let Some(i) = val.clone().try_cast::<i64>() {
                    #[allow(
                        clippy::cast_precision_loss,
                        reason = "color matrix coefficients are small numbers"
                    )]
                    {
                        i as f64
                    }
                } else {
                    return Err(Box::new(EvalAltResult::from(
                        "color_matrix elements must be numbers",
                    )));
                };
                values.push(n);
            }
            img.color_matrix(&values)
                .map_err(|e| Box::new(EvalAltResult::from(e)))?;
            Ok(img)
        },
    );
}

fn register_image_geometry_api(engine: &mut Engine) {
    engine.register_fn("flip_horizontal", |mut img: ScriptImage| {
        img.flip_horizontal();
        img
    });
    engine.register_fn("flip_vertical", |mut img: ScriptImage| {
        img.flip_vertical();
        img
    });
    engine.register_fn("rotate90", |mut img: ScriptImage| {
        img.rotate90();
        img
    });
    engine.register_fn("rotate180", |mut img: ScriptImage| {
        img.rotate180();
        img
    });
    engine.register_fn("rotate270", |mut img: ScriptImage| {
        img.rotate270();
        img
    });

    engine.register_fn(
        "resize",
        |mut img: ScriptImage,
         width: i64,
         height: i64|
         -> Result<ScriptImage, Box<EvalAltResult>> {
            img.resize(width, height)
                .map_err(|e| Box::new(EvalAltResult::from(e)))?;
            Ok(img)
        },
    );
    engine.register_fn(
        "scale",
        |mut img: ScriptImage, factor: f64| -> Result<ScriptImage, Box<EvalAltResult>> {
            img.scale(factor)
                .map_err(|e| Box::new(EvalAltResult::from(e)))?;
            Ok(img)
        },
    );
    engine.register_fn(
        "crop",
        |mut img: ScriptImage,
         x: i64,
         y: i64,
         width: i64,
         height: i64|
         -> Result<ScriptImage, Box<EvalAltResult>> {
            img.crop(x, y, width, height)
                .map_err(|e| Box::new(EvalAltResult::from(e)))?;
            Ok(img)
        },
    );
}

fn register_image_layout_api(engine: &mut Engine) {
    engine.register_fn(
        "resize_to_fit",
        |mut img: ScriptImage,
         max_width: i64,
         max_height: i64|
         -> Result<ScriptImage, Box<EvalAltResult>> {
            img.resize_to_fit(max_width, max_height)
                .map_err(|e| Box::new(EvalAltResult::from(e)))?;
            Ok(img)
        },
    );
    engine.register_fn(
        "pad",
        |mut img: ScriptImage,
         px: i64,
         r: i64,
         g: i64,
         b: i64,
         a: i64|
         -> Result<ScriptImage, Box<EvalAltResult>> {
            img.pad(px, r, g, b, a)
                .map_err(|e| Box::new(EvalAltResult::from(e)))?;
            Ok(img)
        },
    );
    engine.register_fn("auto_crop", |mut img: ScriptImage, tolerance: i64| {
        img.auto_crop(tolerance);
        img
    });
    engine.register_fn("round_corners", |mut img: ScriptImage, radius: i64| {
        img.round_corners(radius);
        img
    });
}

fn register_image_filter_api(engine: &mut Engine) {
    engine.register_fn(
        "blur",
        |mut img: ScriptImage, sigma: f64| -> Result<ScriptImage, Box<EvalAltResult>> {
            img.blur(sigma)
                .map_err(|e| Box::new(EvalAltResult::from(e)))?;
            Ok(img)
        },
    );
    engine.register_fn(
        "sharpen",
        |mut img: ScriptImage,
         sigma: f64,
         threshold: i64|
         -> Result<ScriptImage, Box<EvalAltResult>> {
            img.sharpen(sigma, threshold)
                .map_err(|e| Box::new(EvalAltResult::from(e)))?;
            Ok(img)
        },
    );
    engine.register_fn("pixelate", |mut img: ScriptImage, block_size: i64| {
        img.pixelate(block_size);
        img
    });
    engine.register_fn(
        "pixelate_rect",
        |mut img: ScriptImage, x: i64, y: i64, width: i64, height: i64, block_size: i64| {
            img.pixelate_rect(x, y, width, height, block_size);
            img
        },
    );
    engine.register_raw_fn(
        "fill_rect",
        [
            std::any::TypeId::of::<ScriptImage>(),
            std::any::TypeId::of::<i64>(),
            std::any::TypeId::of::<i64>(),
            std::any::TypeId::of::<i64>(),
            std::any::TypeId::of::<i64>(),
            std::any::TypeId::of::<i64>(),
            std::any::TypeId::of::<i64>(),
            std::any::TypeId::of::<i64>(),
            std::any::TypeId::of::<i64>(),
        ],
        |_ctx, args| {
            let x = args[1].as_int()?;
            let y = args[2].as_int()?;
            let width = args[3].as_int()?;
            let height = args[4].as_int()?;
            let red = args[5].as_int()?;
            let green = args[6].as_int()?;
            let blue = args[7].as_int()?;
            let alpha = args[8].as_int()?;
            let mut img = args[0]
                .read_lock::<ScriptImage>()
                .ok_or_else(|| Box::new(EvalAltResult::from("expected ScriptImage")))?
                .clone();
            img.fill_rect(x, y, width, height, red, green, blue, alpha);
            Ok(rhai::Dynamic::from(img))
        },
    );
}

struct ParsedHeaders {
    name: String,
    category: TransformCategory,
    tooltip: String,
}

fn parse_script_headers(source: &str, filename: &str) -> ParsedHeaders {
    let mut name: Option<String> = None;
    let mut category: Option<TransformCategory> = None;
    let mut tooltip: Option<String> = None;

    for line in source.lines().take(20) {
        let trimmed = line.trim();
        if trimmed.is_empty() {
            continue;
        }
        let Some(comment) = trimmed.strip_prefix("//") else {
            break;
        };
        let comment = comment.trim();
        if let Some(val) = comment.strip_prefix("@name:") {
            let v = val.trim();
            if !v.is_empty() {
                name = Some(v.to_string());
            }
        } else if let Some(val) = comment.strip_prefix("@category:") {
            category = Some(parse_category_name(val.trim()));
        } else if let Some(val) = comment.strip_prefix("@tooltip:") {
            let v = val.trim();
            if !v.is_empty() {
                tooltip = Some(v.to_string());
            }
        }
    }

    let default_name = filename
        .strip_suffix(".rhai")
        .unwrap_or(filename)
        .replace(['_', '-'], " ");

    ParsedHeaders {
        name: name.unwrap_or(default_name),
        category: category.unwrap_or(TransformCategory::Custom),
        tooltip: tooltip.unwrap_or_else(|| format!("Run custom Rhai script ({filename})")),
    }
}

fn parse_category_name(raw: &str) -> TransformCategory {
    match raw.to_ascii_lowercase().as_str() {
        "ai" | "ai & prompt" | "prompt" => TransformCategory::AiPrompt,
        "excel" | "excel / table" | "table" | "spreadsheet" => TransformCategory::Excel,
        "powerbi" | "power bi" | "dax" | "powerquery" => TransformCategory::PowerBi,
        "cleanup" => TransformCategory::Cleanup,
        "case" => TransformCategory::Case,
        "lines" => TransformCategory::Lines,
        "developer" | "developer & encode" | "dev" => TransformCategory::Developer,
        "url" | "url & web" => TransformCategory::Url,
        _ => TransformCategory::Custom,
    }
}

fn truncate_utf8(s: &str, max_bytes: usize) -> &str {
    if s.len() <= max_bytes {
        return s;
    }
    let mut end = max_bytes;
    while end > 0 && !s.is_char_boundary(end) {
        end -= 1;
    }
    &s[..end]
}

fn format_rhai_error(err: &EvalAltResult) -> String {
    match err {
        EvalAltResult::ErrorTooManyOperations(_) => {
            "Script exceeded operation limit (possible infinite loop)".to_string()
        }
        EvalAltResult::ErrorDataTooLarge(kind, _) => {
            format!("Script exceeded maximum {kind} size limit")
        }
        other => other.to_string(),
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn make_text_item(content: &str) -> ClipboardItem {
        ClipboardItem {
            id: 1,
            ..crate::test_support::text_item(content)
        }
    }

    fn make_image_item(width: u32, height: u32) -> ClipboardItem {
        ClipboardItem {
            id: 2,
            ..crate::test_support::image_item(width, height)
        }
    }

    #[test]
    fn test_demo_scripts_seed_and_execute() {
        let tmp = tempfile::tempdir().unwrap();
        let registry = ScriptRegistry::load_from_data_dir(tmp.path());

        assert!(registry.errors().is_empty(), "{:?}", registry.errors());
        assert_eq!(registry.scripts().len(), 2);

        let demo = registry
            .scripts()
            .iter()
            .find(|s| s.filename == DEMO_SCRIPT_FILENAME)
            .expect("filter_errors.rhai should be seeded");
        assert_eq!(demo.name, "Filter Errors (±2 lines)");
        assert_eq!(demo.category, TransformCategory::AiPrompt);
        assert_eq!(demo.target, ScriptTarget::Text);

        let log = "\
INFO boot 1
INFO boot 2
INFO boot 3
INFO boot 4
\x1b[31mERROR\x1b[0m database timeout
INFO retry 1
INFO retry 2
INFO quiet 1
INFO quiet 2
INFO quiet 3
WARN disk 90%
INFO done";

        let item = make_text_item(log);
        assert!(registry.applies_to(demo, &item, true));

        // A masked secret must never reach a user script's `applies_to(text)` probe.
        let masked_secret = ClipboardItem {
            kind: ItemKind::Secret,
            ..make_text_item(log)
        };
        assert!(!registry.applies_to(demo, &masked_secret, false));
        assert!(registry.applies_to(demo, &masked_secret, true));

        let out = registry.execute(demo, log).unwrap();
        assert_eq!(
            out,
            "\
3: INFO boot 3
4: INFO boot 4
5: ERROR database timeout
6: INFO retry 1
7: INFO retry 2
...
9: INFO quiet 2
10: INFO quiet 3
11: WARN disk 90%
12: INFO done"
        );

        let plain_item = make_text_item("just two normal lines\nnothing wrong here");
        assert!(!registry.applies_to(demo, &plain_item, true));

        let bw = registry
            .scripts()
            .iter()
            .find(|s| s.filename == DEMO_IMAGE_SCRIPT_FILENAME)
            .expect("black_and_white.rhai should be seeded");
        assert_eq!(bw.name, "Black & White");
        assert_eq!(bw.target, ScriptTarget::Image);

        let img_item = make_image_item(2, 1);
        assert!(registry.applies_to(bw, &img_item, true));
        assert!(!registry.applies_to(bw, &item, true));
        assert!(!registry.applies_to(demo, &img_item, true));

        // 2x1 image: pure red (255, 0, 0, 128) and pure green (0, 255, 0, 255).
        let png = media::rgba_to_png(2, 1, &[255, 0, 0, 128, 0, 255, 0, 255]).unwrap();
        let (w, h, rgba) = registry.execute_image_rgba(bw, &png).unwrap();
        assert_eq!((w, h), (2, 1));
        // Red luma ~= 54, alpha preserved = 128; Green luma ~= 182, alpha preserved = 255.
        assert_eq!(rgba[0], rgba[1]);
        assert_eq!(rgba[1], rgba[2]);
        assert_eq!(rgba[0], 54);
        assert_eq!(rgba[3], 128);
        assert_eq!(rgba[4], rgba[5]);
        assert_eq!(rgba[5], rgba[6]);
        assert_eq!(rgba[4], 182);
        assert_eq!(rgba[7], 255);
    }

    #[test]
    fn test_rhai_image_color_matrix_geometry_and_bounds() {
        let tmp = tempfile::tempdir().unwrap();
        let dir = tmp.path().join(TRANSFORMS_SUBDIR);
        fs::create_dir_all(&dir).unwrap();
        fs::write(
            dir.join("color_and_rotate.rhai"),
            r"
// @name: Swap RB & Rotate
fn applies_to(w, h) {
    w >= 2 && h >= 1
}
fn transform_image(img) {
    img.color_matrix([
        0.0, 0.0, 1.0,
        0.0, 1.0, 0.0,
        1.0, 0.0, 0.0
    ]).rotate90()
}
",
        )
        .unwrap();
        fs::write(
            dir.join("oversized.rhai"),
            r"
// @name: Oversized Resize
fn transform_image(img) {
    img.resize(10000, 10000)
}
",
        )
        .unwrap();

        let registry = ScriptRegistry::load_from_data_dir(tmp.path());
        assert!(registry.errors().is_empty(), "{:?}", registry.errors());

        let swap = registry
            .scripts()
            .iter()
            .find(|s| s.filename == "color_and_rotate.rhai")
            .unwrap();
        assert!(registry.applies_to(swap, &make_image_item(2, 1), true));
        assert!(!registry.applies_to(swap, &make_image_item(1, 1), true));

        let png = media::rgba_to_png(2, 1, &[200, 50, 10, 255, 10, 20, 30, 255]).unwrap();
        let (w, h, rgba) = registry.execute_image_rgba(swap, &png).unwrap();
        // 2x1 rotated 90 degrees clockwise becomes 1x2, with R and B swapped.
        assert_eq!((w, h), (1, 2));
        assert_eq!(&rgba[0..4], &[10, 50, 200, 255]);
        assert_eq!(&rgba[4..8], &[30, 20, 10, 255]);

        let oversized = registry
            .scripts()
            .iter()
            .find(|s| s.filename == "oversized.rhai")
            .unwrap();
        let err = registry.execute_image_rgba(oversized, &png).unwrap_err();
        assert!(
            err.contains("exceed maximum safe limit"),
            "unexpected error: {err}"
        );
    }

    #[test]
    fn test_rhai_builtin_helpers_and_json() {
        let tmp = tempfile::tempdir().unwrap();
        let dir = tmp.path().join(TRANSFORMS_SUBDIR);
        fs::create_dir_all(&dir).unwrap();
        fs::write(
            dir.join("sanitize.rhai"),
            r"
// @name: Sanitize Helper Test
// @category: Custom
fn transform(text) {
    text.dedent().strip_local_paths().redact_secrets().add_line_numbers()
}
",
        )
        .unwrap();
        fs::write(
            dir.join("json_keys.rhai"),
            r"
// @name: JSON Keys
fn transform(text) {
    let obj = parse_json(text);
    to_json_compact(obj)
}
",
        )
        .unwrap();

        let registry = ScriptRegistry::load_from_data_dir(tmp.path());
        assert!(registry.errors().is_empty(), "{:?}", registry.errors());
        let sanitize = registry
            .scripts()
            .iter()
            .find(|s| s.filename == "sanitize.rhai")
            .unwrap();
        let out = registry
            .execute(
                sanitize,
                "    path=/Users/alice/app\n    token=ghp_abcdefghijklmnopqrstuvwxyz123456",
            )
            .unwrap();
        assert_eq!(out, "1: path=<HOME>/app\n2: token=[REDACTED]");

        let json_script = registry
            .scripts()
            .iter()
            .find(|s| s.filename == "json_keys.rhai")
            .unwrap();
        let compact = registry
            .execute(json_script, "{ \"b\": 2, \"a\": 1 }")
            .unwrap();
        assert_eq!(compact, "{\"a\":1,\"b\":2}");
    }

    #[test]
    fn test_rhai_sandbox_aborts_infinite_loop_and_records_bad_scripts() {
        let tmp = tempfile::tempdir().unwrap();
        let dir = tmp.path().join(TRANSFORMS_SUBDIR);
        fs::create_dir_all(&dir).unwrap();
        fs::write(
            dir.join("loop.rhai"),
            "fn transform(text) { loop { } text }",
        )
        .unwrap();
        fs::write(dir.join("broken.rhai"), "fn transform(text { ??? }").unwrap();
        fs::write(dir.join("missing_fn.rhai"), "fn other(x) { x }").unwrap();

        let registry = ScriptRegistry::load_from_data_dir(tmp.path());
        assert_eq!(registry.scripts().len(), 1);
        assert_eq!(registry.errors().len(), 2);

        let err = registry
            .execute(&registry.scripts()[0], "hello")
            .unwrap_err();
        assert!(err.contains("operation limit"), "unexpected error: {err}");
    }

    #[test]
    fn test_rhai_lines_helper_splits_lf_and_crlf_and_enforces_cap() {
        let tmp = tempfile::tempdir().unwrap();
        let dir = tmp.path().join(TRANSFORMS_SUBDIR);
        fs::create_dir_all(&dir).unwrap();
        fs::write(
            dir.join("lines_method.rhai"),
            r#"
fn transform(text) {
    let out = [];
    for line in text.lines() {
        out.push("[" + line + "]");
    }
    let result = "";
    for (item, idx) in out {
        if idx > 0 { result += "|"; }
        result += item;
    }
    result
}
"#,
        )
        .unwrap();
        fs::write(
            dir.join("lines_fn.rhai"),
            "fn transform(text) { lines(text).len().to_string() }",
        )
        .unwrap();

        let registry = ScriptRegistry::load_from_data_dir(tmp.path());
        assert!(registry.errors().is_empty(), "{:?}", registry.errors());

        let method_script = registry
            .scripts()
            .iter()
            .find(|s| s.filename == "lines_method.rhai")
            .unwrap();
        let out = registry
            .execute(method_script, "alpha\r\nbeta\ngamma\r\n")
            .unwrap();
        assert_eq!(out, "[alpha]|[beta]|[gamma]");

        let fn_script = registry
            .scripts()
            .iter()
            .find(|s| s.filename == "lines_fn.rhai")
            .unwrap();
        assert_eq!(registry.execute(fn_script, "a\r\nb\nc").unwrap(), "3");
        assert_eq!(registry.execute(fn_script, "").unwrap(), "0");

        let oversized = "x\n".repeat(MAX_RHAI_COLLECTION_LEN + 1);
        let err = registry.execute(fn_script, &oversized).unwrap_err();
        assert!(
            err.contains("maximum collection size"),
            "unexpected error: {err}"
        );
    }

    #[test]
    fn test_rhai_text_toolbox_helpers_and_bounds() {
        let tmp = tempfile::tempdir().unwrap();
        let dir = tmp.path().join(TRANSFORMS_SUBDIR);
        fs::create_dir_all(&dir).unwrap();
        fs::write(
            dir.join("toolbox.rhai"),
            r#"
fn transform(text) {
    let cleaned = [];
    for line in text.lines() {
        let s = line.trimmed().strip_prefix("$ ").strip_suffix(";");
        if !s.is_empty() {
            cleaned.push(s.words().join("-"));
        }
    }
    let header = "=".repeat(3) + "\n";
    let start_trimmed = "  hi  ".trim_start();
    let end_trimmed = "  hi  ".trim_end();
    header + cleaned.join("\n") + "\n" + start_trimmed + "|" + end_trimmed
}
"#,
        )
        .unwrap();
        fs::write(
            dir.join("repeat_overflow.rhai"),
            "fn transform(text) { text.repeat(1000000) }",
        )
        .unwrap();
        fs::write(
            dir.join("repeat_neg.rhai"),
            "fn transform(text) { text.repeat(-5) }",
        )
        .unwrap();

        let registry = ScriptRegistry::load_from_data_dir(tmp.path());
        assert!(registry.errors().is_empty(), "{:?}", registry.errors());

        let toolbox = registry
            .scripts()
            .iter()
            .find(|s| s.filename == "toolbox.rhai")
            .unwrap();
        let out = registry
            .execute(toolbox, "  $ echo   hello  ; \r\n\n  git   status  \r\n")
            .unwrap();
        assert_eq!(out, "===\necho-hello\ngit-status\nhi  |  hi");

        let repeat_neg = registry
            .scripts()
            .iter()
            .find(|s| s.filename == "repeat_neg.rhai")
            .unwrap();
        assert_eq!(registry.execute(repeat_neg, "abc").unwrap(), "");

        let repeat_overflow = registry
            .scripts()
            .iter()
            .find(|s| s.filename == "repeat_overflow.rhai")
            .unwrap();
        let err = registry.execute(repeat_overflow, "abcd").unwrap_err();
        assert!(err.contains("maximum size"), "unexpected error: {err}");
    }

    #[test]
    fn test_rhai_image_tier1_helpers_and_bounds() {
        let tmp = tempfile::tempdir().unwrap();
        let dir = tmp.path().join(TRANSFORMS_SUBDIR);
        fs::create_dir_all(&dir).unwrap();

        fs::write(
            dir.join("fit_and_pad.rhai"),
            "fn transform_image(img) { img.resize_to_fit(4, 4).pad(1, 10, 20, 30, 255) }",
        )
        .unwrap();
        fs::write(
            dir.join("flatten_and_crop.rhai"),
            "fn transform_image(img) { img.flatten(255, 255, 255).auto_crop(5) }",
        )
        .unwrap();
        fs::write(
            dir.join("redact_region.rhai"),
            "fn transform_image(img) { img.fill_rect(0, 0, 2, 2, 0, 0, 0, 255).pixelate_rect(2, 0, 2, 2, 2) }",
        )
        .unwrap();
        fs::write(
            dir.join("pad_neg.rhai"),
            "fn transform_image(img) { img.pad(-1, 0, 0, 0, 255) }",
        )
        .unwrap();

        let registry = ScriptRegistry::load_from_data_dir(tmp.path());
        assert!(registry.errors().is_empty(), "{:?}", registry.errors());

        // 8x4 -> resize_to_fit(4, 4) => 4x2 -> pad(1, ...) => 6x4 with border (10,20,30,255)
        let wide_png = media::rgba_to_png(8, 4, &[200_u8; 8 * 4 * 4]).unwrap();
        let fit_pad = registry
            .scripts()
            .iter()
            .find(|s| s.filename == "fit_and_pad.rhai")
            .unwrap();
        let (w, h, rgba) = registry.execute_image_rgba(fit_pad, &wide_png).unwrap();
        assert_eq!((w, h), (6, 4));
        assert_eq!(&rgba[0..4], &[10, 20, 30, 255]);

        // 4x4 transparent image with a 2x2 semi-transparent red center -> flatten(white) -> auto_crop => 2x2
        let mut buf = vec![0_u8; 4 * 4 * 4];
        for y in 1..3 {
            for x in 1..3 {
                let idx = (y * 4 + x) * 4;
                buf[idx..idx + 4].copy_from_slice(&[255, 0, 0, 128]);
            }
        }
        let alpha_png = media::rgba_to_png(4, 4, &buf).unwrap();
        let flatten_crop = registry
            .scripts()
            .iter()
            .find(|s| s.filename == "flatten_and_crop.rhai")
            .unwrap();
        let (cw, ch, crgba) = registry
            .execute_image_rgba(flatten_crop, &alpha_png)
            .unwrap();
        assert_eq!((cw, ch), (2, 2));
        // Semi-transparent red over white: r=255, g=127, b=127, a=255
        assert_eq!(&crgba[0..4], &[255, 127, 127, 255]);

        // Region redaction: 4x2 image, fill left 2x2 black, pixelate right 2x2
        let mut rbuf = vec![255_u8; 4 * 2 * 4];
        // Make top-right pixel red and bottom-right blue so pixelate_rect averages them
        rbuf[2 * 4..2 * 4 + 4].copy_from_slice(&[200, 0, 0, 255]);
        rbuf[3 * 4..3 * 4 + 4].copy_from_slice(&[200, 0, 0, 255]);
        rbuf[(4 + 2) * 4..(4 + 2) * 4 + 4].copy_from_slice(&[0, 0, 200, 255]);
        rbuf[(4 + 3) * 4..(4 + 3) * 4 + 4].copy_from_slice(&[0, 0, 200, 255]);
        let rect_png = media::rgba_to_png(4, 2, &rbuf).unwrap();
        let redact = registry
            .scripts()
            .iter()
            .find(|s| s.filename == "redact_region.rhai")
            .unwrap();
        let (rw, rh, redacted_pixels) = registry.execute_image_rgba(redact, &rect_png).unwrap();
        assert_eq!((rw, rh), (4, 2));
        assert_eq!(&redacted_pixels[0..4], &[0, 0, 0, 255]);
        assert_eq!(&redacted_pixels[2 * 4..2 * 4 + 4], &[100, 0, 100, 255]);

        // Negative pad rejected cleanly
        let pad_neg = registry
            .scripts()
            .iter()
            .find(|s| s.filename == "pad_neg.rhai")
            .unwrap();
        assert!(registry.execute_image_rgba(pad_neg, &wide_png).is_err());

        // Tier 2: get_pixel, round_corners, sharpen
        fs::write(
            dir.join("tier2.rhai"),
            r#"
fn transform_image(img) {
    let px = img.get_pixel(0, 0);
    if px.len() != 4 { throw "bad pixel"; }
    img.sharpen(1.0, 2).round_corners(4)
}
"#,
        )
        .unwrap();
        let registry2 = ScriptRegistry::load_from_data_dir(tmp.path());
        assert!(registry2.errors().is_empty(), "{:?}", registry2.errors());
        let tier2 = registry2
            .scripts()
            .iter()
            .find(|s| s.filename == "tier2.rhai")
            .unwrap();
        let square_png = media::rgba_to_png(12, 12, &[255_u8; 12 * 12 * 4]).unwrap();
        let (tw, th, trgba) = registry2.execute_image_rgba(tier2, &square_png).unwrap();
        assert_eq!((tw, th), (12, 12));
        // Top-left corner pixel should be fully transparent after round_corners(4)
        assert_eq!(trgba[3], 0);
        // Center pixel remains opaque
        let center_alpha = trgba[(6 * 12 + 6) * 4 + 3];
        assert_eq!(center_alpha, 255);
    }
}
