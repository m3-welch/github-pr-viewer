//! Parse `gh pr diff` (git unified diff) into files and numbered rows, so a
//! row can be turned into a review-comment position (path, line, side).

use serde::Serialize;

#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize)]
pub enum RowKind {
    Hunk,
    Context,
    Add,
    Del,
    /// `\ No newline at end of file` and similar
    Meta,
}

#[derive(Debug, Clone, PartialEq, Eq, Serialize)]
pub struct Row {
    pub kind: RowKind,
    pub old: Option<u64>,
    pub new: Option<u64>,
    /// Line text without the leading `+`/`-`/` `.
    pub text: String,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize)]
pub enum Side {
    Left,
    Right,
}

impl Side {
    pub fn api(self) -> &'static str {
        match self {
            Side::Left => "LEFT",
            Side::Right => "RIGHT",
        }
    }
    pub fn from_api(s: &str) -> Side {
        if s.eq_ignore_ascii_case("LEFT") {
            Side::Left
        } else {
            Side::Right
        }
    }
}

impl Row {
    /// Where a review comment on this row goes, or None for hunk headers.
    pub fn anchor(&self) -> Option<(u64, Side)> {
        match self.kind {
            RowKind::Add | RowKind::Context => self.new.map(|n| (n, Side::Right)),
            RowKind::Del => self.old.map(|n| (n, Side::Left)),
            RowKind::Hunk | RowKind::Meta => None,
        }
    }
}

#[derive(Debug, Clone, Default, PartialEq, Eq, Serialize)]
pub struct FileDiff {
    pub path: String,
    pub old_path: String,
    /// "added", "deleted", "renamed", "modified"
    pub status: String,
    pub binary: bool,
    pub rows: Vec<Row>,
}

impl FileDiff {
    pub fn additions(&self) -> usize {
        self.rows.iter().filter(|r| r.kind == RowKind::Add).count()
    }
    pub fn deletions(&self) -> usize {
        self.rows.iter().filter(|r| r.kind == RowKind::Del).count()
    }
    /// Index of the row a thread at (line, side) hangs under.
    pub fn row_for(&self, line: u64, side: Side) -> Option<usize> {
        self.rows.iter().position(|r| match side {
            Side::Right => r.kind != RowKind::Del && r.new == Some(line) && r.kind != RowKind::Hunk,
            Side::Left => r.kind != RowKind::Add && r.old == Some(line) && r.kind != RowKind::Hunk,
        })
    }
}

fn strip_prefix_path(p: &str) -> String {
    let p = p.trim_end_matches('\t').trim();
    let p = p
        .strip_prefix('"')
        .and_then(|p| p.strip_suffix('"'))
        .unwrap_or(p);
    p.strip_prefix("a/")
        .or_else(|| p.strip_prefix("b/"))
        .unwrap_or(p)
        .to_string()
}

fn parse_range_start(s: &str) -> u64 {
    // "-12,5" / "+3" -> 12 / 3
    s[1..]
        .split(',')
        .next()
        .and_then(|n| n.parse().ok())
        .unwrap_or(0)
}

pub fn parse(diff: &str) -> Vec<FileDiff> {
    let mut files: Vec<FileDiff> = Vec::new();
    let mut old_no = 0u64;
    let mut new_no = 0u64;
    let mut in_hunk = false;

    for line in diff.lines() {
        if let Some(rest) = line.strip_prefix("diff --git ") {
            in_hunk = false;
            // Best effort until ---/+++ or rename lines give exact paths.
            let (a, b) = match rest.find(" b/") {
                Some(i) => (&rest[..i], &rest[i + 1..]),
                None => (rest, rest),
            };
            files.push(FileDiff {
                path: strip_prefix_path(b),
                old_path: strip_prefix_path(a),
                status: "modified".into(),
                ..Default::default()
            });
            continue;
        }
        let Some(file) = files.last_mut() else {
            continue;
        };

        if !in_hunk || line.starts_with("@@") {
            if line.starts_with("@@") {
                in_hunk = true;
                let mut parts = line.split_whitespace().skip(1);
                old_no = parts.next().map(parse_range_start).unwrap_or(0);
                new_no = parts.next().map(parse_range_start).unwrap_or(0);
                file.rows.push(Row {
                    kind: RowKind::Hunk,
                    old: None,
                    new: None,
                    text: line.to_string(),
                });
            } else if line.starts_with("new file mode") {
                file.status = "added".into();
            } else if line.starts_with("deleted file mode") {
                file.status = "deleted".into();
            } else if let Some(p) = line.strip_prefix("rename from ") {
                file.old_path = p.to_string();
                file.status = "renamed".into();
            } else if let Some(p) = line.strip_prefix("rename to ") {
                file.path = p.to_string();
                file.status = "renamed".into();
            } else if let Some(p) = line.strip_prefix("--- ") {
                if p != "/dev/null" {
                    file.old_path = strip_prefix_path(p);
                }
            } else if let Some(p) = line.strip_prefix("+++ ") {
                if p != "/dev/null" {
                    file.path = strip_prefix_path(p);
                } else {
                    file.path = file.old_path.clone();
                }
            } else if line.starts_with("Binary files ") || line == "GIT binary patch" {
                file.binary = true;
            }
            continue;
        }

        let (kind, text) = match line.chars().next() {
            Some('+') => (RowKind::Add, &line[1..]),
            Some('-') => (RowKind::Del, &line[1..]),
            Some(' ') => (RowKind::Context, &line[1..]),
            Some('\\') => (RowKind::Meta, line),
            None => (RowKind::Context, ""),
            _ => (RowKind::Context, line),
        };
        let (old, new) = match kind {
            RowKind::Add => {
                new_no += 1;
                (None, Some(new_no - 1))
            }
            RowKind::Del => {
                old_no += 1;
                (Some(old_no - 1), None)
            }
            RowKind::Context => {
                old_no += 1;
                new_no += 1;
                (Some(old_no - 1), Some(new_no - 1))
            }
            _ => (None, None),
        };
        file.rows.push(Row {
            kind,
            old,
            new,
            text: text.replace('\t', "    "),
        });
    }
    files
}

#[cfg(test)]
mod tests {
    use super::*;

    const SAMPLE: &str = "diff --git a/src/lib.rs b/src/lib.rs
index 1111111..2222222 100644
--- a/src/lib.rs
+++ b/src/lib.rs
@@ -10,4 +10,5 @@ fn main() {
 keep
-old
+new
+added
 tail
\\ No newline at end of file
diff --git a/gone.txt b/gone.txt
deleted file mode 100644
--- a/gone.txt
+++ /dev/null
@@ -1 +0,0 @@
-bye
diff --git a/old name.md b/new name.md
similarity index 90%
rename from old name.md
rename to new name.md
diff --git a/logo.png b/logo.png
new file mode 100644
Binary files /dev/null and b/logo.png differ
";

    #[test]
    fn numbers_rows() {
        let files = parse(SAMPLE);
        assert_eq!(files.len(), 4);
        let f = &files[0];
        assert_eq!(f.path, "src/lib.rs");
        assert_eq!(f.additions(), 2);
        assert_eq!(f.deletions(), 1);
        let rows: Vec<_> = f.rows.iter().map(|r| (r.kind, r.old, r.new)).collect();
        assert_eq!(
            rows,
            vec![
                (RowKind::Hunk, None, None),
                (RowKind::Context, Some(10), Some(10)),
                (RowKind::Del, Some(11), None),
                (RowKind::Add, None, Some(11)),
                (RowKind::Add, None, Some(12)),
                (RowKind::Context, Some(12), Some(13)),
                (RowKind::Meta, None, None),
            ]
        );
        assert_eq!(f.rows[2].anchor(), Some((11, Side::Left)));
        assert_eq!(f.rows[4].anchor(), Some((12, Side::Right)));
        assert_eq!(f.rows[0].anchor(), None);
        assert_eq!(f.row_for(13, Side::Right), Some(5));
        assert_eq!(f.row_for(11, Side::Left), Some(2));
    }

    #[test]
    fn file_statuses() {
        let files = parse(SAMPLE);
        assert_eq!(files[1].status, "deleted");
        assert_eq!(files[1].path, "gone.txt");
        assert_eq!(files[2].status, "renamed");
        assert_eq!(files[2].path, "new name.md");
        assert_eq!(files[2].old_path, "old name.md");
        assert_eq!(files[3].status, "added");
        assert!(files[3].binary);
    }
}
