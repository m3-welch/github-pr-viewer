//! Colors, close to GitHub's. Text uses the 16 named terminal colors so the
//! user's theme decides the shades; selection and code backgrounds are fixed
//! dark tints so any text color stays readable. Fixed colors go through
//! [`rgb`], which falls back to the nearest 256-color palette entry on
//! terminals that don't advertise truecolor.

use ratatui::style::{Color, Modifier, Style};

use crate::model::CheckState;

/// Does the terminal take 24-bit colors? herdr panes always do; elsewhere
/// we go by `COLORTERM` (and `TERM=*-direct`), as most terminals advertise.
fn truecolor() -> bool {
    static TRUECOLOR: std::sync::OnceLock<bool> = std::sync::OnceLock::new();
    *TRUECOLOR.get_or_init(|| {
        let var = |n: &str| std::env::var(n).unwrap_or_default();
        let ct = var("COLORTERM").to_ascii_lowercase();
        ct == "truecolor"
            || ct == "24bit"
            || var("TERM").ends_with("-direct")
            || !var("HERDR_PANE_ID").is_empty()
    })
}

/// A fixed color: exact on truecolor terminals, else the nearest entry of
/// the 256-color palette (which nearly every terminal supports).
pub fn rgb(r: u8, g: u8, b: u8) -> Color {
    if truecolor() {
        Color::Rgb(r, g, b)
    } else {
        Color::Indexed(nearest_256(r, g, b))
    }
}

/// Nearest xterm-256 index: the closer of the 6×6×6 color cube entry and
/// the 24-step gray ramp entry.
pub fn nearest_256(r: u8, g: u8, b: u8) -> u8 {
    const LEVELS: [i32; 6] = [0, 95, 135, 175, 215, 255];
    let (r, g, b) = (r as i32, g as i32, b as i32);
    let level = |v: i32| (0..6).min_by_key(|i| (LEVELS[*i] - v).abs()).unwrap_or(0);
    let (ri, gi, bi) = (level(r), level(g), level(b));
    let cube = (LEVELS[ri], LEVELS[gi], LEVELS[bi]);
    let gray_i = (((r + g + b) / 3 - 8 + 5) / 10).clamp(0, 23);
    let gv = 8 + 10 * gray_i;
    let dist = |(x, y, z): (i32, i32, i32)| (x - r).pow(2) + (y - g).pow(2) + (z - b).pow(2);
    if dist((gv, gv, gv)) < dist(cube) {
        232 + gray_i as u8
    } else {
        16 + 36 * ri as u8 + 6 * gi as u8 + bi as u8
    }
}

pub fn dim() -> Style {
    Style::default().fg(Color::DarkGray)
}
pub fn code() -> Style {
    Style::default().fg(Color::Gray)
}
/// Inline `code`: a dark tint behind it, like GitHub's grey pill.
pub fn inline_code() -> Style {
    Style::default().bg(rgb(52, 58, 68))
}
/// Code blocks: the same tint as inline code, across the whole width.
pub fn code_block() -> Style {
    code().patch(inline_code())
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
    Style::default().bg(rgb(38, 79, 120)).fg(Color::White)
}
/// The diff line under the cursor.
pub fn cursor_row() -> Style {
    Style::default().bg(rgb(38, 79, 120))
}
/// Lines in a comment range being marked with `v`.
pub fn range_row() -> Style {
    Style::default().bg(rgb(45, 51, 59))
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

#[cfg(test)]
mod tests {
    use super::nearest_256;

    #[test]
    fn nearest_palette_entries() {
        assert_eq!(nearest_256(0, 0, 0), 16);
        assert_eq!(nearest_256(255, 255, 255), 231);
        assert_eq!(nearest_256(255, 0, 0), 196);
        // dark grays land on the gray ramp
        assert_eq!(nearest_256(52, 58, 68), 237);
        assert_eq!(nearest_256(45, 51, 59), 236);
        // the selection blue stays blue
        assert_eq!(nearest_256(38, 79, 120), 24);
    }
}
