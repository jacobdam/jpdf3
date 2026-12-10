//! Step 1's repeat-pick alarm (#667 ask 2, #680; specs/tooling/next-session.md, step 1 and
//! input 24). When the two newest picks in the pick log named the same owner item, each with
//! the state it has now, a third session would find nothing new to do, as 25 sessions on #510
//! did on 2026-11-29. The scheduler then picks `worker owner-repeat <item>` instead: that
//! session posts one note and labels the item's issue `owner-todo`, so the item waits for the
//! owner (step 1's skip label for an owner issue; the parked term of #679 for an owner comment).
//! A route's pick (`owner-routed #N`, #689) is an item too: a route whose sessions keep dying
//! with nothing changed is alarmed the same way, and the label parks the route.
//!
//! The *state* of an item is a fingerprint (FNV-1a 64, 16 hex digits) of what a session working
//! it changes: the labels of its subjects, every agent PR that is a subject, closes one or names
//! the item, and the owner feed's lines on its subjects. It is logged with each step 1 pick
//! (the pick log's fifth field), so the next run can compare. It is evidence of "no change",
//! not proof: work done only elsewhere (another issue, a sub-issue) doesn't change it (Limits).

use super::{Feed, Issue, Pick, Pr, linked_issue, names_url, parked, pick, valid_floor};

/// The newest bytes of the pick log read (Limits): about 900 lines of about 70 bytes.
pub(super) const LOG_TAIL: u64 = 65_536;
/// The step a repeated pick turns into.
const REPEAT: &str = "owner-repeat";
/// The step of a route's pick (ADR 0020 invariant 3), alarmed like an owner item's (#689).
const ROUTED: &str = "owner-routed";

/// FNV-1a, 64 bits: a fixed, dependency-free digest. Not a security boundary: the pick log is
/// forgeable anyway (Security).
pub(super) fn fnv(text: &str) -> u64 {
    let mut h: u64 = 0xcbf2_9ce4_8422_2325;
    for b in text.bytes() {
        h ^= u64::from(b);
        h = h.wrapping_mul(0x0000_0100_0000_01b3);
    }
    h
}

/// The item a pick's first line names: `<url>` for `worker owner-comment <url>`, `#N` for
/// `worker owner-issue #N` and for a route's `<type> owner-routed #N` (`worker`,
/// `design-technical` or `design`; #689), and either for `worker owner-repeat <item>`. `None`
/// for any other line, and for an item that is empty, holds whitespace, or (`#…`) isn't `#` and
/// digits.
pub(super) fn item(first: &str) -> Option<&str> {
    let (kind, rest) = first.split_once(' ')?;
    let (step, item) = rest.split_once(' ')?;
    let known = match kind {
        "worker" => matches!(step, "owner-comment" | "owner-issue" | ROUTED | REPEAT),
        "design-technical" | "design" => step == ROUTED,
        _ => false,
    };
    if !known || item.is_empty() || item.contains(char::is_whitespace) {
        return None;
    }
    if let Some(d) = item.strip_prefix('#') {
        if d.is_empty() || !d.bytes().all(|b| b.is_ascii_digit()) || step == "owner-comment" {
            return None;
        }
    } else if step == "owner-issue" || step == ROUTED {
        return None;
    }
    Some(item)
}

/// The issue or PR numbers an item is about: for `#N` and for a comment URL's number `N`, `N`
/// and the issue an agent PR numbered `N` closes (`parked::subjects`: a PR route's issue,
/// #689); none for a URL with no number of this repository.
fn subjects(item: &str, prs: &[Pr]) -> Vec<u64> {
    match item.strip_prefix('#') {
        Some(d) => d.parse().ok(),
        None => parked::url_number(item),
    }
    .map(|n| parked::subjects(n, prs))
    .unwrap_or_default()
}

/// The item's state as 16 lowercase hex digits (module docs): the item; each subject's labels
/// (an open issue's, sorted, or `-` when `issues.json` doesn't list it); the digest of each
/// agent PR, any state, that is a subject, closes one, or names a comment item's URL; and each
/// feed line on a subject (an owner issue, or a comment whose own subjects meet the item's).
pub(super) fn fingerprint(item: &str, feed: &[Feed], issues: &[Issue], prs: &[Pr]) -> String {
    let subj = subjects(item, prs);
    let mut text = format!("{item}\n");
    for s in &subj {
        let labels = issues.iter().find(|i| i.number == *s).map(|i| {
            let mut l = i.labels.clone();
            l.sort_unstable();
            l.join(",")
        });
        text.push_str(&format!(
            "issue {s}: {}\n",
            labels.as_deref().unwrap_or("-")
        ));
    }
    for p in prs.iter().filter(|p| {
        subj.contains(&p.number)
            || linked_issue(&p.body).is_some_and(|m| subj.contains(&m))
            || (!item.starts_with('#') && names_url(&p.body, item))
    }) {
        text.push_str(&format!("pr {}: {:016x}\n", p.number, p.digest));
    }
    let mut lines: Vec<String> = feed
        .iter()
        .filter_map(|f| match f {
            Feed::Issue(n) => subj.contains(n).then(|| format!("feed issue {n}")),
            Feed::Comment { url, created_at } => parked::url_number(url)
                .is_some_and(|n| parked::subjects(n, prs).iter().any(|s| subj.contains(s)))
                .then(|| format!("feed {created_at} {url}")),
        })
        .collect();
    lines.sort_unstable();
    for l in lines {
        text.push_str(&l);
        text.push('\n');
    }
    format!("{:016x}", fnv(&text))
}

/// One pick log line as (time, item, state, whether it is an `owner-repeat` pick) when it is a
/// picked line (exit code `0`) of five fields whose time is `YYYY-MM-DDTHH:MM:SSZ`, whose first
/// line names an item and whose state is 16 lowercase hex digits; `Some(None)` for any other
/// exit-0 line (a different pick, an older four-field line); `None` for a line that isn't an
/// exit-0 line (exit 1 or 2: no session worked a pick).
fn entry(line: &str) -> Option<Option<(&str, &str, &str, bool)>> {
    let f: Vec<&str> = line.split('\t').collect();
    if f.get(1) != Some(&"0") {
        return None;
    }
    Some(match f.as_slice() {
        [at, _, first, _, state]
            if valid_floor(at)
                && state.len() == 16
                && state
                    .bytes()
                    .all(|b| b.is_ascii_digit() || (b'a'..=b'f').contains(&b)) =>
        {
            item(first).map(|i| (*at, i, *state, first.starts_with("worker owner-repeat ")))
        }
        _ => None,
    })
}

/// The times of the two newest exit-0 lines of `log` when both are plain picks (not
/// `owner-repeat`) of `item` with `state`, and no `owner-repeat` line of `item` with `state` is
/// anywhere in `log`; else `None`. So the alarm fires at most once per item and state (PR #682
/// R1.1, R1.2): a label it can't park the item with, or one the owner took off, brings no second
/// note until the state changes. A partial last line (no newline yet) counts like any other.
pub(super) fn repeated<'a>(log: &'a str, item: &str, state: &str) -> Option<[&'a str; 2]> {
    let lines: Vec<(&str, &str, &str, bool)> = log.lines().filter_map(entry).flatten().collect();
    if lines
        .iter()
        .any(|(_, i, s, rep)| *rep && *i == item && *s == state)
    {
        return None;
    }
    let mut newest = log.lines().rev().filter_map(entry);
    let (Some(Some((t2, i2, s2, r2))), Some(Some((t1, i1, s1, r1)))) =
        (newest.next(), newest.next())
    else {
        return None;
    };
    (!r1 && !r2 && i1 == item && i2 == item && s1 == state && s2 == state).then_some([t1, t2])
}

/// Step 1's pick with its state set and a `Notes:` line naming it (a step 1 pick that names an
/// item), turned into `worker owner-repeat <item>` when the log shows the same item and state
/// on its two newest picks, with a `Notes:` line that says so instead. Any other pick (an
/// `owner-feed` pick, #694) is returned as it is, with no note.
pub(super) fn check(
    p: Pick,
    log: Option<&str>,
    feed: &[Feed],
    issues: &[Issue],
    prs: &[Pr],
) -> (Pick, Option<String>) {
    let Some(it) = item(&p.first).map(str::to_owned) else {
        return (p, None);
    };
    let state = fingerprint(&it, feed, issues, prs);
    let Some([t1, t2]) = log.and_then(|l| repeated(l, &it, &state)) else {
        let note = format!(
            "owner item {it} has state {state}, logged with this pick: the same item and state on the two newest picks before a run turn its pick into worker {REPEAT} (#680)"
        );
        return (
            Pick {
                state: Some(state),
                ..p
            },
            Some(note),
        );
    };
    let note = format!(
        "owner item {it} was picked at {t1} and at {t2} with the same state {state} (its subjects' labels, its PRs, the owner's text on it): a third session would find nothing new, so this one posts one note and adds owner-todo (#680)"
    );
    // The repeated pick's own list without its session type file (ADR 0028): this session posts
    // one note and exits, by the core's rule a alone.
    let mut load: Vec<String> = p
        .load
        .into_iter()
        .filter(|l| !l.starts_with("ops/tick/"))
        .collect();
    load.push("ops/TICK.md §2 rule a (a repeated pick)".to_owned());
    (
        Pick {
            state: Some(state),
            ..pick(
                format!("worker {REPEAT} {it}"),
                "a (the same owner item picked twice before with nothing changed: post one owner-todo note on its issue, then exit with no record; TICK §2 rule a, #680)",
                load,
            )
        },
        Some(note),
    )
}

#[cfg(test)]
mod tests {
    use super::*;

    const URL: &str = "https://github.com/jacobdam/jpdf3/issues/510#issuecomment-7";
    const S: &str = "0123456789abcdef";

    fn line(at: &str, code: &str, first: &str, state: &str) -> String {
        format!("{at}\t{code}\t{first}\t\t{state}\n")
    }

    #[test]
    fn items_of_first_lines() {
        let ok = [
            (format!("worker owner-comment {URL}"), URL),
            ("worker owner-issue #12".to_owned(), "#12"),
            ("worker owner-repeat #12".to_owned(), "#12"),
            (format!("worker owner-repeat {URL}"), URL),
            ("worker owner-routed #52".to_owned(), "#52"),
            ("design-technical owner-routed #52".to_owned(), "#52"),
            ("design owner-routed #52".to_owned(), "#52"),
        ];
        for (first, want) in &ok {
            assert_eq!(item(first), Some(*want), "{first}");
        }
        let bad = "worker owner-done #12|worker ready #12|worker owner-issue #|worker owner-issue #1a|worker owner-issue 12|worker owner-comment #12|worker owner-comment |worker owner-comment a b|planner|qc owner-issue #1|worker owner-issue|worker owner-routed #|worker owner-routed 52|worker owner-routed #5x|planner owner-routed #52|qc owner-routed #52|design-product owner-routed #52|design owner-comment #52|design-technical owner-repeat #52|design-technical owner-issue #52|worker owner-routed #52 x|worker owner-routed https://github.com/jacobdam/jpdf3/issues/1#issuecomment-2";
        for first in bad.split('|') {
            assert_eq!(item(first), None, "{first:?}");
        }
    }

    #[test]
    fn two_newest_picks_repeat() {
        let p = format!("worker owner-comment {URL}");
        let a = line("2026-11-29T03:28:00Z", "0", &p, S);
        let b = line("2026-11-29T03:38:00Z", "0", &p, S);
        let log = format!("{a}{b}");
        assert_eq!(
            repeated(&log, URL, S),
            Some(["2026-11-29T03:28:00Z", "2026-11-29T03:38:00Z"])
        );
        // Once per item and state: an earlier alarm with this state anywhere stops it, one with
        // another state or another item doesn't; an alarm line is never one of the two picks.
        let r = |state: &str, u: &str| {
            line(
                "2026-11-29T03:20:00Z",
                "0",
                &format!("worker owner-repeat {u}"),
                state,
            )
        };
        assert!(repeated(&format!("{}{a}{b}", r(S, URL)), URL, S).is_none());
        assert!(repeated(&format!("{}{a}{b}", r("0123456789abcdee", URL)), URL, S).is_some());
        assert!(repeated(&format!("{}{a}{b}", r(S, &format!("{URL}0"))), URL, S).is_some());
        assert!(repeated(&format!("{b}{}", r("0123456789abcdee", URL)), URL, S).is_none());
        // Exit 1 and 2 lines are skipped; a missing final newline is fine.
        let e2 = line("2026-11-29T03:40:00Z", "2", "", "");
        let e1 = line("2026-11-29T03:41:00Z", "1", "", "");
        assert!(repeated(&format!("{a}{e2}{b}{e1}"), URL, S).is_some());
        assert!(repeated(log.trim_end(), URL, S).is_some());
    }

    #[test]
    fn near_misses_dont_repeat() {
        let p = format!("worker owner-comment {URL}");
        let a = line("2026-11-29T03:28:00Z", "0", &p, S);
        let b = line("2026-11-29T03:38:00Z", "0", &p, S);
        // Only one earlier pick.
        assert!(repeated(&b, URL, S).is_none());
        assert!(repeated("", URL, S).is_none());
        // Another pick between them, or newest.
        let other = line("2026-11-29T03:30:00Z", "0", "worker ready #19", "");
        assert!(repeated(&format!("{a}{other}{b}"), URL, S).is_none());
        assert!(repeated(&format!("{a}{b}{other}"), URL, S).is_none());
        // A changed state in either.
        let c = line("2026-11-29T03:38:00Z", "0", &p, "0123456789abcdee");
        assert!(repeated(&format!("{a}{c}"), URL, S).is_none());
        assert!(repeated(&format!("{c}{b}"), URL, S).is_none());
        // Another item; the older four-field form; a bad time; a bad state.
        let o = line(
            "2026-11-29T03:28:00Z",
            "0",
            &format!("worker owner-comment {URL}0"),
            S,
        );
        assert!(repeated(&format!("{o}{b}"), URL, S).is_none());
        let four = format!("2026-11-29T03:28:00Z\t0\t{p}\t\n");
        assert!(repeated(&format!("{four}{b}"), URL, S).is_none());
        let t = line("2026-11-29 03:28:00Z", "0", &p, S);
        assert!(repeated(&format!("{t}{b}"), URL, S).is_none());
        for s in [
            "0123456789ABCDEF",
            "0123456789abcde",
            "0123456789abcdef0",
            "0123456789abcdeg",
        ] {
            let x = line("2026-11-29T03:28:00Z", "0", &p, s);
            assert!(repeated(&format!("{x}{b}"), URL, S).is_none(), "{s}");
        }
        // A sixth field.
        let six = format!("2026-11-29T03:28:00Z\t0\t{p}\t\t{S}\tx\n");
        assert!(repeated(&format!("{six}{b}"), URL, S).is_none());
    }

    #[test]
    fn outcome_lines_are_no_picks() {
        // #711: an outcome line (`--outcome noop`) between two picks of one item, or after
        // them, still lets the alarm fire; outcome lines alone, or with one pick, fire nothing.
        let p = format!("worker owner-comment {URL}");
        let a = line("2026-11-29T03:28:00Z", "0", &p, S);
        let b = line("2026-11-29T03:38:00Z", "0", &p, S);
        let n1 = "2026-11-29T03:30:00Z\tnoop\t2026-11-29T03:28:00Z\n";
        let n2 = "2026-11-29T03:40:00Z\tnoop\t2026-11-29T03:38:00Z\n";
        assert_eq!(
            repeated(&format!("{a}{n1}{b}{n2}"), URL, S),
            Some(["2026-11-29T03:28:00Z", "2026-11-29T03:38:00Z"])
        );
        assert!(repeated(&format!("{n1}{n2}"), URL, S).is_none());
        assert!(repeated(&format!("{n1}{b}{n2}"), URL, S).is_none());
    }

    #[test]
    fn fnv_known_values() {
        // The FNV-1a 64 test vectors.
        assert_eq!(fnv(""), 0xcbf2_9ce4_8422_2325);
        assert_eq!(fnv("a"), 0xaf63_dc4c_8601_ec8c);
        assert_eq!(fnv("foobar"), 0x8594_4171_f739_67e8);
    }
}
