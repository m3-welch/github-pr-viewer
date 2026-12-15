//! The Conversation tab's timeline, ordered like GitHub's: the description,
//! then comments, reviews (with their inline threads) and pushed commits by
//! time.

use crate::model::PrDetail;
use crate::text::parse_time;

#[derive(Debug, Clone, PartialEq, Eq)]
pub enum Item {
    Description,
    Comment(usize),
    /// A review and the indexes of the threads it started. Each of those
    /// threads follows it as an [`Item::ReviewThread`], so it can be
    /// selected on its own.
    Review {
        review: usize,
        threads: Vec<usize>,
    },
    /// A thread shown under the review before it.
    ReviewThread(usize),
    /// A thread whose review is unknown (or was not returned).
    Thread(usize),
    /// Consecutive commits.
    Commits(Vec<usize>),
}

impl Item {
    /// Threads this item shows, for reply/resolve.
    pub fn threads(&self) -> Vec<usize> {
        match self {
            Item::Review { threads, .. } => threads.clone(),
            Item::Thread(t) | Item::ReviewThread(t) => vec![*t],
            _ => Vec::new(),
        }
    }
}

pub fn build(d: &PrDetail) -> Vec<Item> {
    let pr = &d.pr;
    let t = |s: &str| parse_time(s).unwrap_or(i64::MAX);
    let mut ev: Vec<(i64, usize, Item)> = Vec::new(); // (time, tiebreak, item)

    for (i, c) in pr.comments.iter().enumerate() {
        ev.push((t(&c.created_at), 1, Item::Comment(i)));
    }

    let mut claimed = vec![false; d.threads.len()];
    for (ri, r) in pr.reviews.iter().enumerate() {
        let threads: Vec<usize> = d
            .threads
            .iter()
            .enumerate()
            .filter(|(ti, th)| !claimed[*ti] && th.review_id() == Some(r.id.as_str()))
            .map(|(ti, _)| ti)
            .collect();
        for &ti in &threads {
            claimed[ti] = true;
        }
        // Replies to threads create empty COMMENTED reviews; GitHub hides them.
        if r.state == "COMMENTED" && r.body.trim().is_empty() && threads.is_empty() {
            continue;
        }
        if r.state == "PENDING" {
            continue;
        }
        ev.push((
            t(&r.submitted_at),
            2,
            Item::Review {
                review: ri,
                threads,
            },
        ));
    }
    for (ti, th) in d.threads.iter().enumerate() {
        if !claimed[ti] {
            ev.push((t(th.created_at()), 3, Item::Thread(ti)));
        }
    }
    for (ci, c) in pr.commits.iter().enumerate() {
        let when = if c.committed_date.is_empty() {
            &c.authored_date
        } else {
            &c.committed_date
        };
        ev.push((t(when), 0, Item::Commits(vec![ci])));
    }
    ev.sort_by_key(|(time, tie, _)| (*time, *tie));

    let mut out = vec![Item::Description];
    for (_, _, item) in ev {
        if let (Item::Commits(new), Some(Item::Commits(prev))) = (&item, out.last_mut()) {
            prev.extend(new);
            continue;
        }
        let threads = match &item {
            Item::Review { threads, .. } => threads.clone(),
            _ => Vec::new(),
        };
        out.push(item);
        out.extend(threads.into_iter().map(Item::ReviewThread));
    }
    out
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::model::*;

    fn review(id: &str, state: &str, body: &str, at: &str) -> Review {
        Review {
            id: id.into(),
            state: state.into(),
            body: body.into(),
            submitted_at: at.into(),
            ..Default::default()
        }
    }

    fn thread(id: &str, review: &str, at: &str) -> ReviewThread {
        ReviewThread {
            id: id.into(),
            path: "a.rs".into(),
            comments: vec![ThreadComment {
                created_at: at.into(),
                pull_request_review: Some(ReviewRef { id: review.into() }),
                ..Default::default()
            }],
            ..Default::default()
        }
    }

    #[test]
    fn orders_and_groups() {
        let d = PrDetail {
            pr: PullRequest {
                comments: vec![IssueComment {
                    created_at: "2024-01-03T00:00:00Z".into(),
                    ..Default::default()
                }],
                reviews: vec![
                    review("R1", "CHANGES_REQUESTED", "fix", "2024-01-02T00:00:00Z"),
                    review("R2", "COMMENTED", "", "2024-01-04T00:00:00Z"), // reply-only: hidden
                    review("R3", "APPROVED", "", "2024-01-05T00:00:00Z"),
                ],
                commits: vec![
                    Commit {
                        committed_date: "2024-01-01T00:00:00Z".into(),
                        ..Default::default()
                    },
                    Commit {
                        committed_date: "2024-01-01T01:00:00Z".into(),
                        ..Default::default()
                    },
                ],
                ..Default::default()
            },
            threads: vec![
                thread("T1", "R1", "2024-01-02T00:00:00Z"),
                thread("T2", "RX", "2024-01-06T00:00:00Z"),
            ],
            ..Default::default()
        };
        assert_eq!(
            build(&d),
            vec![
                Item::Description,
                Item::Commits(vec![0, 1]),
                Item::Review {
                    review: 0,
                    threads: vec![0]
                },
                Item::ReviewThread(0),
                Item::Comment(0),
                Item::Review {
                    review: 2,
                    threads: vec![]
                },
                Item::Thread(1),
            ]
        );
    }
}
