//! Application state and key handling. gh calls run on worker threads and
//! report back through a channel, so the UI never blocks on the network.

use std::collections::HashSet;
use std::sync::mpsc::{channel, Receiver, Sender};
use std::sync::Arc;

use anyhow::Result;
use crossterm::event::{KeyCode, KeyEvent, KeyModifiers};

use crate::diff::{self, FileDiff, RowKind, Side};
use crate::editor::TextArea;
use crate::gh::{self, ListState, ReviewKind, Runner, Write};
use crate::model::{PrDetail, PrSummary, RepoId};
use crate::timeline::{self, Item};

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Tab {
    Conversation,
    Commits,
    Checks,
    Files,
}

impl Tab {
    pub const ALL: [Tab; 4] = [Tab::Conversation, Tab::Commits, Tab::Checks, Tab::Files];
    pub fn title(self) -> &'static str {
        match self {
            Tab::Conversation => "Conversation",
            Tab::Commits => "Commits",
            Tab::Checks => "Checks",
            Tab::Files => "Files changed",
        }
    }
    fn index(self) -> usize {
        Tab::ALL.iter().position(|t| *t == self).unwrap_or(0)
    }
}

pub enum Msg {
    /// The checkout's repository, and the PR of its checked-out branch.
    Repo(Result<RepoId>, Option<u64>),
    List(ListState, Result<Vec<PrSummary>>),
    Pr(RepoId, u64, Box<Result<PrDetail>>),
    Written(Write, Result<()>),
    Info(Result<String>),
}

#[derive(Debug, Clone, PartialEq)]
pub enum ComposeTarget {
    Comment,
    Review(ReviewKind),
    Line {
        path: String,
        line: u64,
        side: Side,
        start: Option<(u64, Side)>,
    },
    Reply {
        comment_id: u64,
        location: String,
    },
}

pub enum Modal {
    Help,
    ReviewPick,
    Compose {
        target: ComposeTarget,
        area: TextArea,
        /// The comment is finished; waiting for y/n.
        confirming: bool,
    },
    /// A write without a body (resolve/unresolve), waiting for y/n.
    Confirm(Write),
    /// "Open a pull request": a URL, OWNER/REPO#N or a number.
    OpenPr {
        input: String,
        error: Option<String>,
    },
}

#[derive(Default)]
pub struct ListView {
    pub state: Option<ListState>,
    pub items: Vec<PrSummary>,
    pub sel: usize,
    pub loaded: bool,
    pub error: Option<String>,
    /// PR for the branch checked out in the project directory.
    pub current: Option<u64>,
}

pub struct PrView {
    pub number: u64,
    pub detail: PrDetail,
    pub tab: Tab,
    pub timeline: Vec<Item>,
    pub conv_sel: usize,
    pub conv_scroll: usize,
    /// Keep the selected item in view on the next draw.
    pub conv_follow: bool,
    /// Resolved threads the user expanded (collapsed by default).
    pub expanded: HashSet<String>,
    pub commits_sel: usize,
    pub checks_sel: usize,
    pub files: Vec<FileDiff>,
    pub files_sel: usize,
    pub diff_open: bool,
    pub diff_cursor: usize,
    pub diff_scroll: usize,
    pub diff_anchor: Option<usize>,
    /// Visible rows in the last frame, for paging.
    pub page: usize,
}

impl PrView {
    pub fn new(number: u64, detail: PrDetail) -> Self {
        let timeline = timeline::build(&detail);
        let files = diff::parse(&detail.diff);
        PrView {
            number,
            detail,
            tab: Tab::Conversation,
            timeline,
            conv_sel: 0,
            conv_scroll: 0,
            conv_follow: true,
            expanded: HashSet::new(),
            commits_sel: 0,
            checks_sel: 0,
            files,
            files_sel: 0,
            diff_open: false,
            diff_cursor: 0,
            diff_scroll: 0,
            diff_anchor: None,
            page: 10,
        }
    }

    /// Swap in reloaded data, keeping the tab and positions where possible.
    fn refresh(&mut self, detail: PrDetail) {
        let mut next = PrView::new(self.number, detail);
        next.tab = self.tab;
        next.conv_sel = self.conv_sel.min(next.timeline.len().saturating_sub(1));
        next.conv_scroll = self.conv_scroll;
        next.conv_follow = false;
        next.expanded = std::mem::take(&mut self.expanded);
        next.commits_sel = self.commits_sel;
        next.checks_sel = self.checks_sel;
        let path = self.files.get(self.files_sel).map(|f| f.path.clone());
        next.files_sel = path
            .and_then(|p| next.files.iter().position(|f| f.path == p))
            .unwrap_or(0);
        next.diff_open = self.diff_open && !next.files.is_empty();
        next.diff_cursor = self.diff_cursor;
        next.diff_scroll = self.diff_scroll;
        *self = next;
    }

    pub fn file(&self) -> Option<&FileDiff> {
        self.files.get(self.files_sel)
    }

    /// Threads shown under the diff row at the cursor.
    pub fn threads_at_cursor(&self) -> Vec<usize> {
        let Some(f) = self.file() else { return vec![] };
        self.detail
            .threads
            .iter()
            .enumerate()
            .filter(|(_, t)| t.path == f.path && !t.is_outdated)
            .filter(|(_, t)| {
                t.line
                    .and_then(|l| f.row_for(l, Side::from_api(&t.diff_side)))
                    == Some(self.diff_cursor)
            })
            .map(|(i, _)| i)
            .collect()
    }

    /// Threads in the open file that can't be placed on a diff row.
    pub fn outdated_in_file(&self) -> Vec<usize> {
        let Some(f) = self.file() else { return vec![] };
        self.detail
            .threads
            .iter()
            .enumerate()
            .filter(|(_, t)| t.path == f.path)
            .filter(|(_, t)| {
                t.is_outdated
                    || t.line
                        .and_then(|l| f.row_for(l, Side::from_api(&t.diff_side)))
                        .is_none()
            })
            .map(|(i, _)| i)
            .collect()
    }

    /// The thread a reply/resolve acts on: under the diff cursor, or in the
    /// selected conversation item.
    pub fn target_thread(&self) -> Option<usize> {
        if self.tab == Tab::Files && self.diff_open {
            return self.threads_at_cursor().first().copied();
        }
        if self.tab == Tab::Conversation {
            let threads = self.timeline.get(self.conv_sel)?.threads();
            // Prefer an open thread when a review holds several.
            return threads
                .iter()
                .copied()
                .find(|&t| !self.detail.threads[t].is_resolved)
                .or_else(|| threads.first().copied());
        }
        None
    }
}

pub struct App {
    pub runner: Arc<dyn Runner>,
    pub repo: Option<RepoId>,
    pub now: i64,
    pub list: ListView,
    pub pr: Option<PrView>,
    /// PR being fetched, for the status line.
    pub loading: Option<String>,
    pub busy: bool,
    pub modal: Option<Modal>,
    pub status: Option<(String, bool)>,
    pub quit: bool,
    /// Composer text to restore if a write fails.
    failed_compose: Option<(ComposeTarget, String)>,
    pending_open: Option<u64>,
    tx: Sender<Msg>,
    rx: Receiver<Msg>,
}

impl App {
    pub fn new(runner: Arc<dyn Runner>, repo: Option<RepoId>, open: Option<u64>, now: i64) -> Self {
        let (tx, rx) = channel();
        let mut app = App {
            runner,
            repo: None,
            now,
            list: ListView::default(),
            pr: None,
            loading: None,
            busy: false,
            modal: None,
            status: None,
            quit: false,
            failed_compose: None,
            pending_open: open,
            tx,
            rx,
        };
        match repo {
            Some(r) => app.repo_ready(r),
            None => {
                // The repo comes from the checkout, so its branch's PR is
                // meaningful. Ask for both at once, and answer together, so
                // the list doesn't flash up before the branch's PR opens.
                app.loading = Some("Finding the GitHub repository…".into());
                let runner = app.runner.clone();
                app.spawn(move || {
                    let r = runner.as_ref();
                    std::thread::scope(|sc| {
                        let cur = sc.spawn(|| gh::current_branch_pr(r));
                        let repo = gh::resolve_repo(r);
                        Msg::Repo(repo, cur.join().ok().flatten())
                    })
                });
            }
        }
        app
    }

    fn spawn(&self, f: impl FnOnce() -> Msg + Send + 'static) {
        let tx = self.tx.clone();
        std::thread::spawn(move || {
            let _ = tx.send(f());
        });
    }

    fn repo_ready(&mut self, repo: RepoId) {
        self.repo = Some(repo);
        match self.pending_open.take() {
            Some(n) => self.open_pr(n),
            None => self.load_list(ListState::Open),
        }
    }

    pub fn load_list(&mut self, state: ListState) {
        let Some(repo) = self.repo.clone() else {
            return;
        };
        self.list.state = Some(state);
        self.loading = Some(format!("Loading {} pull requests…", state.arg()));
        let runner = self.runner.clone();
        self.spawn(move || Msg::List(state, gh::list_prs(runner.as_ref(), &repo, state)));
    }

    pub fn open_pr(&mut self, number: u64) {
        if let Some(repo) = self.repo.clone() {
            self.open_pr_in(repo, number);
        }
    }

    /// Load a PR from any repository. The app moves to that repository only
    /// once the PR has loaded, so a bad link leaves you where you were.
    pub fn open_pr_in(&mut self, repo: RepoId, number: u64) {
        let label = if self.repo.as_ref() == Some(&repo) {
            format!("#{number}")
        } else {
            format!("{}#{number}", repo.full())
        };
        self.loading = Some(format!("Loading {label}…"));
        let runner = self.runner.clone();
        self.spawn(move || {
            let res = gh::view_pr(runner.as_ref(), &repo, number);
            Msg::Pr(repo, number, Box::new(res))
        });
    }

    fn reload_pr(&mut self) {
        if let Some(n) = self.pr.as_ref().map(|p| p.number) {
            self.open_pr(n);
        }
    }

    /// Apply finished background work. Returns true if anything changed.
    pub fn poll(&mut self) -> bool {
        let mut changed = false;
        while let Ok(msg) = self.rx.try_recv() {
            changed = true;
            self.handle_msg(msg);
        }
        changed
    }

    /// Block until the next background result (for tests and --dump).
    pub fn wait(&mut self) {
        if let Ok(msg) = self.rx.recv_timeout(std::time::Duration::from_secs(10)) {
            self.handle_msg(msg);
        }
    }

    pub fn idle(&self) -> bool {
        self.loading.is_none() && !self.busy
    }

    fn handle_msg(&mut self, msg: Msg) {
        match msg {
            Msg::Repo(Ok(r), current) => {
                self.loading = None;
                self.list.current = current;
                // No PR asked for: open the branch's, if it has one.
                if self.pending_open.is_none() {
                    self.pending_open = current;
                }
                self.repo_ready(r);
            }
            Msg::Repo(Err(e), _) => {
                self.loading = None;
                self.list.error = Some(format!(
                    "{e:#}\n\nRun this inside a GitHub repository checkout, or pass -R OWNER/REPO."
                ));
                self.list.loaded = true;
            }
            Msg::List(state, res) => {
                if self.list.state != Some(state) {
                    return; // superseded by a newer request
                }
                self.loading = None;
                self.list.loaded = true;
                match res {
                    Ok(items) => {
                        let first_load = self.list.items.is_empty();
                        self.list.items = items;
                        let cur = self.list.current;
                        if let Some(i) =
                            cur.and_then(|n| self.list.items.iter().position(|p| p.number == n))
                        {
                            if first_load {
                                self.list.sel = i;
                            }
                        }
                        self.list.sel = self.list.sel.min(self.list.items.len().saturating_sub(1));
                        self.list.error = None;
                    }
                    Err(e) => self.list.error = Some(format!("{e:#}")),
                }
            }
            Msg::Pr(repo, number, res) => {
                self.loading = None;
                match *res {
                    Ok(detail) => {
                        if self.repo.as_ref() != Some(&repo) {
                            // Another repository: its list, not this one's.
                            self.repo = Some(repo);
                            self.list = ListView::default();
                            self.pr = None;
                        }
                        if let Some(w) = detail.warnings.first() {
                            self.set_status(w.clone(), true);
                        }
                        match &mut self.pr {
                            Some(pv) if pv.number == number => pv.refresh(detail),
                            _ => self.pr = Some(PrView::new(number, detail)),
                        }
                    }
                    Err(e) => {
                        self.set_status(format!("Could not load #{number}: {e:#}"), true);
                        // Nothing else on screen yet (the branch's PR, or one
                        // asked for at start): fall back to the list.
                        if self.pr.is_none() && !self.list.loaded && self.list.state.is_none() {
                            self.load_list(ListState::Open);
                        }
                    }
                }
            }
            Msg::Written(w, res) => {
                self.busy = false;
                match res {
                    Ok(()) => {
                        self.failed_compose = None;
                        let what = match w {
                            Write::Comment { .. } => "Comment posted",
                            Write::Review { .. } => "Review submitted",
                            Write::LineComment { .. } => "Line comment posted",
                            Write::Reply { .. } => "Reply posted",
                            Write::Resolve { resolve: true, .. } => "Conversation resolved",
                            Write::Resolve { resolve: false, .. } => "Conversation unresolved",
                        };
                        self.set_status(what.into(), false);
                        self.reload_pr();
                    }
                    Err(e) => {
                        self.set_status(format!("Not sent: {e:#}"), true);
                        // Give the text back so nothing typed is lost.
                        if let Some((target, text)) = self.failed_compose.take() {
                            self.modal = Some(Modal::Compose {
                                target,
                                area: TextArea::with_text(&text),
                                confirming: false,
                            });
                        }
                    }
                }
            }
            Msg::Info(res) => match res {
                Ok(s) => self.set_status(s, false),
                Err(e) => self.set_status(format!("{e:#}"), true),
            },
        }
    }

    pub fn set_status(&mut self, s: String, error: bool) {
        self.status = Some((s, error));
    }

    fn send(&mut self, w: Write, compose: Option<(ComposeTarget, String)>) {
        let (Some(repo), Some(pv)) = (self.repo.clone(), self.pr.as_ref()) else {
            return;
        };
        let number = pv.number;
        self.busy = true;
        self.failed_compose = compose;
        self.set_status("Sending…".into(), false);
        let runner = self.runner.clone();
        self.spawn(move || {
            let res = gh::execute(runner.as_ref(), &repo, number, &w);
            Msg::Written(w, res)
        });
    }

    fn write_for(&self, target: &ComposeTarget, body: String) -> Option<Write> {
        let pv = self.pr.as_ref()?;
        Some(match target {
            ComposeTarget::Comment => Write::Comment { body },
            ComposeTarget::Review(kind) => Write::Review { kind: *kind, body },
            ComposeTarget::Line {
                path,
                line,
                side,
                start,
            } => Write::LineComment {
                commit_id: pv.detail.pr.head_ref_oid.clone(),
                path: path.clone(),
                line: *line,
                side: *side,
                start: *start,
                body,
            },
            ComposeTarget::Reply { comment_id, .. } => Write::Reply {
                comment_id: *comment_id,
                body,
            },
        })
    }

    // ---------------- keys ----------------

    /// Bracketed paste goes into the composer as text, never as keys.
    pub fn on_paste(&mut self, s: &str) {
        match &mut self.modal {
            Some(Modal::Compose {
                area,
                confirming: false,
                ..
            }) => area.insert_str(s),
            Some(Modal::OpenPr { input, error }) => {
                input.extend(s.chars().filter(|c| !c.is_control()));
                *error = None;
            }
            _ => {}
        }
    }

    pub fn start_open_prompt(&mut self) {
        self.modal = Some(Modal::OpenPr {
            input: String::new(),
            error: None,
        });
    }

    /// Open what was typed in the prompt, or say why not and keep it open.
    fn submit_open(&mut self, input: String) {
        let Some((repo, n)) = crate::model::parse_pr_ref(&input) else {
            self.modal = Some(Modal::OpenPr {
                error: Some("Not a pull request. Try a URL, OWNER/REPO#N or a number.".into()),
                input,
            });
            return;
        };
        let Some(repo) = repo.or_else(|| self.repo.clone()) else {
            self.modal = Some(Modal::OpenPr {
                error: Some("No repository here: use a URL or OWNER/REPO#N.".into()),
                input,
            });
            return;
        };
        self.open_pr_in(repo, n);
    }

    pub fn on_key(&mut self, k: KeyEvent) {
        if k.modifiers.contains(KeyModifiers::CONTROL) && k.code == KeyCode::Char('c') {
            if matches!(self.modal, Some(Modal::Compose { .. })) {
                self.modal = None;
                self.set_status("Comment discarded".into(), false);
            } else {
                self.quit = true;
            }
            return;
        }
        if self.modal.is_some() {
            self.on_modal_key(k);
            return;
        }
        self.status = None;
        if k.code == KeyCode::Char('?') {
            self.modal = Some(Modal::Help);
            return;
        }
        if self.pr.is_some() {
            self.on_pr_key(k);
        } else {
            self.on_list_key(k);
        }
    }

    fn on_modal_key(&mut self, k: KeyEvent) {
        let Some(modal) = self.modal.take() else {
            return;
        };
        match modal {
            Modal::Help => {} // any key closes
            Modal::OpenPr { mut input, .. } => {
                let ctrl = k.modifiers.contains(KeyModifiers::CONTROL);
                match k.code {
                    KeyCode::Esc => return,
                    KeyCode::Enter => return self.submit_open(input),
                    KeyCode::Char('u') if ctrl => input.clear(),
                    KeyCode::Backspace => {
                        input.pop();
                    }
                    KeyCode::Char(c) if !ctrl => input.push(c),
                    _ => {}
                }
                // Any edit clears the last error.
                self.modal = Some(Modal::OpenPr { input, error: None });
            }
            Modal::ReviewPick => {
                let kind = match k.code {
                    KeyCode::Char('a') => Some(ReviewKind::Approve),
                    KeyCode::Char('r') => Some(ReviewKind::RequestChanges),
                    KeyCode::Char('c') => Some(ReviewKind::Comment),
                    _ => None,
                };
                if let Some(kind) = kind {
                    self.modal = Some(Modal::Compose {
                        target: ComposeTarget::Review(kind),
                        area: TextArea::new(),
                        confirming: false,
                    });
                }
            }
            Modal::Confirm(w) => match k.code {
                KeyCode::Char('y') | KeyCode::Char('Y') => self.send(w, None),
                _ => self.set_status("Cancelled".into(), false),
            },
            Modal::Compose {
                target,
                mut area,
                confirming,
            } => {
                if confirming {
                    match k.code {
                        KeyCode::Char('y') | KeyCode::Char('Y') => {
                            let text = area.text();
                            if let Some(w) = self.write_for(&target, text.trim_end().to_string()) {
                                self.send(w, Some((target, text)));
                            }
                        }
                        KeyCode::Esc | KeyCode::Char('n') | KeyCode::Char('N') => {
                            self.modal = Some(Modal::Compose {
                                target,
                                area,
                                confirming: false,
                            });
                        }
                        _ => {
                            self.modal = Some(Modal::Compose {
                                target,
                                area,
                                confirming: true,
                            })
                        }
                    }
                    return;
                }
                let ctrl = k.modifiers.contains(KeyModifiers::CONTROL);
                let submit = (ctrl && matches!(k.code, KeyCode::Char('s') | KeyCode::Char('d')))
                    || (k.code == KeyCode::Enter && k.modifiers.contains(KeyModifiers::ALT));
                if submit {
                    let optional = matches!(target, ComposeTarget::Review(ReviewKind::Approve));
                    if area.is_blank() && !optional {
                        self.set_status("Write something first (Esc to cancel)".into(), true);
                        self.modal = Some(Modal::Compose {
                            target,
                            area,
                            confirming: false,
                        });
                    } else {
                        self.modal = Some(Modal::Compose {
                            target,
                            area,
                            confirming: true,
                        });
                    }
                    return;
                }
                if k.code == KeyCode::Esc {
                    if area.is_blank() {
                        return; // closed
                    }
                    // Esc never throws away typed text; Ctrl+C does.
                    self.modal = Some(Modal::Compose {
                        target,
                        area,
                        confirming: false,
                    });
                    self.set_status("Ctrl+C discards the comment; Ctrl+S sends it".into(), false);
                    return;
                }
                area.handle(k);
                self.modal = Some(Modal::Compose {
                    target,
                    area,
                    confirming: false,
                });
            }
        }
    }

    fn on_list_key(&mut self, k: KeyEvent) {
        let n = self.list.items.len();
        match k.code {
            KeyCode::Char('q') | KeyCode::Esc => self.quit = true,
            KeyCode::Char('j') | KeyCode::Down => {
                if n > 0 {
                    self.list.sel = (self.list.sel + 1).min(n - 1)
                }
            }
            KeyCode::Char('k') | KeyCode::Up => self.list.sel = self.list.sel.saturating_sub(1),
            KeyCode::Char('g') | KeyCode::Home => self.list.sel = 0,
            KeyCode::Char('G') | KeyCode::End => self.list.sel = n.saturating_sub(1),
            KeyCode::Enter | KeyCode::Char('l') => {
                if let Some(p) = self.list.items.get(self.list.sel) {
                    let num = p.number;
                    self.open_pr(num);
                }
            }
            KeyCode::Char('s') => {
                let next = self.list.state.unwrap_or(ListState::Open).next();
                self.list.sel = 0;
                self.list.items.clear();
                self.load_list(next);
            }
            KeyCode::Char('r') => {
                let state = self.list.state.unwrap_or(ListState::Open);
                self.load_list(state);
            }
            KeyCode::Char('o') => self.start_open_prompt(),
            _ => {}
        }
    }

    fn on_pr_key(&mut self, k: KeyEvent) {
        let Some(pv) = self.pr.as_mut() else { return };
        // keys shared by every tab
        match k.code {
            KeyCode::Char('q') => {
                self.quit = true;
                return;
            }
            KeyCode::Char('o') => {
                self.start_open_prompt();
                return;
            }
            KeyCode::Esc | KeyCode::Char('h') | KeyCode::Backspace => {
                if pv.tab == Tab::Files && pv.diff_open {
                    pv.diff_open = false;
                    pv.diff_anchor = None;
                } else {
                    self.pr = None;
                    if !self.list.loaded {
                        self.load_list(ListState::Open);
                    }
                }
                return;
            }
            KeyCode::Tab | KeyCode::Char(']') if !(pv.tab == Tab::Files && pv.diff_open) => {
                pv.tab = Tab::ALL[(pv.tab.index() + 1) % 4];
                return;
            }
            KeyCode::BackTab | KeyCode::Char('[') if !(pv.tab == Tab::Files && pv.diff_open) => {
                pv.tab = Tab::ALL[(pv.tab.index() + 3) % 4];
                return;
            }
            KeyCode::Char(c @ '1'..='4') => {
                pv.tab = Tab::ALL[(c as u8 - b'1') as usize];
                return;
            }
            KeyCode::Char('r') => {
                self.reload_pr();
                return;
            }
            KeyCode::Char('w') => {
                if let Some(repo) = self.repo.clone() {
                    let n = pv.number;
                    let runner = self.runner.clone();
                    self.spawn(move || {
                        Msg::Info(
                            gh::open_in_browser(runner.as_ref(), &repo, n)
                                .map(|_| "Opened in browser".to_string()),
                        )
                    });
                }
                return;
            }
            KeyCode::Char('R') => {
                self.modal = Some(Modal::ReviewPick);
                return;
            }
            KeyCode::Char('a') => {
                self.start_reply();
                return;
            }
            KeyCode::Char('x') => {
                self.start_resolve();
                return;
            }
            _ => {}
        }
        let page = pv.page.max(1);
        match pv.tab {
            Tab::Conversation => {
                let n = pv.timeline.len();
                match k.code {
                    KeyCode::Char('j') | KeyCode::Down => {
                        pv.conv_sel = (pv.conv_sel + 1).min(n.saturating_sub(1));
                        pv.conv_follow = true;
                    }
                    KeyCode::Char('k') | KeyCode::Up => {
                        pv.conv_sel = pv.conv_sel.saturating_sub(1);
                        pv.conv_follow = true;
                    }
                    KeyCode::Char('g') | KeyCode::Home => {
                        pv.conv_sel = 0;
                        pv.conv_scroll = 0;
                        pv.conv_follow = true;
                    }
                    KeyCode::Char('G') | KeyCode::End => {
                        pv.conv_sel = n.saturating_sub(1);
                        pv.conv_scroll = usize::MAX;
                        pv.conv_follow = false;
                    }
                    KeyCode::PageDown | KeyCode::Char(' ') => {
                        pv.conv_scroll = pv.conv_scroll.saturating_add(page);
                        pv.conv_follow = false;
                    }
                    KeyCode::Char('d') if k.modifiers.contains(KeyModifiers::CONTROL) => {
                        pv.conv_scroll = pv.conv_scroll.saturating_add(page / 2);
                        pv.conv_follow = false;
                    }
                    KeyCode::PageUp => {
                        pv.conv_scroll = pv.conv_scroll.saturating_sub(page);
                        pv.conv_follow = false;
                    }
                    KeyCode::Char('u') if k.modifiers.contains(KeyModifiers::CONTROL) => {
                        pv.conv_scroll = pv.conv_scroll.saturating_sub(page / 2);
                        pv.conv_follow = false;
                    }
                    KeyCode::Enter => {
                        for t in pv
                            .timeline
                            .get(pv.conv_sel)
                            .map(|i| i.threads())
                            .unwrap_or_default()
                        {
                            let id = pv.detail.threads[t].id.clone();
                            if !pv.expanded.remove(&id) {
                                pv.expanded.insert(id);
                            }
                        }
                        pv.conv_follow = true;
                    }
                    KeyCode::Char('c') => self.start_compose(ComposeTarget::Comment),
                    _ => {}
                }
            }
            Tab::Commits => {
                let n = pv.detail.pr.commits.len();
                move_sel(&mut pv.commits_sel, n, k.code, page);
            }
            Tab::Checks => {
                let n = pv.detail.pr.status_check_rollup.len();
                move_sel(&mut pv.checks_sel, n, k.code, page);
            }
            Tab::Files if !pv.diff_open => {
                let n = pv.files.len();
                match k.code {
                    KeyCode::Enter | KeyCode::Char('l') => {
                        if n > 0 {
                            pv.diff_open = true;
                            pv.diff_cursor = first_code_row(&pv.files[pv.files_sel]);
                            pv.diff_scroll = 0;
                        }
                    }
                    code => move_sel(&mut pv.files_sel, n, code, page),
                }
            }
            Tab::Files => self.on_diff_key(k),
        }
    }

    fn on_diff_key(&mut self, k: KeyEvent) {
        let Some(pv) = self.pr.as_mut() else { return };
        let Some(file) = pv.files.get(pv.files_sel) else {
            return;
        };
        let n = file.rows.len();
        let page = pv.page.max(1);
        match k.code {
            KeyCode::Char('j') | KeyCode::Down => {
                pv.diff_cursor = (pv.diff_cursor + 1).min(n.saturating_sub(1))
            }
            KeyCode::Char('k') | KeyCode::Up => pv.diff_cursor = pv.diff_cursor.saturating_sub(1),
            KeyCode::PageDown | KeyCode::Char(' ') => {
                pv.diff_cursor = (pv.diff_cursor + page).min(n.saturating_sub(1))
            }
            KeyCode::PageUp => pv.diff_cursor = pv.diff_cursor.saturating_sub(page),
            KeyCode::Char('d') if k.modifiers.contains(KeyModifiers::CONTROL) => {
                pv.diff_cursor = (pv.diff_cursor + page / 2).min(n.saturating_sub(1))
            }
            KeyCode::Char('u') if k.modifiers.contains(KeyModifiers::CONTROL) => {
                pv.diff_cursor = pv.diff_cursor.saturating_sub(page / 2)
            }
            KeyCode::Char('g') | KeyCode::Home => pv.diff_cursor = 0,
            KeyCode::Char('G') | KeyCode::End => pv.diff_cursor = n.saturating_sub(1),
            KeyCode::Char('n') | KeyCode::Char('}') => {
                // next hunk
                if let Some(i) =
                    (pv.diff_cursor + 1..n).find(|&i| file.rows[i].kind == RowKind::Hunk)
                {
                    pv.diff_cursor = (i + 1).min(n - 1);
                }
            }
            KeyCode::Char('p') | KeyCode::Char('{') => {
                let cur_hunk = (0..=pv.diff_cursor.min(n.saturating_sub(1)))
                    .rev()
                    .find(|&i| file.rows[i].kind == RowKind::Hunk)
                    .unwrap_or(0);
                if let Some(i) = (0..cur_hunk)
                    .rev()
                    .find(|&i| file.rows[i].kind == RowKind::Hunk)
                {
                    pv.diff_cursor = (i + 1).min(n - 1);
                }
            }
            KeyCode::Char(']') | KeyCode::Tab => {
                if pv.files_sel + 1 < pv.files.len() {
                    pv.files_sel += 1;
                    pv.diff_cursor = first_code_row(&pv.files[pv.files_sel]);
                    pv.diff_scroll = 0;
                    pv.diff_anchor = None;
                }
            }
            KeyCode::Char('[') | KeyCode::BackTab => {
                if pv.files_sel > 0 {
                    pv.files_sel -= 1;
                    pv.diff_cursor = first_code_row(&pv.files[pv.files_sel]);
                    pv.diff_scroll = 0;
                    pv.diff_anchor = None;
                }
            }
            KeyCode::Char('v') | KeyCode::Char('V') => {
                pv.diff_anchor = match pv.diff_anchor {
                    Some(_) => None,
                    None => Some(pv.diff_cursor),
                };
            }
            KeyCode::Char('c') => self.start_line_comment(),
            KeyCode::Enter => {
                let ids: Vec<String> = pv
                    .threads_at_cursor()
                    .into_iter()
                    .chain(pv.outdated_in_file())
                    .map(|t| pv.detail.threads[t].id.clone())
                    .collect();
                for id in ids {
                    if !pv.expanded.remove(&id) {
                        pv.expanded.insert(id);
                    }
                }
            }
            _ => {}
        }
    }

    fn start_compose(&mut self, target: ComposeTarget) {
        if self.busy {
            self.set_status("Still sending the last change…".into(), true);
            return;
        }
        self.modal = Some(Modal::Compose {
            target,
            area: TextArea::new(),
            confirming: false,
        });
    }

    fn start_line_comment(&mut self) {
        let Some(pv) = self.pr.as_ref() else { return };
        let Some(file) = pv.file() else { return };
        if pv.detail.pr.head_ref_oid.is_empty() {
            self.set_status("Unknown head commit; press r to reload".into(), true);
            return;
        }
        let Some((line, side)) = file.rows.get(pv.diff_cursor).and_then(|r| r.anchor()) else {
            self.set_status("Move to a code line to comment".into(), true);
            return;
        };
        let mut target = ComposeTarget::Line {
            path: file.path.clone(),
            line,
            side,
            start: None,
        };
        if let Some(a) = pv.diff_anchor.filter(|a| *a != pv.diff_cursor) {
            let (lo, hi) = (a.min(pv.diff_cursor), a.max(pv.diff_cursor));
            if (lo..=hi).any(|i| file.rows[i].kind == RowKind::Hunk) {
                self.set_status("A comment range can't span hunks".into(), true);
                return;
            }
            let first = (lo..=hi).find_map(|i| file.rows[i].anchor());
            let last = (lo..=hi).rev().find_map(|i| file.rows[i].anchor());
            if let (Some(first), Some((line, side))) = (first, last) {
                target = ComposeTarget::Line {
                    path: file.path.clone(),
                    line,
                    side,
                    start: Some(first),
                };
            }
        }
        if let Some(pv) = self.pr.as_mut() {
            pv.diff_anchor = None;
        }
        self.start_compose(target);
    }

    fn start_reply(&mut self) {
        let Some(pv) = self.pr.as_ref() else { return };
        let Some(t) = pv.target_thread() else {
            self.set_status("Select a review thread to reply to".into(), true);
            return;
        };
        let th = &pv.detail.threads[t];
        let Some(first) = th.comments.first().filter(|c| c.database_id > 0) else {
            self.set_status("This thread has no comment id to reply to".into(), true);
            return;
        };
        let target = ComposeTarget::Reply {
            comment_id: first.database_id,
            location: th.location(),
        };
        self.start_compose(target);
    }

    fn start_resolve(&mut self) {
        let Some(pv) = self.pr.as_ref() else { return };
        let Some(t) = pv.target_thread() else {
            self.set_status("Select a review thread to resolve".into(), true);
            return;
        };
        let th = &pv.detail.threads[t];
        self.modal = Some(Modal::Confirm(Write::Resolve {
            thread_id: th.id.clone(),
            resolve: !th.is_resolved,
        }));
    }
}

fn first_code_row(f: &FileDiff) -> usize {
    f.rows
        .iter()
        .position(|r| r.kind != RowKind::Hunk)
        .unwrap_or(0)
}

fn move_sel(sel: &mut usize, n: usize, code: KeyCode, page: usize) {
    let last = n.saturating_sub(1);
    match code {
        KeyCode::Char('j') | KeyCode::Down => *sel = (*sel + 1).min(last),
        KeyCode::Char('k') | KeyCode::Up => *sel = sel.saturating_sub(1),
        KeyCode::PageDown | KeyCode::Char(' ') => *sel = (*sel + page).min(last),
        KeyCode::PageUp => *sel = sel.saturating_sub(page),
        KeyCode::Char('g') | KeyCode::Home => *sel = 0,
        KeyCode::Char('G') | KeyCode::End => *sel = last,
        _ => {}
    }
}
