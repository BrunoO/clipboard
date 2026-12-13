//! Platform-neutral canonical file-reference list parsing, validation, and serialization.
//!
//! Stores copied filesystem references as a versioned JSON payload of canonical `file://` URLs
//! without probing the filesystem or reading file contents.

use serde::{Deserialize, Serialize};
use url::Url;

/// Maximum number of file references accepted per clipboard operation.
pub(crate) const MAX_FILE_REFS: usize = 1024;

/// Maximum serialized UTF-8 byte size for a stored file-reference list (1 MiB).
pub(crate) const MAX_SERIALIZED_BYTES: usize = 1024 * 1024;

const SERIALIZATION_VERSION: u8 = 1;

/// A single validated file or folder reference decoded from a stored file list.
#[derive(Debug, Clone, PartialEq, Eq)]
pub(crate) struct FileRef {
    pub(crate) url: String,
    pub(crate) display_name: String,
    pub(crate) is_dir_hint: bool,
}

#[derive(Debug, Clone, PartialEq, Eq)]
pub(crate) enum FileListError {
    Empty,
    TooManyReferences,
    PayloadTooLarge,
    InvalidUrl,
    #[allow(
        dead_code,
        reason = "used by Windows platform backend and cross-platform unit tests"
    )]
    InvalidPath,
}

impl std::fmt::Display for FileListError {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        match self {
            Self::Empty => f.write_str("file reference list is empty"),
            Self::TooManyReferences => {
                write!(f, "file reference list exceeds {MAX_FILE_REFS} items")
            }
            Self::PayloadTooLarge => {
                write!(
                    f,
                    "file reference list exceeds {MAX_SERIALIZED_BYTES} bytes"
                )
            }
            Self::InvalidUrl => f.write_str("invalid or unsupported file URL"),
            Self::InvalidPath => f.write_str("invalid filesystem path"),
        }
    }
}

impl std::error::Error for FileListError {}

#[derive(Debug, Serialize, Deserialize)]
struct SerializedFileListV1 {
    v: u8,
    files: Vec<String>,
}

/// Validates and canonicalizes a single `file://` URL string without touching the filesystem.
pub(crate) fn normalize_file_url(raw: &str) -> Result<String, FileListError> {
    let trimmed = raw.trim();
    if trimmed.is_empty() || trimmed.contains('\0') {
        return Err(FileListError::InvalidUrl);
    }
    let parsed = Url::parse(trimmed).map_err(|_| FileListError::InvalidUrl)?;
    if parsed.scheme() != "file" || parsed.query().is_some() || parsed.fragment().is_some() {
        return Err(FileListError::InvalidUrl);
    }
    let path = parsed.path();
    if path.is_empty() || !path.starts_with('/') {
        return Err(FileListError::InvalidUrl);
    }
    if contains_encoded_nul(path) {
        return Err(FileListError::InvalidUrl);
    }
    Ok(parsed.into())
}

fn contains_encoded_nul(s: &str) -> bool {
    let bytes = s.as_bytes();
    bytes
        .windows(3)
        .any(|w| w[0] == b'%' && w[1] == b'0' && w[2] == b'0')
}

/// Validates an ordered list of `file://` URLs (preserving order and duplicates) and encodes it
/// into the versioned JSON storage format. Rejects the entire list if any entry is invalid or
/// if either the count or byte-size limit is exceeded.
pub(crate) fn serialize_file_urls(urls: &[String]) -> Result<String, FileListError> {
    if urls.is_empty() {
        return Err(FileListError::Empty);
    }
    if urls.len() > MAX_FILE_REFS {
        return Err(FileListError::TooManyReferences);
    }

    let mut normalized = Vec::with_capacity(urls.len());
    let mut approx_bytes: usize = 32;
    for raw in urls {
        let canonical = normalize_file_url(raw)?;
        approx_bytes = approx_bytes.saturating_add(canonical.len() + 3);
        if approx_bytes > MAX_SERIALIZED_BYTES {
            return Err(FileListError::PayloadTooLarge);
        }
        normalized.push(canonical);
    }

    let payload = SerializedFileListV1 {
        v: SERIALIZATION_VERSION,
        files: normalized,
    };
    let json = serde_json::to_string(&payload).map_err(|_| FileListError::InvalidUrl)?;
    if json.len() > MAX_SERIALIZED_BYTES {
        return Err(FileListError::PayloadTooLarge);
    }
    Ok(json)
}

/// Parses a stored file-list JSON payload into validated [`FileRef`] entries for display/replay.
#[must_use]
pub(crate) fn parse_file_list(serialized: &str) -> Option<Vec<FileRef>> {
    if serialized.len() > MAX_SERIALIZED_BYTES {
        return None;
    }
    let payload: SerializedFileListV1 = serde_json::from_str(serialized).ok()?;
    if payload.v != SERIALIZATION_VERSION
        || payload.files.is_empty()
        || payload.files.len() > MAX_FILE_REFS
    {
        return None;
    }

    let mut out = Vec::with_capacity(payload.files.len());
    for raw in payload.files {
        let canonical = normalize_file_url(&raw).ok()?;
        let (display_name, is_dir_hint) = extract_display_meta(&canonical);
        out.push(FileRef {
            url: canonical,
            display_name,
            is_dir_hint,
        });
    }
    Some(out)
}

/// Extracts only the validated canonical `file://` URLs from a stored file-list payload.
#[must_use]
pub(crate) fn parse_file_urls(serialized: &str) -> Option<Vec<String>> {
    parse_file_list(serialized).map(|refs| refs.into_iter().map(|r| r.url).collect())
}

/// Formats a user-facing confirmation toast for replaying file references.
#[must_use]
pub(crate) fn format_copy_toast(count: usize) -> String {
    let tr = &crate::i18n::current().toasts;
    if count == 1 {
        tr.copied_files_one.clone()
    } else {
        crate::i18n::fmt1(&tr.copied_files_plural, count)
    }
}

fn extract_display_meta(canonical_url: &str) -> (String, bool) {
    let Ok(parsed) = Url::parse(canonical_url) else {
        return ("file".to_string(), false);
    };
    let path = parsed.path();
    let is_dir_hint = path.len() > 1 && path.ends_with('/');

    let last_segment = path
        .split('/')
        .rev()
        .find(|seg| !seg.is_empty())
        .map(percent_decode_utf8);

    match last_segment {
        Some(name) if !name.is_empty() => (name, is_dir_hint),
        _ => ("/".to_string(), true),
    }
}

fn percent_decode_utf8(segment: &str) -> String {
    let bytes = segment.as_bytes();
    let mut decoded = Vec::with_capacity(bytes.len());
    let mut i = 0;
    while i < bytes.len() {
        if bytes[i] == b'%' && i + 2 < bytes.len() {
            if let (Some(hi), Some(lo)) = (hex_val(bytes[i + 1]), hex_val(bytes[i + 2])) {
                decoded.push((hi << 4) | lo);
                i += 3;
                continue;
            }
        }
        decoded.push(bytes[i]);
        i += 1;
    }
    String::from_utf8_lossy(&decoded).into_owned()
}

const fn hex_val(b: u8) -> Option<u8> {
    match b {
        b'0'..=b'9' => Some(b - b'0'),
        b'a'..=b'f' => Some(b - b'a' + 10),
        b'A'..=b'F' => Some(b - b'A' + 10),
        _ => None,
    }
}

/// Percent-encodes a single filesystem path segment for inclusion in a `file://` URL.
#[allow(
    dead_code,
    reason = "used by Windows platform backend and cross-platform unit tests"
)]
fn percent_encode_segment(segment: &str, out: &mut String) {
    const HEX: &[u8; 16] = b"0123456789ABCDEF";
    for &b in segment.as_bytes() {
        if b.is_ascii_alphanumeric() || matches!(b, b'-' | b'.' | b'_' | b'~') {
            out.push(char::from(b));
        } else {
            out.push('%');
            out.push(char::from(HEX[(b >> 4) as usize]));
            out.push(char::from(HEX[(b & 0x0F) as usize]));
        }
    }
}

/// Converts a Windows absolute path (drive-letter, UNC, or `\\?\` extended-length) into a
/// canonical `file://` URL purely via string parsing (zero filesystem I/O).
#[allow(
    dead_code,
    reason = "used by Windows platform backend and cross-platform unit tests"
)]
pub(crate) fn windows_path_to_file_url(raw_path: &str) -> Result<String, FileListError> {
    if raw_path.is_empty() || raw_path.contains('\0') {
        return Err(FileListError::InvalidPath);
    }

    let path = if let Some(rest) = raw_path.strip_prefix(r"\\?\UNC\") {
        return unc_to_file_url(rest);
    } else if let Some(rest) = raw_path.strip_prefix(r"\\?\") {
        rest
    } else if let Some(rest) = raw_path.strip_prefix(r"\\") {
        return unc_to_file_url(rest);
    } else {
        raw_path
    };

    let bytes = path.as_bytes();
    if bytes.len() < 3
        || !bytes[0].is_ascii_alphabetic()
        || bytes[1] != b':'
        || (bytes[2] != b'\\' && bytes[2] != b'/')
    {
        return Err(FileListError::InvalidPath);
    }

    let drive = char::from(bytes[0].to_ascii_uppercase());
    let rest = &path[3..];
    let trailing_sep = rest.ends_with('\\') || rest.ends_with('/');

    let mut url_str = String::with_capacity(path.len() + 16);
    url_str.push_str("file:///");
    url_str.push(drive);
    url_str.push(':');

    let mut has_segments = false;
    for seg in rest.split(['\\', '/']).filter(|s| !s.is_empty()) {
        url_str.push('/');
        percent_encode_segment(seg, &mut url_str);
        has_segments = true;
    }
    if !has_segments || trailing_sep {
        url_str.push('/');
    }

    normalize_file_url(&url_str)
}

#[allow(
    dead_code,
    reason = "used by Windows platform backend and cross-platform unit tests"
)]
fn unc_to_file_url(rest: &str) -> Result<String, FileListError> {
    let mut parts = rest.split(['\\', '/']);
    let host = parts
        .next()
        .filter(|s| !s.is_empty())
        .ok_or(FileListError::InvalidPath)?;
    if host.contains(':') || host.contains('@') || host.contains(' ') {
        return Err(FileListError::InvalidPath);
    }
    let trailing_sep = rest.ends_with('\\') || rest.ends_with('/');

    let mut url_str = String::with_capacity(rest.len() + 16);
    url_str.push_str("file://");
    url_str.push_str(host);

    let mut has_segments = false;
    for seg in parts.filter(|s| !s.is_empty()) {
        url_str.push('/');
        percent_encode_segment(seg, &mut url_str);
        has_segments = true;
    }
    if !has_segments {
        return Err(FileListError::InvalidPath);
    }
    if trailing_sep {
        url_str.push('/');
    }

    normalize_file_url(&url_str)
}

/// Converts a canonical `file://` URL back into a Windows path (drive-letter or UNC) purely via
/// string parsing (zero filesystem I/O).
#[allow(
    dead_code,
    reason = "used by Windows platform backend and cross-platform unit tests"
)]
pub(crate) fn file_url_to_windows_path(raw_url: &str) -> Result<String, FileListError> {
    let canonical = normalize_file_url(raw_url)?;
    let parsed = Url::parse(&canonical).map_err(|_| FileListError::InvalidUrl)?;

    let segments: Vec<String> = parsed
        .path()
        .split('/')
        .filter(|s| !s.is_empty())
        .map(percent_decode_utf8)
        .collect();

    if let Some(host) = parsed
        .host_str()
        .filter(|h| !h.is_empty() && !h.eq_ignore_ascii_case("localhost"))
    {
        if segments.is_empty() {
            return Err(FileListError::InvalidPath);
        }
        let mut out = format!(r"\\{host}");
        for seg in segments {
            if seg.contains('\0') {
                return Err(FileListError::InvalidPath);
            }
            out.push('\\');
            out.push_str(&seg);
        }
        return Ok(out);
    }

    let first = segments.first().ok_or(FileListError::InvalidPath)?;
    let fb = first.as_bytes();
    if fb.len() != 2 || !fb[0].is_ascii_alphabetic() || fb[1] != b':' {
        return Err(FileListError::InvalidPath);
    }

    let mut out = format!("{}:", char::from(fb[0].to_ascii_uppercase()));
    if segments.len() == 1 {
        out.push('\\');
        return Ok(out);
    }
    for seg in &segments[1..] {
        if seg.contains('\0') {
            return Err(FileListError::InvalidPath);
        }
        out.push('\\');
        out.push_str(seg);
    }
    Ok(out)
}

/// Builds a Win32 `CF_HDROP` payload (`DROPFILES` 20-byte header with `fWide = 1`, followed by
/// UTF-16LE NUL-terminated paths and a final terminating NUL).
#[allow(
    dead_code,
    reason = "used by Windows platform backend and cross-platform unit tests"
)]
pub(crate) fn build_windows_cf_hdrop_bytes(paths: &[String]) -> Result<Vec<u8>, FileListError> {
    const DROPFILES_HEADER_BYTES: usize = 20;

    if paths.is_empty() {
        return Err(FileListError::Empty);
    }
    if paths.len() > MAX_FILE_REFS {
        return Err(FileListError::TooManyReferences);
    }

    // Win32 DROPFILES layout (20 bytes):
    //   pFiles: u32 = 20
    //   pt.x:   i32 = 0
    //   pt.y:   i32 = 0
    //   fNC:    i32 = 0
    //   fWide:  i32 = 1 (UTF-16)
    let mut buf = Vec::with_capacity(DROPFILES_HEADER_BYTES + paths.len() * 64);
    buf.extend_from_slice(&20u32.to_ne_bytes());
    buf.extend_from_slice(&0i32.to_ne_bytes());
    buf.extend_from_slice(&0i32.to_ne_bytes());
    buf.extend_from_slice(&0i32.to_ne_bytes());
    buf.extend_from_slice(&1i32.to_ne_bytes());

    for path in paths {
        if path.is_empty() || path.contains('\0') {
            return Err(FileListError::InvalidPath);
        }
        for unit in path.encode_utf16() {
            buf.extend_from_slice(&unit.to_ne_bytes());
        }
        buf.extend_from_slice(&0u16.to_ne_bytes());
        if buf.len() > MAX_SERIALIZED_BYTES * 2 {
            return Err(FileListError::PayloadTooLarge);
        }
    }
    // Final double-NUL terminator
    buf.extend_from_slice(&0u16.to_ne_bytes());
    Ok(buf)
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn serialize_and_parse_preserves_order_duplicates_and_dir_hint() {
        let urls = vec![
            "file:///Users/alice/Documents/report%20final.pdf".to_string(),
            "file:///Users/alice/Projects/app/".to_string(),
            "file:///Users/alice/Documents/report%20final.pdf".to_string(),
        ];

        let serialized = serialize_file_urls(&urls).expect("valid file URL list should serialize");
        let parsed = parse_file_list(&serialized).expect("serialized file list should parse");

        assert_eq!(parsed.len(), 3);
        assert_eq!(parsed[0].display_name, "report final.pdf");
        assert!(!parsed[0].is_dir_hint);
        assert_eq!(parsed[1].display_name, "app");
        assert!(parsed[1].is_dir_hint);
        assert_eq!(parsed[2].url, parsed[0].url);
    }

    #[test]
    fn rejects_non_file_schemes_malformed_urls_and_nul_bytes() {
        for bad in [
            "https://example.com/file.txt",
            "ftp://example.com/a.zip",
            "not-a-url",
            "file:///tmp/a?query=1",
            "file:///tmp/a#frag",
            "file:///tmp/bad%00name.txt",
            "file:///tmp/bad\0name.txt",
            "",
        ] {
            assert!(
                normalize_file_url(bad).is_err(),
                "expected `{bad}` to be rejected"
            );
        }

        // One bad item in a list rejects the entire list (never partial).
        let mixed = vec![
            "file:///Users/alice/ok.txt".to_string(),
            "https://example.com/not-a-file".to_string(),
        ];
        assert_eq!(serialize_file_urls(&mixed), Err(FileListError::InvalidUrl));
    }

    #[test]
    fn enforces_max_reference_count_and_max_byte_size_limits() {
        let too_many: Vec<String> = (0..=MAX_FILE_REFS)
            .map(|i| format!("file:///tmp/file_{i}.txt"))
            .collect();
        assert_eq!(
            serialize_file_urls(&too_many),
            Err(FileListError::TooManyReferences)
        );

        let long_segment = "a".repeat(2048);
        let too_large: Vec<String> = (0..600)
            .map(|i| format!("file:///tmp/{i}_{long_segment}.txt"))
            .collect();
        assert_eq!(
            serialize_file_urls(&too_large),
            Err(FileListError::PayloadTooLarge)
        );
    }

    #[test]
    fn windows_path_url_roundtrip_handles_drive_unc_extended_and_special_chars() {
        let cases = [
            (
                r"C:\Users\Alice\My Docs\report #1 (final).pdf",
                "file:///C:/Users/Alice/My%20Docs/report%20%231%20%28final%29.pdf",
                r"C:\Users\Alice\My Docs\report #1 (final).pdf",
            ),
            (
                r"\\?\D:\Projects\café\notes.md",
                "file:///D:/Projects/caf%C3%A9/notes.md",
                r"D:\Projects\café\notes.md",
            ),
            (
                r"\\fileserver\shared\team\spec.docx",
                "file://fileserver/shared/team/spec.docx",
                r"\\fileserver\shared\team\spec.docx",
            ),
            (
                r"\\?\UNC\fileserver\shared\a b.txt",
                "file://fileserver/shared/a%20b.txt",
                r"\\fileserver\shared\a b.txt",
            ),
        ];

        for (input, expected_url, expected_roundtrip) in cases {
            let url = windows_path_to_file_url(input).expect("valid Windows path");
            assert_eq!(url, expected_url);
            let roundtrip = file_url_to_windows_path(&url).expect("valid Windows file URL");
            assert_eq!(roundtrip, expected_roundtrip);
        }

        assert!(windows_path_to_file_url("relative\\path.txt").is_err());
        assert!(windows_path_to_file_url("").is_err());
    }

    #[test]
    fn build_windows_cf_hdrop_bytes_encodes_dropfiles_header_and_double_nul() {
        let paths = vec![r"C:\a.txt".to_string(), r"D:\b c.txt".to_string()];
        let bytes = build_windows_cf_hdrop_bytes(&paths).expect("valid CF_HDROP buffer");

        // Header: pFiles = 20, pt = (0, 0), fNC = 0, fWide = 1
        assert_eq!(&bytes[0..4], &20u32.to_ne_bytes());
        assert_eq!(&bytes[16..20], &1i32.to_ne_bytes());

        // Decode UTF-16LE payload after 20-byte header
        let units: Vec<u16> = bytes[20..]
            .as_chunks::<2>()
            .0
            .iter()
            .map(|&c| u16::from_ne_bytes(c))
            .collect();
        let decoded: Vec<String> = units
            .split(|&u| u == 0)
            .filter(|slice| !slice.is_empty())
            .map(|slice| String::from_utf16(slice).expect("valid UTF-16"))
            .collect();
        assert_eq!(decoded, paths);
        // Must end with double-NUL (entry NUL + final NUL)
        assert!(units.ends_with(&[0, 0]));
    }
}
