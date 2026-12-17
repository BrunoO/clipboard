//! Platform module: paths.

use super::platform_select;

/// Whether this build has automatic shell-history source discovery.
#[must_use]
pub(crate) const fn shell_history_import_supported() -> bool {
    cfg!(any(target_os = "macos", target_os = "windows"))
}

/// Localized human-readable label for the shell history formats supported on the current OS.
pub(crate) fn shell_history_description() -> &'static str {
    let sh = &crate::i18n::current().shell_history;
    platform_select(&sh.formats_unix, &sh.formats_windows, &sh.formats_unix)
}

/// Returns existing common shell-history files for the current platform.
///
/// Supported on macOS (Zsh/Bash) and Windows (`PSReadLine`/Git Bash); Linux returns empty for now.
#[must_use]
pub(crate) fn shell_history_sources() -> Vec<crate::shell_history::HistorySource> {
    #[cfg(target_os = "macos")]
    {
        super::macos::shell_history_sources()
    }
    #[cfg(target_os = "windows")]
    {
        let appdata = std::env::var_os("APPDATA")
            .map(std::path::PathBuf::from)
            .or_else(dirs::config_dir);
        let home = dirs::home_dir();
        discover_windows_shell_history_sources(appdata.as_deref(), home.as_deref())
    }
    #[cfg(not(any(target_os = "macos", target_os = "windows")))]
    {
        Vec::new()
    }
}

/// Returns the default directory where Ditto stores `Ditto.db` on Windows (`%APPDATA%\Ditto`)
/// if that directory exists, or `None` on other platforms.
#[must_use]
pub(crate) fn ditto_default_dir() -> Option<std::path::PathBuf> {
    #[cfg(target_os = "windows")]
    {
        let appdata = std::env::var_os("APPDATA")
            .map(std::path::PathBuf::from)
            .or_else(dirs::config_dir)?;
        let ditto_dir = appdata.join("Ditto");
        if ditto_dir.is_dir() {
            Some(ditto_dir)
        } else {
            None
        }
    }
    #[cfg(not(target_os = "windows"))]
    {
        None
    }
}

/// Bounded, non-recursive discovery of Windows `PSReadLine` and Git Bash history files.
///
/// Kept host-agnostic so Windows discovery logic is unit-tested on all CI platforms.
#[cfg_attr(not(any(target_os = "windows", test)), allow(dead_code))]
pub(crate) fn discover_windows_shell_history_sources(
    appdata: Option<&std::path::Path>,
    home: Option<&std::path::Path>,
) -> Vec<crate::shell_history::HistorySource> {
    const MAX_PSREADLINE_SCAN_ENTRIES: usize = 32;

    let mut candidates = Vec::new();
    let mut seen = std::collections::HashSet::new();

    if let Some(appdata_dir) = appdata {
        let psreadline_dir = appdata_dir
            .join("Microsoft")
            .join("Windows")
            .join("PowerShell")
            .join("PSReadLine");

        // Prefer the standard PowerShell console host history first.
        push_history_candidate(
            &mut candidates,
            &mut seen,
            psreadline_dir.join("ConsoleHost_history.txt"),
            crate::shell_history::HistoryFormat::PowerShell,
        );

        // Non-recursively list any other host-specific *_history.txt files (e.g. VS Code host).
        if let Ok(read_dir) = std::fs::read_dir(&psreadline_dir) {
            let mut extra_paths: Vec<std::path::PathBuf> = read_dir
                .take(MAX_PSREADLINE_SCAN_ENTRIES)
                .flatten()
                .map(|entry| entry.path())
                .filter(|path| {
                    path.file_name()
                        .and_then(std::ffi::OsStr::to_str)
                        .is_some_and(|name| name.to_ascii_lowercase().ends_with("_history.txt"))
                })
                .collect();
            extra_paths.sort();
            for path in extra_paths {
                push_history_candidate(
                    &mut candidates,
                    &mut seen,
                    path,
                    crate::shell_history::HistoryFormat::PowerShell,
                );
            }
        }
    }

    if let Some(home_dir) = home {
        // Git Bash on Windows stores history in %USERPROFILE%\.bash_history.
        push_history_candidate(
            &mut candidates,
            &mut seen,
            home_dir.join(".bash_history"),
            crate::shell_history::HistoryFormat::Bash,
        );
    }

    candidates
}

#[cfg_attr(not(any(target_os = "windows", test)), allow(dead_code))]
fn push_history_candidate(
    candidates: &mut Vec<crate::shell_history::HistorySource>,
    seen: &mut std::collections::HashSet<std::path::PathBuf>,
    path: std::path::PathBuf,
    format: crate::shell_history::HistoryFormat,
) {
    if !seen.insert(path.clone()) {
        return;
    }
    let Ok(metadata) = std::fs::metadata(&path) else {
        return;
    };
    if !metadata.is_file() {
        return;
    }
    candidates.push(crate::shell_history::HistorySource {
        path,
        format,
        size_bytes: metadata.len(),
    });
}

/// Native shell path quoting style for the current operating system.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
#[allow(dead_code)]
pub(crate) enum ShellPathStyle {
    /// POSIX `sh`/`zsh`/`bash` single-quoted path (`'...'`, escaping `'` as `'\''`).
    Posix,
    /// Windows `cmd` / PowerShell double-quoted path (`"..."`).
    Windows,
}

/// Default shell path quoting style for the current operating system.
#[cfg(target_os = "windows")]
pub(crate) const DEFAULT_SHELL_PATH_STYLE: ShellPathStyle = ShellPathStyle::Windows;
#[cfg(not(target_os = "windows"))]
pub(crate) const DEFAULT_SHELL_PATH_STYLE: ShellPathStyle = ShellPathStyle::Posix;

#[cfg(any(target_os = "windows", test))]
fn strip_prefix_case_insensitive(
    path: &std::path::Path,
    base: &std::path::Path,
) -> Option<std::path::PathBuf> {
    if let Ok(rel) = path.strip_prefix(base) {
        return Some(rel.to_path_buf());
    }
    let mut path_components = path.components();
    for base_comp in base.components() {
        let path_comp = path_components.next()?;
        let base_str = base_comp.as_os_str().to_str()?;
        let path_str = path_comp.as_os_str().to_str()?;
        if !path_str.eq_ignore_ascii_case(base_str) {
            return None;
        }
    }
    Some(path_components.as_path().to_path_buf())
}

/// Remaps a `%LOCALAPPDATA%\...` path into its MSIX virtualized
/// `%LOCALAPPDATA%\Packages\<PackageFamilyName>\LocalCache\Local\...` location.
#[cfg(any(target_os = "windows", test))]
#[must_use]
pub(crate) fn remap_msix_local_app_data_path(
    path: &std::path::Path,
    local_app_data: &std::path::Path,
    package_family_name: &str,
) -> std::path::PathBuf {
    if package_family_name.is_empty() {
        return path.to_path_buf();
    }
    let Some(rel) = strip_prefix_case_insensitive(path, local_app_data) else {
        return path.to_path_buf();
    };
    // Avoid double-remapping if the caller already passed a path inside `Packages\...`.
    if rel
        .components()
        .next()
        .and_then(|c| c.as_os_str().to_str())
        .is_some_and(|first| first.eq_ignore_ascii_case("Packages"))
    {
        return path.to_path_buf();
    }
    let mut out = local_app_data
        .join("Packages")
        .join(package_family_name)
        .join("LocalCache")
        .join("Local");
    if !rel.as_os_str().is_empty() {
        out.push(rel);
    }
    out
}

/// Resolves an application path to the real user-visible location on disk.
///
/// On Windows MSIX (Microsoft Store) installs, writes under `%LOCALAPPDATA%`
/// are transparently virtualized by Windows into
/// `%LOCALAPPDATA%\Packages\<PackageFamilyName>\LocalCache\Local\...`.
/// Unpackaged Windows builds, macOS, and Linux return `path` unchanged.
#[must_use]
pub(crate) fn resolve_user_visible_path(path: &std::path::Path) -> std::path::PathBuf {
    #[cfg(target_os = "windows")]
    {
        if let (Some(local_app_data), Some(pfn)) = (
            dirs::data_local_dir(),
            super::windows::current_package_family_name(),
        ) {
            return remap_msix_local_app_data_path(path, &local_app_data, pfn);
        }
    }
    path.to_path_buf()
}

/// Opens an existing local directory in the OS file manager (Finder, File Explorer, or `xdg-open`).
///
/// Refuses non-directory paths so this helper can never execute arbitrary files.
pub(crate) fn open_directory(path: &std::path::Path) -> Result<(), String> {
    let target = resolve_user_visible_path(path);
    if !path.is_dir() && !target.is_dir() {
        return Err(format!("Directory does not exist: {}", target.display()));
    }

    #[cfg(target_os = "macos")]
    let mut cmd = {
        let mut c = std::process::Command::new("open");
        c.arg(&target);
        c
    };

    #[cfg(target_os = "windows")]
    let mut cmd = {
        let mut c = std::process::Command::new("explorer");
        c.arg(&target);
        c
    };

    #[cfg(all(unix, not(target_os = "macos")))]
    let mut cmd = {
        let mut c = std::process::Command::new("xdg-open");
        c.arg(&target);
        c
    };

    #[cfg(not(any(unix, target_os = "windows")))]
    {
        return Err("Opening folders is not supported on this platform".to_string());
    }

    #[cfg(any(unix, target_os = "windows"))]
    cmd.spawn()
        .map(|_| ())
        .map_err(|e| format!("Failed to open folder: {e}"))
}
