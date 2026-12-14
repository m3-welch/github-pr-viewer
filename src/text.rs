//! Small text helpers: relative time, wrapping, and a light markdown pass.

use ratatui::style::{Modifier, Style};
use ratatui::text::{Line, Span};
use unicode_width::{UnicodeWidthChar, UnicodeWidthStr};

use crate::theme;

/// Seconds since the Unix epoch for an RFC 3339 UTC timestamp
/// (`2024-05-01T12:34:56Z`, fractional seconds and offsets tolerated).
pub fn parse_time(s: &str) -> Option<i64> {
    let s = s.trim();
    if s.len() < 19 || s.starts_with("0001-") {
        return None;
    }
    let num = |a: usize, b: usize| s.get(a..b)?.parse::<i64>().ok();
    let (y, mo, d) = (num(0, 4)?, num(5, 7)?, num(8, 10)?);
    let (h, mi, se) = (num(11, 13)?, num(14, 16)?, num(17, 19)?);
    // days from civil (Howard Hinnant)
    let y2 = if mo <= 2 { y - 1 } else { y };
    let era = if y2 >= 0 { y2 } else { y2 - 399 } / 400;
    let yoe = y2 - era * 400;
    let mp = (mo + 9) % 12;
    let doy = (153 * mp + 2) / 5 + d - 1;
    let doe = yoe * 365 + yoe / 4 - yoe / 100 + doy;
    let days = era * 146097 + doe - 719468;
    let mut t = days * 86400 + h * 3600 + mi * 60 + se;
    // offset like +02:00 at the end
    let tail = &s[19..];
    let tail = tail.trim_start_matches(|c: char| c == '.' || c.is_ascii_digit());
    if let Some(sign) = tail.chars().next().filter(|c| *c == '+' || *c == '-') {
        let oh: i64 = tail.get(1..3).and_then(|x| x.parse().ok()).unwrap_or(0);
        let om: i64 = tail.get(4..6).and_then(|x| x.parse().ok()).unwrap_or(0);
        let off = oh * 3600 + om * 60;
        t -= if sign == '+' { off } else { -off };
    }
    Some(t)
}

pub fn now() -> i64 {
    if let Some(t) = std::env::var("GHPR_NOW").ok().and_then(|s| parse_time(&s)) {
        return t;
    }
    std::time::SystemTime::now()
        .duration_since(std::time::UNIX_EPOCH)
        .map(|d| d.as_secs() as i64)
        .unwrap_or(0)
}

pub fn ago(ts: &str, now: i64) -> String {
    let Some(t) = parse_time(ts) else {
        return String::new();
    };
    let d = (now - t).max(0);
    match d {
        0..=59 => "just now".into(),
        60..=3599 => format!("{}m ago", d / 60),
        3600..=86399 => format!("{}h ago", d / 3600),
        86400..=2_591_999 => format!("{}d ago", d / 86400),
        2_592_000..=31_535_999 => format!("{}mo ago", d / 2_592_000),
        _ => format!("{}y ago", d / 31_536_000),
    }
}

pub fn width(s: &str) -> usize {
    UnicodeWidthStr::width(s)
}

/// Cut `s` to at most `w` columns, adding `…` when cut.
pub fn truncate(s: &str, w: usize) -> String {
    if width(s) <= w {
        return s.to_string();
    }
    if w == 0 {
        return String::new();
    }
    let mut out = String::new();
    let mut used = 0;
    for c in s.chars() {
        let cw = c.width().unwrap_or(0);
        if used + cw + 1 > w {
            break;
        }
        out.push(c);
        used += cw;
    }
    out.push('…');
    out
}

/// Greedy word wrap to `w` columns; very long words are split.
pub fn wrap(s: &str, w: usize) -> Vec<String> {
    let w = w.max(1);
    let mut out = Vec::new();
    for para in s.split('\n') {
        let para = para.trim_end_matches('\r');
        if para.is_empty() {
            out.push(String::new());
            continue;
        }
        let indent: String = para.chars().take_while(|c| *c == ' ').collect();
        let mut line = String::new();
        let mut lw = 0;
        for word in para.split(' ').filter(|x| !x.is_empty()) {
            let ww = width(word);
            let sep = usize::from(!line.is_empty());
            if lw + sep + ww <= w {
                if sep == 1 {
                    line.push(' ');
                } else if line.is_empty() && width(&indent) + ww <= w {
                    line.push_str(&indent);
                    lw += width(&indent);
                }
                line.push_str(word);
                lw += sep + ww;
                continue;
            }
            if !line.is_empty() {
                out.push(std::mem::take(&mut line));
            }
            // split a word longer than the width
            let mut chunk = String::new();
            let mut cw_total = 0;
            for c in word.chars() {
                let cw = c.width().unwrap_or(0);
                if cw_total + cw > w {
                    out.push(std::mem::take(&mut chunk));
                    cw_total = 0;
                }
                chunk.push(c);
                cw_total += cw;
            }
            line = chunk;
            lw = cw_total;
        }
        out.push(line);
    }
    out
}

/// Remove `<!-- ... -->` blocks (PR templates are full of them).
pub fn strip_html_comments(s: &str) -> String {
    let mut out = String::new();
    let mut rest = s;
    while let Some(i) = rest.find("<!--") {
        out.push_str(&rest[..i]);
        match rest[i..].find("-->") {
            Some(j) => rest = &rest[i + j + 3..],
            None => {
                rest = "";
                break;
            }
        }
    }
    out.push_str(rest);
    out
}

/// Render a GitHub markdown body as wrapped, lightly styled lines. Headings
/// are bold, code blocks and quotes are dimmed, task boxes become ☐/☑.
pub fn markdown(body: &str, w: usize) -> Vec<Line<'static>> {
    let body = strip_html_comments(body);
    let body = body.trim_matches('\n');
    let mut out: Vec<Line<'static>> = Vec::new();
    let mut in_code = false;
    let mut blank_run = 0;
    for raw in body.split('\n') {
        let raw = raw.trim_end_matches('\r');
        let trimmed = raw.trim_start();
        if trimmed.starts_with("```") || trimmed.starts_with("~~~") {
            in_code = !in_code;
            continue;
        }
        if in_code {
            out.push(Line::from(Span::styled(
                format!(
                    "  {}",
                    truncate(&raw.replace('\t', "    "), w.saturating_sub(2))
                ),
                theme::code(),
            )));
            blank_run = 0;
            continue;
        }
        if trimmed.is_empty() {
            blank_run += 1;
            if blank_run == 1 && !out.is_empty() {
                out.push(Line::default());
            }
            continue;
        }
        blank_run = 0;
        let (style, text, prefix): (Style, String, &str) = if let Some(h) = heading(trimmed) {
            (
                Style::default().add_modifier(Modifier::BOLD),
                h.to_string(),
                "",
            )
        } else if let Some(q) = trimmed.strip_prefix('>') {
            (theme::dim(), q.trim_start().to_string(), "│ ")
        } else {
            let t = raw
                .replacen("- [ ] ", "☐ ", 1)
                .replacen("- [x] ", "☑ ", 1)
                .replacen("- [X] ", "☑ ", 1)
                .replacen("* [ ] ", "☐ ", 1)
                .replacen("* [x] ", "☑ ", 1);
            let t = bulletize(&t);
            (Style::default(), t, "")
        };
        let text = text.replace("**", "").replace('\t', "    ");
        for l in wrap(&text, w.saturating_sub(width(prefix))) {
            if prefix.is_empty() {
                out.push(Line::from(Span::styled(l, style)));
            } else {
                out.push(Line::from(vec![
                    Span::styled(prefix.to_string(), theme::dim()),
                    Span::styled(l, style),
                ]));
            }
        }
    }
    while out.last().is_some_and(|l| l.width() == 0) {
        out.pop();
    }
    out
}

fn heading(s: &str) -> Option<&str> {
    let hashes = s.chars().take_while(|c| *c == '#').count();
    if (1..=6).contains(&hashes) && s[hashes..].starts_with(' ') {
        Some(s[hashes..].trim())
    } else {
        None
    }
}

fn bulletize(s: &str) -> String {
    let indent = s.len() - s.trim_start().len();
    let t = s.trim_start();
    if let Some(rest) = t.strip_prefix("- ").or_else(|| t.strip_prefix("* ")) {
        format!("{}• {}", " ".repeat(indent), rest)
    } else {
        s.to_string()
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn times() {
        assert_eq!(parse_time("1970-01-01T00:00:00Z"), Some(0));
        assert_eq!(parse_time("2024-03-01T00:00:00Z"), Some(1709251200));
        assert_eq!(parse_time("2024-03-01T02:00:00+02:00"), Some(1709251200));
        assert_eq!(parse_time("2024-03-01T00:00:00.123Z"), Some(1709251200));
        assert_eq!(parse_time("0001-01-01T00:00:00Z"), None);
        assert_eq!(parse_time(""), None);
        let now = 1709251200;
        assert_eq!(ago("2024-02-29T23:00:00Z", now), "1h ago");
        assert_eq!(ago("2024-02-27T00:00:00Z", now), "3d ago");
    }

    #[test]
    fn wrapping() {
        assert_eq!(wrap("aaa bbb ccc", 7), vec!["aaa bbb", "ccc"]);
        assert_eq!(wrap("abcdefghij", 4), vec!["abcd", "efgh", "ij"]);
        assert_eq!(wrap("a\n\nb", 10), vec!["a", "", "b"]);
        assert_eq!(truncate("hello world", 6), "hello…");
        assert_eq!(truncate("hi", 6), "hi");
    }

    #[test]
    fn markdown_basics() {
        let lines = markdown(
            "<!-- template -->\n## Summary\n\n- [x] done\n```\ncode\n```",
            40,
        );
        let text: Vec<String> = lines.iter().map(|l| l.to_string()).collect();
        assert_eq!(text, vec!["Summary", "", "☑ done", "  code"]);
    }
}
