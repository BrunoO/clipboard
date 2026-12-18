#[cfg(not(test))]
use keyring::Entry;
use std::fs;
use std::path::Path;
use zeroize::{Zeroize, Zeroizing};

const SERVICE_NAME: &str = "cipherclipboard";
const KEY_NAME: &str = "db_encryption_key";

#[derive(Debug, PartialEq, Eq)]
enum KeyringRead {
    Found(Zeroizing<String>),
    NotFound,
    Unavailable,
}

/// Indicates where the active database encryption key is currently stored.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub(crate) enum KeyStorageMode {
    /// Key is stored securely in the OS Keyring (Keychain / Credential Manager / Secret Service).
    OsKeyring,
    /// Key is stored in a restricted local `.encryption_key` file (debug cache or keyring unavailable).
    LocalFileFallback,
    /// Key is stored locally, but OS permission/ACL hardening for the file failed.
    LocalFileFallbackDegraded,
}

const fn local_fallback_mode(permissions_degraded: bool) -> KeyStorageMode {
    if permissions_degraded {
        KeyStorageMode::LocalFileFallbackDegraded
    } else {
        KeyStorageMode::LocalFileFallback
    }
}

fn warn_if_local_cache_hardening_failed(permissions_degraded: bool) {
    if permissions_degraded {
        crate::logging::log_message(
            "WARN",
            "Debug local key-file cache was created but its permissions could not be restricted; the active key remains in the OS keyring.",
        );
    }
}

/// Domain error type for encryption key retrieval and storage operations.
#[derive(Debug)]
pub(crate) enum KeyError {
    /// I/O error reading or writing the local key file.
    Io(std::io::Error),
    /// An existing encrypted database was found on disk, but its encryption key could not be recovered.
    ExistingDatabaseMissingKey(String),
    /// The OS cryptographically secure random number generator failed.
    CryptoRng(getrandom::Error),
}

impl std::fmt::Display for KeyError {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        match self {
            Self::Io(err) => write!(f, "Key store I/O error: {err}"),
            Self::ExistingDatabaseMissingKey(msg) => write!(f, "{msg}"),
            Self::CryptoRng(err) => write!(f, "OS CSPRNG failure: {err}"),
        }
    }
}

impl std::error::Error for KeyError {
    fn source(&self) -> Option<&(dyn std::error::Error + 'static)> {
        match self {
            Self::Io(err) => Some(err),
            Self::ExistingDatabaseMissingKey(_) => None,
            Self::CryptoRng(err) => Some(err),
        }
    }
}

impl From<std::io::Error> for KeyError {
    fn from(err: std::io::Error) -> Self {
        Self::Io(err)
    }
}

impl From<getrandom::Error> for KeyError {
    fn from(err: getrandom::Error) -> Self {
        Self::CryptoRng(err)
    }
}

/// Retrieves or securely generates a 256-bit encryption key wrapped in [`Zeroizing`],
/// along with the [`KeyStorageMode`] indicating whether it is backed by the OS Keyring
/// or a local fallback file.
///
/// Strategy:
/// - **Debug builds** (`cfg!(debug_assertions)`): Checks `data_dir/.encryption_key` first so
///   recompiled debug binaries don't trigger repeated macOS Keychain ACL prompts, then falls back
///   to the OS Keyring.
/// - **Release builds** (`!cfg!(debug_assertions)`): Uses the **OS Keyring exclusively** (macOS
///   Keychain, Windows Credential Manager, Linux Secret Service). Any legacy `.encryption_key`
///   file is migrated into the OS Keyring and securely removed from disk. Falls back to the
///   restricted local key file only if the OS Keyring is unavailable (e.g., headless Linux).
///
/// # Errors
/// Returns [`KeyError`] if a key file cannot be read or written with restricted permissions,
/// or if an existing encrypted database is found but its key cannot be recovered.
pub(crate) fn get_or_create_encryption_key(
    data_dir: &Path,
    db_exists: bool,
) -> Result<(Zeroizing<String>, KeyStorageMode), KeyError> {
    get_or_create_encryption_key_with_mode(data_dir, db_exists, cfg!(debug_assertions))
}

fn get_or_create_encryption_key_with_mode(
    data_dir: &Path,
    db_exists: bool,
    allow_key_file_cache: bool,
) -> Result<(Zeroizing<String>, KeyStorageMode), KeyError> {
    let key_file = data_dir.join(".encryption_key");

    let keyring_unavailable = if allow_key_file_cache {
        // Debug mode: prefer local key file to avoid Keychain prompts on every recompile.
        if let Some(key) = read_key_file(&key_file)? {
            let permissions_degraded =
                crate::platform::fs_security::set_restricted_permissions(&key_file);
            #[cfg(debug_assertions)]
            println!(
                "🔐 Loaded encryption key from local key store: {}",
                key_file.display()
            );
            return Ok((key, local_fallback_mode(permissions_degraded)));
        }

        match read_from_keyring() {
            KeyringRead::Found(key) => {
                #[cfg(debug_assertions)]
                println!("🔐 Loaded encryption key from OS Keyring ({SERVICE_NAME}).");
                let permissions_degraded = save_key_file(&key_file, &key)?;
                warn_if_local_cache_hardening_failed(permissions_degraded);
                return Ok((key, KeyStorageMode::OsKeyring));
            }
            KeyringRead::NotFound => false,
            KeyringRead::Unavailable => true,
        }
    } else {
        // Release mode: prefer OS Keyring exclusively and clean up any plaintext key file.
        let unavailable = match read_from_keyring() {
            KeyringRead::Found(key) => {
                #[cfg(debug_assertions)]
                println!("🔐 Loaded encryption key from OS Keyring ({SERVICE_NAME}).");
                if key_file.exists() {
                    remove_key_file(&key_file);
                    #[cfg(debug_assertions)]
                    println!("🧹 Removed legacy plaintext key file from disk.");
                }
                return Ok((key, KeyStorageMode::OsKeyring));
            }
            KeyringRead::NotFound => false,
            KeyringRead::Unavailable => true,
        };

        // Migration path: if an older version stored .encryption_key, move it into the OS Keyring
        // (unless the keyring was already denied/unavailable on the read above).
        if let Some(key) = read_key_file(&key_file)? {
            if !unavailable && write_to_keyring(&key).is_ok() {
                remove_key_file(&key_file);
                #[cfg(debug_assertions)]
                println!("🔐 Migrated encryption key into OS Keyring and removed local key file.");
                return Ok((key, KeyStorageMode::OsKeyring));
            }
            let permissions_degraded =
                crate::platform::fs_security::set_restricted_permissions(&key_file);
            #[cfg(debug_assertions)]
            eprintln!(
                "ℹ️ OS Keyring unavailable; continuing with restricted local key file: {}",
                key_file.display()
            );
            return Ok((key, local_fallback_mode(permissions_degraded)));
        }
        unavailable
    };

    // Safety Check: If the database already exists on disk, we MUST NOT generate a new random key!
    if db_exists {
        return Err(KeyError::ExistingDatabaseMissingKey(
            missing_key_error_message(data_dir),
        ));
    }

    // Fresh setup: Generate a new random 256-bit key
    let new_key = generate_random_hex_key()?;
    #[cfg(debug_assertions)]
    println!("🔑 Generating new 256-bit encryption key for first-time setup...");

    let storage_mode = if allow_key_file_cache {
        let permissions_degraded = save_key_file(&key_file, &new_key)?;
        if keyring_unavailable {
            local_fallback_mode(permissions_degraded)
        } else if let Err(e) = write_to_keyring(&new_key) {
            #[cfg(debug_assertions)]
            eprintln!(
                "ℹ️ Could not write key to OS Keyring ({e}); using local secure file instead."
            );
            #[cfg(not(debug_assertions))]
            let _ = e;
            local_fallback_mode(permissions_degraded)
        } else {
            warn_if_local_cache_hardening_failed(permissions_degraded);
            #[cfg(debug_assertions)]
            println!("🔑 Backed up encryption key to OS Keyring.");
            KeyStorageMode::OsKeyring
        }
    } else if keyring_unavailable {
        let permissions_degraded = save_key_file(&key_file, &new_key)?;
        local_fallback_mode(permissions_degraded)
    } else if let Err(e) = write_to_keyring(&new_key) {
        #[cfg(debug_assertions)]
        eprintln!(
            "ℹ️ Could not write key to OS Keyring ({e}); falling back to restricted local key file."
        );
        #[cfg(not(debug_assertions))]
        let _ = e;
        let permissions_degraded = save_key_file(&key_file, &new_key)?;
        local_fallback_mode(permissions_degraded)
    } else {
        #[cfg(debug_assertions)]
        println!("🔑 Stored encryption key in OS Keyring (Keyring-only release mode).");
        KeyStorageMode::OsKeyring
    };

    Ok((new_key, storage_mode))
}

fn missing_key_error_message(data_dir: &Path) -> String {
    crate::platform::fs_security::missing_key_error_message(data_dir)
}

fn read_key_file(path: &Path) -> Result<Option<Zeroizing<String>>, std::io::Error> {
    crate::platform::fs_security::read_protected_key_file(path)
}

#[cfg(not(test))]
fn read_from_keyring() -> KeyringRead {
    let Ok(entry) = Entry::new(SERVICE_NAME, KEY_NAME) else {
        return KeyringRead::Unavailable;
    };
    match entry.get_password() {
        Ok(key) => {
            let key = Zeroizing::new(key);
            let trimmed = Zeroizing::new(key.trim().to_string());
            if trimmed.is_empty() {
                KeyringRead::NotFound
            } else {
                KeyringRead::Found(trimmed)
            }
        }
        Err(keyring::Error::NoEntry) => KeyringRead::NotFound,
        Err(_) => KeyringRead::Unavailable,
    }
}

#[cfg(not(test))]
fn write_to_keyring(key: &str) -> Result<(), keyring::Error> {
    let entry = Entry::new(SERVICE_NAME, KEY_NAME)?;
    entry.set_password(key)
}

#[cfg(test)]
pub(crate) mod mock_keyring {
    use std::collections::HashMap;
    use std::sync::Mutex;

    #[derive(Default)]
    pub(crate) struct MockKeyringState {
        pub(crate) entries: HashMap<(String, String), String>,
        pub(crate) fail_reads: bool,
        pub(crate) fail_writes: bool,
        pub(crate) write_attempts: usize,
    }

    pub(crate) static MOCK_KEYRING: Mutex<Option<MockKeyringState>> = Mutex::new(None);
    pub(crate) static TEST_LOCK: Mutex<()> = Mutex::new(());

    pub(crate) fn with_state<F, R>(f: F) -> R
    where
        F: FnOnce(&mut MockKeyringState) -> R,
    {
        let mut guard = MOCK_KEYRING
            .lock()
            .unwrap_or_else(std::sync::PoisonError::into_inner);
        if guard.is_none() {
            *guard = Some(MockKeyringState::default());
        }
        f(guard.as_mut().unwrap())
    }

    pub(crate) fn reset() {
        let mut guard = MOCK_KEYRING
            .lock()
            .unwrap_or_else(std::sync::PoisonError::into_inner);
        *guard = Some(MockKeyringState::default());
    }

    pub(crate) fn set_fail_reads(fail: bool) {
        with_state(|s| s.fail_reads = fail);
    }

    pub(crate) fn set_fail_writes(fail: bool) {
        with_state(|s| s.fail_writes = fail);
    }

    pub(crate) fn write_attempts() -> usize {
        with_state(|s| s.write_attempts)
    }

    pub(crate) fn get(service: &str, key_name: &str) -> Option<String> {
        with_state(|s| {
            s.entries
                .get(&(service.to_string(), key_name.to_string()))
                .cloned()
        })
    }
}

#[cfg(test)]
fn read_from_keyring() -> KeyringRead {
    mock_keyring::with_state(|s| {
        if s.fail_reads {
            return KeyringRead::Unavailable;
        }
        s.entries
            .get(&(SERVICE_NAME.to_string(), KEY_NAME.to_string()))
            .map_or(KeyringRead::NotFound, |key| {
                let trimmed = Zeroizing::new(key.trim().to_string());
                if trimmed.is_empty() {
                    KeyringRead::NotFound
                } else {
                    KeyringRead::Found(trimmed)
                }
            })
    })
}

#[cfg(test)]
fn write_to_keyring(key: &str) -> Result<(), keyring::Error> {
    mock_keyring::with_state(|s| {
        s.write_attempts += 1;
        if s.fail_writes {
            Err(keyring::Error::NoStorageAccess(Box::new(
                std::io::Error::new(
                    std::io::ErrorKind::PermissionDenied,
                    "mock keyring write failure",
                ),
            )))
        } else {
            s.entries.insert(
                (SERVICE_NAME.to_string(), KEY_NAME.to_string()),
                key.to_string(),
            );
            Ok(())
        }
    })
}

fn remove_key_file(path: &Path) {
    if let Ok(meta) = fs::metadata(path) {
        let zeros = vec![b'0'; usize::try_from(meta.len()).unwrap_or(64)];
        let _ = fs::write(path, zeros);
    }
    let _ = fs::remove_file(path);
}

/// Writes a local key file and reports whether OS permission hardening failed.
fn save_key_file(path: &Path, key: &str) -> Result<bool, std::io::Error> {
    crate::platform::fs_security::write_protected_key_file(path, key)
}

/// Fills `dest` with cryptographically secure random bytes from the OS CSPRNG.
///
/// # Errors
/// Returns [`KeyError::CryptoRng`] if the OS cryptographic random source fails.
pub(crate) fn fill_random_bytes(dest: &mut [u8]) -> Result<(), KeyError> {
    getrandom::fill(dest).map_err(KeyError::from)
}

/// Infallible wrapper around [`fill_random_bytes`] for password generation.
///
/// If the OS CSPRNG fails, the system is fundamentally compromised — generating
/// passwords without a secure RNG is unsafe, so we abort rather than silently
/// producing weak keys.
pub(crate) fn fill_random_bytes_infallible(dest: &mut [u8]) {
    if let Err(e) = fill_random_bytes(dest) {
        // If the OS CSPRNG fails, the system is fundamentally compromised.
        // Aborting is safer than generating weak keys.
        let _ = e; // error is logged elsewhere; abort is the safety boundary
        std::process::abort();
    }
}

fn encode_hex_lower(bytes: &[u8]) -> Zeroizing<String> {
    const HEX_DIGITS: &[u8; 16] = b"0123456789abcdef";
    let mut out = Zeroizing::new(String::with_capacity(bytes.len() * 2));
    for &b in bytes {
        out.push(char::from(HEX_DIGITS[usize::from(b >> 4)]));
        out.push(char::from(HEX_DIGITS[usize::from(b & 0x0f)]));
    }
    out
}

fn generate_random_hex_key() -> Result<Zeroizing<String>, KeyError> {
    let mut key_bytes = [0u8; 32];
    fill_random_bytes(&mut key_bytes)?;
    let hex_key = encode_hex_lower(&key_bytes);
    key_bytes.zeroize();
    Ok(hex_key)
}

#[allow(clippy::missing_const_for_fn)]
pub(crate) fn set_restricted_dir_permissions(path: &Path) {
    crate::platform::fs_security::set_restricted_dir_permissions(path);
}

#[cfg(test)]
mod tests {
    use super::*;
    use tempfile::tempdir;

    fn test_hex_key(seed: u64) -> String {
        format!("{seed:016x}").repeat(4)
    }

    #[test]
    fn test_encode_hex_lower() {
        assert_eq!(encode_hex_lower(&[]).as_str(), "");
        assert_eq!(
            encode_hex_lower(&[0x00, 0x0f, 0xa5, 0xff]).as_str(),
            "000fa5ff"
        );
    }

    #[test]
    fn test_generate_random_hex_key() {
        let key = generate_random_hex_key().unwrap();
        assert_eq!(key.len(), 64);
        assert!(key.bytes().all(|b| matches!(b, b'0'..=b'9' | b'a'..=b'f')));
    }

    #[test]
    fn test_local_fallback_mode_reports_permission_degradation() {
        assert_eq!(
            local_fallback_mode(false),
            KeyStorageMode::LocalFileFallback
        );
        assert_eq!(
            local_fallback_mode(true),
            KeyStorageMode::LocalFileFallbackDegraded
        );
    }

    #[test]
    fn test_save_and_read_key_file() {
        let _lock = mock_keyring::TEST_LOCK.lock().unwrap();
        mock_keyring::reset();
        let dir = tempdir().unwrap();
        let key_file = dir.path().join(".encryption_key");
        let test_key = test_hex_key(0x0123_4567_89AB_CDEF);

        save_key_file(&key_file, &test_key).unwrap();
        assert!(key_file.exists());
        crate::platform::fs_security::assert_protected_key_file_on_disk(&key_file, &test_key);

        let (loaded, mode) = get_or_create_encryption_key(dir.path(), false).unwrap();
        assert_eq!(loaded.as_str(), test_key.as_str());
        assert!(matches!(
            mode,
            KeyStorageMode::LocalFileFallback | KeyStorageMode::LocalFileFallbackDegraded
        ));
    }

    #[test]
    fn test_remove_key_file_deletes_file() {
        let dir = tempdir().unwrap();
        let key_file = dir.path().join(".encryption_key");
        let short_key = format!("fixture-{:x}", 0x0000_C0DE);
        save_key_file(&key_file, &short_key).unwrap();
        assert!(key_file.exists());

        remove_key_file(&key_file);
        assert!(!key_file.exists());
    }

    #[test]
    fn test_existing_db_without_key_fails_loudly() {
        let _lock = mock_keyring::TEST_LOCK.lock().unwrap();
        mock_keyring::reset();
        let dir = tempdir().unwrap();
        let res = get_or_create_encryption_key_with_mode(dir.path(), true, true);
        assert!(matches!(res, Err(KeyError::ExistingDatabaseMissingKey(_))));
        if let Err(err) = res {
            assert!(err.to_string().contains("existing encrypted database"));
            assert!(std::error::Error::source(&err).is_none());
        }
    }

    #[test]
    fn test_release_mode_reads_legacy_key_file_when_keyring_unavailable() {
        let _lock = mock_keyring::TEST_LOCK.lock().unwrap();
        mock_keyring::reset();
        mock_keyring::set_fail_writes(true);
        let dir = tempdir().unwrap();
        let key_file = dir.path().join(".encryption_key");
        let test_key = test_hex_key(0xFEDC_BA98_7654_3210);
        save_key_file(&key_file, &test_key).unwrap();

        let (loaded, mode) =
            get_or_create_encryption_key_with_mode(dir.path(), true, false).unwrap();
        assert_eq!(loaded.as_str(), test_key.as_str());
        assert!(matches!(
            mode,
            KeyStorageMode::LocalFileFallback | KeyStorageMode::LocalFileFallbackDegraded
        ));
        // Since write_to_keyring failed, the key_file should remain on disk
        assert!(key_file.exists());
    }

    #[test]
    fn test_release_mode_migrates_legacy_key_file_to_keyring() {
        let _lock = mock_keyring::TEST_LOCK.lock().unwrap();
        mock_keyring::reset();
        let dir = tempdir().unwrap();
        let key_file = dir.path().join(".encryption_key");
        let test_key = test_hex_key(0xFEDC_BA98_7654_3210);
        save_key_file(&key_file, &test_key).unwrap();

        let (loaded, mode) =
            get_or_create_encryption_key_with_mode(dir.path(), true, false).unwrap();
        assert_eq!(loaded.as_str(), test_key.as_str());
        assert_eq!(mode, KeyStorageMode::OsKeyring);
        // Successful migration should remove the key file and persist into keyring
        assert!(!key_file.exists());
        assert_eq!(mock_keyring::get(SERVICE_NAME, KEY_NAME), Some(test_key));
    }

    #[test]
    fn test_unavailable_keyring_skips_redundant_write_attempt() {
        let _lock = mock_keyring::TEST_LOCK.lock().unwrap();
        mock_keyring::reset();
        mock_keyring::set_fail_reads(true);
        let dir = tempdir().unwrap();

        let (_loaded, mode) =
            get_or_create_encryption_key_with_mode(dir.path(), false, false).unwrap();
        assert!(matches!(
            mode,
            KeyStorageMode::LocalFileFallback | KeyStorageMode::LocalFileFallbackDegraded
        ));
        assert_eq!(
            mock_keyring::write_attempts(),
            0,
            "must not prompt a second time by attempting a write after a denied/unavailable read"
        );
    }

    #[test]
    fn test_keyring_mock_isolation() {
        let _lock = mock_keyring::TEST_LOCK.lock().unwrap();
        mock_keyring::reset();
        assert_eq!(read_from_keyring(), KeyringRead::NotFound);
        let mock_key = format!("mock-{}-{}", 1, 2);
        write_to_keyring(&mock_key).unwrap();
        assert_eq!(
            read_from_keyring(),
            KeyringRead::Found(Zeroizing::new(mock_key))
        );
        mock_keyring::reset();
        assert_eq!(read_from_keyring(), KeyringRead::NotFound);
    }
}
