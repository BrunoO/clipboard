//! State model and pure step-history engine for the Transform Workbench.
//!
//! Keeps all working buffers inside [`zeroize::Zeroizing`] so secret entries are
//! scrubbed on drop, reset, or redo-tail truncation.

use crate::db::{ClipboardItem, ItemKind};
use crate::script::{CustomScript, ScriptRegistry, ScriptTarget};
use crate::transform::TextTransform;
use zeroize::{Zeroize, Zeroizing};

#[derive(Debug, Clone, Default)]
struct ApplicabilityCache {
    rev: u64,
    builtins: Vec<TextTransform>,
    script_filenames: Vec<String>,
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
    CustomScript { filename: String, name: String },
    ManualEdit,
    Ocr,
}

impl StepOrigin {
    #[must_use]
    pub(crate) const fn icon(&self) -> &'static str {
        match self {
            Self::Source => crate::icons::DATABASE,
            Self::BuiltIn(_) => crate::icons::SLIDERS,
            Self::CustomScript { .. } => crate::icons::CODE,
            Self::ManualEdit => crate::icons::PENCIL,
            Self::Ocr => crate::icons::FILE_TEXT,
        }
    }
}

/// A single committed snapshot in the Workbench undo/redo timeline.
#[derive(Debug, Clone)]
pub(crate) struct WorkbenchStep {
    pub(crate) label: String,
    pub(crate) origin: StepOrigin,
    pub(crate) output: Zeroizing<String>,
    pub(crate) summary: Option<String>,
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
    pub(crate) steps: Vec<WorkbenchStep>,
    pub(crate) cursor: usize,
    pub(crate) draft_buffer: Option<Zeroizing<String>>,
    pub(crate) status: WorkbenchStatus,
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
            steps: vec![WorkbenchStep {
                label: crate::i18n::current()
                    .workbench
                    .step_source_snapshot
                    .clone(),
                origin: StepOrigin::Source,
                output: Zeroizing::new(String::new()),
                summary: Some(crate::i18n::current().workbench.summary_empty_adhoc.clone()),
            }],
            cursor: 0,
            draft_buffer: None,
            status: WorkbenchStatus::Idle,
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
        }
        self.bump_buffer_rev();
    }

    /// Loads a detached snapshot of `item` as step 0 of a new Workbench session.
    pub(crate) fn load_item(&mut self, item: &ClipboardItem, focus_search: bool) {
        let wb = &crate::i18n::current().workbench;
        self.session_id = self.session_id.wrapping_add(1);
        self.draft_buffer = None;
        self.editor_buffer = Zeroizing::new(String::new());
        self.editor_buffer_rev = 0;
        self.confirm_reset = false;
        self.reveal_secret = false;
        self.search_query.clear();
        self.focus_search = focus_search;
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
        self.editor_buffer = Zeroizing::new(String::new());
        self.editor_buffer_rev = 0;
        self.confirm_reset = false;
        self.search_query.clear();
        self.focus_search = focus_search;
        self.bump_buffer_rev();
        self.steps = vec![WorkbenchStep {
            label: wb.step_source_snapshot.clone(),
            origin: StepOrigin::Source,
            output: Zeroizing::new(String::new()),
            summary: Some(wb.summary_empty_adhoc.clone()),
        }];
        self.cursor = 0;
        self.status = WorkbenchStatus::Info(wb.status_empty_ready.clone());
    }

    /// Returns `true` when an image source has not yet produced an OCR text step.
    #[must_use]
    pub(crate) fn is_ocr_pending(&self) -> bool {
        matches!(self.source, WorkbenchSource::ImageOcr { .. })
            && self.cursor == 0
            && self.steps.len() == 1
            && self.steps[0].output.is_empty()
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
        self.steps.truncate(self.cursor + 1);
        self.steps.push(WorkbenchStep {
            label,
            origin,
            output: Zeroizing::new(output),
            summary,
        });
        self.cursor = self.steps.len() - 1;
        self.confirm_reset = false;
        self.bump_buffer_rev();
        true
    }

    /// Applies a built-in [`TextTransform`] to the current working buffer.
    ///
    /// # Errors
    /// Returns an inline error message if the transform rejects the buffer.
    pub(crate) fn apply_builtin(&mut self, transform: TextTransform) -> Result<bool, String> {
        let wb = &crate::i18n::current().workbench;
        if self.is_ocr_pending() {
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
        if self.is_ocr_pending() {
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
        self.steps.len() > 1 || self.has_uncommitted_edit()
    }

    pub(crate) fn undo(&mut self) -> bool {
        self.commit_draft();
        if self.cursor == 0 {
            return false;
        }
        self.cursor -= 1;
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

    pub(crate) fn redo(&mut self) -> bool {
        if !self.can_redo() {
            return false;
        }
        self.draft_buffer = None;
        self.cursor += 1;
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

    pub(crate) fn jump_to(&mut self, index: usize) -> bool {
        if index >= self.steps.len() || index == self.cursor {
            return false;
        }
        self.commit_draft();
        if index >= self.steps.len() {
            return false;
        }
        self.cursor = index;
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

        let image_script_filenames: Vec<String> =
            if let WorkbenchSource::ImageOcr { id, width, height } = self.source {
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
                scripts
                    .scripts()
                    .iter()
                    .filter(|s| {
                        s.target == ScriptTarget::Image
                            && scripts.applies_to(s, &synthetic_img, true)
                    })
                    .map(|s| s.filename.clone())
                    .collect()
            } else {
                Vec::new()
            };

        if self.is_ocr_pending() {
            self.applicability_cache = Some(ApplicabilityCache {
                rev: self.buffer_rev,
                builtins: Vec::new(),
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
        let mut script_filenames: Vec<String> = if allow_script_probe {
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
        script_filenames.extend(image_script_filenames);

        synthetic.content.zeroize();
        self.applicability_cache = Some(ApplicabilityCache {
            rev: self.buffer_rev,
            builtins,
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
}

#[cfg(test)]
mod tests {
    use super::*;

    fn sample_item(id: i64, kind: ItemKind, content: &str) -> ClipboardItem {
        ClipboardItem {
            id,
            kind,
            content: content.to_string(),
            width: None,
            height: None,
            created_at: "2026-12-02 12:00:00".to_string(),
            embedded_colors: Vec::new(),
            file_refs: Vec::new(),
            label: None,
            notes: None,
            is_pinned: false,
            is_excel: false,
            ..Default::default()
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

        assert!(wb.undo());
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
        assert!(wb.undo());
        assert_eq!(wb.steps.len(), 2);
        assert_eq!(wb.cursor, 0);
        assert_eq!(wb.current_text(), "alpha");

        assert!(wb.redo());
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
        assert!(wb.is_ocr_pending());

        let stale_session = wb.session_id.wrapping_sub(1);
        assert!(!wb.complete_ocr(stale_session, Ok("stale text".to_string())));
        assert!(wb.is_ocr_pending());

        let current_session = wb.session_id;
        let extracted_secret = format!("OPENAI_API_KEY=sk-{}", "aB1cD2eF3gH4iJ5kL6mN7oP8");
        assert!(wb.complete_ocr(current_session, Ok(extracted_secret)));
        assert!(!wb.is_ocr_pending());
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
}
