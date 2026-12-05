//! Step 8's close term (#526, part 2 of 3 of #508; ops/tick/planner.md step 4;
//! specs/tooling/next-session.md, step 8). When the current milestone has no open issue, the
//! milestone close runs in stages, each a Planner session: the pre-close checklist (which may
//! start a nightly and stop until it finishes), the owner close notice once the checklist's PR
//! merges, and the close once the notice's 24-hour window ends or the owner's `/approve`
//! counts. Before this term, step 8 ran at most once a day and step 11 only when nothing else
//! applied, so a stage waited for the next day's Planner (on 2026-11-28 about 13.5 h with M0
//! empty).
//!
//! The term is bounded by *events*: each event that can move a stage (an issue of the
//! milestone closed, a nightly finished, `docs/milestones/<m>.md` changed on main, the
//! notice's window ended, an `/approve` given) makes the Planner due until a Planner record
//! *covers* it: a `- Session: planner…` record whose journal file's minute starts after the
//! event (the start of its day when the name has no valid `HHMM-`). A Planner that starts in
//! the event's own minute may have read the state before it, so it covers nothing then. Each
//! event costs at most two Planner runs (the second when the first started in its minute), and
//! a stage the Planner can't move (a hold, a window still open) picks nothing.

use super::{
    Commit, Issue, OWNER, field, iso, list, number, parse_list, record_minute, tagged, text,
    valid_floor,
};
use jpdf_testgen::json::Value;

/// The notice's window (ops/tick/planner.md step 4), in seconds.
const NOTICE_WINDOW: i64 = 86_400;
/// Milestones that close only on the owner's `/approve` (ops/tick/planner.md step 4: M4, the owner
/// preview, PLAN §8). A milestone the owner adds by a comment is not read here: its window's
/// end picks one Planner run, which reads the comment and leaves the notice (Limits).
const APPROVAL_ONLY: [&str; 1] = ["M4"];

/// The title of the owner close notice for milestone `m` (ops/tick/planner.md step 4).
fn notice_title(m: &str) -> String {
    format!("Milestone {m} close: pre-close checklist")
}

/// Unix seconds of a GitHub time `YYYY-MM-DDTHH:MM:SSZ` (`valid_floor`'s form, with
/// `HH` < 24 and `MM`, `SS` < 60); `None` otherwise.
pub(super) fn secs(at: &str) -> Option<i64> {
    if !valid_floor(at) {
        return None;
    }
    let day = crate::metrics::parse_date(at.get(..10)?)?;
    let part = |r: std::ops::Range<usize>| at.get(r)?.parse::<i64>().ok();
    let (h, m, s) = (part(11..13)?, part(14..16)?, part(17..19)?);
    if h >= 24 || m >= 60 || s >= 60 {
        return None;
    }
    // A day of the years 0000–9999 and a time of day: far inside `i64`.
    day.checked_mul(86_400)?.checked_add(
        h.checked_mul(3600)?
            .checked_add(m.checked_mul(60)?.checked_add(s)?)?,
    )
}

fn time_of(v: &Value, key: &str, what: &str) -> Result<i64, String> {
    let at = text(v, key, what)?;
    secs(at).ok_or_else(|| format!("{what}: {key} {at:?} is not YYYY-MM-DDTHH:MM:SSZ"))
}

/// An `all-issues.json` entry: number, milestone title, `closedAt` (`None` while open).
pub(super) type Closed = (u64, Option<String>, Option<i64>);

/// For each entry of `all-issues.json`: its number, milestone title and `closedAt` (`null`
/// while open). Parsed whatever is picked, so a renamed field always fails.
pub(super) fn closes(text_: &str) -> Result<Vec<Closed>, String> {
    let what = "all-issues.json";
    let v = parse_list(text_, what)?;
    let mut out = Vec::new();
    for i in list(&v, what)? {
        let m = match field(i, "milestone", what)? {
            Value::Null => None,
            m => Some(text(m, "title", what)?.to_owned()),
        };
        let at = match field(i, "closedAt", what)? {
            Value::Null => None,
            _ => Some(time_of(i, "closedAt", what)?),
        };
        out.push((number(i, "number", what)?, m, at));
    }
    Ok(out)
}

/// The finished nightlies of `runs.json`: `(databaseId, updatedAt)` of each completed run with
/// event `schedule` or `workflow_dispatch` (the runs ops/tick/planner.md step 4 (a) reads the gate from);
/// such a run needs a valid `updatedAt`, other runs none.
pub(super) fn nightlies(text_: &str) -> Result<Vec<(u64, i64)>, String> {
    let what = "runs.json";
    let v = parse_list(text_, what)?;
    let mut out = Vec::new();
    for r in list(&v, what)? {
        let event = text(r, "event", what)?;
        if text(r, "status", what)? == "completed"
            && matches!(event, "schedule" | "workflow_dispatch")
        {
            out.push((
                number(r, "databaseId", what)?,
                time_of(r, "updatedAt", what)?,
            ));
        }
    }
    Ok(out)
}

#[derive(Clone, Copy, PartialEq, Eq)]
enum Cmd {
    Approve,
    Hold,
    Release,
}

/// An owner command (ops/tick/planner.md step 4): a body starting with `/approve`, `/hold` or `/release`
/// in any ASCII case, then ASCII whitespace or the end. Such a body is never tagged.
fn command(body: &str) -> Option<Cmd> {
    let lower = body.to_ascii_lowercase();
    [
        ("/approve", Cmd::Approve),
        ("/hold", Cmd::Hold),
        ("/release", Cmd::Release),
    ]
    .into_iter()
    .find(|(word, _)| {
        lower
            .strip_prefix(word)
            .is_some_and(|rest| rest.chars().next().is_none_or(|c| c.is_ascii_whitespace()))
    })
    .map(|(_, c)| c)
}

/// An owner command on an issue: `(issue, createdAt, command)`.
type Command = (u64, i64, Cmd);
/// An issue of `owner-open.json`: its number, and whether its comment list may be cut off.
type OwnerIssue = (u64, bool);

/// The comments `gh issue list --json comments` returns per issue: the first (oldest) 100
/// (its GraphQL query reads `comments(first: 100)`). An entry with this many may have more.
const COMMENT_PAGE: usize = 100;

/// The issues of `owner-open.json` (the shared account's open issues, `--author jacobdam`,
/// which hold the agent's notices) and the owner commands on each: each issue number with
/// whether its comment list may be cut off (`COMMENT_PAGE` or more listed), and
/// `(issue, createdAt, command)` in list order. Each command comment by `jacobdam`, on any
/// issue, needs a valid `createdAt`; other comments need none.
fn commands(text_: &str) -> Result<(Vec<OwnerIssue>, Vec<Command>), String> {
    let what = "owner-open.json";
    let v = parse_list(text_, what)?;
    let mut nums = Vec::new();
    let mut out = Vec::new();
    for i in list(&v, what)? {
        let n = number(i, "number", what)?;
        let comments = list(field(i, "comments", what)?, what)?;
        nums.push((n, comments.len() >= COMMENT_PAGE));
        for c in comments {
            let login = match field(c, "author", what)? {
                Value::Null => None,
                a => Some(text(a, "login", what)?),
            };
            if login != Some(OWNER) {
                continue;
            }
            if let Some(cmd) = command(text(c, "body", what)?) {
                out.push((n, time_of(c, "createdAt", what)?, cmd));
            }
        }
    }
    Ok((nums, out))
}

/// The instant before which a Planner record covers an event: the start of the minute in its
/// file name (the session started then, at the latest), or the start of its day without a
/// valid `HHMM-` (the safe side: such a record covers nothing of its own day).
fn record_start(path: &str, day: i64) -> Option<i64> {
    let name = path.rsplit('/').next().unwrap_or_default();
    let base = day.checked_mul(86_400)?;
    match record_minute(name) {
        Some(m) => base.checked_add(m.checked_mul(60)?),
        None => Some(base),
    }
}

/// The parsed inputs the term reads.
pub(super) struct Inputs<'a> {
    pub(super) milestone: &'a str,
    pub(super) issues: &'a [Issue],
    pub(super) closes: &'a [Closed],
    pub(super) nightlies: &'a [(u64, i64)],
    pub(super) log: &'a [Commit],
    pub(super) owner_open: &'a str,
    pub(super) records: &'a [(&'a str, i64, &'a str)],
    pub(super) now: i64,
}

/// Step 8's close term: `Some((reason, notice))` when the Planner is due for a stage of the
/// milestone close, with the notice's number when there is one; `None` otherwise. Owner
/// commands are parsed whatever is picked.
pub(super) fn due(inp: &Inputs<'_>) -> Result<Option<(String, Option<u64>)>, String> {
    let (owners, cmds) = commands(inp.owner_open)?;
    let m = inp.milestone;
    if inp.issues.iter().any(|i| i.milestone.as_deref() == Some(m)) {
        return Ok(None);
    }
    let title = notice_title(m);
    // The notice is the shared account's own issue (#774): the repository is public, so anyone
    // can file one with this title and a tagged body. Only an issue `owner-open.json` lists
    // (`--author jacobdam`) counts; any other is data (CONSTITUTION 1) and is passed over,
    // whatever its number. The lowest-numbered owner-account notice decides.
    let notice = inp.issues.iter().find(|i| {
        i.title == title && tagged(&i.body) && owners.iter().any(|(n, _)| *n == i.number)
    });
    // A notice whose comment list may be cut off (S1.1, PR #785): a `/hold` past the first
    // 100 comments isn't read, and anyone can comment on a public issue to push it there. It
    // has no event, as under a standing `/hold` (fail closed; Limits).
    let cut_off = notice.is_some_and(|n| owners.iter().any(|(m, cut)| *m == n.number && *cut));
    // The notice's `createdAt` is checked whether or not it is cut off (S2.1, PR #785).
    let created = match notice {
        Some(n) => Some(
            secs(&n.created).ok_or_else(|| format!("issues.json: createdAt {:?}", n.created))?,
        ),
        None => None,
    };
    let event: Option<(i64, String)> = match (notice, created) {
        (Some(_), _) if cut_off => None,
        (Some(n), Some(created)) => {
            // Newest last: by time, a tie keeps list order (the later wins).
            let mut own: Vec<(i64, Cmd)> = cmds
                .iter()
                .filter(|(i, _, _)| *i == n.number)
                .map(|(_, t, c)| (*t, *c))
                .collect();
            own.sort_by_key(|(t, _)| *t);
            let held = own
                .iter()
                .rev()
                .find(|(_, c)| *c != Cmd::Approve)
                .is_some_and(|(_, c)| *c == Cmd::Hold);
            let start = own
                .iter()
                .filter(|(_, c)| *c == Cmd::Release)
                .map(|(t, _)| *t)
                .fold(created, i64::max);
            match own.last() {
                Some((t, Cmd::Approve)) if !held => Some((
                    *t,
                    format!(
                        "the owner's /approve of {} on close notice #{} counts",
                        iso(*t),
                        n.number
                    ),
                )),
                _ if held || APPROVAL_ONLY.contains(&m) => None,
                _ => start
                    .checked_add(NOTICE_WINDOW)
                    .filter(|end| inp.now >= *end)
                    .map(|end| {
                        (
                            end,
                            format!(
                                "the 24-hour window of close notice #{} ended at {}",
                                n.number,
                                iso(end)
                            ),
                        )
                    }),
            }
        }
        _ => {
            let doc = format!("docs/milestones/{}.md", m.to_ascii_lowercase());
            let mut events: Vec<(i64, String)> = Vec::new();
            for (n, mm, at) in inp.closes {
                if let (Some(at), true) = (at, mm.as_deref() == Some(m)) {
                    events.push((*at, format!("#{n} closed at {}", iso(*at))));
                }
            }
            for (id, at) in inp.nightlies {
                events.push((*at, format!("nightly run {id} finished at {}", iso(*at))));
            }
            if let Some(c) = inp
                .log
                .iter()
                .find(|c| c.files.iter().any(|(_, p)| *p == doc))
            {
                events.push((
                    c.time,
                    format!(
                        "{doc} changed on main at {} ({})",
                        iso(c.time),
                        c.sha.get(..7).unwrap_or_default()
                    ),
                ));
            }
            // The newest; on a tie, the first listed (an issue before a run before the file).
            events
                .into_iter()
                .reduce(|a, b| if b.0 > a.0 { b } else { a })
                .map(|(at, why)| {
                    (
                        at,
                        format!("the current milestone {m} has no open issue and no close notice, and {why}"),
                    )
                })
        }
    };
    let Some((at, why)) = event else {
        return Ok(None);
    };
    let covered = inp.records.iter().any(|(path, day, rest)| {
        rest.split_whitespace().next() == Some("planner")
            && record_start(path, *day).is_some_and(|start| start > at)
    });
    if covered {
        return Ok(None);
    }
    Ok(Some((
        format!("{why}, after the newest Planner record (ops/tick/planner.md step 4)"),
        notice.map(|n| n.number),
    )))
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn secs_of_github_times() {
        assert_eq!(secs("1970-01-01T00:00:00Z"), Some(0));
        assert_eq!(secs("2026-11-24T06:00:00Z"), Some(1_795_500_000));
        assert_eq!(secs("2026-11-24T23:59:59Z"), Some(1_795_564_799));
        for bad in "2026-11-24T24:00:00Z 2026-11-24T00:60:00Z 2026-11-24T00:00:60Z \
                    2026-13-01T00:00:00Z 2026-11-24 2026-11-24T06:00:00 x"
            .split(' ')
        {
            assert_eq!(secs(bad), None, "{bad}");
        }
    }

    #[test]
    fn owner_commands() {
        for (body, want) in [
            ("/approve", Some(Cmd::Approve)),
            ("/APPROVE now", Some(Cmd::Approve)),
            ("/hold\nwait", Some(Cmd::Hold)),
            ("/Release", Some(Cmd::Release)),
            ("/approved", None),
            ("/holds", None),
            (" /hold", None),
            ("🤖 jpdf-agent /hold", None),
            ("please /approve", None),
        ] {
            assert!(command(body) == want, "{body:?}");
        }
    }

    #[test]
    fn record_start_is_the_start_of_its_minute_or_day() {
        let day = 20_000;
        assert_eq!(
            record_start("ops/journal/x/0001-a.md", day),
            Some(day * 86_400 + 60)
        );
        assert_eq!(
            record_start("ops/journal/x/2359-a.md", day),
            Some((day + 1) * 86_400 - 60)
        );
        for name in ["planner.md", "2400-a.md", "0960-a.md", "0000a.md"] {
            assert_eq!(
                record_start(&format!("ops/journal/x/{name}"), day),
                Some(day * 86_400),
                "{name}"
            );
        }
    }
}
