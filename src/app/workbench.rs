//! State model and pure step-history engine for the Transform Workbench.
//!
//! Keeps all working buffers inside [`zeroize::Zeroizing`] so secret entries are
//! scrubbed on drop, reset, or redo-tail truncation.

use super::workbench_find::{
    decode_escape_tokens, detect_special_chars, find_matches, replace_all, replace_single,
    DetectedSpecialChar, SpecialCharKind,
};
use crate::db::{ClipboardItem, ItemKind};
use crate::image_transform::ImageTransform;
use crate::script::{CustomScript, ScriptRegistry, ScriptTarget};
use crate::transform::TextTransform;
use std::ops::Range;
use zeroize::{Zeroize, Zeroizing};

#[derive(Debug, Clone, Default)]
struct ApplicabilityCache {
    rev: u64,
    builtins: Vec<TextTransform>,
    image_transforms: Vec<ImageTransform>,
    script_filenames: Vec<String>,
}

#[derive(Debug, Clone)]
struct MatchCache {
    rev: u64,
    query: Zeroizing<String>,
    match_case: bool,
    interpret_escapes: bool,
    result: Result<Vec<Range<usize>>, String>,
}

/// Inline Find & Replace state for the Workbench output buffer.
#[allow(
    clippy::struct_excessive_bools,
    reason = "Independent UI flags for panel visibility, focus handoff, case sensitivity, and escape decoding"
)]
#[derive(Debug)]
pub(crate) struct WorkbenchFindState {
    pub(crate) open: bool,
    pub(crate) focus_find: bool,
    pub(crate) find_query: Zeroizing<String>,
    pub(crate) replace_with: Zeroizing<String>,
    pub(crate) replace_auto_suggested: bool,
    pub(crate) match_case: bool,
    pub(crate) interpret_escapes: bool,
    pub(crate) active_match: usize,
    match_cache: Option<MatchCache>,
    detected_cache: Option<(u64, Vec<DetectedSpecialChar>)>,
}

impl Default for WorkbenchFindState {
    fn default() -> Self {
        Self {
            open: false,
            focus_find: false,
            find_query: Zeroizing::new(String::new()),
            replace_with: Zeroizing::new(String::new()),
            replace_auto_suggested: false,
            match_case: false,
            interpret_escapes: true,
            active_match: 0,
            match_cache: None,
            detected_cache: None,
        }
    }
}

impl WorkbenchFindState {
    pub(crate) fn clear(&mut self) {
        self.open = false;
        self.focus_find = false;
        self.find_query = Zeroizing::new(String::new());
        self.replace_with = Zeroizing::new(String::new());
        self.replace_auto_suggested = false;
        self.active_match = 0;
        self.match_cache = None;
        self.detected_cache = None;
    }
}

/// Origin of the content loaded into the Transform Workbench.
#[derive(Debug, Clone, PartialEq, Eq, Default)]
pub(crate) enum WorkbenchSource {
    #[default]
    AdHoc,
    HistoryItem {
        id: i64,
        kind: ItemKind,
        label: Option<String>,
    },
    ImageOcr {
        id: i64,
        width: Option<u32>,
        height: Option<u32>,
    },
}

impl WorkbenchSource {
    #[must_use]
    pub(crate) const fn item_id(&self) -> Option<i64> {
        match self {
            Self::HistoryItem { id, .. } | Self::ImageOcr { id, .. } => Some(*id),
            Self::AdHoc => None,
        }
    }

    #[must_use]
    pub(crate) fn badge_label(&self) -> String {
        match self {
            Self::AdHoc => crate::i18n::current().workbench.badge_adhoc.clone(),
            Self::HistoryItem { id, kind, .. } => {
                let card = &crate::i18n::current().card;
                let kind_name = match kind {
                    ItemKind::Text => card.kind_text.as_str(),
                    ItemKind::Image => card.kind_image.as_str(),
                    ItemKind::Files => card.kind_files.as_str(),
                    ItemKind::Url => "URL",
                    ItemKind::Code => "Code",
                    ItemKind::Color => card.kind_color.as_str(),
                    ItemKind::Secret => card.kind_secret.as_str(),
                };
                format!("#{id} · {kind_name}")
            }
            Self::ImageOcr { id, width, height } => {
                let image = &crate::i18n::current().card.kind_image;
                match (width, height) {
                    (Some(w), Some(h)) => format!("#{id} · {image} ({w}×{h})"),
                    _ => format!("#{id} · {image}"),
                }
            }
        }
    }
}

/// How a committed step in the Workbench timeline was produced.
#[derive(Debug, Clone, PartialEq, Eq)]
pub(crate) enum StepOrigin {
    Source,
    BuiltIn(TextTransform),
    ImageTransform(crate::image_transform::ImageTransform),
    ImageScript { filename: String },
    CustomScript { filename: String, name: String },
    ManualEdit,
    FindReplace,
    Ocr,
}

impl StepOrigin {
    #[must_use]
    pub(crate) const fn icon(&self) -> &'static str {
        match self {
            Self::Source => crate::icons::DATABASE,
            Self::BuiltIn(_) => crate::icons::SLIDERS,
            Self::ImageTransform(_) => crate::icons::IMAGE,
            Self::ImageScript { .. } | Self::CustomScript { .. } => crate::icons::CODE,
            Self::ManualEdit => crate::icons::PENCIL,
            Self::FindReplace => crate::icons::MAGNIFYING_GLASS,
            Self::Ocr => crate::icons::FILE_TEXT,
        }
    }
}

/// A full raster snapshot stored on an image step so timeline navigation can
/// restore the staged image without re-reading or re-running transforms.
#[derive(Debug, Clone)]
pub(crate) struct WorkbenchImageSnapshot {
    pub(crate) width: usize,
    pub(crate) height: usize,
    pub(crate) rgba: Vec<u8>,
    pub(crate) script_name: String,
    pub(crate) toast_success: String,
}

/// A single committed snapshot in the Workbench undo/redo timeline.
#[derive(Debug, Clone)]
pub(crate) struct WorkbenchStep {
    pub(crate) label: String,
    pub(crate) origin: StepOrigin,
    pub(crate) output: Zeroizing<String>,
    pub(crate) summary: Option<String>,
    pub(crate) image: Option<WorkbenchImageSnapshot>,
}

/// Transient execution status displayed in the Workbench inline status bar.
#[derive(Debug, Clone, PartialEq, Eq, Default)]
pub(crate) enum WorkbenchStatus {
    #[default]
    Idle,
    OcrRunning,
    Info(String),
    Error(String),
}

/// Transformed image staged inside the Workbench for before/after preview before copying.
#[derive(Clone)]
pub(crate) struct StagedWorkbenchImage {
    pub(crate) width: usize,
    pub(crate) height: usize,
    pub(crate) rgba: Vec<u8>,
    pub(crate) script_name: String,
    pub(crate) toast_success: String,
    pub(crate) show_original: bool,
    pub(crate) texture: Option<eframe::egui::TextureHandle>,
}

impl std::fmt::Debug for StagedWorkbenchImage {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        f.debug_struct("StagedWorkbenchImage")
            .field("width", &self.width)
            .field("height", &self.height)
            .field("rgba_len", &self.rgba.len())
            .field("script_name", &self.script_name)
            .field("show_original", &self.show_original)
            .finish_non_exhaustive()
    }
}

/// Destination for async background OCR jobs.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub(crate) enum OcrDestination {
    Clipboard,
    Workbench { session_id: u64 },
}

/// Full state for `ActiveView::Workbench`.
#[allow(
    clippy::struct_excessive_bools,
    reason = "Independent UI toggles for secret visibility, transform filtering, editor wrapping, and reset confirmation"
)]
#[derive(Debug)]
pub(crate) struct WorkbenchState {
    pub(crate) session_id: u64,
    pub(crate) source: WorkbenchSource,
    pub(crate) is_secret: bool,
    pub(crate) reveal_secret: bool,
    pub(crate) show_all_transforms: bool,
    pub(crate) wrap_output: bool,
    pub(crate) monospace_output: bool,
    pub(crate) search_query: String,
    pub(crate) focus_search: bool,
    pub(crate) find: WorkbenchFindState,
    pub(crate) steps: Vec<WorkbenchStep>,
    pub(crate) cursor: usize,
    pub(crate) draft_buffer: Option<Zeroizing<String>>,
    pub(crate) status: WorkbenchStatus,
    pub(crate) staged_image: Option<StagedWorkbenchImage>,
    pub(crate) confirm_reset: bool,
    buffer_rev: u64,
    applicability_cache: Option<ApplicabilityCache>,
    editor_buffer: Zeroizing<String>,
    editor_buffer_rev: u64,
    text_metrics_cache: Option<(u64, usize, usize)>,
}

impl Default for WorkbenchState {
    fn default() -> Self {
        Self {
            session_id: 1,
            source: WorkbenchSource::AdHoc,
            is_secret: false,
            reveal_secret: false,
            show_all_transforms: false,
            wrap_output: true,
            monospace_output: true,
            search_query: String::new(),
            focus_search: false,
            find: WorkbenchFindState::default(),
            steps: vec![WorkbenchStep {
                label: crate::i18n::current()
                    .workbench
                    .step_source_snapshot
                    .clone(),
                origin: StepOrigin::Source,
                output: Zeroizing::new(String::new()),
                summary: Some(crate::i18n::current().workbench.summary_empty_adhoc.clone()),
                image: None,
            }],
            cursor: 0,
            draft_buffer: None,
            status: WorkbenchStatus::Idle,
            staged_image: None,
            confirm_reset: false,
            buffer_rev: 1,
            applicability_cache: None,
            editor_buffer: Zeroizing::new(String::new()),
            editor_buffer_rev: 0,
            text_metrics_cache: None,
        }
    }
}

impl WorkbenchState {
    const fn bump_buffer_rev(&mut self) {
        self.buffer_rev = self.buffer_rev.wrapping_add(1);
    }

    pub(crate) fn toggle_reveal_secret(&mut self) {
        self.reveal_secret = !self.reveal_secret;
        if self.is_secret && !self.reveal_secret {
            self.editor_buffer = Zeroizing::new(String::new());
            self.editor_buffer_rev = 0;
            self.find.clear();
        }
        self.bump_buffer_rev();
    }

    /// Loads a detached snapshot of `item` as step 0 of a new Workbench session.
    pub(crate) fn load_item(&mut self, item: &ClipboardItem, focus_search: bool) {
        let wb = &crate::i18n::current().workbench;
        self.session_id = self.session_id.wrapping_add(1);
        self.draft_buffer = None;
        self.staged_image = None;
        self.editor_buffer = Zeroizing::new(String::new());
        self.editor_buffer_rev = 0;
        self.confirm_reset = false;
        self.reveal_secret = false;
        self.search_query.clear();
        self.focus_search = focus_search;
        self.find.clear();
        self.bump_buffer_rev();

        if item.kind == ItemKind::Image {
            self.source = WorkbenchSource::ImageOcr {
                id: item.id,
                width: item.width,
                height: item.height,
            };
            self.is_secret = false;
            self.steps = vec![WorkbenchStep {
                label: wb.step_source_image.clone(),
                origin: StepOrigin::Source,
                output: Zeroizing::new(String::new()),
                summary: Some(wb.summary_awaiting_ocr.clone()),
                image: None,
            }];
            self.cursor = 0;
            self.status = WorkbenchStatus::Info(wb.status_image_loaded.clone());
            return;
        }

        let is_secret = item.kind == ItemKind::Secret;
        self.source = WorkbenchSource::HistoryItem {
            id: item.id,
            kind: item.kind,
            label: item.label.clone(),
        };
        self.is_secret = is_secret;
        self.steps = vec![WorkbenchStep {
            label: wb.step_source_snapshot.clone(),
            origin: StepOrigin::Source,
            output: Zeroizing::new(item.content.clone()),
            summary: Some(wb.summary_detached.clone()),
            image: None,
        }];
        self.cursor = 0;
        self.status = WorkbenchStatus::Info(wb.status_detached_loaded.clone());
    }

    /// Starts a fresh empty ad-hoc Workbench session.
    pub(crate) fn load_empty(&mut self, focus_search: bool) {
        let wb = &crate::i18n::current().workbench;
        self.session_id = self.session_id.wrapping_add(1);
        self.source = WorkbenchSource::AdHoc;
        self.is_secret = false;
        self.reveal_secret = false;
        self.draft_buffer = None;
        self.staged_image = None;
        self.editor_buffer = Zeroizing::new(String::new());
        self.editor_buffer_rev = 0;
        self.confirm_reset = false;
        self.search_query.clear();
        self.focus_search = focus_search;
        self.find.clear();
        self.bump_buffer_rev();
        self.steps = vec![WorkbenchStep {
            label: wb.step_source_snapshot.clone(),
            origin: StepOrigin::Source,
            output: Zeroizing::new(String::new()),
            summary: Some(wb.summary_empty_adhoc.clone()),
            image: None,
        }];
        self.cursor = 0;
        self.status = WorkbenchStatus::Info(wb.status_empty_ready.clone());
    }

    /// Returns `true` when the active step displays the image preview canvas
    /// rather than the text editor (the source image or an image transform/script step).
    #[must_use]
    pub(crate) fn is_image_stage(&self) -> bool {
        matches!(self.source, WorkbenchSource::ImageOcr { .. })
            && self.steps.get(self.cursor).is_some_and(|step| {
                step.image.is_some() || matches!(step.origin, StepOrigin::Source)
            })
    }

    /// Returns `true` when the active image preview or text output can be copied/saved.
    #[must_use]
    pub(crate) fn can_finalize(&self) -> bool {
        if self.is_image_stage() {
            self.staged_image.is_some()
        } else {
            !self.current_text().is_empty()
        }
    }

    /// Returns the active working text (uncommitted draft if present, otherwise current step).
    #[must_use]
    pub(crate) fn current_text(&self) -> &str {
        if let Some(draft) = &self.draft_buffer {
            return draft.as_str();
        }
        self.steps
            .get(self.cursor)
            .map_or("", |step| step.output.as_str())
    }

    /// Returns cached `(line_count, char_count)` for the current working buffer, recomputing
    /// only when `buffer_rev` advances.
    #[must_use]
    pub(crate) fn current_text_metrics(&mut self) -> (usize, usize) {
        if let Some((rev, lines, chars)) = self.text_metrics_cache {
            if rev == self.buffer_rev {
                return (lines, chars);
            }
        }
        let text = self.current_text();
        let lines = if text.is_empty() {
            0
        } else {
            text.lines().count()
        };
        let chars = text.chars().count();
        self.text_metrics_cache = Some((self.buffer_rev, lines, chars));
        (lines, chars)
    }

    /// Returns a mutable reference to the persistent zeroizing `TextEdit` buffer, syncing
    /// from `current_text()` only when `buffer_rev` changed (zero-copy on steady frames).
    pub(crate) fn editor_buffer_mut(&mut self) -> &mut String {
        if self.editor_buffer_rev != self.buffer_rev {
            let current = self.current_text().to_string();
            self.editor_buffer = Zeroizing::new(current);
            self.editor_buffer_rev = self.buffer_rev;
        }
        &mut self.editor_buffer
    }

    /// Propagates an in-place `TextEdit` mutation into `draft_buffer` without invalidating
    /// `editor_buffer` on the following frame.
    pub(crate) fn sync_draft_from_editor(&mut self) {
        let edited = self.editor_buffer.as_str().to_string();
        self.set_draft(edited);
        self.editor_buffer_rev = self.buffer_rev;
    }

    /// Returns `true` if the user has edited the output buffer without committing it yet.
    #[must_use]
    pub(crate) fn has_uncommitted_edit(&self) -> bool {
        let Some(draft) = &self.draft_buffer else {
            return false;
        };
        let committed = self
            .steps
            .get(self.cursor)
            .map_or("", |step| step.output.as_str());
        draft.as_str() != committed
    }

    /// Updates the uncommitted draft buffer from the `TextEdit` widget.
    pub(crate) fn set_draft(&mut self, text: String) {
        let committed = self
            .steps
            .get(self.cursor)
            .map_or("", |step| step.output.as_str());
        if text == committed {
            if self.draft_buffer.take().is_some() {
                self.bump_buffer_rev();
            }
        } else {
            self.draft_buffer = Some(Zeroizing::new(text));
            self.bump_buffer_rev();
        }
    }

    /// Commits any differing manual draft edit as a new `ManualEdit` step.
    pub(crate) fn commit_draft(&mut self) -> bool {
        let Some(draft) = self.draft_buffer.take() else {
            return false;
        };
        let committed = self
            .steps
            .get(self.cursor)
            .map_or("", |step| step.output.as_str());
        if draft.as_str() == committed {
            return false;
        }
        self.steps.truncate(self.cursor + 1);
        self.steps.push(WorkbenchStep {
            label: crate::i18n::current().workbench.step_manual_edit.clone(),
            origin: StepOrigin::ManualEdit,
            output: draft,
            summary: Some(crate::i18n::current().workbench.summary_manual_edit.clone()),
            image: None,
        });
        self.cursor = self.steps.len() - 1;
        self.confirm_reset = false;
        self.bump_buffer_rev();
        true
    }

    /// Pushes a new transform/OCR step if `output` differs from the current buffer.
    ///
    /// Returns `true` if a new step was added, or `false` if the output was unchanged.
    pub(crate) fn push_step(
        &mut self,
        label: String,
        origin: StepOrigin,
        output: String,
        summary: Option<String>,
    ) -> bool {
        self.commit_draft();
        if output == self.current_text() {
            return false;
        }
        self.staged_image = None;
        self.steps.truncate(self.cursor + 1);
        self.steps.push(WorkbenchStep {
            label,
            origin,
            output: Zeroizing::new(output),
            summary,
            image: None,
        });
        self.cursor = self.steps.len() - 1;
        self.confirm_reset = false;
        self.bump_buffer_rev();
        true
    }

    /// Pushes an image transform step to the workbench history.
    ///
    /// Unlike [`Self::push_step`], this does not compare output text because image
    /// transforms produce image data rather than text. Every image transform is
    /// always recorded as a new step.
    pub(crate) fn push_image_step(
        &mut self,
        label: String,
        origin: StepOrigin,
        summary: Option<String>,
        image: WorkbenchImageSnapshot,
    ) {
        self.commit_draft();
        self.steps.truncate(self.cursor + 1);
        self.steps.push(WorkbenchStep {
            label,
            origin,
            output: Zeroizing::new(String::new()),
            summary,
            image: Some(image),
        });
        self.cursor = self.steps.len() - 1;
        self.confirm_reset = false;
        self.bump_buffer_rev();
    }

    /// Applies a built-in [`TextTransform`] to the current working buffer.
    ///
    /// # Errors
    /// Returns an inline error message if the transform rejects the buffer.
    pub(crate) fn apply_builtin(&mut self, transform: TextTransform) -> Result<bool, String> {
        let wb = &crate::i18n::current().workbench;
        if self.is_image_stage() {
            let msg = wb.status_run_ocr_first.clone();
            self.status = WorkbenchStatus::Error(msg.clone());
            return Err(msg);
        }
        self.commit_draft();
        let input = Zeroizing::new(self.current_text().to_string());
        match transform.apply_with_summary(input.as_str()) {
            Ok(out) => {
                let summary = out.summary.clone();
                let changed = self.push_step(
                    transform.label().to_string(),
                    StepOrigin::BuiltIn(transform),
                    out.text,
                    out.summary,
                );
                if changed {
                    self.status = WorkbenchStatus::Info(summary.map_or_else(
                        || crate::i18n::fmt1(&wb.status_applied, transform.label()),
                        |s| crate::i18n::fmt2(&wb.status_applied_summary, transform.label(), s),
                    ));
                } else {
                    self.status = WorkbenchStatus::Info(crate::i18n::fmt1(
                        &wb.status_no_changes,
                        transform.label(),
                    ));
                }
                Ok(changed)
            }
            Err(err) => {
                let msg = format!("{}: {err}", transform.label());
                self.status = WorkbenchStatus::Error(msg.clone());
                Err(msg)
            }
        }
    }

    /// Applies a custom Rhai [`CustomScript`] to the current working buffer.
    ///
    /// # Errors
    /// Returns an inline error message if script execution fails.
    pub(crate) fn apply_script(
        &mut self,
        registry: &ScriptRegistry,
        script: &CustomScript,
    ) -> Result<bool, String> {
        let wb = &crate::i18n::current().workbench;
        if self.is_image_stage() {
            let msg = wb.status_run_ocr_first.clone();
            self.status = WorkbenchStatus::Error(msg.clone());
            return Err(msg);
        }
        self.commit_draft();
        let input = Zeroizing::new(self.current_text().to_string());
        match registry.execute(script, input.as_str()) {
            Ok(out) => {
                let changed = self.push_step(
                    script.name.clone(),
                    StepOrigin::CustomScript {
                        filename: script.filename.clone(),
                        name: script.name.clone(),
                    },
                    out,
                    Some(crate::i18n::fmt1(&wb.summary_rhai, &script.filename)),
                );
                if changed {
                    self.status = WorkbenchStatus::Info(crate::i18n::fmt1(
                        &wb.status_script_applied,
                        &script.name,
                    ));
                } else {
                    self.status = WorkbenchStatus::Info(crate::i18n::fmt1(
                        &wb.status_script_no_changes,
                        &script.name,
                    ));
                }
                Ok(changed)
            }
            Err(err) => {
                let msg = crate::i18n::fmt2(&wb.status_script_failed, &script.name, err);
                self.status = WorkbenchStatus::Error(msg.clone());
                Err(msg)
            }
        }
    }

    /// Ingests an async OCR result if `session_id` still matches the active Workbench session.
    ///
    /// Automatically promotes `is_secret = true` if the extracted text matches secret heuristics.
    pub(crate) fn complete_ocr(&mut self, session_id: u64, result: Result<String, String>) -> bool {
        if session_id != self.session_id {
            return false;
        }
        let wb = &crate::i18n::current().workbench;
        match result {
            Ok(text) => {
                let trimmed = text.trim();
                if trimmed.is_empty() {
                    self.status = WorkbenchStatus::Error(wb.status_no_text.clone());
                    return false;
                }
                if crate::secret::is_likely_secret(trimmed) {
                    self.is_secret = true;
                    self.reveal_secret = false;
                }
                let lines = trimmed.lines().count();
                let chars = trimmed.chars().count();
                let summary = crate::i18n::fmt2(&wb.summary_ocr, chars, lines);
                let changed = self.push_step(
                    wb.step_ocr.clone(),
                    StepOrigin::Ocr,
                    trimmed.to_string(),
                    Some(summary.clone()),
                );
                self.status = WorkbenchStatus::Info(summary);
                changed
            }
            Err(err) => {
                self.status = WorkbenchStatus::Error(crate::i18n::fmt1(&wb.status_ocr_failed, err));
                false
            }
        }
    }

    #[must_use]
    pub(crate) fn can_undo(&self) -> bool {
        self.cursor > 0 || self.has_uncommitted_edit()
    }

    #[must_use]
    pub(crate) const fn can_redo(&self) -> bool {
        self.cursor + 1 < self.steps.len()
    }

    #[must_use]
    pub(crate) fn can_reset(&self) -> bool {
        self.steps.len() > 1 || self.has_uncommitted_edit() || self.staged_image.is_some()
    }

    /// Stages a transformed RGBA image result for in-Workbench preview before copying.
    pub(crate) fn set_staged_image(
        &mut self,
        width: usize,
        height: usize,
        rgba: Vec<u8>,
        script_name: String,
        toast_success: String,
        ctx: &eframe::egui::Context,
    ) {
        let max_texture_side = ctx.input(|i| i.max_texture_side).clamp(256, 2048);
        let (pw, ph, preview_rgba) =
            crate::media::downscale_rgba_for_texture(width, height, rgba.clone(), max_texture_side);
        let color_image = eframe::egui::ColorImage::from_rgba_unmultiplied([pw, ph], &preview_rgba);
        let texture = ctx.load_texture(
            format!("wb_staged_img_{}", self.session_id),
            color_image,
            eframe::egui::TextureOptions::LINEAR,
        );
        self.status = WorkbenchStatus::Info(crate::i18n::fmt3(
            &crate::i18n::current().workbench.status_image_preview,
            &script_name,
            width,
            height,
        ));
        self.staged_image = Some(StagedWorkbenchImage {
            width,
            height,
            rgba,
            script_name,
            toast_success,
            show_original: false,
            texture: Some(texture),
        });
        self.confirm_reset = false;
        self.bump_buffer_rev();
    }

    pub(crate) fn clear_staged_image(&mut self) {
        self.staged_image = None;
        self.confirm_reset = false;
        self.bump_buffer_rev();
        if matches!(self.source, WorkbenchSource::ImageOcr { .. }) {
            self.status =
                WorkbenchStatus::Info(crate::i18n::current().workbench.status_image_loaded.clone());
        }
    }

    fn restore_staged_image_for_cursor(&mut self, ctx: &eframe::egui::Context) {
        if let Some(image) = self
            .steps
            .get(self.cursor)
            .and_then(|step| step.image.clone())
        {
            self.set_staged_image(
                image.width,
                image.height,
                image.rgba,
                image.script_name,
                image.toast_success,
                ctx,
            );
        } else {
            self.staged_image = None;
        }
    }

    pub(crate) fn undo(&mut self, ctx: &eframe::egui::Context) -> bool {
        self.commit_draft();
        if self.cursor == 0 {
            return false;
        }
        self.cursor -= 1;
        self.restore_staged_image_for_cursor(ctx);
        let label = self.steps[self.cursor].label.clone();
        self.status = WorkbenchStatus::Info(crate::i18n::fmt2(
            &crate::i18n::current().workbench.status_undid,
            self.cursor,
            label,
        ));
        self.confirm_reset = false;
        self.bump_buffer_rev();
        true
    }

    pub(crate) fn redo(&mut self, ctx: &eframe::egui::Context) -> bool {
        if !self.can_redo() {
            return false;
        }
        self.draft_buffer = None;
        self.cursor += 1;
        self.restore_staged_image_for_cursor(ctx);
        let label = self.steps[self.cursor].label.clone();
        self.status = WorkbenchStatus::Info(crate::i18n::fmt2(
            &crate::i18n::current().workbench.status_redid,
            self.cursor,
            label,
        ));
        self.confirm_reset = false;
        self.bump_buffer_rev();
        true
    }

    pub(crate) fn jump_to(&mut self, ctx: &eframe::egui::Context, index: usize) -> bool {
        if index >= self.steps.len() || index == self.cursor {
            return false;
        }
        self.commit_draft();
        if index >= self.steps.len() {
            return false;
        }
        self.cursor = index;
        self.restore_staged_image_for_cursor(ctx);
        let label = self.steps[self.cursor].label.clone();
        self.status = WorkbenchStatus::Info(crate::i18n::fmt2(
            &crate::i18n::current().workbench.status_jumped,
            index,
            label,
        ));
        self.confirm_reset = false;
        self.bump_buffer_rev();
        true
    }

    pub(crate) fn reset_to_source(&mut self) {
        self.draft_buffer = None;
        self.staged_image = None;
        self.steps.truncate(1);
        self.cursor = 0;
        self.confirm_reset = false;
        self.bump_buffer_rev();
        self.status = WorkbenchStatus::Info(crate::i18n::current().workbench.status_reset.clone());
    }

    /// Recomputes cached transform and Rhai script applicability only when `buffer_rev` changed.
    ///
    /// Masked secrets (`is_secret && !reveal_secret`) skip automatic Rhai `applies_to` execution
    /// so user scripts never silently inspect unrevealed secret plaintext.
    pub(crate) fn refresh_applicability(&mut self, scripts: &ScriptRegistry) {
        if self
            .applicability_cache
            .as_ref()
            .is_some_and(|c| c.rev == self.buffer_rev)
        {
            return;
        }

        if self.is_image_stage() {
            let (image_script_filenames, image_transforms): (Vec<String>, Vec<ImageTransform>) =
                if let WorkbenchSource::ImageOcr { id, width, height } = self.source {
                    let (width, height) =
                        self.staged_image
                            .as_ref()
                            .map_or((width, height), |staged| {
                                (
                                    u32::try_from(staged.width).ok(),
                                    u32::try_from(staged.height).ok(),
                                )
                            });
                    let synthetic_img = ClipboardItem {
                        id,
                        kind: ItemKind::Image,
                        content: String::new(),
                        width,
                        height,
                        created_at: String::new(),
                        embedded_colors: Vec::new(),
                        file_refs: Vec::new(),
                        label: None,
                        notes: None,
                        is_pinned: false,
                        is_excel: false,
                        ..Default::default()
                    };
                    let image_script_filenames = scripts
                        .scripts()
                        .iter()
                        .filter(|s| {
                            s.target == ScriptTarget::Image
                                && scripts.applies_to(s, &synthetic_img, true)
                        })
                        .map(|s| s.filename.clone())
                        .collect();
                    let image_transforms = ImageTransform::ALL
                        .iter()
                        .copied()
                        .filter(|t| t.applies_to(&synthetic_img))
                        .collect();
                    (image_script_filenames, image_transforms)
                } else {
                    (Vec::new(), Vec::new())
                };
            self.applicability_cache = Some(ApplicabilityCache {
                rev: self.buffer_rev,
                builtins: Vec::new(),
                image_transforms,
                script_filenames: image_script_filenames,
            });
            return;
        }

        let mut synthetic = self.synthetic_item_for_applicability();
        let builtins: Vec<TextTransform> = TextTransform::ALL
            .iter()
            .copied()
            .filter(|t| t.applies_to(&synthetic))
            .collect();

        let allow_script_probe = !self.is_secret || self.reveal_secret;
        let script_filenames: Vec<String> = if allow_script_probe {
            scripts
                .scripts()
                .iter()
                .filter(|s| {
                    s.target == ScriptTarget::Text
                        && scripts.applies_to(s, &synthetic, allow_script_probe)
                })
                .map(|s| s.filename.clone())
                .collect()
        } else {
            Vec::new()
        };

        synthetic.content.zeroize();
        self.applicability_cache = Some(ApplicabilityCache {
            rev: self.buffer_rev,
            builtins,
            image_transforms: Vec::new(),
            script_filenames,
        });
    }

    #[must_use]
    pub(crate) fn is_builtin_applicable(&self, transform: TextTransform) -> bool {
        self.applicability_cache
            .as_ref()
            .is_some_and(|c| c.builtins.contains(&transform))
    }

    #[must_use]
    pub(crate) fn is_image_transform_applicable(&self, transform: ImageTransform) -> bool {
        self.applicability_cache
            .as_ref()
            .is_some_and(|c| c.image_transforms.contains(&transform))
    }

    #[must_use]
    pub(crate) fn is_script_applicable(&self, filename: &str) -> bool {
        self.applicability_cache
            .as_ref()
            .is_some_and(|c| c.script_filenames.iter().any(|f| f == filename))
    }

    /// Synthesizes a fresh [`ClipboardItem`] from the *current* working buffer so
    /// `TextTransform::applies_to` and `ScriptRegistry::applies_to` stay accurate across steps.
    #[must_use]
    pub(crate) fn synthetic_item_for_applicability(&self) -> ClipboardItem {
        let text = self.current_text();
        let kind = if self.is_secret {
            ItemKind::Secret
        } else if crate::db::is_valid_url(text) {
            ItemKind::Url
        } else if crate::color::parse_color(text).is_some() {
            ItemKind::Color
        } else if crate::code::detect_code_language(text).is_some() {
            ItemKind::Code
        } else {
            ItemKind::Text
        };
        let is_excel = text.contains('\t') && text.contains('\n');
        ClipboardItem {
            id: self.source.item_id().unwrap_or(0),
            kind,
            content: text.to_string(),
            width: None,
            height: None,
            created_at: String::new(),
            embedded_colors: Vec::new(),
            file_refs: Vec::new(),
            label: None,
            notes: None,
            is_pinned: false,
            is_excel,
            ..Default::default()
        }
    }

    /// Returns `true` when Find & Replace may operate on the active output buffer.
    #[must_use]
    pub(crate) fn can_find_replace(&self) -> bool {
        !self.is_image_stage() && (!self.is_secret || self.reveal_secret)
    }

    /// Opens the inline Find & Replace bar and requests focus on the Find input.
    pub(crate) fn open_find_replace(&mut self) {
        if !self.can_find_replace() {
            return;
        }
        self.find.open = true;
        self.find.focus_find = true;
    }

    /// Closes the inline Find & Replace bar (preserving query/options for the session).
    pub(crate) const fn close_find_replace(&mut self) {
        self.find.open = false;
        self.find.focus_find = false;
    }

    /// Returns cached special/invisible character counts for the current buffer.
    pub(crate) fn detected_special_chars(&mut self) -> &[DetectedSpecialChar] {
        if !self.can_find_replace() {
            self.find.detected_cache = None;
            return &[];
        }
        let needs_refresh = self
            .find
            .detected_cache
            .as_ref()
            .is_none_or(|(rev, _)| *rev != self.buffer_rev);
        if needs_refresh {
            let detected = detect_special_chars(self.current_text());
            self.find.detected_cache = Some((self.buffer_rev, detected));
        }
        self.find
            .detected_cache
            .as_ref()
            .map_or(&[], |(_, items)| items.as_slice())
    }

    /// Recomputes cached match ranges when buffer revision, query, or options change.
    pub(crate) fn refresh_find_matches(&mut self) -> Result<&[Range<usize>], &str> {
        if !self.can_find_replace() {
            self.find.match_cache = None;
            self.find.active_match = 0;
            return Ok(&[]);
        }

        let cache_valid = self.find.match_cache.as_ref().is_some_and(|c| {
            c.rev == self.buffer_rev
                && c.query.as_str() == self.find.find_query.as_str()
                && c.match_case == self.find.match_case
                && c.interpret_escapes == self.find.interpret_escapes
        });

        if !cache_valid {
            let result = if self.find.find_query.is_empty() {
                Ok(Vec::new())
            } else {
                let decoded = if self.find.interpret_escapes {
                    decode_escape_tokens(self.find.find_query.as_str()).map(Zeroizing::new)
                } else {
                    Ok(Zeroizing::new(self.find.find_query.as_str().to_string()))
                };
                decoded.map(|needle| {
                    find_matches(self.current_text(), needle.as_str(), self.find.match_case)
                })
            };

            if let Ok(ref ranges) = result {
                if ranges.is_empty() || self.find.active_match >= ranges.len() {
                    self.find.active_match = 0;
                }
            } else {
                self.find.active_match = 0;
            }

            self.find.match_cache = Some(MatchCache {
                rev: self.buffer_rev,
                query: Zeroizing::new(self.find.find_query.as_str().to_string()),
                match_case: self.find.match_case,
                interpret_escapes: self.find.interpret_escapes,
                result,
            });
        }

        self.find
            .match_cache
            .as_ref()
            .map_or(Ok(&[]), |cache| match &cache.result {
                Ok(ranges) => Ok(ranges.as_slice()),
                Err(err) => Err(err.as_str()),
            })
    }

    /// Advances the active match cursor forward (wrapping around).
    pub(crate) fn find_next_match(&mut self) {
        let len = self.refresh_find_matches().map_or(0, <[Range<usize>]>::len);
        if len > 0 {
            self.find.active_match = (self.find.active_match + 1) % len;
        }
    }

    /// Moves the active match cursor backward (wrapping around).
    pub(crate) fn find_prev_match(&mut self) {
        let len = self.refresh_find_matches().map_or(0, <[Range<usize>]>::len);
        if len > 0 {
            self.find.active_match = if self.find.active_match == 0 {
                len - 1
            } else {
                self.find.active_match - 1
            };
        }
    }

    /// Swaps the Find and Replace inputs.
    pub(crate) const fn swap_find_and_replace(&mut self) {
        std::mem::swap(&mut self.find.find_query, &mut self.find.replace_with);
        self.find.replace_auto_suggested = false;
        self.find.active_match = 0;
    }

    /// Pre-fills Find with a detected special character token and suggests a clean replacement
    /// when the Replace input is empty or still holds a previous auto-suggestion.
    pub(crate) fn apply_detected_special_char(&mut self, kind: SpecialCharKind) {
        self.find.interpret_escapes = true;
        self.find.find_query = Zeroizing::new(kind.token().to_string());
        if self.find.replace_with.is_empty() || self.find.replace_auto_suggested {
            if let Some(suggested) = kind.suggested_replacement() {
                self.find.replace_with = Zeroizing::new(suggested.to_string());
                self.find.replace_auto_suggested = true;
            }
        }
        self.find.active_match = 0;
    }

    /// Appends a special character token to either the Find (`is_find = true`) or Replace input.
    pub(crate) fn insert_special_token(&mut self, is_find: bool, kind: SpecialCharKind) {
        self.find.interpret_escapes = true;
        if is_find {
            self.find.find_query.push_str(kind.token());
            self.find.active_match = 0;
        } else {
            self.find.replace_with.push_str(kind.token());
            self.find.replace_auto_suggested = false;
        }
    }

    /// Commits any pending draft and decodes the replacement text according to escape settings.
    fn decode_replacement_text(&mut self) -> Result<Zeroizing<String>, String> {
        self.commit_draft();
        if self.find.interpret_escapes {
            decode_escape_tokens(self.find.replace_with.as_str()).map(Zeroizing::new)
        } else {
            Ok(Zeroizing::new(self.find.replace_with.as_str().to_string()))
        }
        .inspect_err(|err| {
            self.status = WorkbenchStatus::Error(err.clone());
        })
    }

    /// Replaces the currently selected match as a single committed `FindReplace` step.
    ///
    /// # Errors
    /// Returns an inline error message if escape decoding fails or Find & Replace is unavailable.
    pub(crate) fn replace_current_match(&mut self) -> Result<bool, String> {
        if !self.can_find_replace() {
            return Ok(false);
        }
        let wb = &crate::i18n::current().workbench;
        let replacement = self.decode_replacement_text()?;

        let active_idx = self.find.active_match;
        let match_res: Result<Option<Range<usize>>, String> = match self.refresh_find_matches() {
            Ok(ranges) => {
                if ranges.is_empty() {
                    Ok(None)
                } else {
                    let idx = active_idx.min(ranges.len() - 1);
                    Ok(Some(ranges[idx].clone()))
                }
            }
            Err(err) => Err(err.to_string()),
        };
        let target_range = match match_res {
            Ok(Some(range)) => range,
            Ok(None) => {
                self.status = WorkbenchStatus::Info(wb.find_no_matches.clone());
                return Ok(false);
            }
            Err(msg) => {
                self.status = WorkbenchStatus::Error(msg.clone());
                return Err(msg);
            }
        };

        let next_text = replace_single(self.current_text(), target_range, replacement.as_str());
        let summary = wb.summary_find_replace_one.clone();
        let changed = self.push_step(
            wb.step_find_replace.clone(),
            StepOrigin::FindReplace,
            next_text,
            Some(summary.clone()),
        );
        if changed {
            self.status = WorkbenchStatus::Info(summary);
            let _ = self.refresh_find_matches();
        } else {
            self.status = WorkbenchStatus::Info(crate::i18n::fmt1(
                &wb.status_no_changes,
                &wb.step_find_replace,
            ));
        }
        Ok(changed)
    }

    /// Replaces all current matches in a single atomic `FindReplace` step.
    ///
    /// # Errors
    /// Returns an inline error message if escape decoding fails or Find & Replace is unavailable.
    pub(crate) fn replace_all_matches(&mut self) -> Result<usize, String> {
        if !self.can_find_replace() {
            return Ok(0);
        }
        let wb = &crate::i18n::current().workbench;
        let replacement = self.decode_replacement_text()?;

        let ranges_res: Result<Vec<Range<usize>>, String> = match self.refresh_find_matches() {
            Ok(ranges) => Ok(ranges.to_vec()),
            Err(err) => Err(err.to_string()),
        };
        let ranges = match ranges_res {
            Ok(ranges) => ranges,
            Err(msg) => {
                self.status = WorkbenchStatus::Error(msg.clone());
                return Err(msg);
            }
        };

        if ranges.is_empty() {
            self.status = WorkbenchStatus::Info(wb.find_no_matches.clone());
            return Ok(0);
        }

        let count = ranges.len();
        let next_text = replace_all(self.current_text(), &ranges, replacement.as_str());
        let summary = if count == 1 {
            wb.summary_find_replace_one.clone()
        } else {
            crate::i18n::fmt1(&wb.summary_find_replace_many, count)
        };
        let changed = self.push_step(
            wb.step_find_replace.clone(),
            StepOrigin::FindReplace,
            next_text,
            Some(summary.clone()),
        );
        if changed {
            self.find.active_match = 0;
            self.status = WorkbenchStatus::Info(summary);
            let _ = self.refresh_find_matches();
            Ok(count)
        } else {
            self.status = WorkbenchStatus::Info(crate::i18n::fmt1(
                &wb.status_no_changes,
                &wb.step_find_replace,
            ));
            Ok(0)
        }
    }
}

#[cfg(test)]
mod tests {

    #[test]
    fn test_workbench_image_transform_applicability_cache_tracks_dimensions() {
        let scripts = ScriptRegistry::empty_for_tests();
        let mut wb = WorkbenchState::default();
        let item = ClipboardItem {
            id: 7,
            width: Some(1200),
            height: Some(800),
            ..crate::test_support::image_item(1200, 800)
        };
        wb.load_item(&item, false);
        wb.refresh_applicability(&scripts);
        assert!(wb.is_image_transform_applicable(
            crate::image_transform::ImageTransform::DownscaleRetina50
        ));
        assert!(wb.is_image_transform_applicable(crate::image_transform::ImageTransform::FitMax800));
        assert!(
            !wb.is_image_transform_applicable(crate::image_transform::ImageTransform::FitMax1280)
        );
        assert!(wb.is_image_transform_applicable(
            crate::image_transform::ImageTransform::CopyBase64DataUri
        ));

        // Staged image dimensions override the original source dimensions and
        // invalidate the cached applicability list via buffer_rev.
        let ctx = eframe::egui::Context::default();
        wb.set_staged_image(
            640,
            400,
            vec![0_u8; 640 * 400 * 4],
            "Fit".to_string(),
            "Copied Fit".to_string(),
            &ctx,
        );
        wb.refresh_applicability(&scripts);
        assert!(!wb.is_image_transform_applicable(
            crate::image_transform::ImageTransform::DownscaleRetina50
        ));
        assert!(
            !wb.is_image_transform_applicable(crate::image_transform::ImageTransform::FitMax800)
        );
        assert!(wb.is_image_transform_applicable(
            crate::image_transform::ImageTransform::CopyBase64DataUri
        ));

        // Clearing the staged image returns to source dimensions.
        wb.clear_staged_image();
        wb.refresh_applicability(&scripts);
        assert!(wb.is_image_transform_applicable(crate::image_transform::ImageTransform::FitMax800));
    }

    #[test]
    fn test_workbench_image_applicability_gated_to_image_stage_after_ocr_and_undo() {
        let scripts = ScriptRegistry::empty_for_tests();
        let ctx = eframe::egui::Context::default();
        let mut wb = WorkbenchState::default();
        let mut item = sample_item(88, ItemKind::Image, "");
        item.width = Some(1200);
        item.height = Some(800);
        wb.load_item(&item, false);
        wb.refresh_applicability(&scripts);
        assert!(wb.is_image_stage());
        assert!(wb.is_image_transform_applicable(crate::image_transform::ImageTransform::Grayscale));

        let sid = wb.session_id;
        assert!(wb.complete_ocr(sid, Ok("OCR body".to_string())));
        assert!(!wb.is_image_stage());
        wb.refresh_applicability(&scripts);
        assert!(
            !wb.is_image_transform_applicable(crate::image_transform::ImageTransform::Grayscale)
        );
        assert!(!wb.is_image_transform_applicable(
            crate::image_transform::ImageTransform::CopyBase64DataUri
        ));

        assert!(wb.undo(&ctx));
        assert!(wb.is_image_stage());
        wb.refresh_applicability(&scripts);
        assert!(wb.is_image_transform_applicable(crate::image_transform::ImageTransform::Grayscale));
    }
    use super::*;

    fn sample_item(id: i64, kind: ItemKind, content: &str) -> ClipboardItem {
        ClipboardItem {
            id,
            created_at: "2026-12-02 12:00:00".to_string(),
            ..crate::test_support::item(kind, content)
        }
    }

    #[test]
    fn test_chain_transforms_undo_redo_and_truncate_tail() {
        let mut wb = WorkbenchState::default();
        let item = sample_item(42, ItemKind::Text, "  hello   world  \n  second line  ");
        wb.load_item(&item, true);

        assert_eq!(wb.steps.len(), 1);
        assert_eq!(wb.cursor, 0);
        assert!(!wb.can_undo());
        assert!(!wb.can_redo());

        assert!(wb.apply_builtin(TextTransform::CollapseWhitespace).unwrap());
        assert_eq!(wb.steps.len(), 2);
        assert_eq!(wb.cursor, 1);
        assert_eq!(wb.current_text(), "hello world second line");

        assert!(wb.apply_builtin(TextTransform::Uppercase).unwrap());
        assert_eq!(wb.steps.len(), 3);
        assert_eq!(wb.cursor, 2);
        assert_eq!(wb.current_text(), "HELLO WORLD SECOND LINE");

        let ctx = eframe::egui::Context::default();
        assert!(wb.undo(&ctx));
        assert_eq!(wb.cursor, 1);
        assert_eq!(wb.current_text(), "hello world second line");
        assert!(wb.can_redo());

        // Applying a new transform from step 1 truncates the redo tail (step 2).
        assert!(wb.apply_builtin(TextTransform::AddLineNumbers).unwrap());
        assert_eq!(wb.steps.len(), 3);
        assert_eq!(wb.cursor, 2);
        assert!(!wb.can_redo());
        assert!(wb.current_text().contains('1') && wb.current_text().contains("hello world"));
    }

    #[test]
    fn test_manual_edit_commits_on_undo_and_transform() {
        let mut wb = WorkbenchState::default();
        wb.load_item(&sample_item(1, ItemKind::Text, "alpha"), false);

        wb.set_draft("alpha beta".to_string());
        assert!(wb.has_uncommitted_edit());
        assert!(wb.can_undo());

        // Undo commits the pending draft first, then steps back to step 0.
        let ctx = eframe::egui::Context::default();
        assert!(wb.undo(&ctx));
        assert_eq!(wb.steps.len(), 2);
        assert_eq!(wb.cursor, 0);
        assert_eq!(wb.current_text(), "alpha");

        assert!(wb.redo(&ctx));
        assert_eq!(wb.cursor, 1);
        assert_eq!(wb.current_text(), "alpha beta");
        assert_eq!(wb.steps[1].origin, StepOrigin::ManualEdit);
    }

    #[test]
    fn test_ocr_session_guard_and_secret_auto_promotion() {
        let mut wb = WorkbenchState::default();
        let mut img = sample_item(7, ItemKind::Image, "");
        img.width = Some(640);
        img.height = Some(480);
        wb.load_item(&img, false);
        assert!(wb.is_image_stage());

        let stale_session = wb.session_id.wrapping_sub(1);
        assert!(!wb.complete_ocr(stale_session, Ok("stale text".to_string())));
        assert!(wb.is_image_stage());

        let current_session = wb.session_id;
        let extracted_secret = format!("OPENAI_API_KEY=sk-{}", "aB1cD2eF3gH4iJ5kL6mN7oP8");
        assert!(wb.complete_ocr(current_session, Ok(extracted_secret)));
        assert!(!wb.is_image_stage());
        assert!(wb.is_secret);
        assert!(!wb.reveal_secret);
        assert_eq!(wb.steps.len(), 2);
        assert_eq!(wb.steps[1].origin, StepOrigin::Ocr);
    }

    #[test]
    fn test_secret_item_stays_masked_and_transforms_error_non_destructively() {
        let mut wb = WorkbenchState::default();
        wb.load_item(&sample_item(9, ItemKind::Secret, "not-json"), false);
        assert!(wb.is_secret);
        assert!(!wb.reveal_secret);

        assert!(wb.apply_builtin(TextTransform::JsonMinify).is_err());
        assert_eq!(wb.steps.len(), 1);
        assert!(matches!(wb.status, WorkbenchStatus::Error(_)));
    }

    #[test]
    fn test_applicability_cache_and_masked_secret_script_guard() {
        let dir = tempfile::tempdir().unwrap();
        let scripts = ScriptRegistry::load_from_data_dir(dir.path());
        assert!(
            scripts
                .scripts()
                .iter()
                .any(|s| s.filename == crate::script::DEMO_SCRIPT_FILENAME),
            "demo text script should be seeded"
        );

        let mut wb = WorkbenchState::default();
        let secret_log = sample_item(11, ItemKind::Secret, "line 1\nERROR: failed auth\nline 3");
        wb.load_item(&secret_log, false);

        // Masked secret must NOT probe Rhai scripts via applies_to.
        wb.refresh_applicability(&scripts);
        assert!(!wb.is_script_applicable(crate::script::DEMO_SCRIPT_FILENAME));

        // Once revealed, toggling bumps buffer_rev and enables script applicability probing.
        wb.toggle_reveal_secret();
        wb.refresh_applicability(&scripts);
        assert!(wb.is_script_applicable(crate::script::DEMO_SCRIPT_FILENAME));
    }

    #[test]
    fn test_find_replace_single_all_navigation_and_undo_redo() {
        let mut wb = WorkbenchState::default();
        wb.load_item(&sample_item(20, ItemKind::Text, "foo Foo FOO"), false);

        wb.open_find_replace();
        assert!(wb.find.open);
        assert!(wb.find.focus_find);

        wb.find.find_query = Zeroizing::new("foo".to_string());
        wb.find.replace_with = Zeroizing::new("bar".to_string());
        assert_eq!(wb.refresh_find_matches().unwrap().len(), 3);
        assert_eq!(wb.find.active_match, 0);

        wb.find_next_match();
        assert_eq!(wb.find.active_match, 1);
        wb.find_prev_match();
        assert_eq!(wb.find.active_match, 0);
        wb.find_prev_match();
        assert_eq!(wb.find.active_match, 2);

        // Replace only the 3rd match ("FOO")
        assert!(wb.replace_current_match().unwrap());
        assert_eq!(wb.current_text(), "foo Foo bar");
        assert_eq!(wb.steps.last().unwrap().origin, StepOrigin::FindReplace);

        // Replace remaining matches ("foo", "Foo")
        assert_eq!(wb.replace_all_matches().unwrap(), 2);
        assert_eq!(wb.current_text(), "bar bar bar");

        // Undo / Redo round-trip
        let ctx = eframe::egui::Context::default();
        assert!(wb.undo(&ctx));
        assert_eq!(wb.current_text(), "foo Foo bar");
        assert!(wb.undo(&ctx));
        assert_eq!(wb.current_text(), "foo Foo FOO");
        assert!(wb.redo(&ctx));
        assert_eq!(wb.current_text(), "foo Foo bar");
    }

    #[test]
    fn test_find_replace_detected_invisibles_and_escape_mode() {
        let mut wb = WorkbenchState::default();
        wb.load_item(
            &sample_item(21, ItemKind::Text, "1\u{00A0}000\u{200B}€\r\n2\u{00A0}000"),
            false,
        );
        wb.open_find_replace();

        let detected = wb.detected_special_chars().to_vec();
        assert!(detected
            .iter()
            .any(|d| d.kind == SpecialCharKind::Nbsp && d.count == 2));
        assert!(detected
            .iter()
            .any(|d| d.kind == SpecialCharKind::Zwsp && d.count == 1));
        assert!(detected
            .iter()
            .any(|d| d.kind == SpecialCharKind::Crlf && d.count == 1));

        // Clicking NBSP chip targets \u{00A0} and suggests " " when replace is empty.
        wb.apply_detected_special_char(SpecialCharKind::Nbsp);
        assert_eq!(wb.find.find_query.as_str(), r"\u{00A0}");
        assert_eq!(wb.find.replace_with.as_str(), " ");
        assert_eq!(wb.replace_all_matches().unwrap(), 2);
        assert_eq!(wb.current_text(), "1 000\u{200B}€\r\n2 000");

        // Clicking ZWSP next updates the auto-suggested replacement to "" (strip).
        wb.apply_detected_special_char(SpecialCharKind::Zwsp);
        assert_eq!(wb.find.find_query.as_str(), r"\u{200B}");
        assert_eq!(wb.find.replace_with.as_str(), "");
        assert_eq!(wb.replace_all_matches().unwrap(), 1);
        assert_eq!(wb.current_text(), "1 000€\r\n2 000");

        // Disabling escape mode matches literal backslash sequences.
        wb.load_item(&sample_item(22, ItemKind::Text, r"a\nb"), false);
        wb.open_find_replace();
        wb.find.interpret_escapes = false;
        wb.find.find_query = Zeroizing::new(r"\n".to_string());
        wb.find.replace_with = Zeroizing::new("-".to_string());
        assert_eq!(wb.replace_all_matches().unwrap(), 1);
        assert_eq!(wb.current_text(), "a-b");
    }

    #[test]
    fn test_find_replace_secret_guard_and_zeroize_on_remask() {
        let mut wb = WorkbenchState::default();
        wb.load_item(&sample_item(23, ItemKind::Secret, "tok_abc_123"), false);

        assert!(!wb.can_find_replace());
        wb.open_find_replace();
        assert!(!wb.find.open);

        wb.toggle_reveal_secret();
        assert!(wb.can_find_replace());
        wb.open_find_replace();
        assert!(wb.find.open);
        wb.find.find_query = Zeroizing::new("abc".to_string());
        wb.find.replace_with = Zeroizing::new("xyz".to_string());
        assert_eq!(wb.replace_all_matches().unwrap(), 1);
        assert_eq!(wb.current_text(), "tok_xyz_123");
        // Step label/summary must never contain the secret substring.
        let step = wb.steps.last().unwrap();
        assert!(!step.label.contains("abc") && !step.label.contains("xyz"));
        assert!(!step.summary.as_deref().unwrap_or("").contains("abc"));

        // Re-masking clears and closes Find & Replace.
        wb.toggle_reveal_secret();
        assert!(!wb.find.open);
        assert!(wb.find.find_query.is_empty());
        assert!(wb.find.replace_with.is_empty());
    }

    #[test]
    fn staged_image_lifecycle_and_reset() {
        let mut wb = WorkbenchState::default();
        let mut img = sample_item(42, ItemKind::Image, "");
        img.width = Some(2);
        img.height = Some(2);
        wb.load_item(&img, false);
        assert!(wb.is_image_stage());
        assert!(wb.staged_image.is_none());
        assert!(!wb.can_reset());

        let ctx = eframe::egui::Context::default();
        wb.set_staged_image(
            2,
            2,
            vec![255; 16],
            "Black & White".to_string(),
            "Copied B&W".to_string(),
            &ctx,
        );
        assert!(wb.staged_image.is_some());
        assert!(wb.can_reset());
        assert!(!wb.staged_image.as_ref().unwrap().show_original);

        wb.clear_staged_image();
        assert!(wb.staged_image.is_none());
        assert!(!wb.can_reset());

        wb.set_staged_image(
            2,
            2,
            vec![128; 16],
            "Invert".to_string(),
            "Copied Invert".to_string(),
            &ctx,
        );
        wb.reset_to_source();
        assert!(wb.staged_image.is_none());
    }

    #[test]
    fn test_image_steps_restore_staged_image_on_jump_undo_redo() {
        let ctx = eframe::egui::Context::default();
        let mut wb = WorkbenchState::default();
        let mut img = sample_item(42, ItemKind::Image, "");
        img.width = Some(2);
        img.height = Some(2);
        wb.load_item(&img, false);
        assert!(wb.is_image_stage());
        assert!(!wb.can_finalize());

        let rgba = vec![7_u8; 16];
        let image = WorkbenchImageSnapshot {
            width: 2,
            height: 2,
            rgba: rgba.clone(),
            script_name: "Grayscale".to_string(),
            toast_success: "Copied Grayscale".to_string(),
        };
        wb.set_staged_image(
            image.width,
            image.height,
            image.rgba.clone(),
            image.script_name.clone(),
            image.toast_success.clone(),
            &ctx,
        );
        wb.push_image_step(
            "Grayscale".to_string(),
            StepOrigin::ImageTransform(ImageTransform::Grayscale),
            Some("2×2".to_string()),
            image,
        );

        assert_eq!(wb.steps.len(), 2);
        assert_eq!(wb.cursor, 1);
        assert!(wb.is_image_stage());
        assert!(wb.can_finalize());
        assert!(wb.steps[1].image.is_some());

        // Jumping to the source image clears the staged snapshot.
        assert!(wb.jump_to(&ctx, 0));
        assert_eq!(wb.cursor, 0);
        assert!(wb.is_image_stage());
        assert!(wb.staged_image.is_none());
        assert!(!wb.can_finalize());

        // Jumping forward restores the exact snapshot and its copy toast metadata.
        assert!(wb.jump_to(&ctx, 1));
        let staged = wb.staged_image.as_ref().expect("staged image restored");
        assert_eq!((staged.width, staged.height), (2, 2));
        assert_eq!(staged.rgba, rgba);
        assert_eq!(staged.script_name, "Grayscale");
        assert_eq!(staged.toast_success, "Copied Grayscale");
        assert!(wb.can_finalize());

        // Undo and redo follow the same image restoration rules.
        assert!(wb.undo(&ctx));
        assert!(wb.staged_image.is_none());
        assert!(!wb.can_finalize());
        assert!(wb.redo(&ctx));
        assert_eq!(wb.staged_image.as_ref().unwrap().rgba, rgba);
        assert!(wb.can_finalize());
    }

    #[test]
    fn test_image_script_step_origin_truncation_and_text_jump() {
        let ctx = eframe::egui::Context::default();
        let mut wb = WorkbenchState::default();
        let mut img = sample_item(43, ItemKind::Image, "");
        img.width = Some(2);
        img.height = Some(2);
        wb.load_item(&img, false);

        let script_image = WorkbenchImageSnapshot {
            width: 2,
            height: 2,
            rgba: vec![1_u8; 16],
            script_name: "Black & White".to_string(),
            toast_success: "Copied script".to_string(),
        };
        wb.push_image_step(
            "Black & White".to_string(),
            StepOrigin::ImageScript {
                filename: "black_and_white.rhai".to_string(),
            },
            Some("2×2".to_string()),
            script_image,
        );
        assert_eq!(
            wb.steps[1].origin,
            StepOrigin::ImageScript {
                filename: "black_and_white.rhai".to_string()
            }
        );
        assert_eq!(wb.steps[1].origin.icon(), crate::icons::CODE);

        // A new image action from an earlier step truncates the redo tail.
        assert!(wb.undo(&ctx));
        assert!(wb.staged_image.is_none());
        let transform_image = WorkbenchImageSnapshot {
            width: 2,
            height: 2,
            rgba: vec![2_u8; 16],
            script_name: "Invert".to_string(),
            toast_success: "Copied Invert".to_string(),
        };
        wb.push_image_step(
            "Invert".to_string(),
            StepOrigin::ImageTransform(ImageTransform::InvertColors),
            Some("2×2".to_string()),
            transform_image,
        );
        assert_eq!(wb.steps.len(), 2);
        assert_eq!(
            wb.steps[1].origin,
            StepOrigin::ImageTransform(ImageTransform::InvertColors)
        );

        // Text steps continue to jump without staging an image.
        let mut text_wb = WorkbenchState::default();
        text_wb.load_item(&sample_item(44, ItemKind::Text, "hello"), false);
        assert!(!text_wb.is_image_stage());
        assert!(text_wb.apply_builtin(TextTransform::Uppercase).unwrap());
        assert!(text_wb.jump_to(&ctx, 0));
        assert_eq!(text_wb.current_text(), "hello");
        assert!(text_wb.staged_image.is_none());
        assert!(text_wb.jump_to(&ctx, 1));
        assert_eq!(text_wb.current_text(), "HELLO");
        assert!(text_wb.staged_image.is_none());
    }
}
