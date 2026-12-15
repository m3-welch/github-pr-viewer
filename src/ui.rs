//! Rendering. Layout adapts to the pane: a reviewers/labels sidebar appears
//! from 100 columns, tab names shorten below 70, and below 40x10 only a
//! size message is drawn.

use ratatui::layout::{Constraint, Layout, Rect};
use ratatui::style::{Color, Modifier, Style};
use ratatui::text::{Line, Span};
use ratatui::widgets::{Block, BorderType, Clear, Paragraph};
use ratatui::Frame;

use crate::app::{App, ComposeTarget, Modal, PrView, Tab};
use crate::diff::{FileDiff, RowKind, Side};
use crate::gh::Write;
use crate::model::{CheckSummary, Label, PullRequest, ReviewThread};
use crate::text::{ago, markdown, parse_time, truncate, width, wrap};
use crate::theme;
use crate::timeline::Item;

pub const MIN_W: u16 = 40;
pub const MIN_H: u16 = 10;
const SIDEBAR_AT: u16 = 100;
const SIDEBAR_W: u16 = 30;

pub fn draw(f: &mut Frame, app: &mut App) {
    let area = f.area();
    if area.width < MIN_W || area.height < MIN_H {
        let msg = format!(
            "needs ≥{MIN_W}x{MIN_H}\n(now {}x{})",
            area.width, area.height
        );
        f.render_widget(Paragraph::new(msg).style(theme::dim()), area);
        return;
    }
    let [body, footer] = Layout::vertical([Constraint::Min(1), Constraint::Length(1)]).areas(area);
    if app.pr.is_some() {
        draw_pr(f, app, body);
    } else {
        draw_list(f, app, body);
    }
    draw_footer(f, app, footer);
    draw_modal(f, app, area);
}

// ---------------------------------------------------------------- list

fn draw_list(f: &mut Frame, app: &mut App, area: Rect) {
    let repo = app
        .repo
        .as_ref()
        .map(|r| r.full())
        .unwrap_or_else(|| "GitHub".into());
    let state = app.list.state.map(|s| s.arg()).unwrap_or("open");
    let w = area.width as usize;
    let mut lines: Vec<Line> = vec![
        Line::from(vec![
            Span::styled(format!(" {repo}"), theme::bold()),
            Span::styled(" · Pull requests · ", theme::dim()),
            Span::styled(state.to_string(), theme::accent()),
            Span::styled(
                if app.list.loaded {
                    format!(" ({})", app.list.items.len())
                } else {
                    String::new()
                },
                theme::dim(),
            ),
        ]),
        Line::styled("─".repeat(w), theme::dim()),
    ];
    let header = lines.len();
    if let Some(e) = &app.list.error {
        for l in wrap(e, w.saturating_sub(2)) {
            lines.push(Line::styled(format!(" {l}"), theme::red()));
        }
        f.render_widget(Paragraph::new(lines), area);
        return;
    }
    if app.list.loaded && app.list.items.is_empty() {
        lines.push(Line::styled(
            format!(" No {state} pull requests."),
            theme::dim(),
        ));
        lines.push(Line::styled(" Press s to show other states.", theme::dim()));
    }
    let avail = (area.height as usize).saturating_sub(header);
    let per = 3;
    let visible = (avail / per).max(1);
    let first = app.list.sel.saturating_sub(visible - 1);
    for (i, p) in app.list.items.iter().enumerate().skip(first).take(visible) {
        let sel = i == app.list.sel;
        let mark = if sel {
            Span::styled("▌", theme::accent())
        } else {
            Span::raw(" ")
        };
        let (icon, istyle) = theme::pr_icon(&p.state, p.is_draft);
        let checks = CheckSummary::of(&p.status_check_rollup);
        let mut right: Vec<Span> = Vec::new();
        if let Some(st) = checks.overall() {
            let (ci, cs) = theme::check(st);
            right.push(Span::styled(ci, cs));
        }
        if let Some((d, ds)) = theme::decision(&p.review_decision) {
            right.push(Span::raw(" "));
            right.push(Span::styled(d.split(' ').next().unwrap_or(""), ds));
        }
        let right_w: usize = right.iter().map(|s| s.width()).sum();
        let title_w = w.saturating_sub(5 + right_w + 1);
        let title = truncate(&p.title, title_w);
        let pad = title_w.saturating_sub(width(&title));
        let tstyle = if sel { theme::bold() } else { Style::default() };
        let mut l1 = vec![
            mark.clone(),
            Span::styled(format!("{icon} "), istyle),
            Span::styled(title, tstyle),
            Span::raw(" ".repeat(pad + 1)),
        ];
        l1.extend(right);
        lines.push(Line::from(l1));

        let mut meta = format!(
            "#{} by {} · updated {}",
            p.number,
            p.author.as_ref().map(|a| a.name()).unwrap_or("ghost"),
            ago(&p.updated_at, app.now)
        );
        if app.list.current == Some(p.number) {
            meta.push_str(" · your branch");
        }
        if w > 70 {
            meta.push_str(&format!(
                " · {} · +{} −{}",
                p.head_ref_name, p.additions, p.deletions
            ));
        }
        let mut l2 = vec![
            mark.clone(),
            Span::styled(
                format!("  {}", truncate(&meta, w.saturating_sub(4))),
                theme::dim(),
            ),
        ];
        let used = width(&meta) + 3;
        if w > used + 4 {
            let mut room = w - used - 2;
            for lab in &p.labels {
                let pill = label_span(lab);
                if pill.width() + 1 > room {
                    break;
                }
                room -= pill.width() + 1;
                l2.push(Span::raw(" "));
                l2.push(pill);
            }
        }
        lines.push(Line::from(l2));
        lines.push(Line::default());
    }
    f.render_widget(Paragraph::new(lines), area);
}

fn label_span(l: &Label) -> Span<'static> {
    let bg = hex_color(&l.color);
    let fg = match bg {
        Some(Color::Rgb(r, g, b))
            if (r as u32 * 299 + g as u32 * 587 + b as u32 * 114) / 1000 < 140 =>
        {
            Color::White
        }
        Some(_) => Color::Black,
        None => Color::Reset,
    };
    let style = match bg {
        Some(bg) => Style::default().bg(bg).fg(fg),
        None => theme::accent(),
    };
    Span::styled(format!(" {} ", l.name), style)
}

fn hex_color(s: &str) -> Option<Color> {
    let s = s.trim_start_matches('#');
    if s.len() != 6 {
        return None;
    }
    let p = |i: usize| u8::from_str_radix(&s[i..i + 2], 16).ok();
    Some(Color::Rgb(p(0)?, p(2)?, p(4)?))
}

// ---------------------------------------------------------------- PR

fn draw_pr(f: &mut Frame, app: &mut App, area: Rect) {
    let now = app.now;
    let repo = app.repo.as_ref().map(|r| r.full()).unwrap_or_default();
    let Some(pv) = app.pr.as_mut() else { return };
    let pr = &pv.detail.pr;
    let w = area.width as usize;

    // header: the title, then OWNER/REPO#N (just #N when narrow), since a
    // PR can come from any repository.
    let mut head: Vec<Line> = Vec::new();
    let num = if w >= 60 && !repo.is_empty() {
        format!(" {repo}#{}", pr.number)
    } else {
        format!(" #{}", pr.number)
    };
    for (i, l) in wrap(&pr.title, w.saturating_sub(width(&num) + 1))
        .into_iter()
        .take(2)
        .enumerate()
    {
        let mut spans = vec![Span::styled(format!(" {l}"), theme::bold())];
        if i == 0 {
            spans.push(Span::styled(num.clone(), theme::dim()));
        }
        head.push(Line::from(spans));
    }
    let (badge, bstyle) = theme::pr_state(&pr.state, pr.is_draft);
    let author = pr.author.as_ref().map(|a| a.name()).unwrap_or("ghost");
    let n = pr.commits.len();
    let verb = match pr.state.as_str() {
        "MERGED" => "merged",
        _ => "wants to merge",
    };
    let sub = format!(
        " {author} {verb} {n} commit{} into {} from {}",
        if n == 1 { "" } else { "s" },
        pr.base_ref_name,
        pr.head_ref_name
    );
    let diffstat = format!("  +{} −{}", pr.additions, pr.deletions);
    let sub_w = w.saturating_sub(width(badge) + width(&diffstat) + 1);
    head.push(Line::from(vec![
        Span::raw(" "),
        Span::styled(badge, bstyle),
        Span::styled(truncate(&sub, sub_w), theme::dim()),
        Span::styled(format!("  +{}", pr.additions), theme::green()),
        Span::styled(format!(" −{}", pr.deletions), theme::red()),
    ]));
    head.push(tabs_line(pv, w));
    let head_h = head.len() as u16;
    let [h, body] = Layout::vertical([Constraint::Length(head_h), Constraint::Min(1)]).areas(area);
    f.render_widget(Paragraph::new(head), h);

    match pv.tab {
        Tab::Conversation => draw_conversation(f, pv, body, now),
        Tab::Commits => draw_commits(f, pv, body, now),
        Tab::Checks => draw_checks(f, pv, body),
        Tab::Files => {
            if pv.diff_open {
                draw_diff(f, pv, body, now)
            } else {
                draw_files(f, pv, body)
            }
        }
    }
}

fn tabs_line(pv: &PrView, w: usize) -> Line<'static> {
    let pr = &pv.detail.pr;
    let counts = [
        pr.comments.len()
            + pv.detail
                .threads
                .iter()
                .map(|t| t.comments.len())
                .sum::<usize>(),
        pr.commits.len(),
        pr.status_check_rollup.len(),
        if pv.files.is_empty() {
            pr.files.len()
        } else {
            pv.files.len()
        },
    ];
    let short = w < 70;
    let mut spans = vec![Span::raw(" ")];
    for (i, t) in Tab::ALL.iter().enumerate() {
        let name = if short {
            match t {
                Tab::Conversation => "Conv",
                Tab::Commits => "Commits",
                Tab::Checks => "Checks",
                Tab::Files => "Files",
            }
        } else {
            t.title()
        };
        let label = format!(" {name} {} ", counts[i]);
        let style = if *t == pv.tab {
            Style::default()
                .add_modifier(Modifier::BOLD | Modifier::UNDERLINED)
                .fg(Color::Cyan)
        } else {
            theme::dim()
        };
        spans.push(Span::styled(label, style));
        if i < 3 {
            spans.push(Span::styled("│", theme::dim()));
        }
    }
    if let Some(st) = CheckSummary::of(&pr.status_check_rollup).overall() {
        let (ci, cs) = theme::check(st);
        if !short {
            spans.push(Span::raw("  "));
            spans.push(Span::styled(ci, cs));
        }
    }
    Line::from(spans)
}

// ---------------------------------------------------------------- conversation

fn draw_conversation(f: &mut Frame, pv: &mut PrView, area: Rect, now: i64) {
    let wide = area.width >= SIDEBAR_AT;
    let (main, side) = if wide {
        let [m, s] =
            Layout::horizontal([Constraint::Min(40), Constraint::Length(SIDEBAR_W)]).areas(area);
        (m, Some(s))
    } else {
        (area, None)
    };
    // Leave a column between the cards and the sidebar's rule.
    let w = main.width as usize - usize::from(wide);
    let mut lines: Vec<Line> = Vec::new();
    let mut ranges = Vec::with_capacity(pv.timeline.len());
    for (i, item) in pv.timeline.iter().enumerate() {
        // A review's threads hang directly under it; everything else is
        // separated by a blank line.
        let attached = matches!(item, Item::ReviewThread(_))
            && matches!(
                pv.timeline.get(i.wrapping_sub(1)),
                Some(Item::Review { .. })
            );
        if i > 0 && !attached {
            lines.push(Line::from(vec![
                Span::raw(" "),
                Span::styled("│", theme::dim()),
            ]));
        }
        let start = lines.len();
        let sel = i == pv.conv_sel;
        let border = if sel { theme::accent() } else { theme::dim() };
        let body = item_lines(pv, item, w.saturating_sub(3), now, border);
        lines.extend(on_spine(body, item_node(pv, item), sel));
        ranges.push((start, lines.len()));
    }
    lines.push(Line::default());
    lines.extend(merge_box(pv, w, now, !wide));

    let h = main.height as usize;
    pv.page = h.saturating_sub(2).max(1);
    let max_scroll = lines.len().saturating_sub(h);
    if pv.conv_follow {
        if let Some(&(s, e)) = ranges.get(pv.conv_sel) {
            if s < pv.conv_scroll {
                pv.conv_scroll = s;
            } else if e > pv.conv_scroll + h {
                pv.conv_scroll = s.max(e.saturating_sub(h)).min(s);
                if e - s <= h {
                    pv.conv_scroll = e - h;
                }
            }
        }
        pv.conv_follow = false;
    }
    pv.conv_scroll = pv.conv_scroll.min(max_scroll);
    let shown: Vec<Line> = lines.into_iter().skip(pv.conv_scroll).take(h).collect();
    f.render_widget(Paragraph::new(shown), main);
    if let Some(s) = side {
        draw_sidebar(f, pv, s);
    }
}

/// The mark an item puts on the timeline line: a dot for comments, the
/// review state for reviews, a small circle for pushed commits, and a branch
/// for each thread hanging off its review.
fn item_node(pv: &PrView, item: &Item) -> Option<(&'static str, Style)> {
    match item {
        Item::Description | Item::Comment(_) => Some(("●", theme::dim())),
        Item::Review { review, .. } => {
            let (icon, style, _) = theme::review_state(&pv.detail.pr.reviews[*review].state);
            Some((icon, style))
        }
        Item::ReviewThread(_) => Some(("├", theme::dim())),
        Item::Thread(_) => Some(("◆", theme::dim())),
        Item::Commits(_) => Some(("○", theme::dim())),
    }
}

/// Hang an item's lines off the timeline line: its node on the first line
/// (joined to a card's top border with `─`), the line itself beside the rest.
/// The selected item's stretch of line is heavy and accented.
fn on_spine(
    body: Vec<Line<'static>>,
    node: Option<(&'static str, Style)>,
    sel: bool,
) -> Vec<Line<'static>> {
    let (bar, bar_style) = if sel {
        ("┃", theme::accent().add_modifier(Modifier::BOLD))
    } else {
        ("│", theme::dim())
    };
    let link_style = if sel { theme::accent() } else { theme::dim() };
    body.into_iter()
        .enumerate()
        .map(|(k, mut l)| {
            let starts_card = |s: Option<&Span>| s.is_some_and(|s| s.content.starts_with('╭'));
            let (mark, link) = match node {
                // A branch off the line: draw the indent before the thread
                // as a line too, into the card's corner.
                Some(("├", _)) if k == 0 => {
                    let into_card = starts_card(l.spans.get(1));
                    if let Some(first) = l.spans.first_mut() {
                        let n = first.content.chars().count();
                        if n > 0 && first.content.trim().is_empty() {
                            let dashes = if into_card { n } else { n - 1 };
                            *first = Span::styled(
                                format!("{}{}", "─".repeat(dashes), " ".repeat(n - dashes)),
                                link_style,
                            );
                        }
                    }
                    (
                        Span::styled(if sel { "┣" } else { "├" }, bar_style),
                        Span::styled("─", link_style),
                    )
                }
                Some((g, st)) if k == 0 => {
                    let st = if sel {
                        st.patch(theme::accent()).add_modifier(Modifier::REVERSED)
                    } else {
                        st
                    };
                    let link = if starts_card(l.spans.first()) {
                        Span::styled("─", link_style)
                    } else {
                        Span::raw(" ")
                    };
                    (Span::styled(g, st), link)
                }
                _ => (Span::styled(bar, bar_style), Span::raw(" ")),
            };
            let mut spans = vec![Span::raw(" "), mark, link];
            spans.extend(l.spans);
            Line::from(spans)
        })
        .collect()
}

fn association(a: &str) -> String {
    match a {
        "OWNER" => "Owner".into(),
        "MEMBER" => "Member".into(),
        "COLLABORATOR" => "Collaborator".into(),
        "CONTRIBUTOR" => "Contributor".into(),
        "FIRST_TIME_CONTRIBUTOR" => "First-time contributor".into(),
        _ => String::new(),
    }
}

fn indent(lines: Vec<Line<'static>>, n: usize) -> Vec<Line<'static>> {
    lines
        .into_iter()
        .map(|l| {
            let mut spans = vec![Span::raw(" ".repeat(n))];
            spans.extend(l.spans);
            Line::from(spans)
        })
        .collect()
}

/// A row inside a [`card`].
pub enum Row {
    Text(Line<'static>),
    /// A thin rule between comments.
    Rule,
}

/// A rounded box with a title in its top border:
///
/// ```text
/// ╭─ alice commented · 4d ago ────── Member ─╮
/// │ body                                     │
/// ╰─ a reply · x resolve ────────────────────╯
/// ```
///
/// Body lines must already fit `w - 4` columns.
pub fn card(
    title: Vec<Span<'static>>,
    right: Vec<Span<'static>>,
    body: Vec<Row>,
    footer: Vec<Span<'static>>,
    w: usize,
    border: Style,
) -> Vec<Line<'static>> {
    let w = w.max(12);
    let span_w = |s: &[Span]| s.iter().map(|x| x.width()).sum::<usize>();
    let mut out = Vec::with_capacity(body.len() + 2);

    let mut right = right;
    if 3 + span_w(&title) + 1 + span_w(&right) + 3 > w {
        right.clear();
    }
    let mut top = vec![Span::styled("╭─ ", border)];
    let mut used = 3;
    let room = w.saturating_sub(6 + span_w(&right) + if right.is_empty() { 0 } else { 2 });
    for s in title {
        let left = room.saturating_sub(used - 3);
        if left == 0 {
            break;
        }
        let t = truncate(&s.content, left);
        used += width(&t);
        top.push(Span::styled(t, s.style));
    }
    top.push(Span::styled(" ", border));
    used += 1;
    let rw = span_w(&right);
    let fill = w.saturating_sub(used + rw + if rw > 0 { 3 } else { 0 } + 1);
    top.push(Span::styled("─".repeat(fill), border));
    if rw > 0 {
        top.push(Span::styled(" ", border));
        top.extend(right);
        top.push(Span::styled(" ─", border));
    }
    top.push(Span::styled("╮", border));
    out.push(Line::from(top));

    let inner = w - 4;
    for row in body {
        match row {
            Row::Rule => out.push(Line::from(vec![
                Span::styled("├", border),
                Span::styled("┄".repeat(w - 2), theme::dim()),
                Span::styled("┤", border),
            ])),
            Row::Text(l) => {
                let lw = l.width();
                let mut spans = vec![Span::styled("│ ", border)];
                spans.extend(l.spans);
                spans.push(Span::raw(" ".repeat(inner.saturating_sub(lw))));
                spans.push(Span::styled(" │", border));
                out.push(Line::from(spans));
            }
        }
    }

    let fw = span_w(&footer);
    if fw > 0 && fw + 6 <= w {
        let mut bottom = vec![Span::styled("╰─ ", border)];
        bottom.extend(footer);
        bottom.push(Span::styled(
            format!(" {}╯", "─".repeat(w - 5 - fw)),
            border,
        ));
        out.push(Line::from(bottom));
    } else {
        out.push(Line::styled(format!("╰{}╯", "─".repeat(w - 2)), border));
    }
    out
}

fn text_rows(lines: Vec<Line<'static>>) -> Vec<Row> {
    lines.into_iter().map(Row::Text).collect()
}

fn who(a: &Option<crate::model::Actor>) -> String {
    a.as_ref().map(|a| a.name()).unwrap_or("ghost").to_string()
}

/// "who did-what · when" as spans for a card title or an event line.
fn byline(
    icon: Option<(&str, Style)>,
    who: &str,
    what: &str,
    when: &str,
    now: i64,
) -> Vec<Span<'static>> {
    let mut spans = Vec::new();
    if let Some((i, s)) = icon {
        spans.push(Span::styled(format!("{i} "), s));
    }
    spans.push(Span::styled(who.to_string(), theme::bold()));
    spans.push(Span::styled(format!(" {what}"), theme::dim()));
    let t = ago(when, now);
    if !t.is_empty() {
        spans.push(Span::styled(format!(" · {t}"), theme::dim()));
    }
    spans
}

/// Lines for one timeline entry. Comments and review bodies are cards;
/// events without text (an approval, pushed commits) are a single line, like
/// GitHub's timeline.
fn item_lines(pv: &PrView, item: &Item, w: usize, now: i64, border: Style) -> Vec<Line<'static>> {
    let pr = &pv.detail.pr;
    let inner = w.saturating_sub(4);
    match item {
        Item::Description => {
            let body = if pr.body.trim().is_empty() {
                vec![Line::styled("No description provided.", theme::dim())]
            } else {
                markdown(&pr.body, inner)
            };
            card(
                byline(
                    None,
                    &who(&pr.author),
                    "opened this pull request",
                    &pr.created_at,
                    now,
                ),
                vec![Span::styled("Author", theme::dim())],
                text_rows(body),
                vec![],
                w,
                border,
            )
        }
        Item::Comment(i) => {
            let c = &pr.comments[*i];
            let body = if c.is_minimized {
                let why = if c.minimized_reason.is_empty() {
                    String::new()
                } else {
                    format!(" ({})", c.minimized_reason.to_lowercase())
                };
                vec![Line::styled(
                    format!("This comment was hidden{why}."),
                    theme::dim(),
                )]
            } else {
                markdown(&c.body, inner)
            };
            let assoc = association(&c.author_association);
            card(
                byline(None, &who(&c.author), "commented", &c.created_at, now),
                if assoc.is_empty() {
                    vec![]
                } else {
                    vec![Span::styled(assoc, theme::dim())]
                },
                text_rows(body),
                vec![],
                w,
                border,
            )
        }
        Item::Review { review, threads } => {
            let r = &pr.reviews[*review];
            let (_, _, what) = theme::review_state(&r.state);
            let title = byline(None, &who(&r.author), what, &r.submitted_at, now);
            if r.body.trim().is_empty() {
                let mut l = title;
                if !threads.is_empty() {
                    let n = threads.len();
                    l.push(Span::styled(
                        format!(" · {n} conversation{}", if n == 1 { "" } else { "s" }),
                        theme::dim(),
                    ));
                }
                return vec![Line::from(l)];
            }
            card(
                title,
                vec![],
                text_rows(markdown(&r.body, inner)),
                vec![],
                w,
                border,
            )
        }
        Item::ReviewThread(t) => {
            let th = &pv.detail.threads[*t];
            indent(
                thread_card(
                    th,
                    w.saturating_sub(4),
                    now,
                    pv.expanded.contains(&th.id),
                    true,
                    border,
                ),
                4,
            )
        }
        Item::Thread(t) => {
            let th = &pv.detail.threads[*t];
            let mut out = vec![Line::from(byline(
                None,
                &who(&th.comments.first().and_then(|c| c.author.clone())),
                "left a review comment",
                th.created_at(),
                now,
            ))];
            out.extend(indent(
                thread_card(
                    th,
                    w.saturating_sub(4),
                    now,
                    pv.expanded.contains(&th.id),
                    true,
                    border,
                ),
                4,
            ));
            out
        }
        Item::Commits(cs) => {
            let n = cs.len();
            let what = format!("added {n} commit{}", if n == 1 { "" } else { "s" });
            let mut out = vec![Line::from(byline(
                None,
                &pr.commits[cs[0]].author_name(),
                &what,
                &pr.commits[cs[n - 1]].committed_date,
                now,
            ))];
            for &c in cs {
                let c = &pr.commits[c];
                out.push(Line::from(vec![
                    Span::styled(format!("    {} ", c.short_oid()), theme::accent()),
                    Span::raw(truncate(&c.message_headline, w.saturating_sub(13))),
                ]));
            }
            out
        }
    }
}

/// A review thread as a card: file and line in the title, the diff lines it
/// is on, then each comment, divided by thin rules. A resolved thread is
/// one line until expanded.
pub fn thread_card(
    th: &ReviewThread,
    w: usize,
    now: i64,
    expanded: bool,
    show_hunk: bool,
    border: Style,
) -> Vec<Line<'static>> {
    let n = th.comments.len();
    let mut badges = Vec::new();
    if th.is_resolved {
        badges.push(Span::styled(
            "Resolved",
            Style::default().fg(Color::Magenta),
        ));
    }
    if th.is_outdated {
        if !badges.is_empty() {
            badges.push(Span::styled(" · ", theme::dim()));
        }
        badges.push(Span::styled("Outdated", Style::default().fg(Color::Yellow)));
    }
    if th.is_resolved && !expanded {
        let mut spans = vec![
            Span::styled("▸ ", border),
            Span::styled(
                truncate(&th.location(), w.saturating_sub(40)),
                theme::link(),
            ),
            Span::raw("  "),
        ];
        spans.extend(badges);
        spans.push(Span::styled(
            format!(
                " · {n} comment{} · Enter to show",
                if n == 1 { "" } else { "s" }
            ),
            theme::dim(),
        ));
        return vec![Line::from(spans)];
    }

    let inner = w.saturating_sub(4);
    let mut body = Vec::new();
    if show_hunk {
        if let Some(c) = th.comments.first() {
            let hunk: Vec<&str> = c
                .diff_hunk
                .lines()
                .filter(|l| !l.starts_with("@@"))
                .collect();
            for l in hunk.iter().skip(hunk.len().saturating_sub(3)) {
                let style = match l.chars().next() {
                    Some('+') => theme::add_row(),
                    Some('-') => theme::del_row(),
                    _ => theme::code(),
                };
                body.push(Row::Text(Line::styled(
                    truncate(&l.replace('\t', "    "), inner),
                    style,
                )));
            }
            if !hunk.is_empty() {
                body.push(Row::Rule);
            }
        }
    }
    for (i, c) in th.comments.iter().enumerate() {
        if i > 0 {
            body.push(Row::Rule);
        }
        body.push(Row::Text(Line::from(
            byline(None, &who(&c.author), "", &c.created_at, now)
                .into_iter()
                .filter(|s| s.content != " ")
                .collect::<Vec<_>>(),
        )));
        body.extend(text_rows(markdown(&c.body, inner)));
    }
    let footer = vec![Span::styled(
        if th.is_resolved {
            "a reply · x unresolve"
        } else {
            "a reply · x resolve"
        },
        theme::dim(),
    )];
    card(
        vec![Span::styled(th.location(), theme::link())],
        badges,
        body,
        footer,
        w,
        border,
    )
}

/// GitHub's box at the end of the conversation: reviews, checks, mergeability.
fn merge_box(pv: &PrView, w: usize, now: i64, with_sidebar: bool) -> Vec<Line<'static>> {
    let pr = &pv.detail.pr;
    let mut out = vec![Line::styled(
        format!("──── Merge status {}", "─".repeat(w.saturating_sub(18))),
        theme::dim(),
    )];
    let item = |icon: &str, style: Style, text: String| {
        Line::from(vec![
            Span::raw("  "),
            Span::styled(format!("{icon} "), style),
            Span::raw(text),
        ])
    };

    match theme::decision(&pr.review_decision) {
        Some((d, s)) => out.push(Line::from(vec![
            Span::raw("  "),
            Span::styled(d.to_string(), s.add_modifier(Modifier::BOLD)),
        ])),
        None if !pr.latest_reviews.is_empty() => out.push(Line::styled("  Reviews", theme::bold())),
        None => {}
    }
    for r in &pr.latest_reviews {
        let (icon, style, what) = theme::review_state(&r.state);
        let who = r.author.as_ref().map(|a| a.name()).unwrap_or("ghost");
        let again = if rerequested(pr, who) {
            " · re-requested"
        } else {
            ""
        };
        out.push(Line::from(vec![
            Span::raw("    "),
            Span::styled(format!("{icon} "), style),
            Span::raw(who.to_string()),
            Span::styled(
                format!(" {what} · {}{again}", ago(&r.submitted_at, now)),
                theme::dim(),
            ),
        ]));
    }
    for rr in pr
        .review_requests
        .iter()
        .filter(|rr| !reviewed(pr, &rr.login))
    {
        out.push(Line::from(vec![
            Span::raw("    "),
            Span::styled("○ ", theme::yellow()),
            Span::raw(rr.display()),
            Span::styled(" review requested", theme::dim()),
        ]));
    }

    let cs = CheckSummary::of(&pr.status_check_rollup);
    if let Some(st) = cs.overall() {
        let (icon, style) = theme::check(st);
        let headline = match st {
            crate::model::CheckState::Failure => "Some checks were not successful",
            crate::model::CheckState::Pending => "Some checks haven't completed yet",
            _ => "All checks have passed",
        };
        let mut parts = Vec::new();
        if cs.success > 0 {
            parts.push(format!("{} successful", cs.success));
        }
        if cs.failure > 0 {
            parts.push(format!("{} failing", cs.failure));
        }
        if cs.pending > 0 {
            parts.push(format!("{} in progress", cs.pending));
        }
        if cs.skipped > 0 {
            parts.push(format!("{} skipped", cs.skipped));
        }
        out.push(item(icon, style, headline.into()));
        out.push(Line::styled(
            format!("    {}", parts.join(", ")),
            theme::dim(),
        ));
    }

    let (icon, style, text) = match (
        pr.state.as_str(),
        pr.is_draft,
        pr.mergeable.as_str(),
        pr.merge_state_status.as_str(),
    ) {
        ("MERGED", ..) => (
            "⇄",
            theme::purple(),
            format!("Merged {}", ago(&pr.merged_at, now)),
        ),
        ("CLOSED", ..) => (
            "⊘",
            theme::red(),
            format!("Closed {}", ago(&pr.closed_at, now)),
        ),
        (_, true, ..) => (
            "◌",
            theme::dim(),
            "This pull request is still a draft".into(),
        ),
        (_, _, "CONFLICTING", _) => (
            "✗",
            theme::red(),
            "This branch has conflicts that must be resolved".into(),
        ),
        (_, _, _, "BEHIND") => (
            "○",
            theme::yellow(),
            "This branch is out-of-date with the base branch".into(),
        ),
        (_, _, _, "BLOCKED") => ("○", theme::yellow(), "Merging is blocked".into()),
        (_, _, _, "UNSTABLE") => (
            "○",
            theme::yellow(),
            "Can be merged, but some checks are failing".into(),
        ),
        (_, _, _, "CLEAN") | (_, _, _, "HAS_HOOKS") => {
            ("✓", theme::green(), "Ready to merge".into())
        }
        _ => ("○", theme::dim(), "Checking mergeability…".into()),
    };
    out.push(item(icon, style, text));

    if with_sidebar {
        if !pr.assignees.is_empty() {
            out.push(Line::from(vec![
                Span::styled("  Assignees ", theme::dim()),
                Span::raw(
                    pr.assignees
                        .iter()
                        .map(|a| a.name().to_string())
                        .collect::<Vec<_>>()
                        .join(", "),
                ),
            ]));
        }
        if !pr.labels.is_empty() {
            let mut spans = vec![Span::styled("  Labels ", theme::dim())];
            for l in &pr.labels {
                spans.push(label_span(l));
                spans.push(Span::raw(" "));
            }
            out.push(Line::from(spans));
        }
    }
    if !pr.url.is_empty() {
        out.push(Line::styled(format!("  {}", pr.url), theme::link()));
    }
    out
}

/// A reviewer who reviewed and was asked to review again.
fn rerequested(pr: &PullRequest, login: &str) -> bool {
    pr.review_requests.iter().any(|r| r.login == login)
}

fn reviewed(pr: &PullRequest, login: &str) -> bool {
    !login.is_empty()
        && pr
            .latest_reviews
            .iter()
            .any(|r| r.author.as_ref().is_some_and(|a| a.login == login))
}

fn draw_sidebar(f: &mut Frame, pv: &PrView, area: Rect) {
    let pr = &pv.detail.pr;
    let w = area.width.saturating_sub(2) as usize;
    let mut l: Vec<Line> = Vec::new();
    let section = |l: &mut Vec<Line>, t: &str| {
        if !l.is_empty() {
            l.push(Line::default());
        }
        l.push(Line::styled(t.to_string(), theme::bold()));
    };
    section(&mut l, "Reviewers");
    let mut any = false;
    for r in &pr.latest_reviews {
        let (icon, style, _) = theme::review_state(&r.state);
        let who = r.author.as_ref().map(|a| a.name()).unwrap_or("ghost");
        let mut spans = vec![
            Span::styled(format!("{icon} "), style),
            Span::raw(truncate(who, w - 4)),
        ];
        if rerequested(pr, who) {
            spans.push(Span::styled(" ↻", theme::yellow()));
        }
        l.push(Line::from(spans));
        any = true;
    }
    for rr in pr
        .review_requests
        .iter()
        .filter(|rr| !reviewed(pr, &rr.login))
    {
        l.push(Line::from(vec![
            Span::styled("○ ", theme::yellow()),
            Span::raw(truncate(&rr.display(), w - 2)),
        ]));
        any = true;
    }
    if !any {
        l.push(Line::styled("No reviews", theme::dim()));
    }
    section(&mut l, "Assignees");
    if pr.assignees.is_empty() {
        l.push(Line::styled("No one assigned", theme::dim()));
    }
    for a in &pr.assignees {
        l.push(Line::raw(truncate(a.name(), w)));
    }
    section(&mut l, "Labels");
    if pr.labels.is_empty() {
        l.push(Line::styled("None yet", theme::dim()));
    }
    for lab in &pr.labels {
        let mut s = label_span(lab);
        s.content = truncate(&s.content, w).into();
        l.push(Line::from(s));
    }
    let open = pv.detail.threads.iter().filter(|t| !t.is_resolved).count();
    if !pv.detail.threads.is_empty() {
        section(&mut l, "Conversations");
        l.push(Line::from(vec![
            Span::raw(format!("{open} open")),
            Span::styled(
                format!(", {} resolved", pv.detail.threads.len() - open),
                theme::dim(),
            ),
        ]));
    }
    let block = Block::default()
        .borders(ratatui::widgets::Borders::LEFT)
        .border_style(theme::dim())
        .padding(ratatui::widgets::Padding::horizontal(1));
    f.render_widget(Paragraph::new(l).block(block), area);
}

// ---------------------------------------------------------------- commits / checks

fn list_window(sel: usize, n: usize, h: usize) -> usize {
    if n <= h {
        0
    } else {
        sel.saturating_sub(h / 2).min(n - h)
    }
}

fn draw_commits(f: &mut Frame, pv: &mut PrView, area: Rect, now: i64) {
    let commits = &pv.detail.pr.commits;
    let w = area.width as usize;
    let h = area.height as usize;
    pv.page = h.saturating_sub(1).max(1);
    let mut lines = Vec::new();
    if commits.is_empty() {
        lines.push(Line::styled(" No commits", theme::dim()));
    }
    let first = list_window(pv.commits_sel, commits.len(), h.saturating_sub(3));
    for (i, c) in commits.iter().enumerate().skip(first) {
        let sel = i == pv.commits_sel;
        let meta = format!("{} · {}", c.author_name(), ago(&c.committed_date, now));
        let room = w.saturating_sub(12 + width(&meta) + 2);
        let head = truncate(&c.message_headline, room);
        let pad = room.saturating_sub(width(&head));
        let base = if sel {
            theme::selected()
        } else {
            Style::default()
        };
        lines.push(Line::from(vec![
            Span::styled(
                format!(" {} ", if sel { "▌" } else { " " }),
                theme::accent(),
            ),
            Span::styled(format!("{}  ", c.short_oid()), theme::accent()),
            Span::styled(format!("{head}{}", " ".repeat(pad)), base),
            Span::styled(format!("  {meta}"), theme::dim()),
        ]));
        if sel && !c.message_body.trim().is_empty() {
            for l in wrap(c.message_body.trim(), w.saturating_sub(14))
                .into_iter()
                .take(6)
            {
                lines.push(Line::styled(format!("            {l}"), theme::dim()));
            }
        }
    }
    f.render_widget(Paragraph::new(lines), area);
}

fn duration(a: &str, b: &str) -> String {
    match (parse_time(a), parse_time(b)) {
        (Some(a), Some(b)) if b >= a => {
            let d = b - a;
            if d >= 3600 {
                format!("{}h {}m", d / 3600, d % 3600 / 60)
            } else if d >= 60 {
                format!("{}m {}s", d / 60, d % 60)
            } else {
                format!("{d}s")
            }
        }
        _ => String::new(),
    }
}

fn draw_checks(f: &mut Frame, pv: &mut PrView, area: Rect) {
    let checks = &pv.detail.pr.status_check_rollup;
    let w = area.width as usize;
    let h = area.height as usize;
    pv.page = h.saturating_sub(3).max(1);
    let cs = CheckSummary::of(checks);
    let mut lines = vec![Line::styled(
        format!(
            " {} checks · {} successful, {} failing, {} in progress, {} skipped",
            cs.total(),
            cs.success,
            cs.failure,
            cs.pending,
            cs.skipped
        ),
        theme::dim(),
    )];
    if checks.is_empty() {
        lines = vec![Line::styled(
            " No checks reported for this pull request",
            theme::dim(),
        )];
    }
    let first = list_window(pv.checks_sel, checks.len(), h.saturating_sub(3));
    for (i, c) in checks
        .iter()
        .enumerate()
        .skip(first)
        .take(h.saturating_sub(3))
    {
        let sel = i == pv.checks_sel;
        let (icon, style) = theme::check(c.state());
        let dur = duration(&c.started_at, &c.completed_at);
        let room = w.saturating_sub(6 + width(&dur) + 1);
        let name = truncate(&c.display_name(), room);
        let pad = room.saturating_sub(width(&name));
        lines.push(Line::from(vec![
            Span::styled(
                format!(" {} ", if sel { "▌" } else { " " }),
                theme::accent(),
            ),
            Span::styled(format!("{icon} "), style),
            Span::styled(
                format!("{name}{}", " ".repeat(pad)),
                if sel {
                    theme::selected()
                } else {
                    Style::default()
                },
            ),
            Span::styled(format!(" {dur}"), theme::dim()),
        ]));
    }
    if let Some(c) = checks.get(pv.checks_sel) {
        if !c.url().is_empty() {
            let at = (h as u16).saturating_sub(1);
            let r = Rect {
                x: area.x,
                y: area.y + at,
                width: area.width,
                height: 1,
            };
            f.render_widget(Paragraph::new(lines), Rect { height: at, ..area });
            f.render_widget(
                Paragraph::new(Line::styled(
                    format!(" {}", truncate(c.url(), w.saturating_sub(2))),
                    theme::link(),
                )),
                r,
            );
            return;
        }
    }
    f.render_widget(Paragraph::new(lines), area);
}

// ---------------------------------------------------------------- files

fn status_letter(s: &str) -> (&'static str, Style) {
    match s {
        "added" => ("A", theme::green()),
        "deleted" => ("D", theme::red()),
        "renamed" => ("R", theme::yellow()),
        _ => ("M", theme::yellow()),
    }
}

fn draw_files(f: &mut Frame, pv: &mut PrView, area: Rect) {
    let w = area.width as usize;
    let h = area.height as usize;
    pv.page = h.saturating_sub(2).max(1);
    let pr = &pv.detail.pr;
    let mut lines = vec![Line::from(vec![
        Span::styled(format!(" {} files changed ", pv.files.len()), theme::dim()),
        Span::styled(format!("+{}", pr.additions), theme::green()),
        Span::styled(format!(" −{}", pr.deletions), theme::red()),
        Span::styled(
            "   Enter to view the diff and comment on lines",
            theme::dim(),
        ),
    ])];
    if pv.files.is_empty() {
        lines.push(Line::styled(
            " The diff is not available (see the status line); file list:",
            theme::dim(),
        ));
        for c in &pr.files {
            lines.push(Line::raw(format!(
                "   {}  +{} −{}",
                c.path, c.additions, c.deletions
            )));
        }
        f.render_widget(Paragraph::new(lines), area);
        return;
    }
    let first = list_window(pv.files_sel, pv.files.len(), h.saturating_sub(1));
    for (i, fd) in pv.files.iter().enumerate().skip(first) {
        let sel = i == pv.files_sel;
        let (letter, ls) = status_letter(&fd.status);
        let threads = pv
            .detail
            .threads
            .iter()
            .filter(|t| t.path == fd.path)
            .count();
        let open = pv
            .detail
            .threads
            .iter()
            .filter(|t| t.path == fd.path && !t.is_resolved)
            .count();
        let stat = format!("+{} −{}", fd.additions(), fd.deletions());
        let talk = match (threads, open) {
            (0, _) => String::new(),
            (t, 0) => format!("  {t} resolved"),
            (_, o) => format!("  {o} open"),
        };
        let room = w.saturating_sub(6 + width(&stat) + width(&talk) + 1);
        let name = if fd.status == "renamed" {
            format!("{} → {}", fd.old_path, fd.path)
        } else {
            fd.path.clone()
        };
        let name = truncate(&name, room);
        let pad = room.saturating_sub(width(&name));
        lines.push(Line::from(vec![
            Span::styled(
                format!(" {} ", if sel { "▌" } else { " " }),
                theme::accent(),
            ),
            Span::styled(format!("{letter} "), ls),
            Span::styled(
                format!("{name}{}", " ".repeat(pad)),
                if sel {
                    theme::selected()
                } else {
                    Style::default()
                },
            ),
            Span::styled(format!(" +{}", fd.additions()), theme::green()),
            Span::styled(format!(" −{}", fd.deletions()), theme::red()),
            Span::styled(
                talk,
                if open > 0 {
                    theme::yellow()
                } else {
                    theme::dim()
                },
            ),
        ]));
    }
    f.render_widget(Paragraph::new(lines), area);
}

fn draw_diff(f: &mut Frame, pv: &mut PrView, area: Rect, now: i64) {
    let Some(file) = pv.files.get(pv.files_sel) else {
        return;
    };
    let w = area.width as usize;
    let h = area.height as usize;
    let (letter, ls) = status_letter(&file.status);
    let head = Line::from(vec![
        Span::styled(format!(" {letter} "), ls),
        Span::styled(truncate(&file.path, w.saturating_sub(30)), theme::bold()),
        Span::styled(format!("  +{}", file.additions()), theme::green()),
        Span::styled(format!(" −{}", file.deletions()), theme::red()),
        Span::styled(
            format!("  file {}/{}", pv.files_sel + 1, pv.files.len()),
            theme::dim(),
        ),
    ]);
    let file_threads: Vec<&ReviewThread> = pv
        .detail
        .threads
        .iter()
        .filter(|t| t.path == file.path)
        .collect();

    let mut lines: Vec<Line> = Vec::new();
    let mut cursor_line = 0;
    // end of the cursor row plus the threads under it
    let mut cursor_end = 0;
    // threads that can't be placed on a row (outdated) go first
    for th in file_threads
        .iter()
        .filter(|t| placed_row(file, t).is_none())
    {
        lines.extend(indent(
            thread_card(
                th,
                w.saturating_sub(4),
                now,
                pv.expanded.contains(&th.id),
                true,
                theme::dim(),
            ),
            2,
        ));
    }
    if file.binary {
        lines.push(Line::styled("  Binary file not shown", theme::dim()));
    }
    let range = pv
        .diff_anchor
        .map(|a| (a.min(pv.diff_cursor), a.max(pv.diff_cursor)));
    let gw = 5;
    for (ri, row) in file.rows.iter().enumerate() {
        if ri == pv.diff_cursor {
            cursor_line = lines.len();
        }
        let num = |n: Option<u64>| {
            n.map(|n| format!("{n:>gw$}"))
                .unwrap_or_else(|| " ".repeat(gw))
        };
        let (mark, style) = match row.kind {
            RowKind::Add => ("+", theme::add_row()),
            RowKind::Del => ("-", theme::del_row()),
            RowKind::Hunk => ("", theme::hunk_row()),
            RowKind::Meta => ("", theme::dim()),
            RowKind::Context => (" ", Style::default()),
        };
        let mut spans = if row.kind == RowKind::Hunk {
            vec![Span::styled(truncate(&row.text, w), style)]
        } else {
            let text = truncate(&row.text, w.saturating_sub(2 * gw + 4));
            vec![
                Span::styled(format!("{} {} ", num(row.old), num(row.new)), theme::dim()),
                Span::styled(format!("{mark} {text}"), style),
            ]
        };
        let in_range = range.is_some_and(|(lo, hi)| ri >= lo && ri <= hi);
        if ri == pv.diff_cursor || in_range {
            let used: usize = spans.iter().map(|s| s.width()).sum();
            spans.push(Span::raw(" ".repeat(w.saturating_sub(used))));
            let hl = if ri == pv.diff_cursor {
                theme::cursor_row()
            } else {
                theme::range_row()
            };
            spans = spans.into_iter().map(|s| s.patch_style(hl)).collect();
        }
        lines.push(Line::from(spans));
        if ri == pv.diff_cursor {
            cursor_end = lines.len();
        }
        for th in file_threads
            .iter()
            .filter(|t| placed_row(file, t) == Some(ri))
        {
            lines.extend(indent(
                thread_card(
                    th,
                    w.saturating_sub(4 + 2 * gw),
                    now,
                    pv.expanded.contains(&th.id),
                    false,
                    if ri == pv.diff_cursor {
                        theme::accent()
                    } else {
                        theme::dim()
                    },
                ),
                2 * gw + 3,
            ));
            if ri == pv.diff_cursor {
                cursor_end = lines.len();
            }
        }
    }

    let body_h = h.saturating_sub(1);
    pv.page = body_h.saturating_sub(2).max(1);
    if cursor_line < pv.diff_scroll {
        pv.diff_scroll = cursor_line.saturating_sub(2);
    } else if cursor_end > pv.diff_scroll + body_h {
        // show the row's threads too, but never push the row itself off
        pv.diff_scroll = (cursor_end + 2.min(body_h / 3))
            .saturating_sub(body_h)
            .min(cursor_line);
    }
    pv.diff_scroll = pv.diff_scroll.min(lines.len().saturating_sub(body_h));
    let shown: Vec<Line> = std::iter::once(head)
        .chain(lines.into_iter().skip(pv.diff_scroll).take(body_h))
        .collect();
    f.render_widget(Paragraph::new(shown), area);
}

fn placed_row(file: &FileDiff, t: &ReviewThread) -> Option<usize> {
    if t.is_outdated {
        return None;
    }
    t.line
        .and_then(|l| file.row_for(l, Side::from_api(&t.diff_side)))
}

// ---------------------------------------------------------------- footer & modals

fn draw_footer(f: &mut Frame, app: &App, area: Rect) {
    let w = area.width as usize;
    let line = if let Some(l) = &app.loading {
        Line::styled(format!(" {l}"), theme::yellow())
    } else if let Some((s, err)) = &app.status {
        Line::styled(
            format!(" {}", truncate(s, w.saturating_sub(2))),
            if *err { theme::red() } else { theme::green() },
        )
    } else {
        let hints = match &app.pr {
            None => "↑↓ select · Enter open · o open link · s state · r refresh · ? help · q quit",
            Some(pv) => match pv.tab {
                Tab::Conversation => "↑↓ items · c comment · R review · a reply · x resolve · Tab next · Esc back · ? help",
                Tab::Files if pv.diff_open => "↑↓ lines · c comment · v range · a reply · x resolve · [ ] file · n/p hunk · Esc files",
                Tab::Files => "↑↓ files · Enter diff · R review · Tab next · Esc back · ? help",
                _ => "↑↓ move · R review · r refresh · w browser · Tab next · Esc back · ? help",
            },
        };
        Line::styled(
            format!(" {}", truncate(hints, w.saturating_sub(2))),
            theme::dim(),
        )
    };
    f.render_widget(Paragraph::new(line), area);
}

fn centered(area: Rect, w: u16, h: u16) -> Rect {
    let w = w.min(area.width.saturating_sub(2)).max(10);
    let h = h.min(area.height.saturating_sub(2)).max(3);
    Rect {
        x: area.x + (area.width.saturating_sub(w)) / 2,
        y: area.y + (area.height.saturating_sub(h)) / 2,
        width: w,
        height: h,
    }
}

fn modal_block(title: String) -> Block<'static> {
    Block::bordered()
        .border_type(BorderType::Rounded)
        .border_style(theme::accent())
        .title(Span::styled(format!(" {title} "), theme::bold()))
}

pub const HELP: &[(&str, &str)] = &[
    ("Everywhere", ""),
    ("↑↓ / j k", "move"),
    ("PgUp PgDn, Ctrl+U/D", "page"),
    ("g / G", "top / bottom"),
    ("r", "refresh from GitHub"),
    ("o", "open a pull request: paste a URL, OWNER/REPO#N or #N"),
    ("? / q", "help / quit"),
    ("Pull request list", ""),
    ("Enter", "open the pull request"),
    ("s", "open → merged → closed → all"),
    ("Pull request", ""),
    ("Tab, Shift+Tab, 1-4", "switch tab"),
    ("Esc", "back"),
    ("c", "comment (in a diff: on the line)"),
    ("R", "submit a review: approve, changes, comment"),
    ("a", "reply to the selected review thread"),
    ("x", "resolve or unresolve that thread"),
    ("Enter", "show/hide resolved threads; open a file's diff"),
    ("w", "open in the browser"),
    ("Diff", ""),
    ("v", "start/stop a line range for a comment"),
    ("n / p", "next / previous hunk"),
    ("[ / ]", "previous / next file"),
    ("Composer", ""),
    ("Ctrl+S", "finish, then y to send"),
    ("Esc", "nothing is lost; Ctrl+C discards"),
];

fn draw_modal(f: &mut Frame, app: &App, area: Rect) {
    let Some(modal) = &app.modal else { return };
    match modal {
        Modal::OpenPr { input, error } => {
            let w = area.width.saturating_sub(4).clamp(30, 72);
            let r = centered(area, w, 6);
            // Show the end of a long URL, where the cursor is.
            let room = (w as usize).saturating_sub(6);
            let chars: Vec<char> = input.chars().collect();
            let shown: String = if chars.len() > room {
                std::iter::once('…')
                    .chain(chars[chars.len() + 1 - room..].iter().copied())
                    .collect()
            } else {
                input.clone()
            };
            let hint = match error {
                Some(e) => Line::styled(format!(" {e}"), theme::red()),
                None => Line::styled(" A URL, OWNER/REPO#N or a number", theme::dim()),
            };
            let lines = vec![
                Line::from(vec![
                    Span::styled(" › ", theme::accent()),
                    Span::raw(shown),
                    Span::styled("▏", theme::accent()),
                ]),
                hint,
                Line::default(),
                Line::styled(" Enter open · Esc cancel", theme::dim()),
            ];
            f.render_widget(Clear, r);
            f.render_widget(
                Paragraph::new(lines).block(modal_block("Open a pull request".into())),
                r,
            );
        }
        Modal::Help => {
            let r = centered(area, 74, HELP.len() as u16 + 2);
            let lines: Vec<Line> = HELP
                .iter()
                .map(|(k, v)| {
                    if v.is_empty() {
                        Line::styled(k.to_string(), theme::bold().fg(Color::Cyan))
                    } else {
                        Line::from(vec![
                            Span::styled(format!("  {k:<22}"), theme::bold()),
                            Span::raw(v.to_string()),
                        ])
                    }
                })
                .collect();
            f.render_widget(Clear, r);
            f.render_widget(Paragraph::new(lines).block(modal_block("Keys".into())), r);
        }
        Modal::ReviewPick => {
            let r = centered(area, 46, 7);
            let lines = vec![
                Line::from(vec![
                    Span::styled("  a ", theme::bold()),
                    Span::styled("✓ ", theme::green()),
                    Span::raw("Approve"),
                ]),
                Line::from(vec![
                    Span::styled("  r ", theme::bold()),
                    Span::styled("± ", theme::red()),
                    Span::raw("Request changes"),
                ]),
                Line::from(vec![
                    Span::styled("  c ", theme::bold()),
                    Span::styled("◆ ", theme::dim()),
                    Span::raw("Comment"),
                ]),
                Line::default(),
                Line::styled("  any other key cancels", theme::dim()),
            ];
            f.render_widget(Clear, r);
            f.render_widget(
                Paragraph::new(lines).block(modal_block("Submit review".into())),
                r,
            );
        }
        Modal::Confirm(w) => {
            let (Some(repo), Some(pv)) = (&app.repo, &app.pr) else {
                return;
            };
            let where_ = match w {
                Write::Resolve { thread_id, .. } => pv
                    .detail
                    .threads
                    .iter()
                    .find(|t| &t.id == thread_id)
                    .map(|t| t.location())
                    .unwrap_or_default(),
                _ => String::new(),
            };
            let r = centered(area, 60, 6);
            let lines = vec![
                Line::raw(format!(" {}?", w.describe(repo, pv.number))),
                Line::styled(format!(" {where_}"), theme::link()),
                Line::default(),
                Line::from(vec![
                    Span::styled(" y ", theme::bold()),
                    Span::raw("yes   "),
                    Span::styled("any other key ", theme::bold()),
                    Span::raw("no"),
                ]),
            ];
            f.render_widget(Clear, r);
            f.render_widget(
                Paragraph::new(lines).block(modal_block("Confirm".into())),
                r,
            );
        }
        Modal::Compose {
            target,
            area: text,
            confirming,
        } => {
            let Some(pv) = &app.pr else { return };
            let title = match target {
                ComposeTarget::Comment => format!("Comment on #{}", pv.number),
                ComposeTarget::Review(k) => format!("Review #{}: {}", pv.number, k.label()),
                ComposeTarget::Line {
                    path,
                    line,
                    start,
                    side,
                } => match start {
                    Some((s, _)) => format!("Comment on {path}:{s}-{line}"),
                    None => format!(
                        "Comment on {path}:{line}{}",
                        if *side == Side::Left { " (old)" } else { "" }
                    ),
                },
                ComposeTarget::Reply { location, .. } => format!("Reply on {location}"),
            };
            let mw = (area.width as f32 * 0.85) as u16;
            let mh = (area.height as f32 * 0.7) as u16;
            let r = centered(area, mw.max(36), mh.max(8));
            f.render_widget(Clear, r);
            let block = modal_block(title);
            let inner = block.inner(r);
            f.render_widget(block, r);

            let mut context: Vec<Line> = Vec::new();
            if let ComposeTarget::Line {
                path,
                line,
                side,
                start,
            } = target
            {
                if let Some(fd) = pv.files.iter().find(|f| &f.path == path) {
                    let lo = start.map(|s| s.0).unwrap_or(*line);
                    for row in fd
                        .rows
                        .iter()
                        .filter(|r| match r.anchor() {
                            Some((n, s)) => {
                                s == *side && n >= lo && n <= *line
                                    || start.is_some_and(|st| s == st.1 && n >= st.0 && n <= *line)
                            }
                            None => false,
                        })
                        .take(4)
                    {
                        let style = match row.kind {
                            RowKind::Add => theme::add_row(),
                            RowKind::Del => theme::del_row(),
                            _ => theme::code(),
                        };
                        context.push(Line::styled(
                            truncate(&format!(" {}", row.text), inner.width as usize),
                            style,
                        ));
                    }
                }
            }
            if matches!(
                target,
                ComposeTarget::Review(crate::gh::ReviewKind::Approve)
            ) {
                context.push(Line::styled(
                    " (an approval comment is optional)",
                    theme::dim(),
                ));
            }
            let ctx_h = context.len() as u16;
            let [c_area, t_area, f_area] = Layout::vertical([
                Constraint::Length(ctx_h),
                Constraint::Min(1),
                Constraint::Length(2),
            ])
            .areas(inner);
            f.render_widget(Paragraph::new(context), c_area);

            let tw = t_area.width.saturating_sub(1) as usize;
            let (rows, (cr, cc)) = text.layout(tw);
            let th = t_area.height as usize;
            let skip = (cr + 1).saturating_sub(th);
            let shown: Vec<Line> = rows
                .into_iter()
                .skip(skip)
                .take(th)
                .map(|r| Line::raw(format!(" {r}")))
                .collect();
            f.render_widget(Paragraph::new(shown), t_area);

            let footer = if *confirming {
                let mut what = vec![Line::from(vec![Span::styled(
                    format!(" {}? ", app_describe(app, target)),
                    theme::yellow().add_modifier(Modifier::BOLD),
                )])];
                what.push(Line::from(vec![
                    Span::styled(" y ", theme::bold()),
                    Span::raw("send   "),
                    Span::styled("n/Esc ", theme::bold()),
                    Span::raw("keep editing"),
                ]));
                what
            } else {
                f.set_cursor_position((t_area.x + 1 + cc as u16, t_area.y + (cr - skip) as u16));
                vec![
                    Line::styled("─".repeat(f_area.width as usize), theme::dim()),
                    Line::from(vec![
                        Span::styled(" Ctrl+S ", theme::bold()),
                        Span::raw("done  "),
                        Span::styled("Ctrl+C ", theme::bold()),
                        Span::raw("discard  "),
                        Span::styled("Enter ", theme::bold()),
                        Span::raw("new line"),
                    ]),
                ]
            };
            f.render_widget(Paragraph::new(footer), f_area);
        }
    }
}

fn app_describe(app: &App, target: &ComposeTarget) -> String {
    let (Some(repo), Some(pv)) = (&app.repo, &app.pr) else {
        return String::new();
    };
    let w = match target {
        ComposeTarget::Comment => Write::Comment {
            body: String::new(),
        },
        ComposeTarget::Review(k) => Write::Review {
            kind: *k,
            body: String::new(),
        },
        ComposeTarget::Line {
            path,
            line,
            side,
            start,
        } => Write::LineComment {
            commit_id: String::new(),
            path: path.clone(),
            line: *line,
            side: *side,
            start: *start,
            body: String::new(),
        },
        ComposeTarget::Reply { comment_id, .. } => Write::Reply {
            comment_id: *comment_id,
            body: String::new(),
        },
    };
    w.describe(repo, pv.number)
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn card_lines_are_exactly_as_wide_as_asked() {
        let s = |t: &str| vec![Span::raw(t.to_string())];
        for w in [12, 20, 40, 80, 81] {
            for title in ["", "alice commented · 4d ago", &"x".repeat(100)] {
                for right in ["", "Author", "Resolved · Outdated"] {
                    for footer in ["", "a reply · x resolve"] {
                        let body = vec![Row::Text(Line::raw("hello")), Row::Rule];
                        let lines = card(s(title), s(right), body, s(footer), w, Style::default());
                        for l in &lines {
                            assert_eq!(
                                l.width(),
                                w,
                                "w={w} title={title:?} right={right:?} footer={footer:?}: {l:?}"
                            );
                        }
                    }
                }
            }
        }
    }
}
