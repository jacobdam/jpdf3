//! Step 8's close term (#526, part 2 of 3 of #508; ops/tick/planner.md step 4;
//! specs/tooling/next-session.md, step 8). When the current milestone has no open issue, the
//! sessions' part of its close runs in stages, each a Planner session: the pre-close checklist
//! (which may start a nightly and stop until it finishes), then the owner close notice once
//! the checklist's PR merges. The close itself (the `mN` tag, closing the GitHub milestone) is
//! the owner's (owner ruling on #840, #859): while the notice is open it is the owner's turn,
//! and only an issue of the milestone closed since the notice was filed (work no checklist
//! judged) makes the Planner due, to re-check and stop the close. Before this term, step 8 ran
//! at most once a day and step 11 only when nothing else applied, so a stage waited for the
//! next day's Planner (on 2026-11-28 about 13.5 h with M0 empty).
//!
//! The term is bounded by *events*: each event that can move a stage (an issue of the
//! milestone closed, a nightly finished, `docs/milestones/<m>.md` changed on main; with a
//! notice, an issue of the milestone closed at or after its creation) makes the Planner due
//! until a Planner record *covers* it: a `- Session: planner…` record whose journal file's
//! minute starts after the event (the start of its day when the name has no valid `HHMM-`). A
//! Planner that starts in the event's own minute may have read the state before it, so it
//! covers nothing then. Each event costs at most two Planner runs (the second when the first
//! started in its minute).

use super::{
    Commit, Issue, field, iso, list, number, parse_list, record_minute, tagged, text, valid_floor,
};
use jpdf_testgen::json::Value;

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

/// The issue numbers of `owner-open.json` (the shared account's open issues, `--author
/// jacobdam`, which hold the agent's notices; #774). Comments are not read here: the close
/// term reads no owner command since the owner closes the milestone (#859).
fn owners(text_: &str) -> Result<Vec<u64>, String> {
    let what = "owner-open.json";
    let v = parse_list(text_, what)?;
    list(&v, what)?
        .iter()
        .map(|i| number(i, "number", what))
        .collect()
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
}

/// Step 8's close term: `Some((reason, notice))` when the Planner is due for a stage of the
/// milestone close, with the notice's number when there is one; `None` otherwise.
/// `owner-open.json` is parsed whatever is picked.
pub(super) fn due(inp: &Inputs<'_>) -> Result<Option<(String, Option<u64>)>, String> {
    let owners = owners(inp.owner_open)?;
    let m = inp.milestone;
    if inp.issues.iter().any(|i| i.milestone.as_deref() == Some(m)) {
        return Ok(None);
    }
    let title = notice_title(m);
    // The notice is the shared account's own issue (#774): the repository is public, so anyone
    // can file one with this title and a tagged body. Only an issue `owner-open.json` lists
    // (`--author jacobdam`) counts; any other is data (CONSTITUTION 1) and is passed over,
    // whatever its number. The lowest-numbered owner-account notice decides.
    let notice = inp
        .issues
        .iter()
        .find(|i| i.title == title && tagged(&i.body) && owners.contains(&i.number));
    let created = match notice {
        Some(n) => Some(
            secs(&n.created).ok_or_else(|| format!("issues.json: createdAt {:?}", n.created))?,
        ),
        None => None,
    };
    // An issue of the milestone closed (at or after `since`, when given).
    let closed_events = |since: Option<i64>| {
        inp.closes
            .iter()
            .filter_map(|(n, mm, at)| match (at, mm.as_deref() == Some(m)) {
                (Some(at), true) if since.is_none_or(|s| *at >= s) => {
                    Some((*at, format!("#{n} closed at {}", iso(*at))))
                }
                _ => None,
            })
            .collect::<Vec<_>>()
    };
    // The newest; on a tie, the first listed.
    let newest = |events: Vec<(i64, String)>| {
        events
            .into_iter()
            .reduce(|a, b| if b.0 > a.0 { b } else { a })
    };
    let event: Option<(i64, String)> = match (notice, created) {
        // The owner's turn (#859): only work no checklist judged moves a stage, the Planner's
        // re-check, which stops the close (ops/tick/planner.md step 4). The session that files
        // the notice re-checks once more after filing it, which judges every close before the
        // notice's `createdAt`; a close in that second counts too (the safe side).
        (Some(n), Some(created)) => newest(closed_events(Some(created))).map(|(at, why)| {
            (
                at,
                format!(
                    "the current milestone {m} has no open issue, and {why}, after close notice #{} was filed",
                    n.number
                ),
            )
        }),
        _ => {
            let doc = format!("docs/milestones/{}.md", m.to_ascii_lowercase());
            let mut events = closed_events(None);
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
            // An issue before a run before the file on a tie.
            newest(events).map(|(at, why)| {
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

    /// #859: `owners` reads only each entry's number, never its comments.
    #[test]
    fn owners_reads_only_the_numbers() {
        assert_eq!(
            owners(r#"[{"number":900,"comments":[]},{"number":7,"comments":[{"x":1}]}]"#),
            Ok(vec![900, 7])
        );
        assert_eq!(owners(r#"[{"number":900,"comments":"x"}]"#), Ok(vec![900]));
        assert_eq!(owners("[]"), Ok(vec![]));
        for bad in [r#"[{"comments":[]}]"#, r#"[{"number":"900"}]"#, "{}", "x"] {
            assert!(owners(bad).is_err(), "{bad}");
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
