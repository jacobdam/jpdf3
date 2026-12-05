//! The lesson files a pick loads (ADR 0028 clause 4; specs/tooling/next-session.md, *Lesson
//! files*): a fixed set for the picks of rules b, e and f, and the `lessons` files of the
//! `area:` of the issue the pick names (an own PR: the issue it closes). ops/lessons/all.md is
//! read by every session in ops/TICK.md §1, and a session type's own file by the `Lessons:`
//! line of its `ops/tick/` file, so neither is listed here.

use std::collections::BTreeMap;

use super::{IssueMeta, Pr, linked_issue, named_number};
use crate::issue_lint::{Area, lesson_file};

/// Rules b and e (main red, nightly findings, flaky tests) and rule f (a leftover branch).
const JUDGE_CI: &str = "ops/lessons/judge-ci.md";
const TOOLING: &str = "ops/lessons/tooling.md";

/// The fixed set of a `worker` pick's second word: rules b and e load judge-ci and tooling,
/// rule f tooling, every other kind nothing.
fn fixed(kind: &str) -> &'static [&'static str] {
    match kind {
        "main-red" | "flaky" | "nightly" => &[JUDGE_CI, TOOLING],
        "leftover-worktree" => &[TOOLING],
        _ => &[],
    }
}

/// The lesson files of the pick whose first line is `first`, in order, each once: the fixed
/// set, then the `lessons` files of the named issue's one listed `area:` label. Nothing for an
/// `owner-repeat` (it posts one note) or a `design-window` (a merge step), and no area files
/// when the pick names no number (`idle`, `planner`, `audit due`), names a PR that closes no issue, or the issue is
/// not in `meta` or has no single listed `area:` label (issue-lint reports those).
pub(super) fn files(
    first: &str,
    prs: &[Pr],
    meta: &BTreeMap<u64, IssueMeta>,
    areas: &[Area],
) -> Vec<String> {
    let words: Vec<&str> = first.split_whitespace().collect();
    let (head, kind) = match words.as_slice() {
        [head, kind, ..] => (*head, *kind),
        [head] => (*head, ""),
        [] => return Vec::new(),
    };
    if kind == "owner-repeat" || kind == "design-window" {
        return Vec::new();
    }
    let mut out: Vec<String> = if head == "worker" { fixed(kind) } else { &[] }
        .iter()
        .map(|f| (*f).to_owned())
        .collect();
    // The last word names the issue or PR; a one-word pick (`planner`, `owner-feed`) names none.
    let issue = match words.as_slice() {
        [_, .., last] => {
            named_number(last).and_then(|n| match prs.iter().find(|p| p.number == n) {
                Some(p) => linked_issue(&p.body),
                None => Some(n),
            })
        }
        _ => None,
    };
    let labels = issue
        .and_then(|n| meta.get(&n))
        .map(|m| m.labels.as_slice());
    let mut listed = areas.iter().filter(|a| {
        labels.is_some_and(|ls| {
            ls.iter()
                .any(|l| l.strip_prefix("area:") == Some(a.name.as_str()))
        })
    });
    if let (Some(a), None) = (listed.next(), listed.next()) {
        for l in a.lessons.iter().flatten() {
            let f = lesson_file(l);
            if !out.contains(&f) {
                out.push(f);
            }
        }
    }
    out
}
