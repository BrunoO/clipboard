//! Id-based LIFO / FIFO Paste Stack state machine and sequential Form Mode value queue.

use std::collections::VecDeque;

/// Stack stepping direction for Paste Next (§7).
#[derive(Debug, Clone, Copy, PartialEq, Eq, Default)]
pub(crate) enum StackMode {
    #[default]
    Lifo,
    Fifo,
}

#[derive(Debug, Clone)]
enum InFlightTarget {
    History { submitted_id: i64, mode: StackMode },
    FormCell { cell_index: usize },
}

#[derive(Debug, Clone)]
struct InFlightPaste {
    seq: u64,
    target: InFlightTarget,
    secret_to_clear: Option<zeroize::Zeroizing<String>>,
}

/// Transient value queue for sequential Form Mode pasting from text lines or table cells.
#[derive(Debug, Clone)]
pub(crate) struct FormCellQueue {
    pub(crate) source_item_id: i64,
    pub(crate) cells: Vec<String>,
    /// Index of the next cell to display as current (advances when pasted or skipped).
    pub(crate) next_index: usize,
    /// Index of the next cell to submit on a Paste Next press (tracks in-flight bursts).
    submitted_index: usize,
}

/// Outcome of requesting the next value from an active Form Mode queue.
#[derive(Debug, Clone, PartialEq, Eq)]
pub(crate) enum FormCellStep {
    /// Submit this non-empty cell text with the assigned sequence number.
    Submit { seq: u64, text: String },
    /// Current cell was empty; advanced cleanly without pasting (preserves field alignment).
    SkippedEmpty,
    /// Queue is exhausted or inactive.
    Empty,
}

/// Result of reconciling a `Pasted` outcome against the in-flight queue.
pub(crate) enum PastedReconciliation {
    Stale,
    Reconciled {
        secret_to_clear: Option<zeroize::Zeroizing<String>>,
    },
}

/// Id-based LIFO / FIFO Paste Stack state machine (§7), with an optional Form Mode value queue.
#[derive(Debug, Default)]
pub(crate) struct PasteStackState {
    pub(crate) next_marker: Option<i64>,
    pub(crate) mode: StackMode,
    pub(crate) form_queue: Option<FormCellQueue>,
    next_seq: u64,
    in_flight: VecDeque<InFlightPaste>,
    pub(crate) scroll_to_marker: bool,
}

impl PasteStackState {
    /// Arms sequential Form Mode on `source_item_id` with an ordered list of values.
    pub(crate) fn start_form_queue(&mut self, source_item_id: i64, cells: Vec<String>) {
        if cells.len() < 2 {
            return;
        }
        self.form_queue = Some(FormCellQueue {
            source_item_id,
            cells,
            next_index: 0,
            submitted_index: 0,
        });
        self.in_flight
            .retain(|entry| !matches!(entry.target, InFlightTarget::FormCell { .. }));
    }

    /// Cancels Form Mode and returns Paste Next to normal LIFO/FIFO history stepping.
    pub(crate) fn cancel_form_queue(&mut self) {
        self.form_queue = None;
        self.in_flight
            .retain(|entry| !matches!(entry.target, InFlightTarget::FormCell { .. }));
    }

    /// Skips the current Form Mode value (useful when a web form omits an optional field).
    pub(crate) fn skip_form_cell(&mut self) {
        let Some(q) = self.form_queue.as_mut() else {
            return;
        };
        let next = q.next_index.saturating_add(1);
        q.next_index = next;
        q.submitted_index = q.submitted_index.max(next);
        if q.next_index >= q.cells.len() {
            self.cancel_form_queue();
        }
    }

    /// Resets Form Mode back to the first value (`1/N`).
    pub(crate) fn reset_form_queue(&mut self) {
        if let Some(q) = self.form_queue.as_mut() {
            q.next_index = 0;
            q.submitted_index = 0;
        }
        self.in_flight
            .retain(|entry| !matches!(entry.target, InFlightTarget::FormCell { .. }));
    }

    /// Returns `(source_item_id, current_1_based, total, next_value_preview)` when Form Mode is active.
    #[must_use]
    pub(crate) fn form_queue_status(&self) -> Option<(i64, usize, usize, &str)> {
        let q = self.form_queue.as_ref()?;
        let cell = q.cells.get(q.next_index)?;
        Some((
            q.source_item_id,
            q.next_index + 1,
            q.cells.len(),
            cell.as_str(),
        ))
    }

    /// Steps the active Form Mode queue for one Paste Next hotkey press.
    ///
    /// Empty cells advance cleanly without pasting so column-to-field alignment is preserved.
    pub(crate) fn take_next_form_cell(&mut self) -> FormCellStep {
        let Some(q) = self.form_queue.as_mut() else {
            return FormCellStep::Empty;
        };
        let Some(cell) = q.cells.get(q.submitted_index).cloned() else {
            if !self
                .in_flight
                .iter()
                .any(|e| matches!(e.target, InFlightTarget::FormCell { .. }))
            {
                self.form_queue = None;
            }
            return FormCellStep::Empty;
        };

        let cell_index = q.submitted_index;
        q.submitted_index += 1;

        if cell.is_empty() {
            let has_earlier_in_flight = self.in_flight.iter().any(|e| {
                matches!(
                    e.target,
                    InFlightTarget::FormCell { cell_index: idx } if idx < cell_index
                )
            });
            if !has_earlier_in_flight {
                q.next_index = q.submitted_index;
            }
            if q.next_index >= q.cells.len() {
                self.form_queue = None;
            }
            return FormCellStep::SkippedEmpty;
        }

        self.next_seq = self.next_seq.saturating_add(1);
        let seq = self.next_seq;
        self.in_flight.push_back(InFlightPaste {
            seq,
            target: InFlightTarget::FormCell { cell_index },
            secret_to_clear: None,
        });
        FormCellStep::Submit { seq, text: cell }
    }

    /// Resets to LIFO with the `NEXT` marker on the newest entry (or `None` if empty).
    pub(crate) fn reset_to_newest(&mut self, full_ids: &[i64]) {
        self.mode = StackMode::Lifo;
        self.next_marker = full_ids.first().copied();
        self.form_queue = None;
        self.in_flight.clear();
    }

    /// Manually places the `NEXT` marker on `id`:
    /// - newest entry → `StackMode::Lifo` (Rule 5)
    /// - any older entry → `StackMode::Fifo` (Rule 2)
    pub(crate) fn place_marker(&mut self, id: i64, full_ids: &[i64]) {
        if !full_ids.contains(&id) {
            return;
        }
        self.next_marker = Some(id);
        self.mode = if full_ids.first().copied() == Some(id) {
            StackMode::Lifo
        } else {
            StackMode::Fifo
        };
        self.form_queue = None;
        self.in_flight.clear();
    }

    /// Resolves the next history id to submit for a Paste Next press from full, unfiltered history.
    #[must_use]
    pub(crate) fn next_target_id(&self, full_ids: &[i64]) -> Option<i64> {
        if let Some(last) = self.in_flight.iter().rev().find_map(|e| match e.target {
            InFlightTarget::History { submitted_id, mode } => Some((submitted_id, mode)),
            InFlightTarget::FormCell { .. } => None,
        }) {
            let pos = full_ids.iter().position(|&id| id == last.0)?;
            match last.1 {
                StackMode::Lifo => full_ids.get(pos + 1).copied(),
                // Stop an in-flight FIFO burst at the newest entry to avoid accidental double-pastes.
                StackMode::Fifo => pos.checked_sub(1).and_then(|i| full_ids.get(i).copied()),
            }
        } else {
            self.next_marker.filter(|id| full_ids.contains(id))
        }
    }

    /// Records an in-flight history submission and returns its monotonic sequence number.
    pub(crate) fn record_submission(
        &mut self,
        submitted_id: i64,
        secret_to_clear: Option<zeroize::Zeroizing<String>>,
    ) -> u64 {
        self.next_seq = self.next_seq.saturating_add(1);
        let seq = self.next_seq;
        self.in_flight.push_back(InFlightPaste {
            seq,
            target: InFlightTarget::History {
                submitted_id,
                mode: self.mode,
            },
            secret_to_clear,
        });
        seq
    }

    /// Reconciles a `Pasted { seq }` outcome, advancing `next_marker` or `form_queue`.
    pub(crate) fn on_pasted(&mut self, seq: u64, full_ids: &[i64]) -> PastedReconciliation {
        let Some(idx) = self.in_flight.iter().position(|e| e.seq == seq) else {
            return PastedReconciliation::Stale;
        };
        let Some(entry) = self.in_flight.remove(idx) else {
            return PastedReconciliation::Stale;
        };

        match entry.target {
            InFlightTarget::FormCell { cell_index } => {
                if let Some(q) = self.form_queue.as_mut() {
                    q.next_index = q.next_index.max(cell_index + 1);
                    // Advance past any empty cells that were already skipped after this cell.
                    while q.next_index < q.submitted_index
                        && q.cells.get(q.next_index).is_some_and(String::is_empty)
                    {
                        q.next_index += 1;
                    }
                    if q.next_index >= q.cells.len() {
                        self.form_queue = None;
                    }
                }
            }
            InFlightTarget::History { submitted_id, mode } => {
                if let Some(pos) = full_ids.iter().position(|&id| id == submitted_id) {
                    match mode {
                        StackMode::Lifo => {
                            self.mode = StackMode::Lifo;
                            self.next_marker = full_ids.get(pos + 1).copied();
                        }
                        StackMode::Fifo => {
                            if pos == 0 {
                                // Rule 3: newest entry pasted → automatically return to LIFO on newest.
                                self.mode = StackMode::Lifo;
                                self.next_marker = full_ids.first().copied();
                            } else {
                                self.mode = StackMode::Fifo;
                                self.next_marker = full_ids.get(pos - 1).copied();
                            }
                        }
                    }
                } else if self
                    .next_marker
                    .is_some_and(|marker| !full_ids.contains(&marker))
                {
                    self.reset_to_newest(full_ids);
                }
            }
        }

        PastedReconciliation::Reconciled {
            secret_to_clear: entry.secret_to_clear,
        }
    }

    /// Reconciles a `Failed { seq }` outcome: removes the in-flight entry and rolls back
    /// `submitted_index` for Form Mode values so the value can be retried.
    pub(crate) fn on_failed(&mut self, seq: u64) -> bool {
        let Some(idx) = self.in_flight.iter().position(|e| e.seq == seq) else {
            return false;
        };
        if let Some(entry) = self.in_flight.remove(idx) {
            if let InFlightTarget::FormCell { cell_index } = entry.target {
                if let Some(q) = self.form_queue.as_mut() {
                    q.submitted_index = q.submitted_index.min(cell_index);
                }
            }
            true
        } else {
            false
        }
    }

    /// Updates `next_marker` and clears `form_queue` if `deleted_id` is removed from history.
    pub(crate) fn on_entry_deleted(
        &mut self,
        deleted_id: i64,
        ids_before_delete: &[i64],
        ids_after_delete: &[i64],
    ) {
        if self
            .form_queue
            .as_ref()
            .is_some_and(|q| q.source_item_id == deleted_id)
        {
            self.cancel_form_queue();
        }
        if self.next_marker != Some(deleted_id) {
            return;
        }
        let Some(pos) = ids_before_delete.iter().position(|&id| id == deleted_id) else {
            self.reset_to_newest(ids_after_delete);
            return;
        };
        match self.mode {
            StackMode::Lifo => {
                self.next_marker = ids_before_delete
                    .get(pos + 1)
                    .copied()
                    .filter(|id| ids_after_delete.contains(id));
            }
            StackMode::Fifo => {
                if let Some(newer) = pos
                    .checked_sub(1)
                    .and_then(|i| ids_before_delete.get(i).copied())
                    .filter(|id| ids_after_delete.contains(id))
                {
                    // Stays in FIFO until the newest entry is pasted (Rule 3).
                    self.next_marker = Some(newer);
                } else {
                    self.mode = StackMode::Lifo;
                    self.next_marker = ids_after_delete.first().copied();
                }
            }
        }
    }
}

#[cfg(test)]
mod tests {
    use super::{FormCellStep, PasteStackState, PastedReconciliation, StackMode};

    #[test]
    fn test_paste_stack_lifo_and_fifo_transitions() {
        // History newest-first: [C=3, B=2, A=1]
        let ids = [3_i64, 2, 1];
        let mut stack = PasteStackState::default();
        stack.reset_to_newest(&ids);
        assert_eq!(stack.mode, StackMode::Lifo);
        assert_eq!(stack.next_marker, Some(3));

        // LIFO: C -> B -> A -> None (AC-3, AC-13)
        for (expected_id, expected_next) in [(3, Some(2)), (2, Some(1)), (1, None)] {
            assert_eq!(stack.next_target_id(&ids), Some(expected_id));
            let seq = stack.record_submission(expected_id, None);
            assert!(matches!(
                stack.on_pasted(seq, &ids),
                PastedReconciliation::Reconciled { .. }
            ));
            assert_eq!(stack.mode, StackMode::Lifo);
            assert_eq!(stack.next_marker, expected_next);
        }
        assert_eq!(stack.next_target_id(&ids), None);

        // AC-23: Place marker on A (oldest) -> switches to FIFO, 3 presses paste A, B, C, then back to LIFO on C
        stack.place_marker(1, &ids);
        assert_eq!(stack.mode, StackMode::Fifo);
        assert_eq!(stack.next_marker, Some(1));

        let s1 = stack.record_submission(1, None);
        assert!(matches!(
            stack.on_pasted(s1, &ids),
            PastedReconciliation::Reconciled { .. }
        ));
        assert_eq!(stack.mode, StackMode::Fifo);
        assert_eq!(stack.next_marker, Some(2));

        let s2 = stack.record_submission(2, None);
        assert!(matches!(
            stack.on_pasted(s2, &ids),
            PastedReconciliation::Reconciled { .. }
        ));
        // Stepping onto newest entry stays FIFO until newest is actually pasted!
        assert_eq!(stack.mode, StackMode::Fifo);
        assert_eq!(stack.next_marker, Some(3));

        let s3 = stack.record_submission(3, None);
        assert!(matches!(
            stack.on_pasted(s3, &ids),
            PastedReconciliation::Reconciled { .. }
        ));
        assert_eq!(stack.mode, StackMode::Lifo);
        assert_eq!(stack.next_marker, Some(3));

        // Rule 5: manually placing marker on newest means LIFO
        stack.place_marker(1, &ids);
        assert_eq!(stack.mode, StackMode::Fifo);
        stack.place_marker(3, &ids);
        assert_eq!(stack.mode, StackMode::Lifo);
        assert_eq!(stack.next_marker, Some(3));
    }

    #[test]
    fn test_paste_stack_reset_failure_in_flight_and_deletions() {
        let ids = [3_i64, 2, 1];
        let mut stack = PasteStackState::default();

        // AC-24: new copy during FIFO resets to LIFO on new entry
        stack.place_marker(1, &ids);
        assert_eq!(stack.mode, StackMode::Fifo);
        let ids_with_d = [4_i64, 3, 2, 1];
        stack.reset_to_newest(&ids_with_d);
        assert_eq!(stack.mode, StackMode::Lifo);
        assert_eq!(stack.next_marker, Some(4));

        // AC-14: failure does not advance marker; queued job behind it still advances from its own submitted_id
        let s1 = stack.record_submission(4, None);
        assert_eq!(stack.next_target_id(&ids_with_d), Some(3));
        let s2 = stack.record_submission(3, None);
        assert!(stack.on_failed(s1));
        assert_eq!(stack.next_marker, Some(4));
        assert!(matches!(
            stack.on_pasted(s2, &ids_with_d),
            PastedReconciliation::Reconciled { .. }
        ));
        assert_eq!(stack.next_marker, Some(2));

        // In-flight burst in FIFO stops at newest entry
        stack.place_marker(2, &ids);
        let f1 = stack.record_submission(2, None);
        assert_eq!(stack.next_target_id(&ids), Some(3));
        let f2 = stack.record_submission(3, None);
        assert_eq!(stack.next_target_id(&ids), None);
        assert!(matches!(
            stack.on_pasted(f1, &ids),
            PastedReconciliation::Reconciled { .. }
        ));
        assert!(matches!(
            stack.on_pasted(f2, &ids),
            PastedReconciliation::Reconciled { .. }
        ));
        assert_eq!(stack.mode, StackMode::Lifo);
        assert_eq!(stack.next_marker, Some(3));

        // AC-26: marker follows its entry by id across non-clipboard inserts and deletions above it
        stack.place_marker(2, &ids);
        let ids_after_non_clip_insert = [5_i64, 3, 2, 1];
        assert_eq!(stack.next_target_id(&ids_after_non_clip_insert), Some(2));

        // Deleting an entry above the marker leaves marker on its id
        stack.on_entry_deleted(3, &ids, &[2, 1]);
        assert_eq!(stack.next_marker, Some(2));

        // Deleting the marked entry in FIFO moves to next newer; if none, switches to LIFO on newest
        stack.place_marker(2, &ids);
        stack.on_entry_deleted(2, &ids, &[3, 1]);
        assert_eq!(stack.mode, StackMode::Fifo);
        assert_eq!(stack.next_marker, Some(3));
        stack.on_entry_deleted(3, &[3, 1], &[1]);
        assert_eq!(stack.mode, StackMode::Lifo);
        assert_eq!(stack.next_marker, Some(1));

        // Deleting the marked entry in LIFO moves to next older; if none, sets None
        stack.on_entry_deleted(1, &[1], &[]);
        assert_eq!(stack.mode, StackMode::Lifo);
        assert_eq!(stack.next_marker, None);
    }

    #[test]
    fn test_paste_stack_form_mode_queue_preserves_empty_cells_and_reconciles() {
        let ids = [10_i64, 9, 8];
        let mut stack = PasteStackState::default();
        stack.reset_to_newest(&ids);

        stack.start_form_queue(
            10,
            vec![
                "Dupont".to_string(),
                "Jean".to_string(),
                String::new(), // empty cell
                "Acme".to_string(),
            ],
        );
        assert_eq!(stack.form_queue_status(), Some((10, 1, 4, "Dupont")));

        // Cell 1 submitted and pasted
        let seq1 = match stack.take_next_form_cell() {
            FormCellStep::Submit { seq, text } => {
                assert_eq!(text, "Dupont");
                seq
            }
            other => unreachable!("expected Submit, got {other:?}"),
        };
        assert!(matches!(
            stack.on_pasted(seq1, &ids),
            PastedReconciliation::Reconciled { .. }
        ));
        assert_eq!(stack.form_queue_status(), Some((10, 2, 4, "Jean")));

        // Cell 2 fails -> rolls back submitted_index so it can be retried
        let seq2 = match stack.take_next_form_cell() {
            FormCellStep::Submit { seq, text } => {
                assert_eq!(text, "Jean");
                seq
            }
            other => unreachable!("expected Submit, got {other:?}"),
        };
        assert!(stack.on_failed(seq2));
        let seq2_retry = match stack.take_next_form_cell() {
            FormCellStep::Submit { seq, text } => {
                assert_eq!(text, "Jean");
                seq
            }
            other => unreachable!("expected retry Submit, got {other:?}"),
        };
        assert!(matches!(
            stack.on_pasted(seq2_retry, &ids),
            PastedReconciliation::Reconciled { .. }
        ));
        assert_eq!(stack.form_queue_status(), Some((10, 3, 4, "")));

        // Cell 3 is empty -> advances cleanly without pasting
        assert_eq!(stack.take_next_form_cell(), FormCellStep::SkippedEmpty);
        assert_eq!(stack.form_queue_status(), Some((10, 4, 4, "Acme")));

        // Cell 4 pasted -> Form Mode completes and clears automatically
        let seq4 = match stack.take_next_form_cell() {
            FormCellStep::Submit { seq, text } => {
                assert_eq!(text, "Acme");
                seq
            }
            other => unreachable!("expected Submit, got {other:?}"),
        };
        assert!(matches!(
            stack.on_pasted(seq4, &ids),
            PastedReconciliation::Reconciled { .. }
        ));
        assert_eq!(stack.form_queue_status(), None);

        // Skip, reset, and cancel on delete
        stack.start_form_queue(10, vec!["A".to_string(), "B".to_string(), "C".to_string()]);
        stack.skip_form_cell();
        assert_eq!(stack.form_queue_status(), Some((10, 2, 3, "B")));
        stack.reset_form_queue();
        assert_eq!(stack.form_queue_status(), Some((10, 1, 3, "A")));
        stack.on_entry_deleted(10, &ids, &[9, 8]);
        assert_eq!(stack.form_queue_status(), None);
    }
}
