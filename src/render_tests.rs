//! Render snapshots of the demo data at several pane sizes.

use std::sync::Arc;

use crossterm::event::{KeyCode, KeyEvent, KeyModifiers};
use ratatui::backend::TestBackend;
use ratatui::Terminal;

use std::sync::Mutex;

use crate::app::{App, Modal, Tab};
use crate::demo::{DemoRunner, NOW};
use crate::gh::Runner;
use crate::model::RepoId;
use crate::text::parse_time;
use crate::ui;

pub fn demo_app(open: Option<u64>) -> App {
    let mut app = App::new(
        Arc::new(DemoRunner),
        RepoId::parse("acme/rocket"),
        open,
        parse_time(NOW).unwrap(),
    );
    while !app.idle() {
        app.wait();
    }
    app
}

pub fn render(app: &mut App, w: u16, h: u16) -> String {
    let mut term = Terminal::new(TestBackend::new(w, h)).unwrap();
    term.draw(|f| ui::draw(f, app)).unwrap();
    let buf = term.backend().buffer().clone();
    let mut out = String::new();
    for y in 0..h {
        let mut line = String::new();
        for x in 0..w {
            line.push_str(buf[(x, y)].symbol());
        }
        out.push_str(line.trim_end());
        out.push('\n');
    }
    out
}

pub fn press(app: &mut App, keys: &str) {
    for c in keys.chars() {
        let code = match c {
            '\n' => KeyCode::Enter,
            '\t' => KeyCode::Tab,
            '\x1b' => KeyCode::Esc,
            c => KeyCode::Char(c),
        };
        app.on_key(KeyEvent::new(code, KeyModifiers::NONE));
    }
    while !app.idle() {
        app.wait();
    }
}

pub fn ctrl(app: &mut App, c: char) {
    app.on_key(KeyEvent::new(KeyCode::Char(c), KeyModifiers::CONTROL));
    while !app.idle() {
        app.wait();
    }
}

/// DemoRunner that records every call and can be told to fail writes.
struct Recorder {
    calls: Mutex<Vec<(Vec<String>, Option<String>)>>,
    fail_writes: bool,
}

impl Runner for Recorder {
    fn run(&self, args: &[String], stdin: Option<&str>) -> anyhow::Result<String> {
        self.calls
            .lock()
            .unwrap()
            .push((args.to_vec(), stdin.map(String::from)));
        let write = args
            .iter()
            .any(|a| a == "comment" || a == "review" || a == "POST" || a.contains("mutation"));
        if write && self.fail_writes {
            anyhow::bail!("HTTP 422: Validation Failed");
        }
        DemoRunner.run(args, stdin)
    }
}

fn recorded_app(fail_writes: bool) -> (App, Arc<Recorder>) {
    let rec = Arc::new(Recorder {
        calls: Mutex::new(Vec::new()),
        fail_writes,
    });
    let mut app = App::new(
        rec.clone(),
        RepoId::parse("acme/rocket"),
        Some(42),
        parse_time(NOW).unwrap(),
    );
    while !app.idle() {
        app.wait();
    }
    (app, rec)
}

/// The write calls (not the reads) made so far.
fn writes(rec: &Recorder) -> Vec<(String, Option<String>)> {
    rec.calls
        .lock()
        .unwrap()
        .iter()
        .filter(|(a, _)| {
            a.iter()
                .any(|x| x == "comment" || x == "review" || x == "POST" || x.contains("mutation"))
        })
        .map(|(a, s)| (a.join(" "), s.clone()))
        .collect()
}

fn json(s: &Option<String>) -> serde_json::Value {
    serde_json::from_str(s.as_deref().unwrap()).unwrap()
}

fn open_file(app: &mut App, path: &str) {
    press(app, "4");
    let i = app
        .pr
        .as_ref()
        .unwrap()
        .files
        .iter()
        .position(|f| f.path == path)
        .unwrap();
    press(app, &"j".repeat(i));
    press(app, "\n");
}

fn cursor_to(app: &mut App, new_line: u64) {
    loop {
        let pv = app.pr.as_ref().unwrap();
        let row = &pv.files[pv.files_sel].rows[pv.diff_cursor];
        if row.new == Some(new_line) {
            return;
        }
        press(app, "j");
    }
}

#[test]
fn line_comment_is_confirmed_then_posted() {
    let (mut app, rec) = recorded_app(false);
    open_file(&mut app, "src/retry.rs");
    cursor_to(&mut app, 34);
    press(&mut app, "c");
    for c in "Off by one?".chars() {
        press(&mut app, &c.to_string());
    }
    ctrl(&mut app, 's');
    assert!(writes(&rec).is_empty(), "nothing is sent before y");
    insta::assert_snapshot!("confirm_line_comment", render(&mut app, 80, 24));
    press(&mut app, "y");
    let w = writes(&rec);
    assert_eq!(w.len(), 1);
    assert_eq!(
        w[0].0,
        "api --method POST repos/acme/rocket/pulls/42/comments --input -"
    );
    let v = json(&w[0].1);
    assert_eq!(v["path"], "src/retry.rs");
    assert_eq!(v["line"], 34);
    assert_eq!(v["side"], "RIGHT");
    assert_eq!(v["body"], "Off by one?");
    assert_eq!(v["commit_id"], "3c4d5e6f708192a3b4c5d6e7f8091a2b3c4d5e6f");
    assert!(v.get("start_line").is_none());
    assert_eq!(app.status.as_ref().unwrap().0, "Line comment posted");
    assert!(app.modal.is_none());
}

#[test]
fn range_comment_on_deleted_and_added_lines() {
    let (mut app, rec) = recorded_app(false);
    open_file(&mut app, "src/client.rs");
    // "-        let resp = ..." (old line 20) through the first added line (new 28)
    loop {
        let pv = app.pr.as_ref().unwrap();
        let row = &pv.files[pv.files_sel].rows[pv.diff_cursor];
        if row.old == Some(20) && row.new.is_none() {
            break;
        }
        press(&mut app, "j");
    }
    press(&mut app, "v");
    press(&mut app, "jjjjjj"); // 5 more deletions, then the first addition
    press(&mut app, "c");
    press(&mut app, "x");
    ctrl(&mut app, 's');
    press(&mut app, "y");
    let v = json(&writes(&rec)[0].1);
    assert_eq!(v["start_line"], 20);
    assert_eq!(v["start_side"], "LEFT");
    assert_eq!(v["line"], 28);
    assert_eq!(v["side"], "RIGHT");
}

#[test]
fn hunk_header_cannot_be_commented() {
    let (mut app, rec) = recorded_app(false);
    open_file(&mut app, "src/client.rs");
    press(&mut app, "g");
    press(&mut app, "c");
    assert!(app.modal.is_none());
    assert!(app.status.as_ref().unwrap().1);
    assert!(writes(&rec).is_empty());
}

#[test]
fn reply_and_resolve_from_the_conversation() {
    let (mut app, rec) = recorded_app(false);
    // select bob's review, which holds the open jitter() thread
    while !matches!(
        app.pr.as_ref().unwrap().timeline[app.pr.as_ref().unwrap().conv_sel],
        crate::timeline::Item::Review { review: 0, .. }
    ) {
        press(&mut app, "j");
    }
    press(&mut app, "a");
    press(&mut app, "k");
    ctrl(&mut app, 's');
    press(&mut app, "y");
    press(&mut app, "x");
    assert!(matches!(app.modal, Some(Modal::Confirm(_))));
    insta::assert_snapshot!("confirm_resolve", render(&mut app, 80, 24));
    press(&mut app, "y");
    let w = writes(&rec);
    assert_eq!(
        w[0].0,
        "api --method POST repos/acme/rocket/pulls/42/comments/2001/replies --input -"
    );
    assert_eq!(json(&w[0].1)["body"], "k");
    assert!(w[1].0.contains("resolveReviewThread"));
    assert!(w[1].0.ends_with("id=PRRT_kwDOAAAAAc5cccc1"));
}

#[test]
fn approve_with_empty_body() {
    let (mut app, rec) = recorded_app(false);
    press(&mut app, "R");
    insta::assert_snapshot!("review_pick", render(&mut app, 60, 16));
    press(&mut app, "a");
    ctrl(&mut app, 's');
    press(&mut app, "y");
    assert_eq!(writes(&rec)[0].0, "pr review 42 -R acme/rocket --approve");
    assert_eq!(writes(&rec)[0].1, None);
}

#[test]
fn request_changes_needs_a_body() {
    let (mut app, rec) = recorded_app(false);
    press(&mut app, "Rr");
    ctrl(&mut app, 's');
    assert!(matches!(
        app.modal,
        Some(Modal::Compose {
            confirming: false,
            ..
        })
    ));
    assert!(app.status.as_ref().unwrap().1);
    assert!(writes(&rec).is_empty());
}

#[test]
fn comment_survives_esc_and_no() {
    let (mut app, rec) = recorded_app(false);
    press(&mut app, "c");
    for c in "Ship it".chars() {
        press(&mut app, &c.to_string());
    }
    app.on_key(KeyEvent::new(KeyCode::Enter, KeyModifiers::NONE));
    app.on_paste("pasted\ttext");
    press(&mut app, "\x1b"); // Esc keeps the draft
    assert!(matches!(app.modal, Some(Modal::Compose { .. })));
    insta::assert_snapshot!("compose_comment", render(&mut app, 80, 24));
    ctrl(&mut app, 's');
    press(&mut app, "n"); // back to editing
    assert!(matches!(
        app.modal,
        Some(Modal::Compose {
            confirming: false,
            ..
        })
    ));
    ctrl(&mut app, 's');
    press(&mut app, "y");
    let w = writes(&rec);
    assert_eq!(w[0].0, "pr comment 42 -R acme/rocket --body-file -");
    assert_eq!(w[0].1.as_deref(), Some("Ship it\npasted    text"));
}

#[test]
fn failed_send_gives_the_text_back() {
    let (mut app, _rec) = recorded_app(true);
    press(&mut app, "c");
    press(&mut app, "hi");
    ctrl(&mut app, 's');
    press(&mut app, "y");
    match &app.modal {
        Some(Modal::Compose {
            area,
            confirming: false,
            ..
        }) => assert_eq!(area.text(), "hi"),
        _ => panic!("composer not restored"),
    }
    let (msg, err) = app.status.clone().unwrap();
    assert!(err);
    assert!(msg.contains("422"), "{msg}");
}

#[test]
fn ctrl_c_discards_the_draft_but_not_the_app() {
    let (mut app, _rec) = recorded_app(false);
    press(&mut app, "chi");
    ctrl(&mut app, 'c');
    assert!(app.modal.is_none());
    assert!(!app.quit);
    ctrl(&mut app, 'c');
    assert!(app.quit);
}

#[test]
fn back_from_pr_loads_the_list() {
    let mut app = demo_app(Some(42));
    press(&mut app, "\x1b");
    assert!(app.pr.is_none());
    assert_eq!(app.list.items.len(), 4);
    press(&mut app, "\n");
    assert_eq!(app.pr.as_ref().unwrap().tab, Tab::Conversation);
}

#[test]
fn snapshots() {
    let mut app = demo_app(None);
    insta::assert_snapshot!("list_80x24", render(&mut app, 80, 24));
    insta::assert_snapshot!("list_40x10", render(&mut app, 40, 10));
    insta::assert_snapshot!("too_small", render(&mut app, 39, 9));

    let mut app = demo_app(Some(42));
    for (w, h) in [(40, 10), (80, 24), (120, 40), (200, 60)] {
        insta::assert_snapshot!(format!("conversation_{w}x{h}"), render(&mut app, w, h));
    }
    press(&mut app, "G");
    insta::assert_snapshot!("conversation_end_120x40", render(&mut app, 120, 40));
    press(&mut app, "2");
    insta::assert_snapshot!("commits_80x12", render(&mut app, 80, 12));
    press(&mut app, "3");
    insta::assert_snapshot!("checks_80x14", render(&mut app, 80, 14));
    press(&mut app, "4");
    insta::assert_snapshot!("files_80x12", render(&mut app, 80, 12));
    open_file(&mut app, "src/retry.rs");
    cursor_to(&mut app, 30);
    insta::assert_snapshot!("diff_100x30", render(&mut app, 100, 30));
    insta::assert_snapshot!("diff_40x10", render(&mut app, 40, 10));
    press(&mut app, "?");
    insta::assert_snapshot!("help_80x32", render(&mut app, 80, 32));
}

#[test]
fn loading_errors_are_shown_not_panicked() {
    struct NoGh;
    impl Runner for NoGh {
        fn run(&self, _: &[String], _: Option<&str>) -> anyhow::Result<String> {
            anyhow::bail!("`gh` not found. Install the GitHub CLI (https://cli.github.com) and run `gh auth login`.")
        }
    }
    let mut app = App::new(Arc::new(NoGh), None, None, 0);
    while !app.idle() {
        app.wait();
    }
    insta::assert_snapshot!("no_gh_80x12", render(&mut app, 80, 12));
}

#[test]
fn enter_expands_a_resolved_thread_in_the_diff() {
    let mut app = demo_app(Some(42));
    open_file(&mut app, "src/retry.rs");
    cursor_to(&mut app, 32);
    assert!(render(&mut app, 100, 30).contains("Enter to show"));
    press(&mut app, "\n");
    let screen = render(&mut app, 100, 30);
    assert!(
        screen.contains("Switched to `checked_pow` with a cap."),
        "{screen}"
    );
    assert!(screen.contains("x unresolve"));
}

/// Text screenshots for the README:
/// `cargo test readme_shots -- --ignored --nocapture`
#[test]
#[ignore]
fn readme_shots() {
    let mut app = demo_app(Some(42));
    while !matches!(
        app.pr.as_ref().unwrap().timeline[app.pr.as_ref().unwrap().conv_sel],
        crate::timeline::Item::ReviewThread(0)
    ) {
        press(&mut app, "j");
    }
    println!("{}", render(&mut app, 96, 30));
    press(&mut app, "G");
    println!("{}", render(&mut app, 96, 22));
    open_file(&mut app, "src/retry.rs");
    cursor_to(&mut app, 33);
    println!("{}", render(&mut app, 96, 22));
}

#[test]
fn each_thread_under_a_review_is_its_own_stop() {
    let (mut app, rec) = recorded_app(false);
    // j stops on the README.md thread card itself, not just on bob's review
    while !matches!(
        app.pr.as_ref().unwrap().timeline[app.pr.as_ref().unwrap().conv_sel],
        crate::timeline::Item::ReviewThread(3)
    ) {
        press(&mut app, "j");
    }
    press(&mut app, "a");
    press(&mut app, "k");
    ctrl(&mut app, 's');
    press(&mut app, "y");
    press(&mut app, "x");
    press(&mut app, "y");
    let w = writes(&rec);
    assert_eq!(
        w[0].0,
        "api --method POST repos/acme/rocket/pulls/42/comments/2006/replies --input -"
    );
    assert!(w[1].0.ends_with("id=PRRT_kwDOAAAAAc5cccc4"));
}

/// DemoRunner in a checkout whose branch has `branch_pr` (None: no PR), that
/// records the calls.
struct Checkout {
    branch_pr: Option<u64>,
    calls: Mutex<Vec<String>>,
}

impl Runner for Checkout {
    fn run(&self, args: &[String], stdin: Option<&str>) -> anyhow::Result<String> {
        self.calls.lock().unwrap().push(args.join(" "));
        if args.join(" ") == "pr view --json number" {
            return match self.branch_pr {
                Some(n) => Ok(format!(r#"{{"number":{n}}}"#)),
                None => anyhow::bail!("no pull requests found for branch \"main\""),
            };
        }
        DemoRunner.run(args, stdin)
    }
}

fn checkout_app(branch_pr: Option<u64>) -> (App, Arc<Checkout>) {
    let gh = Arc::new(Checkout {
        branch_pr,
        calls: Mutex::new(Vec::new()),
    });
    let mut app = App::new(gh.clone(), None, None, parse_time(NOW).unwrap());
    while !app.idle() {
        app.wait();
    }
    (app, gh)
}

#[test]
fn starts_on_the_branch_pr() {
    let (mut app, _) = checkout_app(Some(42));
    assert_eq!(app.pr.as_ref().map(|p| p.number), Some(42));
    // Back: the list, with the branch's PR marked and selected.
    press(&mut app, "\x1b");
    assert!(app.pr.is_none());
    assert_eq!(app.list.current, Some(42));
    assert_eq!(app.list.items[app.list.sel].number, 42);
}

#[test]
fn starts_on_the_list_without_a_branch_pr() {
    let (app, gh) = checkout_app(None);
    assert!(app.pr.is_none());
    assert_eq!(app.list.items.len(), 4);
    // It never tried to load a PR.
    let calls = gh.calls.lock().unwrap();
    assert!(
        !calls.iter().any(|c| c.starts_with("pr view 4")),
        "{calls:?}"
    );
}

#[test]
fn a_branch_pr_that_wont_load_falls_back_to_the_list() {
    let (app, _) = checkout_app(Some(7)); // the demo only has #42
    assert!(app.pr.is_none());
    assert_eq!(app.list.items.len(), 4);
    assert!(app.status.as_ref().unwrap().0.contains("Could not load #7"));
}

#[test]
fn a_pr_asked_for_wins_over_the_branch_pr() {
    let gh = Arc::new(Checkout {
        branch_pr: Some(7),
        calls: Mutex::new(Vec::new()),
    });
    let mut app = App::new(gh, None, Some(42), parse_time(NOW).unwrap());
    while !app.idle() {
        app.wait();
    }
    assert_eq!(app.pr.as_ref().map(|p| p.number), Some(42));
}

fn paste(app: &mut App, s: &str) {
    app.on_paste(s);
}

#[test]
fn o_opens_a_pasted_link_from_another_repo() {
    let (mut app, gh) = checkout_app(None);
    press(&mut app, "o");
    paste(&mut app, "https://github.com/octo/cli/pull/42/files");
    insta::assert_snapshot!("open_prompt_80x12", render(&mut app, 80, 12));
    press(&mut app, "\n");
    assert!(app.modal.is_none());
    assert_eq!(app.repo.as_ref().unwrap().full(), "octo/cli");
    assert_eq!(app.pr.as_ref().map(|p| p.number), Some(42));
    assert!(render(&mut app, 80, 24).contains("octo/cli"));
    // Back goes to that repo's list, not the checkout's.
    press(&mut app, "\x1b");
    let calls = gh.calls.lock().unwrap();
    assert!(
        calls.last().unwrap().starts_with("pr list -R octo/cli"),
        "{calls:?}"
    );
    assert_eq!(app.list.current, None);
}

#[test]
fn o_takes_a_number_or_owner_repo_ref() {
    let mut app = demo_app(None);
    press(&mut app, "o#42\n");
    assert_eq!(app.pr.as_ref().map(|p| p.number), Some(42));
    assert_eq!(app.repo.as_ref().unwrap().full(), "acme/rocket");
    press(&mut app, "oocto/cli#42\n");
    assert_eq!(app.repo.as_ref().unwrap().full(), "octo/cli");
}

#[test]
fn o_keeps_you_where_you_were_when_it_fails() {
    let mut app = demo_app(Some(42));
    // Not a PR: the prompt stays open with the reason; typing clears it.
    press(&mut app, "onope\n");
    match &app.modal {
        Some(Modal::OpenPr {
            error: Some(e),
            input,
        }) => {
            assert_eq!(input, "nope");
            assert!(e.contains("Not a pull request"));
        }
        _ => panic!("prompt closed"),
    }
    press(&mut app, "\x1b");
    assert!(app.modal.is_none());
    // A PR that won't load: same repo, same PR on screen.
    press(&mut app, "oocto/cli#7\n");
    assert_eq!(app.repo.as_ref().unwrap().full(), "acme/rocket");
    assert_eq!(app.pr.as_ref().map(|p| p.number), Some(42));
    assert!(app.status.as_ref().unwrap().0.contains("Could not load #7"));
}
