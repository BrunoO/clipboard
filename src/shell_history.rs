//! Safe, bounded parsers for importable shell history files.

use std::collections::HashMap;
use std::hash::{DefaultHasher, Hash, Hasher};
use std::io::Read;
use std::path::{Path, PathBuf};
use zeroize::Zeroizing;

pub(crate) const MAX_HISTORY_FILE_BYTES: u64 = 8 * 1024 * 1024;
pub(crate) const MAX_PARSED_COMMANDS: usize = 20_000;
pub(crate) const MAX_COMMAND_BYTES: usize = 64 * 1024;
pub(crate) const MAX_IMPORT_COMMANDS: usize = 500;

#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash, Default)]
pub(crate) enum HistoryFormat {
    Bash,
    #[default]
    Zsh,
    PowerShell,
}

impl HistoryFormat {
    pub(crate) const ALL: [Self; 3] = [Self::Zsh, Self::Bash, Self::PowerShell];

    #[must_use]
    pub(crate) const fn display_name(self) -> &'static str {
        match self {
            Self::Bash => "Bash",
            Self::Zsh => "Zsh",
            Self::PowerShell => "PowerShell",
        }
    }

    #[must_use]
    pub(crate) fn inferred_from_path(path: &Path) -> Self {
        let name = path
            .file_name()
            .and_then(std::ffi::OsStr::to_str)
            .unwrap_or_default()
            .to_ascii_lowercase();
        if name.ends_with("_history.txt")
            || name.contains("psreadline")
            || name.contains("powershell")
        {
            Self::PowerShell
        } else if name.contains("bash") {
            Self::Bash
        } else {
            Self::Zsh
        }
    }
}

#[derive(Debug, Clone)]
pub(crate) struct HistorySource {
    pub(crate) path: PathBuf,
    pub(crate) format: HistoryFormat,
    pub(crate) size_bytes: u64,
}

pub(crate) struct HistoryCommand {
    pub(crate) command: Zeroizing<String>,
    pub(crate) timestamp: Option<i64>,
    pub(crate) occurrences: usize,
    pub(crate) source_order: usize,
    pub(crate) potentially_sensitive: bool,
}

impl HistoryCommand {
    /// Heuristic filter that hides short, single-token shell noise (such as `ls`, `pwd`, `cd ..`,
    /// or `git status`) so reusable multi-argument or multiline commands surface first.
    #[must_use]
    pub(crate) fn is_useful(&self) -> bool {
        let trimmed = self.command.trim();
        trimmed.contains('\n') || (trimmed.len() >= 18 && trimmed.contains(' '))
    }
}

pub(crate) struct ParsedHistory {
    pub(crate) commands: Vec<HistoryCommand>,
    pub(crate) skipped_invalid_encoding: usize,
}

#[derive(Debug)]
pub(crate) enum HistoryImportError {
    Io,
    FileTooLarge,
    TooManyCommands,
    CommandTooLarge,
    InvalidCommand,
}

impl std::fmt::Display for HistoryImportError {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        match self {
            Self::Io => write!(f, "Could not read the selected history file."),
            Self::FileTooLarge => write!(
                f,
                "The selected history file exceeds the 8 MiB import limit."
            ),
            Self::TooManyCommands => write!(
                f,
                "The selected file contains more than 20,000 commands. Choose a smaller history file."
            ),
            Self::CommandTooLarge => write!(
                f,
                "A history entry exceeds the 64 KiB command limit. No commands were imported."
            ),
            Self::InvalidCommand => write!(
                f,
                "The selected history file contains an invalid command entry. No commands were imported."
            ),
        }
    }
}

impl std::error::Error for HistoryImportError {}

/// Decodes Zsh's metafication encoding (`0x83` followed by `byte ^ 0x20`) back into raw UTF-8
/// bytes so non-ASCII paths and characters in `.zsh_history` are preserved instead of being
/// treated as invalid UTF-8.
fn unmetafy_zsh_bytes(raw: &[u8]) -> Zeroizing<Vec<u8>> {
    let mut out = Zeroizing::new(Vec::with_capacity(raw.len()));
    let mut idx = 0;
    while idx < raw.len() {
        if raw[idx] == 0x83 && idx + 1 < raw.len() {
            out.push(raw[idx + 1] ^ 0x20);
            idx += 2;
        } else {
            out.push(raw[idx]);
            idx += 1;
        }
    }
    out
}

/// Reads and parses a bounded history file without invoking a shell or logging its contents.
pub(crate) fn parse_history_file(
    path: &Path,
    format: HistoryFormat,
) -> Result<ParsedHistory, HistoryImportError> {
    let metadata = std::fs::metadata(path).map_err(|_| HistoryImportError::Io)?;
    if !metadata.is_file() {
        return Err(HistoryImportError::Io);
    }
    if metadata.len() > MAX_HISTORY_FILE_BYTES {
        return Err(HistoryImportError::FileTooLarge);
    }

    let file = std::fs::File::open(path).map_err(|_| HistoryImportError::Io)?;
    if !file
        .metadata()
        .map_err(|_| HistoryImportError::Io)?
        .is_file()
    {
        return Err(HistoryImportError::Io);
    }
    let mut bytes = Zeroizing::new(Vec::new());
    file.take(MAX_HISTORY_FILE_BYTES + 1)
        .read_to_end(&mut bytes)
        .map_err(|_| HistoryImportError::Io)?;
    if u64::try_from(bytes.len()).map_err(|_| HistoryImportError::FileTooLarge)?
        > MAX_HISTORY_FILE_BYTES
    {
        return Err(HistoryImportError::FileTooLarge);
    }

    let decoded_bytes = match format {
        HistoryFormat::Zsh => unmetafy_zsh_bytes(&bytes),
        HistoryFormat::Bash | HistoryFormat::PowerShell => bytes,
    };
    let text = Zeroizing::new(String::from_utf8_lossy(&decoded_bytes).into_owned());
    let mut parsed = match format {
        HistoryFormat::Bash => parse_bash(text.as_str())?,
        HistoryFormat::Zsh => parse_zsh(text.as_str())?,
        HistoryFormat::PowerShell => parse_powershell(text.as_str())?,
    };
    parsed.commands = collapse_duplicates(parsed.commands);
    Ok(parsed)
}

/// Parses `PSReadLine` history (`ConsoleHost_history.txt` and other `*_history.txt` files).
///
/// Strips an optional leading UTF-8 BOM, normalizes `\r\n`, and joins multiline commands encoded
/// with `PSReadLine`'s trailing unescaped backtick (`` ` ``) line-continuation marker.
fn parse_powershell(text: &str) -> Result<ParsedHistory, HistoryImportError> {
    let text = text.strip_prefix('\u{feff}').unwrap_or(text);
    let mut result = Vec::new();
    let mut skipped_invalid_encoding = 0;
    let mut current_command: Zeroizing<String> = Zeroizing::default();
    let mut source_order = 0;

    for line in text.split_terminator('\n') {
        let line = line.strip_suffix('\r').unwrap_or(line);
        if line.trim().is_empty() && current_command.is_empty() {
            continue;
        }
        let is_continued = has_unescaped_trailing_backtick(line);
        let segment = if is_continued {
            line.strip_suffix('`').unwrap_or(line)
        } else {
            line
        };
        append_line(&mut current_command, segment)?;
        if !is_continued {
            push_command(
                &mut result,
                std::mem::take(&mut current_command),
                None,
                source_order,
                &mut skipped_invalid_encoding,
            )?;
            source_order += 1;
        }
    }

    if !current_command.is_empty() {
        push_command(
            &mut result,
            current_command,
            None,
            source_order,
            &mut skipped_invalid_encoding,
        )?;
    }

    Ok(ParsedHistory {
        commands: result,
        skipped_invalid_encoding,
    })
}

fn has_unescaped_trailing_backtick(line: &str) -> bool {
    line.bytes().rev().take_while(|byte| *byte == b'`').count() % 2 == 1
}

fn parse_bash(text: &str) -> Result<ParsedHistory, HistoryImportError> {
    let mut result = Vec::new();
    let mut skipped_invalid_encoding = 0;
    let mut current_timestamp = None;
    let mut current_command: Zeroizing<String> = Zeroizing::default();
    let mut source_order = 0;

    for line in text.split_terminator('\n') {
        let line = line.strip_suffix('\r').unwrap_or(line);
        if let Some(timestamp) = bash_timestamp(line) {
            let previous_len = result.len();
            push_command(
                &mut result,
                std::mem::take(&mut current_command),
                current_timestamp.take(),
                source_order,
                &mut skipped_invalid_encoding,
            )?;
            source_order += usize::from(result.len() > previous_len);
            current_timestamp = Some(timestamp);
        } else if current_timestamp.is_some() {
            append_line(&mut current_command, line)?;
        } else if !line.trim().is_empty() {
            push_command(
                &mut result,
                Zeroizing::new(line.to_string()),
                None,
                source_order,
                &mut skipped_invalid_encoding,
            )?;
            source_order += 1;
        }
    }

    if current_timestamp.is_some() {
        push_command(
            &mut result,
            current_command,
            current_timestamp,
            source_order,
            &mut skipped_invalid_encoding,
        )?;
    }
    Ok(ParsedHistory {
        commands: result,
        skipped_invalid_encoding,
    })
}

fn bash_timestamp(line: &str) -> Option<i64> {
    let digits = line.strip_prefix('#')?;
    if digits.is_empty() || !digits.bytes().all(|byte| byte.is_ascii_digit()) {
        return None;
    }
    digits.parse().ok()
}

fn parse_zsh(text: &str) -> Result<ParsedHistory, HistoryImportError> {
    let lines: Vec<&str> = text
        .split_terminator('\n')
        .map(|line| line.strip_suffix('\r').unwrap_or(line))
        .collect();
    if lines.iter().any(|line| zsh_extended_entry(line).is_some()) {
        return parse_zsh_extended(&lines);
    }

    let mut result = Vec::new();
    let mut skipped_invalid_encoding = 0;
    let mut current_command: Zeroizing<String> = Zeroizing::default();
    let mut source_order = 0;

    for line in lines {
        if line.trim().is_empty() && current_command.is_empty() {
            continue;
        }
        append_line(&mut current_command, line)?;
        if !has_unescaped_trailing_backslash(line) {
            push_command(
                &mut result,
                std::mem::take(&mut current_command),
                None,
                source_order,
                &mut skipped_invalid_encoding,
            )?;
            source_order += 1;
        }
    }

    if !current_command.is_empty() {
        push_command(
            &mut result,
            current_command,
            None,
            source_order,
            &mut skipped_invalid_encoding,
        )?;
    }
    Ok(ParsedHistory {
        commands: result,
        skipped_invalid_encoding,
    })
}

fn parse_zsh_extended(lines: &[&str]) -> Result<ParsedHistory, HistoryImportError> {
    let mut result = Vec::new();
    let mut skipped_invalid_encoding = 0;
    let mut current_command: Option<Zeroizing<String>> = None;
    let mut current_timestamp = None;
    let mut source_order = 0;

    for line in lines {
        if let Some((timestamp, command)) = zsh_extended_entry(line) {
            if let Some(previous) = current_command.take() {
                push_command(
                    &mut result,
                    previous,
                    current_timestamp.take(),
                    source_order,
                    &mut skipped_invalid_encoding,
                )?;
                source_order += 1;
            }
            current_command = Some(Zeroizing::new(command.to_string()));
            current_timestamp = Some(timestamp);
        } else if let Some(command) = current_command.as_mut() {
            append_line(command, line)?;
        } else if !line.trim().is_empty() {
            push_command(
                &mut result,
                Zeroizing::new((*line).to_string()),
                None,
                source_order,
                &mut skipped_invalid_encoding,
            )?;
            source_order += 1;
        }
    }

    if let Some(command) = current_command {
        push_command(
            &mut result,
            command,
            current_timestamp,
            source_order,
            &mut skipped_invalid_encoding,
        )?;
    }
    Ok(ParsedHistory {
        commands: result,
        skipped_invalid_encoding,
    })
}

fn has_unescaped_trailing_backslash(line: &str) -> bool {
    line.bytes().rev().take_while(|byte| *byte == b'\\').count() % 2 == 1
}

fn zsh_extended_entry(line: &str) -> Option<(i64, &str)> {
    let remainder = line.strip_prefix(": ")?;
    let (timestamp, remainder) = remainder.split_once(':')?;
    if timestamp.is_empty() || !timestamp.bytes().all(|byte| byte.is_ascii_digit()) {
        return None;
    }
    let (duration, command) = remainder.split_once(';')?;
    if duration.is_empty() || !duration.bytes().all(|byte| byte.is_ascii_digit()) {
        return None;
    }
    Some((timestamp.parse().ok()?, command))
}

fn append_line(command: &mut Zeroizing<String>, line: &str) -> Result<(), HistoryImportError> {
    if !command.is_empty() {
        command.push('\n');
    }
    command.push_str(line);
    if command.len() > MAX_COMMAND_BYTES {
        return Err(HistoryImportError::CommandTooLarge);
    }
    if command.contains('\0') {
        return Err(HistoryImportError::InvalidCommand);
    }
    Ok(())
}

fn push_command(
    result: &mut Vec<HistoryCommand>,
    command: Zeroizing<String>,
    timestamp: Option<i64>,
    source_order: usize,
    skipped_invalid_encoding: &mut usize,
) -> Result<(), HistoryImportError> {
    if command.contains('\u{fffd}') {
        *skipped_invalid_encoding += 1;
        return Ok(());
    }
    if command.trim().is_empty() {
        return Ok(());
    }
    if command.contains('\0') {
        return Err(HistoryImportError::InvalidCommand);
    }
    if command.len() > MAX_COMMAND_BYTES {
        return Err(HistoryImportError::CommandTooLarge);
    }
    if result.len() >= MAX_PARSED_COMMANDS {
        return Err(HistoryImportError::TooManyCommands);
    }
    result.push(HistoryCommand {
        potentially_sensitive: crate::secret::is_likely_secret(command.as_str()),
        command,
        timestamp,
        occurrences: 1,
        source_order,
    });
    Ok(())
}

fn collapse_duplicates(commands: Vec<HistoryCommand>) -> Vec<HistoryCommand> {
    let mut result: Vec<HistoryCommand> = Vec::new();
    let mut indices: HashMap<u64, Vec<usize>> = HashMap::new();

    for command in commands {
        let mut hasher = DefaultHasher::new();
        command.command.as_str().hash(&mut hasher);
        let hash = hasher.finish();
        let duplicate_index = indices.get(&hash).and_then(|candidates| {
            candidates
                .iter()
                .copied()
                .find(|&index| result[index].command.as_str() == command.command.as_str())
        });

        if let Some(index) = duplicate_index {
            let existing: &mut HistoryCommand = &mut result[index];
            existing.occurrences += 1;
            existing.source_order = command.source_order;
            if command.timestamp.is_some() {
                existing.timestamp = command.timestamp;
            }
            existing.potentially_sensitive |= command.potentially_sensitive;
        } else {
            let index = result.len();
            indices.entry(hash).or_default().push(index);
            result.push(command);
        }
    }
    result.sort_by_key(|command| std::cmp::Reverse(command.source_order));
    result
}

#[cfg(test)]
mod tests {
    use super::{
        collapse_duplicates, parse_bash, parse_history_file, parse_zsh, HistoryFormat,
        HistoryImportError, MAX_HISTORY_FILE_BYTES,
    };

    #[test]
    fn bash_plain_history_keeps_newest_first_and_collapses_duplicates() {
        let parsed = parse_bash("pwd\ncargo test\npwd\n").unwrap();
        let collapsed = collapse_duplicates(parsed.commands);

        assert_eq!(collapsed.len(), 2);
        assert_eq!(collapsed[0].command.as_str(), "pwd");
        assert_eq!(collapsed[0].occurrences, 2);
        assert_eq!(collapsed[1].command.as_str(), "cargo test");
    }

    #[test]
    fn bash_timestamps_delimit_multiline_commands() {
        let parsed =
            parse_bash("#1700000000\nprintf '%s\\n' \\\nhello\n#1700000001\npwd\n").unwrap();

        assert_eq!(parsed.commands.len(), 2);
        assert_eq!(
            parsed.commands[0].command.as_str(),
            "printf '%s\\n' \\\nhello"
        );
        assert_eq!(parsed.commands[0].timestamp, Some(1_700_000_000));
        assert_eq!(parsed.commands[1].command.as_str(), "pwd");
        assert_eq!(parsed.commands[1].timestamp, Some(1_700_000_001));
    }

    #[test]
    fn zsh_extended_history_parses_timestamps_and_multiline_commands() {
        let parsed =
            parse_zsh(": 1700000000:2;printf '%s\\n' \\\nhello\n: 1700000001:0;pwd\n").unwrap();

        assert_eq!(parsed.commands.len(), 2);
        assert_eq!(
            parsed.commands[0].command.as_str(),
            "printf '%s\\n' \\\nhello"
        );
        assert_eq!(parsed.commands[0].timestamp, Some(1_700_000_000));
        assert_eq!(parsed.commands[1].command.as_str(), "pwd");
    }

    #[test]
    fn zsh_basic_history_parses_one_command_per_line() {
        let parsed = parse_zsh("git status\ncargo test\n").unwrap();

        assert_eq!(parsed.commands.len(), 2);
        assert_eq!(parsed.commands[0].command.as_str(), "git status");
    }

    #[test]
    fn parser_can_be_selected_from_a_history_filename() {
        assert_eq!(
            HistoryFormat::inferred_from_path(std::path::Path::new(".bash_history")),
            HistoryFormat::Bash
        );
        assert_eq!(
            HistoryFormat::inferred_from_path(std::path::Path::new(".zsh_history")),
            HistoryFormat::Zsh
        );
    }

    #[test]
    fn zsh_basic_history_joins_backslash_continuations_only() {
        let parsed = parse_zsh("printf '%s\\n' \\\nhello\npwd\n").unwrap();

        assert_eq!(parsed.commands.len(), 2);
        assert_eq!(
            parsed.commands[0].command.as_str(),
            "printf '%s\\n' \\\nhello"
        );
        assert_eq!(parsed.commands[1].command.as_str(), "pwd");
    }

    #[test]
    fn selected_file_is_read_only_and_invalid_utf8_entries_are_skipped() {
        let file = tempfile::NamedTempFile::new().unwrap();
        let contents = b"git status\n\xff\ncargo test\n";
        std::fs::write(file.path(), contents).unwrap();

        let parsed = parse_history_file(file.path(), HistoryFormat::Zsh).unwrap();
        assert_eq!(parsed.commands.len(), 2);
        assert_eq!(parsed.skipped_invalid_encoding, 1);
        assert_eq!(parsed.commands[0].command.as_str(), "cargo test");
        assert_eq!(parsed.commands[1].command.as_str(), "git status");
        assert_eq!(std::fs::read(file.path()).unwrap(), contents);
    }

    #[test]
    fn oversized_history_file_is_rejected_before_parsing() {
        let file = tempfile::NamedTempFile::new().unwrap();
        file.as_file().set_len(MAX_HISTORY_FILE_BYTES + 1).unwrap();

        assert!(matches!(
            parse_history_file(file.path(), HistoryFormat::Zsh),
            Err(HistoryImportError::FileTooLarge)
        ));
    }

    #[test]
    fn zsh_metafied_utf8_bytes_are_decoded_without_skipping() {
        // "café" in UTF-8 is [0x63, 0x61, 0x66, 0xc3, 0xa9];
        // Zsh metafies bytes in 0x83..=0x9f or special meta bytes, e.g. 0x83 + (0x83 ^ 0x20) = 0x83 0xa3
        // Let's encode "echo café\n" where 0xa9 is metafied as [0x83, 0xa9 ^ 0x20] = [0x83, 0x89].
        let file = tempfile::NamedTempFile::new().unwrap();
        let contents: &[u8] = &[
            b'e',
            b'c',
            b'h',
            b'o',
            b' ',
            b'c',
            b'a',
            b'f',
            0xc3,
            0x83,
            0xa9 ^ 0x20,
            b'\n',
        ];
        std::fs::write(file.path(), contents).unwrap();

        let parsed = parse_history_file(file.path(), HistoryFormat::Zsh).unwrap();
        assert_eq!(parsed.skipped_invalid_encoding, 0);
        assert_eq!(parsed.commands.len(), 1);
        assert_eq!(parsed.commands[0].command.as_str(), "echo café");
    }

    #[test]
    fn single_line_nul_byte_is_rejected_consistently() {
        assert!(matches!(
            parse_bash("echo a\0b\n"),
            Err(HistoryImportError::InvalidCommand)
        ));
    }

    #[test]
    fn useful_command_filter_hides_short_noise_and_keeps_reusable_commands() {
        let parsed = parse_zsh(
            "ls\npwd\ngit status\ndocker compose up -d --build\nprintf 'hi' \\\n  world\n",
        )
        .unwrap();
        let useful: Vec<&str> = parsed
            .commands
            .iter()
            .filter(|cmd| cmd.is_useful())
            .map(|cmd| cmd.command.as_str())
            .collect();
        assert_eq!(
            useful,
            vec!["docker compose up -d --build", "printf 'hi' \\\n  world"]
        );
    }

    #[test]
    fn powershell_psreadline_parses_bom_crlf_multiline_and_inferred_path() {
        assert_eq!(
            HistoryFormat::inferred_from_path(std::path::Path::new("ConsoleHost_history.txt")),
            HistoryFormat::PowerShell
        );
        assert_eq!(
            HistoryFormat::inferred_from_path(std::path::Path::new(
                "Visual Studio Code Host_history.txt"
            )),
            HistoryFormat::PowerShell
        );

        let file = tempfile::NamedTempFile::new().unwrap();
        let contents =
            "\u{feff}Get-ChildItem -Recurse`\r\n  | Where-Object { $_.Length -gt 1MB }\r\ngit status\r\ngit status\r\n";
        std::fs::write(file.path(), contents).unwrap();

        let parsed = parse_history_file(file.path(), HistoryFormat::PowerShell).unwrap();
        assert_eq!(parsed.skipped_invalid_encoding, 0);
        assert_eq!(parsed.commands.len(), 2);
        assert_eq!(parsed.commands[0].command.as_str(), "git status");
        assert_eq!(parsed.commands[0].occurrences, 2);
        assert_eq!(
            parsed.commands[1].command.as_str(),
            "Get-ChildItem -Recurse\n  | Where-Object { $_.Length -gt 1MB }"
        );
    }
}
