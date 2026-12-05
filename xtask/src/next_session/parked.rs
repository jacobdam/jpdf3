//! Step 1's parked owner items (#667 ask 1, #679; specs/tooling/next-session.md, step 1 and
//! input 23). An owner comment whose session ended "waiting on owner" is left out of rule a
//! until the owner writes again, so a parked item no longer outranks all other work in every
//! session (25 records-only PRs on #510, 2026-11-29).
//!
//! An item is *parked* when all of these hold:
//! - its conversation (the issue or PR number in its URL) has a `picked up` reply for it, a
//!   comment by the owner account whose body starts `🤖 jpdf-agent picked up <url>` (TICK §0);
//! - one of its *subjects* (that number, and the issue an agent PR with that number closes)
//!   carries `owner-todo` or `blocked` now, and the newest `labeled` event of a label it
//!   carries is later than the item's newest `picked up` reply (the picking session parked it;
//!   GitHub writes no event when a carried label is added again, so a session re-adds it);
//! - no owner comment in the feed whose subjects include that subject was created at or after
//!   the newest such event (new owner text on the issue or its PR brings every item back). The
//!   item is such a comment itself, so it must be older than the label event: the label was
//!   added after the owner wrote, at a time to the second (GitHub's `created_at`).

use super::{
    Error, Feed, Issue, OWNER, Pr, TAG, field, gh, has_label, linked_issue, list, list_of, number,
    parse_feed, parse_issues, parse_list, parse_prs, reply, text, valid_floor,
};
use jpdf_testgen::json::Value;

/// The labels that park an item (#667 ask 1): the owner's turn, or work stopped.
const PARK_LABELS: [&str; 2] = ["owner-todo", "blocked"];
const SITE: &str = "https://github.com/jacobdam/jpdf3/";
const PICKED_UP: &str = "picked up ";
const WHAT: &str = "parked.json";

/// An owner comment left out of step 1, and why.
pub(super) struct Parked {
    pub(super) url: String,
    pub(super) created: String,
    /// The subject whose label parks it.
    pub(super) on: u64,
    pub(super) label: String,
    /// The label's newest `labeled` event.
    pub(super) since: String,
}

/// The issue or PR number of an owner comment's URL: `<SITE>issues/<N>#…` or `<SITE>pull/<N>#…`,
/// `N` plain ASCII digits. Anything else is `None` (never parked).
pub(super) fn url_number(url: &str) -> Option<u64> {
    let rest = url.strip_prefix(SITE)?;
    let rest = rest
        .strip_prefix("issues/")
        .or_else(|| rest.strip_prefix("pull/"))?;
    let (digits, _) = rest.split_once('#')?;
    if digits.is_empty() || !digits.bytes().all(|b| b.is_ascii_digit()) {
        return None;
    }
    digits.parse().ok()
}

/// `n` and, when `n` is an agent PR that closes another issue, that issue.
pub(super) fn subjects(n: u64, prs: &[Pr]) -> Vec<u64> {
    let mut out = vec![n];
    if let Some(m) = prs
        .iter()
        .find(|p| p.number == n)
        .and_then(|p| linked_issue(&p.body))
        .filter(|m| *m != n)
    {
        out.push(m);
    }
    out
}

/// The park labels `n` carries now: an open issue's in `issues.json`, else an open agent PR's.
fn carried(n: u64, issues: &[Issue], prs: &[Pr]) -> Vec<&'static str> {
    let labels: &[String] = match issues.iter().find(|i| i.number == n) {
        Some(i) => &i.labels,
        None => prs
            .iter()
            .find(|p| p.open && p.number == n)
            .map(|p| p.labels.as_slice())
            .unwrap_or_default(),
    };
    PARK_LABELS
        .into_iter()
        .filter(|l| has_label(labels, l))
        .collect()
}

/// The feed's comments as (url, created_at).
fn comments(feed: &[Feed]) -> impl Iterator<Item = (&str, &str)> {
    feed.iter().filter_map(|f| match f {
        Feed::Comment { url, created_at } => Some((url.as_str(), created_at.as_str())),
        Feed::Issue(_) => None,
    })
}

/// The numbers whose timelines input 23 holds: for each feed comment with a subject carrying
/// a park label, its own number and each such subject. Sorted, each once.
fn candidates(feed: &[Feed], prs: &[Pr], issues: &[Issue]) -> Vec<u64> {
    let mut out = Vec::new();
    for (url, _) in comments(feed) {
        let Some(n) = url_number(url) else { continue };
        let labeled: Vec<u64> = subjects(n, prs)
            .into_iter()
            .filter(|s| !carried(*s, issues, prs).is_empty())
            .collect();
        if !labeled.is_empty() {
            out.push(n);
            out.extend(labeled);
        }
    }
    out.sort_unstable();
    out.dedup();
    out
}

/// A `picked up` URL token is kept only when it is plain URL text, so the rebuilt body is
/// valid JSON without escaping.
fn plain(token: &str) -> bool {
    !token.is_empty()
        && token
            .bytes()
            .all(|b| b.is_ascii_graphic() && b != b'"' && b != b'\\')
}

/// One number's entry of input 23 from `gh api --paginate --slurp …/timeline` output (an
/// array of pages): its `labeled` events of a park label, and the owner account's `commented`
/// events whose body starts `<TAG> picked up <token>`, rebuilt as that line alone. A page or
/// kept event that doesn't parse is an error (exit 1).
fn trim_timeline(n: u64, pages: &str) -> Result<String, String> {
    let what = "gh api …/timeline";
    let v = parse_list(pages, what)?;
    let mut events = Vec::new();
    for page in list_of(&v) {
        for e in list(page, what)? {
            let kind = e.get("event").and_then(Value::as_str);
            if kind != Some("labeled") && kind != Some("commented") {
                continue;
            }
            let at = text(e, "created_at", what)?;
            if !valid_floor(at) {
                return Err(format!(
                    "{what}: created_at {at:?} is not YYYY-MM-DDTHH:MM:SSZ"
                ));
            }
            if kind == Some("labeled") {
                let name = text(field(e, "label", what)?, "name", what)?;
                if PARK_LABELS.contains(&name) {
                    events.push(format!(
                        r#"{{"event":"labeled","created_at":"{at}","label":{{"name":"{name}"}}}}"#
                    ));
                }
                continue;
            }
            let login = match field(e, "user", what)? {
                Value::Null => None,
                u => Some(text(u, "login", what)?),
            };
            let token = text(e, "body", what)?
                .strip_prefix(TAG)
                .and_then(|r| r.strip_prefix(' '))
                .and_then(|r| r.strip_prefix(PICKED_UP))
                .and_then(|r| r.split_whitespace().next())
                .filter(|t| plain(t));
            if let (Some(OWNER), Some(t)) = (login, token) {
                events.push(format!(
                    r#"{{"event":"commented","created_at":"{at}","user":{{"login":"{OWNER}"}},"body":"{TAG} {PICKED_UP}{t}"}}"#
                ));
            }
        }
    }
    Ok(format!(
        r#"{{"number":{n},"events":[{}]}}"#,
        events.join(",")
    ))
}

/// Live input 23: one timeline call per candidate. Inputs that don't parse give `[]` (no
/// call), so the step that reads them reports the error as before.
pub(super) fn live(feed: &str, prs: &str, issues: &str) -> Result<String, Error> {
    let (Ok(feed), Ok(prs), Ok(issues)) = (parse_feed(feed), parse_prs(prs), parse_issues(issues))
    else {
        return Ok("[]".to_owned());
    };
    let mut parts = Vec::new();
    for n in candidates(&feed, &prs, &issues) {
        let pages = gh(&format!(
            "api --paginate --slurp repos/jacobdam/jpdf3/issues/{n}/timeline?per_page=100"
        ))?;
        parts.push(trim_timeline(n, &pages).map_err(Error::Broken)?);
    }
    Ok(format!("[{}]", parts.join(",")))
}

/// One entry of `parked.json`: (park label, created_at) of each `labeled` event and
/// (body, created_at) of each owner-account `commented` event. Other events are ignored.
type Timeline = (Vec<(String, String)>, Vec<(String, String)>);

fn parse(text_: &str) -> Result<Vec<(u64, Timeline)>, String> {
    let v = parse_list(text_, WHAT)?;
    let mut out = Vec::new();
    for i in list(&v, WHAT)? {
        let n = number(i, "number", WHAT)?;
        let mut labeled = Vec::new();
        let mut bodies = Vec::new();
        for e in list(field(i, "events", WHAT)?, WHAT)? {
            let kind = text(e, "event", WHAT)?;
            if kind != "labeled" && kind != "commented" {
                continue;
            }
            let at = text(e, "created_at", WHAT)?;
            if !valid_floor(at) {
                return Err(format!(
                    "{WHAT}: created_at {at:?} is not YYYY-MM-DDTHH:MM:SSZ"
                ));
            }
            if kind == "labeled" {
                let name = text(field(e, "label", WHAT)?, "name", WHAT)?;
                labeled.push((name.to_owned(), at.to_owned()));
            } else {
                let login = match field(e, "user", WHAT)? {
                    Value::Null => None,
                    u => Some(text(u, "login", WHAT)?),
                };
                let body = text(e, "body", WHAT)?;
                if login == Some(OWNER) {
                    bodies.push((body.to_owned(), at.to_owned()));
                }
            }
        }
        out.push((n, (labeled, bodies)));
    }
    Ok(out)
}

/// The feed comments step 1 leaves out (module doc), in feed order.
pub(super) fn parked(
    feed: &[Feed],
    prs: &[Pr],
    issues: &[Issue],
    text_: &str,
) -> Result<Vec<Parked>, String> {
    let timelines = parse(text_)?;
    let entry = |n: u64| timelines.iter().find(|(m, _)| *m == n).map(|(_, t)| t);
    // The newest `labeled` event of a park label `s` carries now, as (label, created_at).
    let park = |s: u64| -> Option<(String, String)> {
        let now = carried(s, issues, prs);
        entry(s)?
            .0
            .iter()
            .filter(|(l, _)| now.contains(&l.as_str()))
            .max_by(|a, b| a.1.cmp(&b.1))
            .cloned()
    };
    // New owner text on `s`: a feed comment with `s` among its subjects, at or after `since`.
    let newer = |s: u64, since: &str| {
        comments(feed).any(|(u, at)| {
            at >= since && url_number(u).is_some_and(|m| subjects(m, prs).contains(&s))
        })
    };
    let mut out = Vec::new();
    for (url, created) in comments(feed) {
        let Some(n) = url_number(url) else { continue };
        // The newest `picked up` reply for this item: a session took it then.
        let Some(picked) = entry(n).and_then(|(_, bodies)| {
            bodies
                .iter()
                .filter(|(b, _)| reply(std::slice::from_ref(b), "picked up", url))
                .map(|(_, at)| at.as_str())
                .max()
        }) else {
            continue;
        };
        for s in subjects(n, prs) {
            // The label event must follow the pick-up (to the second), so it is the picking
            // session's "waiting on owner" and not a label that was already there. An item
            // created at or after it is new owner text itself.
            if let Some((label, since)) = park(s)
                && since.as_str() > picked
                && !newer(s, &since)
            {
                out.push(Parked {
                    url: url.to_owned(),
                    created: created.to_owned(),
                    on: s,
                    label,
                    since,
                });
                break;
            }
        }
    }
    Ok(out)
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn url_numbers() {
        let ok = [
            ("issues/510#issuecomment-1", 510),
            ("pull/551#discussion_r2", 551),
            ("pull/7#pullrequestreview-3", 7),
        ];
        for (tail, n) in ok {
            assert_eq!(url_number(&format!("{SITE}{tail}")), Some(n), "{tail}");
        }
        let bad = "issues/510 issues/#c issues/5a1#c issues/+5#c pulls/5#c issues/510";
        for tail in bad.split(' ') {
            assert_eq!(url_number(&format!("{SITE}{tail}")), None, "{tail}");
        }
        assert_eq!(
            url_number("https://github.com/other/jpdf3/issues/5#c"),
            None
        );
        assert_eq!(
            url_number(&format!("{SITE}issues/99999999999999999999#c")),
            None
        );
    }

    fn page(events: &[&str]) -> String {
        format!("[[{}]]", events.join(","))
    }

    #[test]
    fn trim_keeps_park_labels_and_owner_pickups_only() {
        let at = r#""created_at":"2026-11-29T03:08:32Z""#;
        let body = |b: &str| {
            format!(r#"{{"event":"commented",{at},"user":{{"login":"jacobdam"}},"body":{b:?}}}"#)
        };
        let url = "https://github.com/jacobdam/jpdf3/issues/510#issuecomment-1";
        let pages = page(&[
            &format!(r#"{{"event":"labeled",{at},"label":{{"name":"owner-todo"}}}}"#),
            &format!(r#"{{"event":"labeled",{at},"label":{{"name":"ready"}}}}"#),
            &format!(r#"{{"event":"unlabeled",{at},"label":{{"name":"blocked"}}}}"#),
            &body(&format!("{TAG} picked up {url} (session x)")),
            &body(&format!("{TAG} done: {url}")),
            &body(&format!("{TAG}picked up {url}")),
            &body(&format!("{TAG} picked up a\"b")),
            &body(&format!("picked up {url}")),
            &format!(
                r#"{{"event":"commented",{at},"user":{{"login":"x"}},"body":"{TAG} picked up {url}"}}"#
            ),
            &format!(r#"{{"event":"commented",{at},"user":null,"body":"{TAG} picked up {url}"}}"#),
            r#"{"event":"cross-referenced"}"#,
        ]);
        let got = trim_timeline(510, &pages).unwrap();
        assert_eq!(
            got,
            format!(
                r#"{{"number":510,"events":[{{"event":"labeled",{at},"label":{{"name":"owner-todo"}}}},{{"event":"commented",{at},"user":{{"login":"jacobdam"}},"body":"{TAG} picked up {url}"}}]}}"#
            )
        );
        // The trimmed text is what `parse` reads.
        let parsed = parse(&format!("[{got}]")).unwrap();
        assert_eq!(parsed.len(), 1);
        assert_eq!(parsed[0].1.0.len(), 1);
        assert_eq!(
            parsed[0].1.1,
            vec![(
                format!("{TAG} picked up {url}"),
                "2026-11-29T03:08:32Z".to_owned()
            )]
        );
        // Two pages are both read.
        let two = format!(
            "[[{}],[{}]]",
            format_args!(r#"{{"event":"labeled",{at},"label":{{"name":"blocked"}}}}"#),
            format_args!(r#"{{"event":"labeled",{at},"label":{{"name":"owner-todo"}}}}"#)
        );
        assert_eq!(
            trim_timeline(1, &two).unwrap().matches("labeled").count(),
            2
        );
    }

    #[test]
    fn trim_errors() {
        let bad = [
            "{}",
            r#"[[{"event":"labeled","created_at":"2026-11-29","label":{"name":"blocked"}}]]"#,
            r#"[[{"event":"labeled","created_at":"2026-11-29T00:00:00Z"}]]"#,
            r#"[[{"event":"commented","created_at":"2026-11-29T00:00:00Z","body":"b"}]]"#,
            r#"[[{"event":"commented","created_at":"2026-11-29T00:00:00Z","user":null}]]"#,
            r#"[[{"event":"labeled"}]]"#,
            "[7]",
        ];
        for b in bad {
            assert!(trim_timeline(1, b).is_err(), "{b}");
        }
    }

    #[test]
    fn candidates_are_at_most_two_per_comment_and_each_once() {
        let pr = |n: u64, body: &str, l: &str| {
            format!(
                r#"{{"number":{n},"state":"OPEN","isDraft":false,"autoMergeRequest":null,"createdAt":"2026-11-20T00:00:00Z","body":"{TAG} {body}","headRefName":"t/x","labels":[{l}],"statusCheckRollup":[],"mergeable":"MERGEABLE"}}"#
            )
        };
        let prs = parse_prs(&format!(
            "[{},{}]",
            pr(551, "Closes #510", r#"{"name":"owner-todo"}"#),
            pr(552, "Closes #9", "")
        ))
        .unwrap();
        let issues = parse_issues(
            r#"[{"number":510,"title":"t","labels":[{"name":"blocked"}],"body":"","milestone":null,"createdAt":"2026-11-20T00:00:00Z"},
                {"number":9,"title":"t","labels":[{"name":"ready"}],"body":"","milestone":null,"createdAt":"2026-11-20T00:00:00Z"}]"#,
        )
        .unwrap();
        let line = |u: &str| {
            format!(
                r#"{{"kind":"comment","url":"{SITE}{u}","created_at":"2026-11-29T00:00:00Z","body":"b"}}"#
            )
        };
        let feed = |urls: &[&str]| {
            let l: Vec<String> = urls.iter().map(|u| line(u)).collect();
            parse_feed(&l.join("\n")).unwrap()
        };
        // The PR and the issue it links both labeled: two numbers.
        assert_eq!(
            candidates(&feed(&["pull/551#discussion_r1"]), &prs, &issues),
            vec![510, 551]
        );
        // The same numbers from several comments: each once.
        assert_eq!(
            candidates(
                &feed(&[
                    "pull/551#discussion_r1",
                    "issues/510#issuecomment-2",
                    "issues/510#issuecomment-3"
                ]),
                &prs,
                &issues
            ),
            vec![510, 551]
        );
        // No park label on a subject: no call.
        assert!(
            candidates(
                &feed(&["pull/552#discussion_r1", "issues/9#issuecomment-1"]),
                &prs,
                &issues
            )
            .is_empty()
        );
        // The comment's own number is read even when only its linked issue is labeled.
        let prs2 = parse_prs(&format!("[{}]", pr(551, "Closes #510", ""))).unwrap();
        assert_eq!(
            candidates(&feed(&["pull/551#discussion_r1"]), &prs2, &issues),
            vec![510, 551]
        );
    }
}
