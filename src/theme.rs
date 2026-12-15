//! Colors, close to GitHub's. Text uses the 16 named terminal colors so the
//! user's theme decides the shades; selection backgrounds are fixed dark
//! tints (herdr panes are truecolor) so any text color stays readable.

use ratatui::style::{Color, Modifier, Style};

use crate::model::CheckState;

pub fn dim() -> Style {
    Style::default().fg(Color::DarkGray)
}
pub fn code() -> Style {
    Style::default().fg(Color::Gray)
}
/// Inline `code`: a dark tint behind it, like GitHub's grey pill.
pub fn inline_code() -> Style {
    Style::default().bg(Color::Rgb(52, 58, 68))
}
pub fn bold() -> Style {
    Style::default().add_modifier(Modifier::BOLD)
}
pub fn accent() -> Style {
    Style::default().fg(Color::Cyan)
}
pub fn link() -> Style {
    Style::default().fg(Color::Blue)
}
pub fn green() -> Style {
    Style::default().fg(Color::Green)
}
pub fn red() -> Style {
    Style::default().fg(Color::Red)
}
pub fn yellow() -> Style {
    Style::default().fg(Color::Yellow)
}
pub fn purple() -> Style {
    Style::default().fg(Color::Magenta)
}
pub fn selected() -> Style {
    Style::default()
        .bg(Color::Rgb(38, 79, 120))
        .fg(Color::White)
}
/// The diff line under the cursor.
pub fn cursor_row() -> Style {
    Style::default().bg(Color::Rgb(38, 79, 120))
}
/// Lines in a comment range being marked with `v`.
pub fn range_row() -> Style {
    Style::default().bg(Color::Rgb(45, 51, 59))
}
pub fn add_row() -> Style {
    Style::default().fg(Color::Green)
}
pub fn del_row() -> Style {
    Style::default().fg(Color::Red)
}
pub fn hunk_row() -> Style {
    Style::default().fg(Color::Cyan)
}

/// (badge text, style) for a PR state, like GitHub's coloured pill.
pub fn pr_state(state: &str, draft: bool) -> (&'static str, Style) {
    let pill = |c: Color| {
        Style::default()
            .bg(c)
            .fg(Color::Black)
            .add_modifier(Modifier::BOLD)
    };
    match (state, draft) {
        ("MERGED", _) => (" Merged ", pill(Color::Magenta)),
        ("CLOSED", _) => (" Closed ", pill(Color::Red)),
        (_, true) => (" Draft ", pill(Color::Gray)),
        _ => (" Open ", pill(Color::Green)),
    }
}

/// Small state icon for list rows.
pub fn pr_icon(state: &str, draft: bool) -> (&'static str, Style) {
    match (state, draft) {
        ("MERGED", _) => ("⇄", purple()),
        ("CLOSED", _) => ("⊘", red()),
        (_, true) => ("◌", dim()),
        _ => ("●", green()),
    }
}

pub fn review_state(state: &str) -> (&'static str, Style, &'static str) {
    match state {
        "APPROVED" => ("✓", green(), "approved these changes"),
        "CHANGES_REQUESTED" => ("±", red(), "requested changes"),
        "DISMISSED" => ("✗", dim(), "had their review dismissed"),
        "PENDING" => ("…", yellow(), "has a pending review"),
        _ => ("◆", dim(), "reviewed"),
    }
}

pub fn decision(d: &str) -> Option<(&'static str, Style)> {
    match d {
        "APPROVED" => Some(("✓ Approved", green())),
        "CHANGES_REQUESTED" => Some(("± Changes requested", red())),
        "REVIEW_REQUIRED" => Some(("○ Review required", yellow())),
        _ => None,
    }
}

pub fn check(state: CheckState) -> (&'static str, Style) {
    match state {
        CheckState::Success => ("✓", green()),
        CheckState::Failure => ("✗", red()),
        CheckState::Pending => ("●", yellow()),
        CheckState::Skipped => ("⊘", dim()),
        CheckState::Neutral => ("○", dim()),
    }
}
