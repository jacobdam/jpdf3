//! The report's *Areas* section (ADR 0011 §4; specs/tooling/metrics.md, Behavior, Report section 6):
//! per `area:` label, the open issues, the issues opened and closed in the period, and the
//! deepest `Follow-up of:` chain (all history), from `issues-open.json`, `issues-opened.json`,
//! `issues-closed.json` and `follow-ups.json`.
//!
//! Labels and bodies are GitHub data: an area name reaches the report only through `cell` and
//! `json_str`, and a body is read only for its `Follow-up of: #N` line.

use jpdf_testgen::json::Value;
use std::collections::{BTreeMap, BTreeSet};
use std::fmt::Write as _;

use super::{LIST_LIMIT, array, cell, json_str, label_names, num, parse_list};

/// The row of issues without exactly one `area:` label (none, or several).
pub const NO_AREA: &str = "(no single area)";

/// One area's numbers.
#[derive(Debug, Default, Clone, PartialEq, Eq)]
pub struct Row {
    pub open: u64,
    pub opened: u64,
    pub closed: u64,
    /// (issues on the deepest chain ending in an issue of this area, root included; the
    /// lowest-numbered issue ending such a chain), `None` without a follow-up issue.
    pub chain: Option<(u64, u64)>,
}

/// Per area, `Row::chain`'s (length, end).
pub type Deepest = BTreeMap<String, (u64, u64)>;

/// The area of an issue: `X` of its one `area:X` label (`X` not empty), else `NO_AREA`.
pub fn area_of(labels: &[&str]) -> String {
    let mut it = labels
        .iter()
        .filter_map(|l| l.strip_prefix("area:"))
        .filter(|a| !a.is_empty());
    match (it.next(), it.next()) {
        (Some(a), None) => a.to_owned(),
        _ => NO_AREA.to_owned(),
    }
}

/// `N` of the issue's first `Follow-up of: #N` line (leading whitespace allowed, the line's
/// form exactly as `cargo xtask issue-lint` checks it), else `None`.
pub fn parent_of(body: &str) -> Option<u64> {
    body.lines()
        .find_map(|l| crate::issue_lint::follow_up_parent(l.trim_start()))
}

/// Counts one list's issues per area into `rows`, through `slot`; returns whether the list
/// hit `LIST_LIMIT`.
fn count(
    text: &str,
    what: &str,
    rows: &mut BTreeMap<String, Row>,
    keep: impl Fn(&Value) -> Result<bool, String>,
    slot: fn(&mut Row) -> &mut u64,
) -> Result<bool, String> {
    let v = parse_list(text, what)?;
    let list = array(&v, what)?;
    for i in list {
        num(i, "number", what)?;
        if keep(i)? {
            let n = slot(rows.entry(area_of(&label_names(i))).or_default());
            *n = n.saturating_add(1);
        }
    }
    Ok(list.len() >= LIST_LIMIT)
}

/// The per-area rows, and the names of the lists among them that hit `LIST_LIMIT`.
///
/// `open` is every open issue; `opened` is filtered to `createdAt` in the period and `closed`
/// to `closedAt` in it by `in_period` (both lists are already searched by that range; the
/// filter keeps a saved `raw/` honest under `--from` with another period).
pub fn rows(
    open: &str,
    opened: &str,
    closed: &str,
    follow_ups: &str,
    in_period: &dyn Fn(&Value, &str, &str) -> Result<bool, String>,
) -> Result<(BTreeMap<String, Row>, Vec<&'static str>), String> {
    let mut rows = BTreeMap::new();
    let mut cut = Vec::new();
    if count(
        open,
        "issues-open.json",
        &mut rows,
        |_| Ok(true),
        |r| &mut r.open,
    )? {
        cut.push("open issues");
    }
    let f = "issues-opened.json";
    let keep = |i: &Value| in_period(i, "createdAt", f);
    if count(opened, f, &mut rows, keep, |r| &mut r.opened)? {
        cut.push("opened issues");
    }
    let f = "issues-closed.json";
    let keep = |i: &Value| in_period(i, "closedAt", f);
    if count(closed, f, &mut rows, keep, |r| &mut r.closed)? {
        cut.push("closed issues");
    }
    let (deepest, hit) = chains(follow_ups)?;
    if hit {
        cut.push("follow-up issues");
    }
    for (area, chain) in deepest {
        rows.entry(area).or_default().chain = Some(chain);
    }
    Ok((rows, cut))
}

/// Per area, the deepest chain ending in an issue of that area (`Row::chain`), and whether the
/// list hit `LIST_LIMIT`.
///
/// Each listed issue with a `Follow-up of: #N` line is a link to `N`. A chain is walked from an
/// issue up its links until an issue with no line (or one not listed: the root), counting every
/// issue once; a link back to an issue already on the walk (an edit made a cycle) ends it. Each
/// walk visits at most the list's length + 1 issues (the unlisted root), so the whole is
/// quadratic in the list's length: at most `LIST_LIMIT` entries from `gh`, uncapped under `--from`.
pub fn chains(text: &str) -> Result<(Deepest, bool), String> {
    let what = "follow-ups.json";
    let v = parse_list(text, what)?;
    let list = array(&v, what)?;
    // number → (parent, area) of every listed issue with a line.
    let mut links: BTreeMap<u64, (u64, String)> = BTreeMap::new();
    for i in list {
        let n = num(i, "number", what)?;
        let body = i.get("body").and_then(Value::as_str).unwrap_or("");
        if let Some(p) = parent_of(body) {
            links.insert(n, (p, area_of(&label_names(i))));
        }
    }
    let mut deepest = Deepest::new();
    for (&end, (_, area)) in &links {
        let mut seen = BTreeSet::from([end]);
        let mut cur = end;
        while let Some((parent, _)) = links.get(&cur) {
            if !seen.insert(*parent) {
                break;
            }
            cur = *parent;
        }
        let len = u64::try_from(seen.len()).unwrap_or(u64::MAX);
        // Ascending `end`: a tie keeps the lowest-numbered end.
        let best = deepest.entry(area.clone()).or_insert((len, end));
        if len > best.0 {
            *best = (len, end);
        }
    }
    Ok((deepest, list.len() >= LIST_LIMIT))
}

/// `opened/closed` with one decimal (rounded down), or `n/a` with nothing closed.
fn ratio(opened: u64, closed: u64) -> String {
    match opened.saturating_mul(10).checked_div(closed) {
        Some(t) => format!("{}.{}", t / 10, t % 10),
        None => "n/a".to_owned(),
    }
}

/// The markdown section, areas by name with `NO_AREA` last.
pub fn md(o: &mut String, rows: &BTreeMap<String, Row>) {
    o.push_str("## Areas (ADR 0011 §4)\n\n");
    o.push_str(
        "Open issues now; opened and closed in the period; the deepest `Follow-up of:` chain \
         over all history, root included, ending in an issue of the area.\n\n",
    );
    if rows.is_empty() {
        o.push_str("No issues.\n\n");
        return;
    }
    o.push_str("| Area | Open | Opened | Closed | Opened per closed | Deepest chain |\n");
    o.push_str("|---|---|---|---|---|---|\n");
    for (area, r) in ordered(rows) {
        let chain = r
            .chain
            .map_or_else(|| "-".to_owned(), |(len, end)| format!("{len} (#{end})"));
        let _ = writeln!(
            o,
            "| {} | {} | {} | {} | {} | {chain} |",
            cell(area),
            r.open,
            r.opened,
            r.closed,
            ratio(r.opened, r.closed)
        );
    }
    o.push('\n');
}

/// The `areas` list of `metrics.json`, in the markdown's order.
pub fn json(rows: &BTreeMap<String, Row>) -> String {
    let parts: Vec<String> = ordered(rows)
        .map(|(area, r)| {
            let (len, end) = match r.chain {
                Some((len, end)) => (len.to_string(), end.to_string()),
                None => ("null".to_owned(), "null".to_owned()),
            };
            format!(
                "{{\"area\":{},\"open\":{},\"opened\":{},\"closed\":{},\"deepest_chain\":{len},\"chain_end\":{end}}}",
                json_str(area),
                r.open,
                r.opened,
                r.closed
            )
        })
        .collect();
    format!("[{}]", parts.join(","))
}

fn ordered(rows: &BTreeMap<String, Row>) -> impl Iterator<Item = (&String, &Row)> {
    let named = rows.iter().filter(|(a, _)| a.as_str() != NO_AREA);
    named.chain(rows.iter().filter(|(a, _)| a.as_str() == NO_AREA))
}
