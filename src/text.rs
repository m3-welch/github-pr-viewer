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

/// Render a GitHub markdown body as wrapped, styled lines. Headings are
/// bold, code blocks and quotes are dimmed, task boxes become ☐/☑, and
/// inline `**bold**`, `*italic*`, `~~strike~~` and `` `code` `` are styled
/// (code as a padded pill, like GitHub's, instead of showing backticks).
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
    // An indented line is code only after a blank line (or more indented
    // code), and not while it could be the continuation of a list item.
    let mut prev_blank = true;
    let mut in_indented_code = false;
    let mut in_list = false;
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
            prev_blank = false;
            in_indented_code = false;
            continue;
        }
        if in_code {
            out.push(code_line(raw, w));
            blank_run = 0;
            continue;
        }
        if trimmed.is_empty() {
            let more_code = in_indented_code
                && raws[i..]
                    .iter()
                    .find(|r| !r.trim().is_empty())
                    .is_some_and(|r| r.starts_with("    ") || r.starts_with('\t'));
            if more_code {
                out.push(code_line("", w));
                continue;
            }
            blank_run += 1;
            prev_blank = true;
            if blank_run == 1 && !out.is_empty() {
                out.push(Line::default());
            }
            continue;
        }
        let indented = raw.starts_with("    ") || raw.starts_with('\t');
        if indented && (in_indented_code || (prev_blank && !in_list)) {
            let code = raw
                .strip_prefix("    ")
                .or_else(|| raw.strip_prefix('\t'))
                .unwrap_or(raw);
            out.push(code_line(code, w));
            blank_run = 0;
            prev_blank = false;
            in_indented_code = true;
            continue;
        }
        let was_blank = prev_blank;
        blank_run = 0;
        prev_blank = false;
        in_indented_code = false;
        if is_rule(trimmed) {
            out.push(Line::styled("─".repeat(w.max(1)), theme::dim()));
            in_list = false;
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
            in_list = false;
            continue;
        }
        if is_list_item(trimmed) {
            in_list = true;
        } else if was_blank && !indented {
            in_list = false;
        }
        let (style, text, prefix): (Style, String, &str) = if let Some(h) = heading(trimmed) {
            (theme::bold(), h.to_string(), "")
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
        let segs = inline(&text.replace('\t', "    "), style);
        for l in wrap_segs(&segs, w.saturating_sub(width(prefix))) {
            let mut spans = Vec::new();
            if !prefix.is_empty() {
                spans.push(Span::styled(prefix.to_string(), theme::dim()));
            }
            spans.extend(l);
            out.push(Line::from(spans));
        }
    }
    while out.last().is_some_and(|l| l.width() == 0) {
        out.pop();
    }
    out
}

/// One line of a code block: tinted across the whole width, like GitHub's
/// grey code box, with the text inset by two columns.
fn code_line(raw: &str, w: usize) -> Line<'static> {
    let text = format!(
        "  {}",
        truncate(&raw.replace('\t', "    "), w.saturating_sub(3))
    );
    let pad = w.saturating_sub(width(&text));
    Line::from(Span::styled(
        format!("{text}{}", " ".repeat(pad)),
        theme::code_block(),
    ))
}

fn is_list_item(s: &str) -> bool {
    let digits = s.chars().take_while(char::is_ascii_digit).count();
    s.starts_with("- ")
        || s.starts_with("* ")
        || s.starts_with("+ ")
        || (digits > 0 && (s[digits..].starts_with(". ") || s[digits..].starts_with(") ")))
}

/// Marks a line that came from a `<summary>` element.
const SUMMARY: &str = "\u{1}summary ";

/// Stands in for the padding around inline code while wrapping, so the
/// padding sticks to the code instead of being a place to break.
const PAD: char = '\u{a0}';

/// A run of text in one style.
type Seg = (String, Style);

/// Parse inline markdown into styled runs on top of `base`: `**bold**`,
/// `*italic*` / `_italic_`, `~~strike~~` and `` `code` ``. Links keep only
/// their text and images become `[alt]`. Markers that don't pair up (a lone
/// `*`, `snake_case`) stay as written; `\*` escapes.
fn inline(s: &str, base: Style) -> Vec<Seg> {
    let s = links(s);
    let c: Vec<char> = s.chars().collect();
    let mut out: Vec<Seg> = Vec::new();
    let mut text = String::new();
    // bold, italic, strikethrough
    let mut on = [false; 3];
    let mods = [Modifier::BOLD, Modifier::ITALIC, Modifier::CROSSED_OUT];
    let style = |on: &[bool; 3]| {
        (0..3)
            .filter(|k| on[*k])
            .fold(base, |x, k| x.add_modifier(mods[k]))
    };
    let mut i = 0;
    while i < c.len() {
        let ch = c[i];
        // escapes
        if ch == '\\' && c.get(i + 1).is_some_and(|n| n.is_ascii_punctuation()) {
            text.push(c[i + 1]);
            i += 2;
            continue;
        }
        // code spans: a run of n backticks up to the next run of exactly n
        if ch == '`' {
            let n = c[i..].iter().take_while(|x| **x == '`').count();
            if let Some(end) = find_backticks(&c, i + n, n) {
                let mut code: String = c[i + n..end].iter().collect();
                if code.len() > 2 && code.starts_with(' ') && code.ends_with(' ') {
                    code = code[1..code.len() - 1].to_string();
                }
                push_seg(&mut out, &mut text, style(&on));
                out.push((
                    format!("{PAD}{code}{PAD}"),
                    style(&on).patch(theme::inline_code()),
                ));
                i = end + n;
                continue;
            }
            text.extend(&c[i..i + n]);
            i += n;
            continue;
        }
        let mut matched = false;
        for (m, k) in [("**", 0), ("__", 0), ("~~", 2), ("*", 1), ("_", 1)] {
            let ml = m.chars().count();
            if !c[i..].starts_with(&m.chars().collect::<Vec<_>>()) {
                continue;
            }
            let ok = if on[k] {
                closes(&c, i, ml, m)
            } else {
                opens(&c, i, ml, m) && find_closer(&c, i + ml, m).is_some()
            };
            if ok {
                push_seg(&mut out, &mut text, style(&on));
                on[k] = !on[k];
                i += ml;
                matched = true;
            }
            break;
        }
        if matched {
            continue;
        }
        text.push(ch);
        i += 1;
    }
    push_seg(&mut out, &mut text, style(&on));
    out
}

fn push_seg(out: &mut Vec<Seg>, text: &mut String, style: Style) {
    if !text.is_empty() {
        out.push((std::mem::take(text), style));
    }
}

fn find_backticks(c: &[char], from: usize, n: usize) -> Option<usize> {
    let mut j = from;
    while j < c.len() {
        if c[j] == '`' {
            let run = c[j..].iter().take_while(|x| **x == '`').count();
            if run == n {
                return Some(j);
            }
            j += run;
        } else {
            j += 1;
        }
    }
    None
}

fn is_word(c: Option<&char>) -> bool {
    c.is_some_and(|c| c.is_alphanumeric())
}

/// Can the marker `m` at `i` open emphasis? It must be followed by a
/// non-space, and `_` must not sit inside a word.
fn opens(c: &[char], i: usize, ml: usize, m: &str) -> bool {
    let next = c.get(i + ml);
    let prev = i.checked_sub(1).and_then(|p| c.get(p));
    next.is_some_and(|n| !n.is_whitespace())
        && !(m.starts_with('_') && is_word(prev))
        // `*` / `_` next to another marker char is part of a longer run
        && next != m.chars().next().as_ref()
}

fn closes(c: &[char], i: usize, ml: usize, m: &str) -> bool {
    let prev = i.checked_sub(1).and_then(|p| c.get(p));
    let next = c.get(i + ml);
    prev.is_some_and(|p| !p.is_whitespace()) && !(m.starts_with('_') && is_word(next))
}

fn find_closer(c: &[char], from: usize, m: &str) -> Option<usize> {
    let mc: Vec<char> = m.chars().collect();
    let mut j = from;
    while j < c.len() {
        if c[j] == '\\' {
            j += 2;
            continue;
        }
        if c[j] == '`' {
            let n = c[j..].iter().take_while(|x| **x == '`').count();
            match find_backticks(c, j + n, n) {
                Some(e) => j = e + n,
                None => j += n,
            }
            continue;
        }
        if c[j..].starts_with(&mc) {
            // a single marker must not be half of a double one
            let run = c[j..].iter().take_while(|x| **x == mc[0]).count();
            if (mc.len() == 1 && run == 1 || mc.len() == 2 && run >= 2)
                && closes(c, j, mc.len(), m)
                && j > from
            {
                return Some(j);
            }
            j += run;
            continue;
        }
        j += 1;
    }
    None
}

/// `[text](url)` keeps its text, `![alt](url)` becomes `[alt]`.
fn links(s: &str) -> String {
    let mut out = String::new();
    let mut rest = s;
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

fn seg_width(segs: &[Seg]) -> usize {
    segs.iter().map(|(t, _)| width(t)).sum()
}

/// Spans for styled runs, merging neighbours of the same style.
fn to_spans(segs: Vec<Seg>) -> Vec<Span<'static>> {
    let mut merged: Vec<Seg> = Vec::new();
    for (t, st) in segs.into_iter().filter(|(t, _)| !t.is_empty()) {
        match merged.last_mut() {
            Some((lt, ls)) if *ls == st => lt.push_str(&t),
            _ => merged.push((t, st)),
        }
    }
    merged
        .into_iter()
        .map(|(t, st)| Span::styled(t.replace(PAD, " "), st))
        .collect()
}

/// Greedy word wrap of styled runs to `w` columns, like [`wrap`]: leading
/// indentation is kept on every line and over-long words are split.
fn wrap_segs(segs: &[Seg], w: usize) -> Vec<Vec<Span<'static>>> {
    let w = w.max(1);
    // words (runs of non-space, possibly in several styles) and the
    // single spaces between them
    enum Tok {
        Word(Vec<Seg>),
        Space(Style),
    }
    let mut toks: Vec<Tok> = Vec::new();
    let mut indent = 0;
    let mut leading = true;
    for (text, st) in segs {
        for ch in text.chars() {
            if ch == ' ' {
                if leading {
                    indent += 1;
                } else {
                    toks.push(Tok::Space(*st));
                }
                continue;
            }
            leading = false;
            match toks.last_mut() {
                Some(Tok::Word(word)) => match word.last_mut() {
                    Some((t, s)) if s == st => t.push(ch),
                    _ => word.push((ch.to_string(), *st)),
                },
                _ => toks.push(Tok::Word(vec![(ch.to_string(), *st)])),
            }
        }
    }
    let indent = if indent < w { indent } else { 0 };
    let mut lines: Vec<Vec<Seg>> = Vec::new();
    let mut line: Vec<Seg> = Vec::new();
    let mut lw = 0;
    let mut spaces: Vec<Seg> = Vec::new();
    for tok in toks {
        let word = match tok {
            Tok::Space(st) => {
                spaces.push((" ".into(), st));
                continue;
            }
            Tok::Word(word) => word,
        };
        let ww = seg_width(&word);
        let sw = if line.is_empty() { 0 } else { spaces.len() };
        if line.is_empty() {
            spaces.clear();
            if indent > 0 && indent + ww <= w {
                line.push((" ".repeat(indent), Style::default()));
                lw = indent;
            }
        }
        if lw + sw + ww <= w {
            line.append(&mut spaces);
            line.extend(word);
            lw += sw + ww;
            continue;
        }
        spaces.clear();
        if !line.is_empty() {
            lines.push(std::mem::take(&mut line));
            lw = 0;
            if indent > 0 && indent + ww <= w {
                line.push((" ".repeat(indent), Style::default()));
                lw = indent;
            }
        }
        if lw + ww <= w {
            line.extend(word);
            lw += ww;
            continue;
        }
        // split a word longer than the width
        for (text, st) in word {
            for ch in text.chars() {
                let cw = ch.width().unwrap_or(0);
                if lw + cw > w && lw > 0 {
                    lines.push(std::mem::take(&mut line));
                    lw = 0;
                }
                match line.last_mut() {
                    Some((t, s)) if *s == st => t.push(ch),
                    _ => line.push((ch.to_string(), st)),
                }
                lw += cw;
            }
        }
    }
    lines.push(line);
    lines.into_iter().map(to_spans).collect()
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

fn table_cells(row: &str) -> Vec<Vec<Seg>> {
    let row = row.trim().trim_start_matches('|');
    let row = row.strip_suffix('|').unwrap_or(row);
    row.split('|')
        .map(|c| inline(c.trim(), Style::default()))
        .collect()
}

/// Aligned columns when they fit in `w`, otherwise one wrapped line per row.
fn table(rows: &[Vec<Vec<Seg>>], w: usize) -> Vec<Line<'static>> {
    let cols = rows.iter().map(Vec::len).max().unwrap_or(0);
    let mut widths = vec![0; cols];
    for r in rows {
        for (c, cell) in r.iter().enumerate() {
            widths[c] = widths[c].max(seg_width(cell));
        }
    }
    let sep = " │ ";
    let total: usize = widths.iter().sum::<usize>() + width(sep) * cols.saturating_sub(1);
    let mut out = Vec::new();
    for (n, r) in rows.iter().enumerate() {
        let header = |st: Style| if n == 0 { st.patch(theme::bold()) } else { st };
        let empty = Vec::new();
        if total <= w {
            let mut spans = Vec::new();
            for (c, cw) in widths.iter().enumerate() {
                if c > 0 {
                    spans.push(Span::styled(sep, theme::dim()));
                }
                let cell = r.get(c).unwrap_or(&empty);
                let cell: Vec<Seg> = cell
                    .iter()
                    .map(|(t, st)| (t.clone(), header(*st)))
                    .collect();
                let pad = if c + 1 == cols {
                    0
                } else {
                    cw - seg_width(&cell)
                };
                spans.extend(to_spans(cell));
                if pad > 0 {
                    spans.push(Span::raw(" ".repeat(pad)));
                }
            }
            out.push(Line::from(spans));
            if n == 0 {
                let rule: Vec<String> = widths.iter().map(|w| "─".repeat(*w)).collect();
                out.push(Line::styled(rule.join("─┼─"), theme::dim()));
            }
        } else {
            let mut joined: Vec<Seg> = Vec::new();
            for (c, cell) in r.iter().enumerate() {
                if c > 0 {
                    joined.push((sep.to_string(), theme::dim()));
                }
                joined.extend(cell.iter().map(|(t, st)| (t.clone(), header(*st))));
            }
            out.extend(wrap_segs(&joined, w).into_iter().map(Line::from));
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
            ("b" | "strong", _) => out.push_str("**"),
            ("i" | "em", _) => out.push('*'),
            ("s" | "del" | "strike", _) => out.push_str("~~"),
            _ => {} // a, sub, sup, span, ...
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
        assert_eq!(
            text,
            vec![
                "Summary",
                "",
                "☑ done",
                &format!("  code{}", " ".repeat(34))
            ]
        );
    }

    fn plain(body: &str, w: usize) -> Vec<String> {
        markdown(body, w)
            .iter()
            .map(|l| l.to_string().trim_end().to_string())
            .collect()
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

    /// Copilot's current review format (late 2026): plain markdown with an
    /// emoji verdict heading, bold section labels, a per-file table and a
    /// review-effort footer, with no HTML.
    #[test]
    fn copilot_review_markdown() {
        let body = "### 🟡 Changes recommended\n\n**1 open issue**\n\n**What changed in this PR**\n\nAdds a `RetryPolicy` to the HTTP client.\n\n**Changes:**\n- Adds a `retry` module with `RetryPolicy::run`.\n- Routes `Client::send` through the policy.\n\n| File | Description |\n| ---- | ----------- |\n| src/retry.rs | New retry policy. |\n| src/client.rs | Sends requests through the policy. |\n\nReview effort: Balanced";
        assert_eq!(
            plain(body, 60),
            vec![
                "🟡 Changes recommended",
                "",
                "1 open issue",
                "",
                "What changed in this PR",
                "",
                "Adds a  RetryPolicy  to the HTTP client.",
                "",
                "Changes:",
                "• Adds a  retry  module with  RetryPolicy::run .",
                "• Routes  Client::send  through the policy.",
                "",
                "File          │ Description",
                "──────────────┼───────────────────────────────────",
                "src/retry.rs  │ New retry policy.",
                "src/client.rs │ Sends requests through the policy.",
                "",
                "Review effort: Balanced",
            ]
        );
    }

    /// A Copilot line comment: a bold title, the explanation, then a
    /// suggested change.
    #[test]
    fn copilot_line_comment() {
        let body = "**Treat every 2xx status as success**\n\nOnly `200 OK` counts as success here.\n```suggestion\n                    s if s.is_success() => Ok(resp),\n```";
        assert_eq!(
            plain(body, 60),
            vec![
                "Treat every 2xx status as success",
                "",
                "Only  200 OK  counts as success here.",
                "Suggested change:",
                "                      s if s.is_success() => Ok(resp),",
            ]
        );
    }

    #[test]
    fn suggestion_and_inline_html() {
        let body = "[nitpick] Use <code>Vec&lt;u8&gt;</code> here.<br>See [docs](https://x.y).\n```suggestion\nlet a = Vec::<u8>::new(); // <b>kept</b>\n```";
        assert_eq!(
            plain(body, 80),
            vec![
                "[nitpick] Use  Vec<u8>  here.",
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

    /// (text, bold, italic, code) for each span of each line.
    fn styled(body: &str, w: usize) -> Vec<Vec<(String, bool, bool, bool)>> {
        markdown(body, w)
            .into_iter()
            .map(|l| {
                l.spans
                    .into_iter()
                    .map(|s| {
                        let m = s.style.add_modifier;
                        (
                            s.content.to_string(),
                            m.contains(Modifier::BOLD),
                            m.contains(Modifier::ITALIC),
                            s.style.bg == theme::inline_code().bg,
                        )
                    })
                    .collect()
            })
            .collect()
    }

    fn sp(t: &str, b: bool, i: bool, c: bool) -> (String, bool, bool, bool) {
        (t.to_string(), b, i, c)
    }

    #[test]
    fn inline_styles() {
        assert_eq!(
            styled("Use **`checked_pow`** or _cap_ it, *really*.", 80),
            vec![vec![
                sp("Use ", false, false, false),
                sp(" checked_pow ", true, false, true),
                sp(" or ", false, false, false),
                sp("cap", false, true, false),
                sp(" it, ", false, false, false),
                sp("really", false, true, false),
                sp(".", false, false, false),
            ]]
        );
    }

    #[test]
    fn markers_that_dont_pair_stay() {
        let p = |s: &str| plain(s, 80).join("\n");
        assert_eq!(p("snake_case_name and a_b"), "snake_case_name and a_b");
        assert_eq!(p("2 * 3 * 4 and a lone *"), "2 * 3 * 4 and a lone *");
        assert_eq!(
            p(r"\*not italic\* and `unclosed"),
            "*not italic* and `unclosed"
        );
        assert_eq!(p("``has ` inside``"), " has ` inside");
        assert_eq!(p("~~gone~~ <del>also</del>"), "gone also");
    }

    #[test]
    fn code_padding_wraps_with_the_code() {
        // the pill's padding never starts or ends a line on its own
        let lines = plain("aaaa `bbbb` cccc", 11);
        assert_eq!(lines, vec!["aaaa  bbbb", "cccc"]);
        let spans = &markdown("aaaa `bbbb` cccc", 11)[0].spans;
        assert_eq!(spans.last().unwrap().style.bg, theme::inline_code().bg);
    }

    #[test]
    fn blank_lines_inside_indented_code_stay_tinted() {
        let lines = markdown("text\n\n    a\n\n    b\n\nafter", 20);
        let tinted: Vec<bool> = lines
            .iter()
            .map(|l| {
                l.spans
                    .first()
                    .is_some_and(|s| s.style == theme::code_block())
            })
            .collect();
        assert_eq!(tinted, vec![false, false, true, true, true, false, false]);
    }

    #[test]
    fn indented_code_blocks() {
        let body = "**src/retry.rs:42**\n\n    let d = 2u32.pow(n);\n\n* overflows\n\n    still part of the item\n\ntext";
        let lines = markdown(body, 60);
        let text: Vec<String> = lines
            .iter()
            .map(|l| l.to_string().trim_end().to_string())
            .collect();
        assert_eq!(
            text,
            vec![
                "src/retry.rs:42",
                "",
                "  let d = 2u32.pow(n);",
                "",
                "• overflows",
                "",
                "    still part of the item",
                "",
                "text",
            ]
        );
        assert!(lines[0].spans[0]
            .style
            .add_modifier
            .contains(Modifier::BOLD));
        // code blocks are tinted across the whole width
        assert_eq!(lines[2].spans[0].style, theme::code_block());
        assert_eq!(lines[2].width(), 60);
        assert_ne!(lines[6].spans[0].style, theme::code_block());
    }
}
