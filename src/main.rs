mod app;
mod demo;
mod diff;
mod editor;
mod gh;
mod herdr;
mod model;
mod text;
mod theme;
mod timeline;
mod ui;

#[cfg(test)]
mod render_tests;

use std::io::{self, Write as _};
use std::sync::Arc;
use std::time::Duration;

use anyhow::{bail, Context, Result};
use crossterm::event::{self, Event, KeyEventKind};
use crossterm::terminal::{self, EnterAlternateScreen, LeaveAlternateScreen};
use crossterm::{cursor, execute};
use ratatui::backend::CrosstermBackend;
use ratatui::Terminal;

use crate::app::App;
use crate::gh::{GhCli, Runner};
use crate::model::{parse_pr_ref, RepoId};

const USAGE: &str = "\
gh-pr-viewer — GitHub pull requests in a herdr pane, via the gh CLI

USAGE:
    gh-pr-viewer [OPTIONS] [PR]

With no PR: opens the pull request for the checked-out branch if there is
one, otherwise lists the repository's pull requests.

ARGS:
    PR                a pull request in any repository:
                      https://github.com/OWNER/REPO/pull/N, OWNER/REPO#N,
                      or a number (#N) in the current repository

OPTIONS:
    -R, --repo OWNER/REPO   repository (default: the one in --dir)
    --dir PATH              directory to run gh in (default: herdr context, then cwd)
    --action NAME           run a herdr action: open | open-popup | open-url
    --dump [--json]         print what would be shown, then exit
    --demo                  built-in sample data; nothing is sent to GitHub
    --print-context         print the herdr environment, then exit
    -V, --version
    -h, --help

ENV:
    GHPR_DIR, GHPR_URL      set by the herdr actions
    GHPR_GH                 gh binary to use (default: gh)
";

#[derive(Default, Debug)]
struct Args {
    repo: Option<String>,
    dir: Option<String>,
    target: Option<String>,
    action: Option<String>,
    dump: bool,
    json: bool,
    demo: bool,
    print_context: bool,
}

fn parse_args() -> Result<Option<Args>> {
    let mut a = Args::default();
    let mut it = std::env::args().skip(1);
    while let Some(arg) = it.next() {
        match arg.as_str() {
            "-h" | "--help" => {
                print!("{USAGE}");
                return Ok(None);
            }
            "-V" | "--version" => {
                println!("gh-pr-viewer {}", env!("CARGO_PKG_VERSION"));
                return Ok(None);
            }
            "-R" | "--repo" => a.repo = Some(it.next().context("--repo needs OWNER/REPO")?),
            "--dir" => a.dir = Some(it.next().context("--dir needs a path")?),
            "--action" => a.action = Some(it.next().context("--action needs a name")?),
            "--dump" => a.dump = true,
            "--json" => a.json = true,
            "--demo" => a.demo = true,
            "--print-context" => a.print_context = true,
            s if s.starts_with('-') => bail!("unknown option {s}\n\n{USAGE}"),
            s => a.target = Some(s.to_string()),
        }
    }
    Ok(Some(a))
}

fn main() {
    if let Err(e) = real_main() {
        eprintln!("gh-pr-viewer: {e:#}");
        std::process::exit(1);
    }
}

fn real_main() -> Result<()> {
    let Some(args) = parse_args()? else {
        return Ok(());
    };
    if args.print_context {
        print!("{}", herdr::describe_env());
        return Ok(());
    }
    let action = args.action.clone().or_else(|| {
        std::env::var("HERDR_PLUGIN_ACTION_ID")
            .ok()
            .filter(|s| !s.is_empty())
    });
    if let Some(action) = action {
        return herdr::run_action(&action);
    }

    // What to open: CLI arg, then GHPR_URL (set by the open-url action).
    let target = args
        .target
        .clone()
        .or_else(|| std::env::var("GHPR_URL").ok().filter(|s| !s.is_empty()));
    let mut repo = match &args.repo {
        Some(r) => Some(RepoId::parse(r).with_context(|| format!("bad --repo `{r}`"))?),
        None => None,
    };
    let mut number = None;
    if let Some(t) = &target {
        let (r, n) = parse_pr_ref(t).with_context(|| {
            format!("`{t}` is not a pull request: use a URL, OWNER/REPO#N or a number")
        })?;
        // A repo in the reference wins over the checkout's; -R wins over both.
        repo = repo.or(r);
        number = Some(n);
    }

    let (runner, now): (Arc<dyn Runner>, i64) = if args.demo {
        (
            Arc::new(demo::DemoRunner),
            text::parse_time(demo::NOW).unwrap_or_else(text::now),
        )
    } else {
        let dir = herdr::pane_dir(args.dir.clone());
        if let Some(d) = &dir {
            if !d.is_dir() {
                bail!("directory not found: {}", d.display());
            }
        }
        (Arc::new(GhCli::new(dir)), text::now())
    };

    let mut app = App::new(runner, repo, number, now);

    if args.dump {
        return dump(&mut app, args.json);
    }
    run_tui(app)
}

fn dump(app: &mut App, json: bool) -> Result<()> {
    while !app.idle() {
        app.wait();
    }
    if let Some((msg, true)) = &app.status {
        eprintln!("warning: {msg}");
    }
    if let Some(pv) = &app.pr {
        if json {
            println!("{}", serde_json::to_string_pretty(&pv.detail)?);
        } else {
            let pr = &pv.detail.pr;
            println!(
                "#{} {} [{}{}]",
                pr.number,
                pr.title,
                pr.state,
                if pr.is_draft { ", draft" } else { "" }
            );
            println!(
                "{} -> {}  +{} -{}",
                pr.head_ref_name, pr.base_ref_name, pr.additions, pr.deletions
            );
            println!("review decision: {}", pr.review_decision);
            println!(
                "timeline: {} items, threads: {}, files in diff: {}",
                pv.timeline.len(),
                pv.detail.threads.len(),
                pv.files.len()
            );
            for t in &pv.detail.threads {
                println!(
                    "  thread {} resolved={} outdated={} comments={}",
                    t.location(),
                    t.is_resolved,
                    t.is_outdated,
                    t.comments.len()
                );
            }
        }
        return Ok(());
    }
    if let Some(e) = &app.list.error {
        bail!("{e}");
    }
    if json {
        println!("{}", serde_json::to_string_pretty(&app.list.items)?);
    } else {
        for p in &app.list.items {
            println!("#{:<6} {:<10} {}", p.number, p.review_decision, p.title);
        }
    }
    Ok(())
}

fn restore_terminal() {
    let _ = terminal::disable_raw_mode();
    let _ = execute!(
        io::stdout(),
        event::DisableBracketedPaste,
        LeaveAlternateScreen,
        cursor::Show
    );
}

fn run_tui(mut app: App) -> Result<()> {
    let prev = std::panic::take_hook();
    std::panic::set_hook(Box::new(move |info| {
        restore_terminal();
        prev(info);
    }));

    terminal::enable_raw_mode().context("this needs a terminal")?;
    execute!(
        io::stdout(),
        EnterAlternateScreen,
        event::EnableBracketedPaste
    )?;
    let mut term = Terminal::new(CrosstermBackend::new(io::stdout()))?;
    let res = (|| -> Result<()> {
        let mut dirty = true;
        loop {
            if app.poll() {
                dirty = true;
            }
            if dirty {
                term.draw(|f| ui::draw(f, &mut app))?;
                dirty = false;
            }
            if app.quit {
                return Ok(());
            }
            if event::poll(Duration::from_millis(100))? {
                match event::read()? {
                    Event::Key(k) if k.kind != KeyEventKind::Release => app.on_key(k),
                    Event::Paste(s) => app.on_paste(&s),
                    _ => {}
                }
                dirty = true;
            }
        }
    })();
    restore_terminal();
    let _ = io::stdout().flush();
    res
}
