//! Checks herdr-plugin.toml against the rules herdr enforces (as of 0.9.5)
//! and against this repository (versions, build outputs).

use std::collections::HashSet;
use std::path::Path;

use toml::Value;

fn manifest() -> Value {
    let text =
        std::fs::read_to_string(Path::new(env!("CARGO_MANIFEST_DIR")).join("herdr-plugin.toml"))
            .expect("herdr-plugin.toml");
    text.parse().expect("valid TOML")
}

fn table<'a>(m: &'a Value, key: &str) -> Vec<&'a Value> {
    m.get(key)
        .and_then(Value::as_array)
        .map(|a| a.iter().collect())
        .unwrap_or_default()
}

fn str_of<'a>(v: &'a Value, key: &str) -> &'a str {
    v.get(key).and_then(Value::as_str).unwrap_or("")
}

fn argv(v: &Value) -> Vec<String> {
    v.get("command")
        .and_then(Value::as_array)
        .expect("command must be an argv array")
        .iter()
        .map(|a| a.as_str().expect("argv items are strings").to_string())
        .collect()
}

#[test]
fn required_fields_and_id() {
    let m = manifest();
    for k in ["id", "name", "version", "min_herdr_version"] {
        assert!(!str_of(&m, k).trim().is_empty(), "{k} is required");
    }
    let id = str_of(&m, "id");
    assert!(id
        .chars()
        .all(|c| c.is_ascii_alphanumeric() || ".:_-".contains(c)));
    assert_eq!(id, "m3-welch.github-pr-viewer");
}

#[test]
fn version_matches_cargo() {
    assert_eq!(str_of(&manifest(), "version"), env!("CARGO_PKG_VERSION"));
}

#[test]
fn platforms_are_known() {
    let m = manifest();
    let known = ["linux", "macos", "windows"];
    let mut all: Vec<&Value> = vec![&m];
    for t in ["build", "panes", "actions", "startup", "events"] {
        all.extend(table(&m, t));
    }
    for v in all {
        if let Some(p) = v.get("platforms").and_then(Value::as_array) {
            for p in p {
                assert!(known.contains(&p.as_str().unwrap()), "unknown platform {p}");
            }
        }
    }
}

#[test]
fn local_ids_are_valid_and_unique() {
    let m = manifest();
    for t in ["panes", "actions", "link_handlers"] {
        let mut seen = HashSet::new();
        for e in table(&m, t) {
            let id = str_of(e, "id");
            assert!(!id.is_empty(), "{t} entry without id");
            assert!(!id.contains('.'), "{t} id `{id}` must not contain dots");
            assert!(
                id.chars()
                    .all(|c| c.is_ascii_alphanumeric() || ":_-".contains(c)),
                "{t} id `{id}`"
            );
            assert!(seen.insert(id.to_string()), "duplicate {t} id {id}");
        }
    }
}

#[test]
fn panes_are_well_formed() {
    let m = manifest();
    for p in table(&m, "panes") {
        let placement = p
            .get("placement")
            .and_then(Value::as_str)
            .unwrap_or("overlay");
        assert!(
            ["overlay", "popup", "split", "tab", "zoomed"].contains(&placement),
            "bad placement {placement}"
        );
        let sized = p.get("width").is_some() || p.get("height").is_some();
        assert!(
            !sized || placement == "popup",
            "width/height only for popups"
        );
        assert!(!argv(p).is_empty());
    }
}

#[test]
fn actions_and_link_handlers() {
    let m = manifest();
    let actions: HashSet<String> = table(&m, "actions")
        .iter()
        .map(|a| str_of(a, "id").to_string())
        .collect();
    for a in table(&m, "actions") {
        assert!(!argv(a).is_empty());
        for c in a
            .get("contexts")
            .and_then(Value::as_array)
            .into_iter()
            .flatten()
        {
            assert!(
                ["global", "workspace", "tab", "pane", "selection"].contains(&c.as_str().unwrap())
            );
        }
    }
    for h in table(&m, "link_handlers") {
        assert!(
            actions.contains(str_of(h, "action")),
            "link handler names a missing action"
        );
        assert!(!str_of(h, "pattern").is_empty());
    }
}

#[test]
fn build_produces_every_runtime_command() {
    let m = manifest();
    let build = table(&m, "build");
    assert_eq!(build.len(), 1);
    assert_eq!(
        argv(build[0]),
        vec!["cargo", "build", "--release", "--locked"]
    );
    // `cargo build --release` produces target/release/<bin>; every pane and
    // action must run exactly that binary (no shell syntax in argv).
    let bin = format!("target/release/{}", env!("CARGO_PKG_NAME"));
    for t in ["panes", "actions"] {
        for e in table(&m, t) {
            let a = argv(e);
            assert_eq!(a[0], bin, "{t} {} runs {}", str_of(e, "id"), a[0]);
            assert!(a
                .iter()
                .all(|x| !x.contains('$') && !x.contains('|') && !x.contains("&&")));
        }
    }
}

#[test]
fn link_pattern_matches_pull_urls_only() {
    // Mirror the pattern by hand (no regex dependency): pull URLs with an
    // optional tail match; issues and other hosts do not.
    let m = manifest();
    let p = str_of(table(&m, "link_handlers")[0], "pattern");
    assert_eq!(
        p,
        r"^https://github\.com/[^/]+/[^/]+/pull/[0-9]+([/?#].*)?$"
    );
}
