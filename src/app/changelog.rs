//! Embedded `CHANGELOG.md` parser and inline collapsible renderer for **Settings → About**.

use eframe::egui;
use std::sync::OnceLock;

const EMBEDDED_CHANGELOG: &str = include_str!("../../CHANGELOG.md");

#[derive(Debug, Clone, PartialEq, Eq)]
pub(super) struct ChangelogRelease {
    pub(super) version: String,
    pub(super) date: Option<String>,
    pub(super) sections: Vec<ChangelogSection>,
}

#[derive(Debug, Clone, PartialEq, Eq)]
pub(super) struct ChangelogSection {
    pub(super) heading: String,
    pub(super) items: Vec<ChangelogEntry>,
}

#[derive(Debug, Clone, PartialEq, Eq)]
pub(super) struct ChangelogEntry {
    pub(super) title: Option<String>,
    pub(super) body: String,
}

/// Returns the parsed embedded changelog releases (computed once per process).
#[must_use]
pub(super) fn embedded_releases() -> &'static [ChangelogRelease] {
    static RELEASES: OnceLock<Vec<ChangelogRelease>> = OnceLock::new();
    RELEASES
        .get_or_init(|| parse_changelog(EMBEDDED_CHANGELOG))
        .as_slice()
}

fn parse_release_heading(rest: &str) -> (String, Option<String>) {
    let trimmed = rest.trim();
    if let Some(after_open) = trimmed.strip_prefix('[') {
        if let Some((ver, after_close)) = after_open.split_once(']') {
            let date = after_close
                .trim()
                .strip_prefix('-')
                .map(str::trim)
                .filter(|s| !s.is_empty())
                .map(str::to_string);
            return (ver.trim().to_string(), date);
        }
    }
    (trimmed.to_string(), None)
}

fn parse_bullet_entry(text: &str) -> ChangelogEntry {
    let trimmed = text.trim();
    if let Some(after_open) = trimmed.strip_prefix("**") {
        if let Some((bold, after_close)) = after_open.split_once("**") {
            let title = bold.trim().trim_end_matches(':').trim();
            let body = after_close.trim().trim_start_matches(':').trim();
            if !title.is_empty() {
                return ChangelogEntry {
                    title: Some(title.to_string()),
                    body: body.to_string(),
                };
            }
        }
    }
    ChangelogEntry {
        title: None,
        body: trimmed.to_string(),
    }
}

fn push_non_empty_section(
    release: &mut Option<ChangelogRelease>,
    section: &mut Option<ChangelogSection>,
) {
    if let Some(sec) = section.take() {
        if !sec.items.is_empty() {
            if let Some(rel) = release.as_mut() {
                rel.sections.push(sec);
            }
        }
    }
}

fn push_non_empty_release(
    releases: &mut Vec<ChangelogRelease>,
    release: &mut Option<ChangelogRelease>,
    section: &mut Option<ChangelogSection>,
) {
    push_non_empty_section(release, section);
    if let Some(rel) = release.take() {
        if !rel.sections.is_empty() {
            releases.push(rel);
        }
    }
}

/// Parses a Keep-a-Changelog Markdown document into structured releases, skipping
/// empty releases (such as an empty `[Unreleased]` placeholder).
#[must_use]
pub(super) fn parse_changelog(markdown: &str) -> Vec<ChangelogRelease> {
    let mut releases = Vec::new();
    let mut current_release: Option<ChangelogRelease> = None;
    let mut current_section: Option<ChangelogSection> = None;

    for raw_line in markdown.lines() {
        let line = raw_line.trim();
        if let Some(rest) = line.strip_prefix("## ") {
            push_non_empty_release(&mut releases, &mut current_release, &mut current_section);
            let (version, date) = parse_release_heading(rest);
            if !version.is_empty() {
                current_release = Some(ChangelogRelease {
                    version,
                    date,
                    sections: Vec::new(),
                });
            }
        } else if let Some(rest) = line.strip_prefix("### ") {
            push_non_empty_section(&mut current_release, &mut current_section);
            let heading = rest.trim();
            if current_release.is_some() && !heading.is_empty() {
                current_section = Some(ChangelogSection {
                    heading: heading.to_string(),
                    items: Vec::new(),
                });
            }
        } else if let Some(rest) = line.strip_prefix("- ") {
            if current_release.is_some() {
                let sec = current_section.get_or_insert_with(|| ChangelogSection {
                    heading: "Changes".to_string(),
                    items: Vec::new(),
                });
                sec.items.push(parse_bullet_entry(rest));
            }
        }
    }

    push_non_empty_release(&mut releases, &mut current_release, &mut current_section);
    releases
}

fn release_header_label(release: &ChangelogRelease) -> String {
    let version =
        if release.version.eq_ignore_ascii_case("unreleased") || release.version.starts_with('v') {
            release.version.clone()
        } else {
            format!("v{}", release.version)
        };
    match &release.date {
        Some(date) => format!("{version}  ·  {date}"),
        None => version,
    }
}

fn section_heading_color(heading: &str, is_dark: bool) -> egui::Color32 {
    match heading.to_ascii_lowercase().as_str() {
        "added" => crate::theme::accent_color(is_dark),
        "fixed" => crate::theme::success_color(is_dark),
        "changed" => crate::theme::warning_color(is_dark),
        _ => crate::theme::text_primary(is_dark),
    }
}

fn build_entry_job(entry: &ChangelogEntry, is_dark: bool) -> egui::text::LayoutJob {
    let mut job = egui::text::LayoutJob::default();
    let primary = crate::theme::text_primary(is_dark);
    let secondary = crate::theme::text_secondary(is_dark);
    let body_font = egui::FontId::proportional(11.0);
    let code_font = egui::FontId::monospace(10.5);

    job.append(
        "• ",
        0.0,
        egui::TextFormat {
            font_id: body_font.clone(),
            color: secondary,
            ..Default::default()
        },
    );

    if let Some(title) = &entry.title {
        job.append(
            title,
            0.0,
            egui::TextFormat {
                font_id: body_font.clone(),
                color: primary,
                ..Default::default()
            },
        );
        if !entry.body.is_empty() {
            job.append(
                ": ",
                0.0,
                egui::TextFormat {
                    font_id: body_font.clone(),
                    color: secondary,
                    ..Default::default()
                },
            );
        }
    }

    // Render inline `code` spans in monospace and regular prose in secondary color.
    for (idx, segment) in entry.body.split('`').enumerate() {
        if segment.is_empty() {
            continue;
        }
        let is_code = idx % 2 == 1;
        job.append(
            segment,
            0.0,
            egui::TextFormat {
                font_id: if is_code {
                    code_font.clone()
                } else {
                    body_font.clone()
                },
                color: if is_code { primary } else { secondary },
                ..Default::default()
            },
        );
    }
    job
}

/// Renders the embedded changelog as inline collapsible release sections.
pub(super) fn render_inline_changelog(ui: &mut egui::Ui, is_dark: bool) {
    let releases = embedded_releases();
    if releases.is_empty() {
        return;
    }

    ui.add_space(4.0);
    ui.separator();
    ui.add_space(4.0);

    let tr = &crate::i18n::current().changelog;
    ui.label(
        egui::RichText::new(&tr.title)
            .color(crate::theme::text_primary(is_dark))
            .strong(),
    );
    ui.label(
        egui::RichText::new(&tr.subtitle)
            .color(crate::theme::text_secondary(is_dark))
            .size(11.0),
    );
    ui.add_space(4.0);

    for (idx, release) in releases.iter().enumerate() {
        let header = egui::RichText::new(release_header_label(release))
            .color(crate::theme::text_primary(is_dark))
            .size(11.5)
            .strong();
        egui::CollapsingHeader::new(header)
            .id_salt(("about_changelog_release", idx, &release.version))
            .default_open(idx == 0)
            .show(ui, |ui| {
                for (sec_idx, section) in release.sections.iter().enumerate() {
                    if sec_idx > 0 {
                        ui.add_space(4.0);
                    }
                    ui.label(
                        egui::RichText::new(&section.heading)
                            .color(section_heading_color(&section.heading, is_dark))
                            .size(11.0)
                            .strong(),
                    );
                    for entry in &section.items {
                        ui.add(egui::Label::new(build_entry_job(entry, is_dark)).wrap());
                    }
                }
            });
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn test_parse_changelog_skips_empty_unreleased_and_parses_entries() {
        let sample = "\
# Changelog

## [Unreleased]

## [0.8.0] - 2026-12-10

### Added
- **Feature A:** First `inline` item.
- Plain bullet without bold title.

### Fixed
- **Bug B**: Fixed something important.
";
        let releases = parse_changelog(sample);
        assert_eq!(releases.len(), 1);
        assert_eq!(releases[0].version, "0.8.0");
        assert_eq!(releases[0].date.as_deref(), Some("2026-12-10"));
        assert_eq!(releases[0].sections.len(), 2);
        assert_eq!(releases[0].sections[0].heading, "Added");
        assert_eq!(releases[0].sections[0].items.len(), 2);
        assert_eq!(
            releases[0].sections[0].items[0].title.as_deref(),
            Some("Feature A")
        );
        assert_eq!(
            releases[0].sections[0].items[0].body,
            "First `inline` item."
        );
        assert_eq!(releases[0].sections[0].items[1].title, None);
        assert_eq!(
            releases[0].sections[1].items[0].title.as_deref(),
            Some("Bug B")
        );
        assert_eq!(
            releases[0].sections[1].items[0].body,
            "Fixed something important."
        );
    }

    #[test]
    fn test_embedded_changelog_parses_non_empty_releases() {
        let releases = embedded_releases();
        assert_ne!(releases.len(), 0);
        assert!(releases.iter().any(|r| r.version == "0.8.0"));
        for release in releases {
            assert_ne!(release.sections.len(), 0);
            for section in &release.sections {
                assert_ne!(section.items.len(), 0);
            }
        }
    }

    #[test]
    fn test_release_header_label_formatting() {
        let versioned = ChangelogRelease {
            version: "0.8.0".to_string(),
            date: Some("2026-12-10".to_string()),
            sections: Vec::new(),
        };
        assert_eq!(release_header_label(&versioned), "v0.8.0  ·  2026-12-10");

        let unreleased = ChangelogRelease {
            version: "Unreleased".to_string(),
            date: None,
            sections: Vec::new(),
        };
        assert_eq!(release_header_label(&unreleased), "Unreleased");
    }
}
