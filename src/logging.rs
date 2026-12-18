//! Safe, panic-resilient, size-capped application log writer (`app.log`).

use std::io::Write;
use std::path::PathBuf;
use std::sync::{Mutex, OnceLock, PoisonError, TryLockError};

const MAX_LOG_BYTES: u64 = 1024 * 1024; // Rotate app.log once it reaches 1 MiB
const MAX_LOG_MESSAGE_CHARS: usize = 1024;
const REDACTED_PATH: &str = "<path>";

static LOG_LOCK: Mutex<()> = Mutex::new(());
static LOG_DIR: OnceLock<Option<PathBuf>> = OnceLock::new();
static LOG_FILE: OnceLock<Option<PathBuf>> = OnceLock::new();

pub(crate) fn log_dir() -> Option<&'static std::path::Path> {
    LOG_DIR
        .get_or_init(|| {
            let dir = dirs::data_local_dir()?.join("cipherclipboard");
            let _ = std::fs::create_dir_all(&dir);
            crate::crypto::set_restricted_dir_permissions(&dir);
            Some(dir)
        })
        .as_deref()
}

pub(crate) fn log_file_path() -> Option<&'static std::path::Path> {
    LOG_FILE
        .get_or_init(|| log_dir().map(|d| d.join("app.log")))
        .as_deref()
}

/// Sanitizes a message for the persistent/tree-visible log sinks.
///
/// Debug builds keep the full detail for local diagnosis. Release builds
/// redact path-like tokens (which can carry the home directory, username,
/// or data-directory location) and truncate long messages, so raw OS/SQLite
/// error strings cannot leak filesystem layout into `app.log` or stderr.
/// User-facing UI dialogs/toasts are unaffected and keep actionable detail.
#[must_use]
pub(crate) fn sanitize_for_log(message: &str) -> String {
    if cfg!(debug_assertions) {
        message.to_owned()
    } else {
        sanitize_log_message(message)
    }
}

/// Formats an error value for logging without leaking local paths in release builds.
#[must_use]
pub(crate) fn sanitized_error(error: impl std::fmt::Display) -> String {
    sanitize_for_log(&error.to_string())
}

fn sanitize_log_message(message: &str) -> String {
    let mut sanitized = String::with_capacity(message.len());
    let mut token = String::new();
    for ch in message.chars() {
        if ch.is_whitespace() {
            sanitized.push_str(&redacted_token(&token));
            token.clear();
            sanitized.push(ch);
        } else {
            token.push(ch);
        }
    }
    sanitized.push_str(&redacted_token(&token));
    truncate_log_message(&mut sanitized);
    sanitized
}

fn redacted_token(token: &str) -> String {
    if token.is_empty() {
        return String::new();
    }
    if let Some((key, value)) = token.split_once('=') {
        if !key.is_empty() && looks_like_path(value) {
            return format!("{key}={REDACTED_PATH}");
        }
    }
    let prefix_len = token.len()
        - token
            .trim_start_matches(['\'', '"', '(', '[', '{', '<'])
            .len();
    let rest = &token[prefix_len..];
    let suffix_len = rest.len()
        - rest
            .trim_end_matches(['.', ',', ';', ':', '!', '?', ')', ']', '}', '>', '\'', '"'])
            .len();
    let core = &rest[..rest.len() - suffix_len];
    if looks_like_path(core) {
        format!(
            "{}{}{}",
            &token[..prefix_len],
            REDACTED_PATH,
            &rest[rest.len() - suffix_len..]
        )
    } else {
        token.to_owned()
    }
}

fn looks_like_path(core: &str) -> bool {
    if core.len() <= 1 {
        return false;
    }
    if core.starts_with('/') || core.starts_with("~/") || core.starts_with("\\\\") {
        return true;
    }
    let bytes = core.as_bytes();
    if bytes.len() >= 3
        && bytes[0].is_ascii_alphabetic()
        && bytes[1] == b':'
        && (bytes[2] == b'\\' || bytes[2] == b'/')
    {
        return true;
    }
    core.contains('/') || core.contains('\\')
}

fn truncate_log_message(message: &mut String) {
    if message.chars().count() <= MAX_LOG_MESSAGE_CHARS {
        return;
    }
    let cut = message
        .char_indices()
        .nth(MAX_LOG_MESSAGE_CHARS)
        .map_or(message.len(), |(index, _)| index);
    message.truncate(cut);
    message.push_str(" …<truncated>");
}

pub(crate) fn log_message(level: &str, message: &str) {
    // Unit tests intentionally exercise failure paths (forced VACUUM failures,
    // poisoned-mutex recovery). Writing those diagnostics to the user's real
    // app.log makes production logs look corrupt, so keep test runs silent.
    if cfg!(test) {
        return;
    }

    let Some(dir) = log_dir() else {
        return;
    };
    let Some(path) = log_file_path() else {
        return;
    };

    // Guard rotation and appends against concurrent writers.
    // Inside a panic hook, use try_lock() so we never self-deadlock if the
    // panicking thread was already holding LOG_LOCK.
    let _guard = if std::thread::panicking() {
        match LOG_LOCK.try_lock() {
            Ok(g) => g,
            Err(TryLockError::Poisoned(p)) => p.into_inner(),
            Err(TryLockError::WouldBlock) => return,
        }
    } else {
        LOG_LOCK.lock().unwrap_or_else(PoisonError::into_inner)
    };

    if let Ok(meta) = std::fs::metadata(path) {
        if meta.len() >= MAX_LOG_BYTES {
            let backup = dir.join("app.log.old");
            let _ = std::fs::remove_file(&backup);
            let _ = std::fs::rename(path, &backup);
        }
    }
    if let Ok(mut file) = crate::platform::fs_security::open_restricted_append_file(path) {
        let ts = jiff::ZonedDateTime::now().strftime("%Y-%m-%d %H:%M:%S");
        let message = sanitize_for_log(message);
        let _ = writeln!(file, "[{ts}] [{level}] {message}");
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn test_log_file_path_ends_with_app_log() {
        if let Some(path) = log_file_path() {
            assert!(path.ends_with("app.log"));
        }
    }

    #[test]
    fn test_log_dir_ends_with_app_name() {
        if let Some(dir) = log_dir() {
            assert!(dir.ends_with("cipherclipboard"));
        }
    }

    #[test]
    fn test_sanitize_log_message_redacts_unix_and_windows_paths() {
        let unix = sanitize_log_message(
            "failed to open '/Users/alice/Library/Application Support/cipherclipboard/clipboard_history.db': locked",
        );
        assert!(!unix.contains("/Users"), "{unix}");
        assert!(!unix.contains("alice"), "{unix}");
        assert!(unix.contains(REDACTED_PATH), "{unix}");
        assert!(unix.ends_with("locked"), "{unix}");

        let windows =
            sanitize_log_message(r"failed at C:\Users\alice\AppData\Local\cipherclipboard\db");
        assert!(!windows.contains("alice"), "{windows}");
        assert!(windows.contains(REDACTED_PATH), "{windows}");

        let key_value = sanitize_log_message("path=/home/alice/db.sqlite");
        assert_eq!(key_value, format!("path={REDACTED_PATH}"));
    }

    #[test]
    fn test_sanitized_error_follows_build_profile() {
        let rendered = sanitized_error("failed at /Users/alice/db");
        if cfg!(debug_assertions) {
            assert!(rendered.contains("/Users/alice"), "{rendered}");
        } else {
            assert!(!rendered.contains("alice"), "{rendered}");
            assert!(rendered.contains(REDACTED_PATH), "{rendered}");
        }
    }

    #[test]
    fn test_sanitize_log_message_preserves_plain_and_truncates_long() {
        assert_eq!(
            sanitize_log_message("clipboard writer unavailable"),
            "clipboard writer unavailable"
        );
        let long = "x".repeat(MAX_LOG_MESSAGE_CHARS + 64);
        let sanitized = sanitize_log_message(&long);
        assert!(sanitized.ends_with("<truncated>"), "{sanitized}");
        assert!(sanitized.chars().count() <= MAX_LOG_MESSAGE_CHARS + 16);
    }
}
