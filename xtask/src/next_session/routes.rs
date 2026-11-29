//! Step 1's owner routes, issue half (ADR 0020 invariants 1 and 3, #685; specs/tooling/next-session.md,
//! step 1 and input 25). A session that works an owner item needing more than a reply may *route*
//! it: file the work as an issue the scheduler reads, so the item stops being picked on its own
//! and the work keeps rule a's priority as `owner-routed`.
//!
//! A *route issue* is an open issue labeled `owner-work`, authored by the owner account, and
//! either
//! - tagged, with a body line `Owner instruction: <URL>` (the URL exact, then whitespace or the
//!   end) naming a pending owner comment or inline review comment (from the feed's `FLOOR` on,
//!   not a review body, not an `/approve` that step 3 counts); or
//! - an untagged owner issue (the owner's own) that is itself a pending owner item: in the feed,
//!   without a `done:` reply and without a skip label. It routes itself only.
//!
//! A line naming anything else (a stranger's comment, a handled one, a pre-floor one, a review
//! body, an owner issue's URL) routes nothing, and an issue with no routed item is no route.
//! A *PR route* (#686) is an open agent PR whose body holds the line for such a comment, or
//! one that links (`Closes #N`) an open route issue; step 1 picks it only through step 3's own
//! test (`own_pr_due`). An agent PR naming an item any other way keeps today's in-flight test.

use super::{ISSUE_URL, OWNER, field, has_label, labels, list, number, parse_list, tagged, text};
use jpdf_testgen::json::Value;

/// The label that makes an issue a route (ADR 0020 invariant 1).
pub(super) const ROUTE_LABEL: &str = "owner-work";
const LINE: &str = "Owner instruction: ";
const WHAT: &str = "owner-work.json";

/// An open route issue and the pending owner items it routes.
pub(super) struct Route {
    pub(super) number: u64,
    pub(super) labels: Vec<String>,
    /// Comment URLs from its `Owner instruction:` lines, or its own issue URL (an owner issue).
    pub(super) items: Vec<String>,
}

/// `body` has a line `Owner instruction: <url>`, the URL followed by whitespace or the end.
pub(super) fn routes_url(body: &str, url: &str) -> bool {
    body.lines().any(|l| {
        l.trim_start()
            .strip_prefix(LINE)
            .and_then(|r| r.strip_prefix(url))
            .is_some_and(|r| r.chars().next().is_none_or(char::is_whitespace))
    })
}

/// The routes in `owner-work.json` (`number`, `author`, `body`, `labels` of each open issue
/// labeled `owner-work`). `comments`: the pending owner comment URLs a line may route;
/// `issues`: the pending owner issues. Every entry is parsed, so a renamed field always fails.
pub(super) fn routes(text_: &str, comments: &[&str], issues: &[u64]) -> Result<Vec<Route>, String> {
    let v = parse_list(text_, WHAT)?;
    let mut out = Vec::new();
    for i in list(&v, WHAT)? {
        let n = number(i, "number", WHAT)?;
        let l = labels(i, WHAT)?;
        let body = text(i, "body", WHAT)?;
        let login = match field(i, "author", WHAT)? {
            Value::Null => None,
            a => Some(text(a, "login", WHAT)?),
        };
        if login != Some(OWNER) || !has_label(&l, ROUTE_LABEL) {
            continue;
        }
        let items: Vec<String> = if tagged(body) {
            comments
                .iter()
                .filter(|u| routes_url(body, u))
                .map(|u| (*u).to_owned())
                .collect()
        } else if issues.contains(&n) {
            vec![format!("{ISSUE_URL}{n}")]
        } else {
            Vec::new()
        };
        if !items.is_empty() {
            out.push(Route {
                number: n,
                labels: l,
                items,
            });
        }
    }
    out.sort_unstable_by_key(|r| r.number);
    Ok(out)
}

/// The issue or PR number an item's URL sits on: the whole number after `/issues/` or
/// `/pull/` (ADR 0020 invariant 3), so `…/issues/520#…` never sits on #52 or #5.
pub(super) fn sits_on(url: &str) -> Option<u64> {
    ["/issues/", "/pull/"].iter().find_map(|seg| {
        let rest = url.split_once(seg)?.1;
        let digits: String = rest.chars().take_while(char::is_ascii_digit).collect();
        digits.parse().ok()
    })
}

/// The pick's first word and step for a route issue: `design-technical` with `design`,
/// `design` with `design-product` (Design: product, ADR 0020 invariant 3), else `worker`.
pub(super) fn kind(labels: &[String]) -> &'static str {
    if has_label(labels, super::PRODUCT_LABEL) {
        "design"
    } else if has_label(labels, super::DESIGN_LABEL) {
        "design-technical"
    } else {
        "worker"
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    const C: &str = "https://github.com/jacobdam/jpdf3/issues/40#issuecomment-123";

    #[test]
    fn line_names_the_url_exactly() {
        for (body, ok) in [
            (format!("x\nOwner instruction: {C}\ny"), true),
            (format!("  Owner instruction: {C} (ask 2)"), true),
            (format!("Owner instruction: {C}"), true),
            (format!("Owner instruction: {C}4"), false),
            (format!("Owner instruction: {C}#x"), false),
            (format!("See Owner instruction: {C}"), false),
            (format!("Owner instruction:{C}"), false),
            (C.to_owned(), false),
        ] {
            assert_eq!(routes_url(&body, C), ok, "{body:?}");
        }
    }

    #[test]
    fn sits_on_reads_a_whole_number() {
        let cases = [
            (
                "https://github.com/jacobdam/jpdf3/issues/52#issuecomment-5",
                Some(52),
            ),
            (
                "https://github.com/jacobdam/jpdf3/issues/520#issuecomment-52",
                Some(520),
            ),
            (
                "https://github.com/jacobdam/jpdf3/pull/7#discussion_r52",
                Some(7),
            ),
            ("https://github.com/jacobdam/jpdf3/issues/52", Some(52)),
            ("https://github.com/jacobdam/jpdf3/issues/#x", None),
            ("https://github.com/jacobdam/jpdf3/commit/52", None),
        ];
        for (url, want) in cases {
            assert_eq!(sits_on(url), want, "{url}");
        }
    }

    #[test]
    fn kind_by_label() {
        let l = |s: &[&str]| s.iter().map(|x| (*x).to_owned()).collect::<Vec<_>>();
        assert_eq!(kind(&l(&["owner-work"])), "worker");
        assert_eq!(kind(&l(&["owner-work", "design"])), "design-technical");
        assert_eq!(kind(&l(&["design-product", "design"])), "design");
    }
}
