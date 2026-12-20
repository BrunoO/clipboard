//! Platform module: paste.

use super::{
    mark_clipboard_concealed, set_paste_next_in_flight, write_clipboard_image,
    write_clipboard_text_formatted, ClipboardFormats,
};
use crate::logging::log_message;
use std::time::Duration;

#[derive(Clone, Copy)]
pub(super) struct PasteRequest {
    pub(super) restore_focus: bool,
    pub(super) auto_paste: bool,
    pub(super) auto_paste_delay_ms: u64,
}

fn restore_focus_platform() {
    #[cfg(any(target_os = "macos", target_os = "windows", target_os = "linux"))]
    super::backend::restore_focus();
}

/// Serializes synthetic paste sequences between `focus-paste-worker` and `paste-next-worker`
/// so their clipboard writes and keystrokes never interleave.
static PASTE_SIMULATION_LOCK: std::sync::Mutex<()> = std::sync::Mutex::new(());

fn simulate_paste_if_foreground() {
    #[cfg(any(target_os = "macos", target_os = "windows", target_os = "linux"))]
    {
        let _guard = PASTE_SIMULATION_LOCK
            .lock()
            .unwrap_or_else(std::sync::PoisonError::into_inner);
        if !super::backend::is_target_foreground() {
            log_message(
                "WARN",
                "Auto-paste skipped: captured target window/application is not in the foreground",
            );
            return;
        }
        #[cfg(target_os = "windows")]
        let _ = super::backend::simulate_paste();
        #[cfg(not(target_os = "windows"))]
        super::backend::simulate_paste();
    }
}

fn wait_for_modifiers_released(modifiers: global_hotkey::hotkey::Modifiers, timeout: Duration) {
    if modifiers.is_empty() {
        return;
    }
    let deadline = std::time::Instant::now() + timeout;
    #[cfg(any(target_os = "macos", target_os = "windows", target_os = "linux"))]
    while super::backend::are_modifiers_held(modifiers) {
        if std::time::Instant::now() >= deadline {
            break;
        }
        std::thread::sleep(Duration::from_millis(10));
    }
    #[cfg(not(any(target_os = "macos", target_os = "windows", target_os = "linux")))]
    let _ = deadline;
}

fn simulate_paste_foreground(
    release_modifiers: global_hotkey::hotkey::Modifiers,
) -> Result<(), &'static str> {
    #[cfg(any(target_os = "macos", target_os = "windows", target_os = "linux"))]
    {
        super::backend::simulate_paste_foreground(release_modifiers)
    }
    #[cfg(not(any(target_os = "macos", target_os = "windows", target_os = "linux")))]
    {
        let _ = release_modifiers;
        Err("paste simulation unsupported on this platform")
    }
}

// The sender lives only in `PasteWorker`; shutdown drops it so both the `recv`
// and `recv_timeout` Disconnected arms below become reachable.
pub(super) fn paste_worker_loop(rx: &std::sync::mpsc::Receiver<PasteRequest>) {
    let mut pending: Option<PasteRequest> = None;
    loop {
        let mut req = if let Some(r) = pending.take() {
            r
        } else {
            let Ok(r) = rx.recv() else {
                break;
            };
            r
        };
        // Coalesce any burst of queued requests, keeping only the latest.
        // A disconnected channel means shutdown already dropped the sender, so
        // do not begin new focus/paste side effects for this request.
        loop {
            match rx.try_recv() {
                Ok(newer) => req = newer,
                Err(std::sync::mpsc::TryRecvError::Empty) => break,
                Err(std::sync::mpsc::TryRecvError::Disconnected) => return,
            }
        }

        // If auto_paste is active, focus MUST be switched to the target application
        // so the simulated keystrokes are received by that application.
        if req.restore_focus || req.auto_paste {
            restore_focus_platform();
        }

        if req.auto_paste {
            // Give the OS window server time to switch key focus to the target
            // application before dispatching keystrokes. If a newer request arrives
            // during this window, supersede this paste immediately.
            match rx.recv_timeout(Duration::from_millis(req.auto_paste_delay_ms)) {
                Ok(newer) => {
                    pending = Some(newer);
                    continue;
                }
                Err(std::sync::mpsc::RecvTimeoutError::Disconnected) => break,
                Err(std::sync::mpsc::RecvTimeoutError::Timeout) => {}
            }

            // Shutdown may have dropped the sender just after the delay elapsed.
            // Also honor a request that arrived in that narrow window.
            match rx.try_recv() {
                Ok(newer) => {
                    pending = Some(newer);
                    continue;
                }
                Err(std::sync::mpsc::TryRecvError::Disconnected) => break,
                Err(std::sync::mpsc::TryRecvError::Empty) => {}
            }

            simulate_paste_if_foreground();
        }
    }
}

/// Owned paste-worker state. Dropping the sender lets the worker exit through
/// its existing `Disconnected` break path; the join handle is taken exactly once.
#[derive(Debug)]
pub(super) struct PasteWorker {
    pub(super) sender: std::sync::Mutex<Option<std::sync::mpsc::Sender<PasteRequest>>>,
    pub(super) handle: std::sync::Mutex<Option<std::thread::JoinHandle<()>>>,
}

impl PasteWorker {
    pub(super) fn send(&self, request: PasteRequest) {
        let sender = self
            .sender
            .lock()
            .unwrap_or_else(std::sync::PoisonError::into_inner);
        if let Some(tx) = sender.as_ref() {
            let _ = tx.send(request);
        }
    }

    /// Drops the only sender, then joins the worker so in-flight OS side effects complete.
    pub(super) fn shutdown(&self) {
        let sender = self
            .sender
            .lock()
            .unwrap_or_else(std::sync::PoisonError::into_inner)
            .take();
        drop(sender);

        let handle = self
            .handle
            .lock()
            .unwrap_or_else(std::sync::PoisonError::into_inner)
            .take();
        if let Some(handle) = handle {
            if handle.join().is_err() {
                log_message("ERROR", "focus-paste worker panicked during shutdown");
            }
        }
    }
}

static PASTE_WORKER: std::sync::OnceLock<PasteWorker> = std::sync::OnceLock::new();

fn paste_worker() -> &'static PasteWorker {
    PASTE_WORKER.get_or_init(|| {
        let (tx, rx) = std::sync::mpsc::channel::<PasteRequest>();
        let handle = std::thread::Builder::new()
            .name("focus-paste-worker".to_string())
            .spawn(move || paste_worker_loop(&rx));
        if let Err(e) = &handle {
            log_message("ERROR", &format!("Failed to spawn focus-paste worker: {e}"));
        }
        PasteWorker {
            sender: std::sync::Mutex::new(Some(tx)),
            handle: std::sync::Mutex::new(handle.ok()),
        }
    })
}

/// Shuts down both paste workers if they were started. Safe to call more than once.
pub(crate) fn shutdown_paste_worker() {
    if let Some(worker) = PASTE_WORKER.get() {
        worker.shutdown();
    }
    if let Some(worker) = PASTE_NEXT_WORKER.get() {
        worker.shutdown();
    }
}

/// Restores focus to the previous application and optionally simulates a paste keystroke.
pub(crate) fn restore_focus_and_paste(
    restore_focus: bool,
    auto_paste: bool,
    auto_paste_delay_ms: u64,
) {
    if !restore_focus && !auto_paste {
        return;
    }

    paste_worker().send(PasteRequest {
        restore_focus,
        auto_paste,
        auto_paste_delay_ms,
    });
}

/// Payload executed by the ordered `paste-next-worker`.
pub(crate) enum PasteNextPayload {
    Text {
        text: zeroize::Zeroizing<String>,
        conceal: bool,
        /// Stored RTF/HTML representations to publish alongside plain text.
        /// Ignored (dropped by construction in the executor) when `conceal` is true.
        formats: ClipboardFormats,
    },
    Image {
        width: usize,
        height: usize,
        rgba: Vec<u8>,
    },
}

/// A single Paste Next unit of work executed strictly in submission order.
pub(crate) struct PasteNextJob {
    pub(crate) seq: u64,
    pub(crate) payload: PasteNextPayload,
    pub(crate) settle_ms: u64,
    pub(crate) release_modifiers: global_hotkey::hotkey::Modifiers,
    pub(crate) db: crate::db::Database,
    pub(crate) ctx: eframe::egui::Context,
}

/// Completion outcome emitted by `paste-next-worker` for `App::logic()` reconciliation.
#[derive(Debug, Clone, PartialEq, Eq)]
pub(crate) enum PasteNextOutcome {
    Pasted { seq: u64 },
    Failed { seq: u64, reason: &'static str },
}

/// RAII guard ensuring `PASTE_NEXT_IN_FLIGHT` is always cleared even if simulation unwinds.
struct PasteNextInFlightGuard;

impl PasteNextInFlightGuard {
    fn enter() -> Self {
        set_paste_next_in_flight(true);
        Self
    }
}

impl Drop for PasteNextInFlightGuard {
    fn drop(&mut self) {
        set_paste_next_in_flight(false);
    }
}

pub(super) trait PasteNextExecutor {
    fn execute_job(&mut self, job: PasteNextJob) -> PasteNextOutcome;
}

struct OsPasteNextExecutor {
    clipboard: Option<arboard::Clipboard>,
}

impl OsPasteNextExecutor {
    const fn new() -> Self {
        Self { clipboard: None }
    }

    fn ensure_clipboard(&mut self) -> Option<&mut arboard::Clipboard> {
        if self.clipboard.is_none() {
            match arboard::Clipboard::new() {
                Ok(cb) => self.clipboard = Some(cb),
                Err(e) => {
                    log_message("WARN", &format!("Paste Next clipboard init failed: {e}"));
                    return None;
                }
            }
        }
        self.clipboard.as_mut()
    }
}

impl PasteNextExecutor for OsPasteNextExecutor {
    fn execute_job(&mut self, job: PasteNextJob) -> PasteNextOutcome {
        const MODIFIER_RELEASE_TIMEOUT: Duration = Duration::from_millis(500);

        let seq = job.seq;
        // Paste Next never switches window focus, so only a brief clipboard-settle delay is needed.
        let settle_ms = job.settle_ms.clamp(15, 40);
        let release_modifiers = job.release_modifiers;
        let db = job.db;
        let ctx = job.ctx;

        // 1. Wait for physical hotkey modifiers to be released (bounded timeout).
        wait_for_modifiers_released(release_modifiers, MODIFIER_RELEASE_TIMEOUT);

        // 2. Serialize clipboard write + synthetic paste against `focus-paste-worker`.
        let outcome = {
            let _lock = PASTE_SIMULATION_LOCK
                .lock()
                .unwrap_or_else(std::sync::PoisonError::into_inner);

            // Write payload and arm unified skip marker immediately before OS clipboard write.
            let write_ok = match job.payload {
                PasteNextPayload::Text {
                    text,
                    conceal,
                    formats,
                } => {
                    db.skip_next_capture(crate::db::SkipCaptureTarget::Text(text.clone()));
                    // Concealed payloads must never publish formatted markup.
                    let formats = if conceal {
                        ClipboardFormats::default()
                    } else {
                        formats
                    };
                    let res = self.ensure_clipboard().is_some_and(|cb| {
                        write_clipboard_text_formatted(cb, text.as_str(), &formats).is_ok()
                    });
                    if res && conceal {
                        mark_clipboard_concealed();
                    }
                    res
                }
                PasteNextPayload::Image {
                    width,
                    height,
                    rgba,
                } => {
                    let fp = crate::media::image_fingerprint(width, height, &rgba);
                    db.skip_next_capture(crate::db::SkipCaptureTarget::Image(fp));
                    self.ensure_clipboard().is_some_and(|cb| {
                        write_clipboard_image(cb, width, height, &rgba, None).is_ok()
                    })
                }
            };

            if write_ok {
                // 3. Wait settle_ms so the OS pasteboard is updated and readable.
                std::thread::sleep(Duration::from_millis(settle_ms));

                // 4. Simulate paste into the current foreground window with re-entrancy guard.
                let sim_res = {
                    let _guard = PasteNextInFlightGuard::enter();
                    simulate_paste_foreground(release_modifiers)
                };

                match sim_res {
                    Ok(()) => PasteNextOutcome::Pasted { seq },
                    Err(reason) => {
                        db.clear_skip_capture();
                        PasteNextOutcome::Failed { seq, reason }
                    }
                }
            } else {
                // Drop cached clipboard handle so next job retries initialization.
                self.clipboard = None;
                db.clear_skip_capture();
                PasteNextOutcome::Failed {
                    seq,
                    reason: "clipboard write failed",
                }
            }
        };

        ctx.request_repaint();
        outcome
    }
}

pub(super) fn paste_next_worker_loop<E: PasteNextExecutor>(
    rx: &std::sync::mpsc::Receiver<PasteNextJob>,
    outcome_tx: &crossbeam_channel::Sender<PasteNextOutcome>,
    executor: &mut E,
) {
    while let Ok(job) = rx.recv() {
        let outcome = executor.execute_job(job);
        if outcome_tx.send(outcome).is_err() {
            break;
        }
    }
}

struct PasteNextWorker {
    sender: std::sync::Mutex<Option<std::sync::mpsc::Sender<PasteNextJob>>>,
    outcome_rx: crossbeam_channel::Receiver<PasteNextOutcome>,
    handle: std::sync::Mutex<Option<std::thread::JoinHandle<()>>>,
}

impl PasteNextWorker {
    fn send(&self, job: PasteNextJob) {
        let sender = self
            .sender
            .lock()
            .unwrap_or_else(std::sync::PoisonError::into_inner);
        if let Some(tx) = sender.as_ref() {
            let _ = tx.send(job);
        }
    }

    fn shutdown(&self) {
        let sender = self
            .sender
            .lock()
            .unwrap_or_else(std::sync::PoisonError::into_inner)
            .take();
        drop(sender);

        let handle = self
            .handle
            .lock()
            .unwrap_or_else(std::sync::PoisonError::into_inner)
            .take();
        if let Some(handle) = handle {
            if handle.join().is_err() {
                log_message("ERROR", "paste-next-worker panicked during shutdown");
            }
        }
    }
}

static PASTE_NEXT_WORKER: std::sync::OnceLock<PasteNextWorker> = std::sync::OnceLock::new();

fn paste_next_worker() -> &'static PasteNextWorker {
    PASTE_NEXT_WORKER.get_or_init(|| {
        let (tx, rx) = std::sync::mpsc::channel::<PasteNextJob>();
        let (outcome_tx, outcome_rx) = crossbeam_channel::unbounded::<PasteNextOutcome>();
        let handle = std::thread::Builder::new()
            .name("paste-next-worker".to_string())
            .spawn(move || {
                let mut executor = OsPasteNextExecutor::new();
                paste_next_worker_loop(&rx, &outcome_tx, &mut executor);
            });
        if let Err(e) = &handle {
            log_message("ERROR", &format!("Failed to spawn paste-next-worker: {e}"));
        }
        PasteNextWorker {
            sender: std::sync::Mutex::new(Some(tx)),
            outcome_rx,
            handle: std::sync::Mutex::new(handle.ok()),
        }
    })
}

/// Submits a Paste Next job to the ordered `paste-next-worker` without blocking the caller.
pub(crate) fn submit_paste_next(job: PasteNextJob) {
    paste_next_worker().send(job);
}

/// Non-blocking poll for completed Paste Next outcomes (returns `None` if worker not started or empty).
#[must_use]
pub(crate) fn try_recv_paste_next_outcome() -> Option<PasteNextOutcome> {
    PASTE_NEXT_WORKER
        .get()
        .and_then(|worker| worker.outcome_rx.try_recv().ok())
}
