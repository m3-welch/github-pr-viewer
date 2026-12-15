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
/// Inline HTML (which bots like Copilot use heavily: `<details>`, `<sub>`,
/// `<a>`, entities) is turned into its markdown equivalent first, and
/// pipe tables are drawn as aligned columns.
pub fn markdown(body: &str, w: usize) -> Vec<Line<'static>> {
    let body = html_to_markdown(&strip_html_comments(body));
    let body = body.trim_matches('\n');
    let raws: Vec<&str> = body.split('\n').map(|l| l.trim_end_matches('\r')).collect();
    let mut out: Vec<Line<'static>> = Vec::new();
    let mut in_code = false;
    let mut blank_run = 0;
    let mut i = 0;
    while i < raws.len() {
        let raw = raws[i];
        i += 1;
        let trimmed = raw.trim_start();
        if trimmed.starts_with("```") || trimmed.starts_with("~~~") {
            if !in_code && trimmed[3..].trim().eq_ignore_ascii_case("suggestion") {
                out.push(Line::styled("Suggested change:", theme::dim()));
            }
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
        if is_rule(trimmed) {
            out.push(Line::styled("─".repeat(w.max(1)), theme::dim()));
            continue;
        }
        if trimmed.starts_with('|') && raws.get(i).is_some_and(|n| is_table_separator(n)) {
            let mut rows = vec![table_cells(trimmed)];
            i += 1; // the separator
            while let Some(r) = raws.get(i).map(|r| r.trim()).filter(|r| r.starts_with('|')) {
                rows.push(table_cells(r));
                i += 1;
            }
            out.extend(table(&rows, w));
            continue;
        }
        let (style, text, prefix): (Style, String, &str) = if let Some(h) = heading(trimmed) {
            (
                Style::default().add_modifier(Modifier::BOLD),
                h.to_string(),
                "",
            )
        } else if let Some(q) = trimmed.strip_prefix('>') {
            (theme::dim(), q.trim_start().to_string(), "│ ")
        } else if let Some(s) = trimmed.strip_prefix(SUMMARY) {
            (theme::bold(), format!("▸ {}", s.trim()), "")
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
        let text = inline(&text).replace('\t', "    ");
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

/// Marks a line that came from a `<summary>` element.
const SUMMARY: &str = "\u{1}summary ";

/// Inline markdown that has no terminal styling here: bold markers go,
/// `[text](url)` keeps its text, `![alt](url)` becomes `[alt]`.
fn inline(s: &str) -> String {
    let s = s.replace("**", "");
    let mut out = String::new();
    let mut rest = s.as_str();
    while let Some(open) = rest.find('[') {
        let image = rest[..open].ends_with('!');
        let Some(close) = rest[open..].find("](").map(|c| open + c) else {
            break;
        };
        let Some(end) = rest[close..].find(')').map(|e| close + e) else {
            break;
        };
        let text = &rest[open + 1..close];
        if text.contains('[') || rest[close + 2..end].contains(' ') {
            // not a simple link: keep the bracket and move on
            out.push_str(&rest[..=open]);
            rest = &rest[open + 1..];
            continue;
        }
        if image {
            out.push_str(&rest[..open - 1]);
            out.push_str(&format!(
                "[{}]",
                if text.is_empty() { "image" } else { text }
            ));
        } else {
            out.push_str(&rest[..open]);
            out.push_str(text);
        }
        rest = &rest[end + 1..];
    }
    out.push_str(rest);
    out
}

fn is_rule(s: &str) -> bool {
    let s: String = s.chars().filter(|c| *c != ' ').collect();
    s.len() >= 3
        && ["-", "*", "_"]
            .iter()
            .any(|m| s.chars().all(|c| c.to_string() == *m))
}

fn is_table_separator(s: &str) -> bool {
    let s = s.trim();
    s.starts_with('|') && s.contains('-') && s.chars().all(|c| matches!(c, '|' | '-' | ':' | ' '))
}

fn table_cells(row: &str) -> Vec<String> {
    let row = row.trim().trim_start_matches('|');
    let row = row.strip_suffix('|').unwrap_or(row);
    row.split('|').map(|c| inline(c.trim())).collect()
}

/// Aligned columns when they fit in `w`, otherwise one wrapped line per row.
fn table(rows: &[Vec<String>], w: usize) -> Vec<Line<'static>> {
    let cols = rows.iter().map(Vec::len).max().unwrap_or(0);
    let mut widths = vec![0; cols];
    for r in rows {
        for (c, cell) in r.iter().enumerate() {
            widths[c] = widths[c].max(width(cell));
        }
    }
    let sep = " │ ";
    let total: usize = widths.iter().sum::<usize>() + width(sep) * cols.saturating_sub(1);
    let mut out = Vec::new();
    for (n, r) in rows.iter().enumerate() {
        let style = if n == 0 {
            theme::bold()
        } else {
            Style::default()
        };
        if total <= w {
            let mut spans = Vec::new();
            for (c, cw) in widths.iter().enumerate() {
                if c > 0 {
                    spans.push(Span::styled(sep, theme::dim()));
                }
                let cell = r.get(c).map(String::as_str).unwrap_or("");
                let pad = if c + 1 == cols { 0 } else { cw - width(cell) };
                spans.push(Span::styled(format!("{cell}{}", " ".repeat(pad)), style));
            }
            out.push(Line::from(spans));
            if n == 0 {
                let rule: Vec<String> = widths.iter().map(|w| "─".repeat(*w)).collect();
                out.push(Line::styled(rule.join("─┼─"), theme::dim()));
            }
        } else {
            for l in wrap(&r.join(sep), w) {
                out.push(Line::styled(l, style));
            }
        }
    }
    out
}

/// Turn the inline HTML GitHub allows in markdown into plain markdown, outside
/// fenced code. Tags we don't know (`Vec<T>`, `a < b`) are left alone.
pub fn html_to_markdown(s: &str) -> String {
    let mut out = String::with_capacity(s.len());
    let mut in_code = false;
    for (n, line) in s.split('\n').enumerate() {
        if n > 0 {
            out.push('\n');
        }
        let t = line.trim_start();
        if t.starts_with("```") || t.starts_with("~~~") {
            in_code = !in_code;
            out.push_str(line);
        } else if in_code {
            out.push_str(line);
        } else {
            out.push_str(&html_line(line));
        }
    }
    out
}

fn html_line(line: &str) -> String {
    let mut out = String::new();
    let mut rest = line;
    while let Some(lt) = rest.find('<') {
        out.push_str(&decode_entities(&rest[..lt]));
        rest = &rest[lt..];
        let Some((tag, len)) = parse_tag(rest) else {
            out.push('<');
            rest = &rest[1..];
            continue;
        };
        rest = &rest[len..];
        let name = tag.name.as_str();
        match (name, tag.closing) {
            ("br", _) => out.push('\n'),
            ("hr", _) => out.push_str("\n---\n"),
            ("summary", false) => {
                out.push('\n');
                out.push_str(SUMMARY);
            }
            ("li", false) => out.push_str("\n- "),
            ("code", _) => out.push('`'),
            ("img", _) => {
                let alt = tag.attr("alt").unwrap_or_default();
                out.push_str(&format!(
                    "[{}]",
                    if alt.is_empty() { "image" } else { &alt }
                ));
            }
            ("blockquote", false) => out.push_str("\n> "),
            ("td" | "th", false) => out.push_str(" │ "),
            ("pre", _) => out.push('\n'),
            (h, false) if h.len() == 2 && h.starts_with('h') && h[1..].parse::<u8>().is_ok() => {
                out.push('\n');
                out.push_str(&"#".repeat(h[1..].parse().unwrap_or(1)));
                out.push(' ');
            }
            (
                "details" | "summary" | "p" | "div" | "ul" | "ol" | "table" | "tr" | "thead"
                | "tbody" | "blockquote" | "h1" | "h2" | "h3" | "h4" | "h5" | "h6",
                _,
            ) => out.push('\n'),
            _ => {} // inline formatting: a, b, strong, em, sub, sup, span, ...
        }
    }
    out.push_str(&decode_entities(rest));
    out
}

struct Tag {
    name: String,
    closing: bool,
    attrs: String,
}

impl Tag {
    fn attr(&self, key: &str) -> Option<String> {
        let mut rest = self.attrs.as_str();
        while let Some(i) = rest.find(key) {
            let before_ok = i == 0 || rest[..i].ends_with(char::is_whitespace);
            let after = rest[i + key.len()..].trim_start();
            if before_ok {
                if let Some(v) = after.strip_prefix('=') {
                    let v = v.trim_start();
                    let q = v.chars().next()?;
                    let val = if q == '"' || q == '\'' {
                        v[1..].split(q).next().unwrap_or("")
                    } else {
                        v.split(|c: char| c.is_whitespace() || c == '>')
                            .next()
                            .unwrap_or("")
                    };
                    return Some(decode_entities(val));
                }
            }
            rest = &rest[i + key.len()..];
        }
        None
    }
}

const TAGS: &[&str] = &[
    "a",
    "abbr",
    "b",
    "blockquote",
    "br",
    "code",
    "del",
    "details",
    "div",
    "em",
    "g-emoji",
    "h1",
    "h2",
    "h3",
    "h4",
    "h5",
    "h6",
    "hr",
    "i",
    "img",
    "ins",
    "kbd",
    "li",
    "mark",
    "ol",
    "p",
    "picture",
    "pre",
    "s",
    "samp",
    "small",
    "source",
    "span",
    "strike",
    "strong",
    "sub",
    "summary",
    "sup",
    "table",
    "tbody",
    "td",
    "th",
    "thead",
    "tr",
    "tt",
    "u",
    "ul",
    "var",
];

/// Parse a known HTML tag at the start of `s`; returns it and its length.
fn parse_tag(s: &str) -> Option<(Tag, usize)> {
    let body = s.strip_prefix('<')?;
    let (closing, body) = match body.strip_prefix('/') {
        Some(b) => (true, b),
        None => (false, body),
    };
    let name_len = body
        .find(|c: char| !(c.is_ascii_alphanumeric() || c == '-'))
        .unwrap_or(body.len());
    let name = body[..name_len].to_ascii_lowercase();
    if !TAGS.contains(&name.as_str()) {
        return None;
    }
    let after = &body[name_len..];
    if !(after.starts_with('>') || after.starts_with('/') || after.starts_with(char::is_whitespace))
    {
        return None;
    }
    // find the closing '>' outside quotes
    let mut quote = None;
    for (i, c) in after.char_indices() {
        match (quote, c) {
            (None, '"' | '\'') => quote = Some(c),
            (Some(q), c) if c == q => quote = None,
            (None, '>') => {
                let attrs = after[..i].trim_end_matches('/').to_string();
                let len = s.len() - after.len() + i + 1;
                return Some((
                    Tag {
                        name,
                        closing,
                        attrs,
                    },
                    len,
                ));
            }
            _ => {}
        }
    }
    None
}

fn decode_entities(s: &str) -> String {
    if !s.contains('&') {
        return s.to_string();
    }
    let mut out = String::new();
    let mut rest = s;
    while let Some(i) = rest.find('&') {
        out.push_str(&rest[..i]);
        rest = &rest[i..];
        let end = rest.find(';').filter(|e| *e <= 10);
        let decoded = end.and_then(|e| {
            let ent = &rest[1..e];
            let c = match ent {
                "amp" => '&',
                "lt" => '<',
                "gt" => '>',
                "quot" => '"',
                "apos" => '\'',
                "nbsp" => ' ',
                _ => {
                    let n = ent.strip_prefix('#')?;
                    let code = match n.strip_prefix(['x', 'X']) {
                        Some(h) => u32::from_str_radix(h, 16).ok()?,
                        None => n.parse().ok()?,
                    };
                    char::from_u32(code)?
                }
            };
            Some((c, e + 1))
        });
        match decoded {
            Some((c, len)) => {
                out.push(c);
                rest = &rest[len..];
            }
            None => {
                out.push('&');
                rest = &rest[1..];
            }
        }
    }
    out.push_str(rest);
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

    fn plain(body: &str, w: usize) -> Vec<String> {
        markdown(body, w).iter().map(|l| l.to_string()).collect()
    }

    #[test]
    fn copilot_review_html() {
        let body = "## Pull Request Overview\n\nAdds retries &amp; backoff.\n\n<details>\n<summary>Show a summary per file</summary>\n\n| File | Description |\n| ---- | ----------- |\n| src/retry.rs | New module |\n| README.md | Docs |\n</details>\n\n---\n\n<sub>**Tip:** Customize your code reviews with copilot-instructions.md. <a href=\"/acme/rocket/new/main/.github?filename=copilot-instructions.md\" class=\"Link--inTextBlock\" target=\"_blank\" rel=\"noopener noreferrer\">Create the file</a> or <a href=\"https://docs.github.com\">learn how to get started</a>.</sub>";
        assert_eq!(
            plain(body, 60),
            vec![
                "Pull Request Overview",
                "",
                "Adds retries & backoff.",
                "",
                "▸ Show a summary per file",
                "",
                "File         │ Description",
                "─────────────┼────────────",
                "src/retry.rs │ New module",
                "README.md    │ Docs",
                "",
                &"─".repeat(60),
                "",
                "Tip: Customize your code reviews with",
                "copilot-instructions.md. Create the file or learn how to get",
                "started.",
            ]
        );
    }

    #[test]
    fn suggestion_and_inline_html() {
        let body = "[nitpick] Use <code>Vec&lt;u8&gt;</code> here.<br>See [docs](https://x.y).\n```suggestion\nlet a = Vec::<u8>::new(); // <b>kept</b>\n```";
        assert_eq!(
            plain(body, 80),
            vec![
                "[nitpick] Use `Vec<u8>` here.",
                "See docs.",
                "Suggested change:",
                "  let a = Vec::<u8>::new(); // <b>kept</b>",
            ]
        );
    }

    #[test]
    fn unknown_angle_brackets_are_left_alone() {
        assert_eq!(
            plain("a < b and Option<T> & <foo>", 80),
            vec!["a < b and Option<T> & <foo>"]
        );
        assert_eq!(
            plain("<img src=\"x.png\" alt=\"diagram\">", 80),
            vec!["[diagram]"]
        );
    }

    #[test]
    fn wide_tables_fall_back_to_rows() {
        let body = "| a | b |\n|---|---|\n| one two three | four |";
        assert_eq!(plain(body, 10), vec!["a │ b", "one two", "three │", "four"]);
    }
}
