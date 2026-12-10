//! The retro period rule (ADR 0018 clause 6 and "The period"; specs/tooling/metrics.md, Period):
//! the default `--since` is the day after the newest dated `Period:` end of the retro records,
//! of any kind for a daily period and of weekly records for a `--weekly` one.
//!
//! A record's head is its first three lines, read from origin/main's tree with one `git grep`
//! (`RECORD_GREP_ARGS`). Record text is data: only lines 2 and 3 are read, and only as the two
//! fixed forms below.

use std::collections::BTreeMap;

use super::{DEFAULT_DAYS, fmt_day, parse_date};

/// `git grep` arguments that print the first three lines of every file under `docs/retros/` on
/// origin/main as `origin/main:<path>:<line>:<text>` (`-e ^` matches every line, empty ones
/// too; `-m 3` stops after three).
pub(crate) const RECORD_GREP_ARGS: &[&str] = &[
    "grep",
    "--no-color",
    // A `grep.column` setting would add a column field after the line number.
    "--no-column",
    "-n",
    "-m",
    "3",
    "-e",
    "^",
    "origin/main",
    "--",
    "docs/retros/",
];

/// The tree-ish prefix `git grep` puts before each path.
const TREE: &str = "origin/main:";

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub(crate) enum Kind {
    Daily,
    Weekly,
    Incident,
}

/// One retro record, as the period rule reads it.
#[derive(Debug, Clone, PartialEq, Eq)]
pub(crate) struct Record {
    pub(crate) path: String,
    pub(crate) kind: Kind,
    /// The last day of its period; None for `Period: none` (an incident record).
    pub(crate) end: Option<i64>,
}

/// Which default period `metrics` computes.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Default)]
pub enum Which {
    #[default]
    Daily,
    Weekly,
}

/// Where the report's period came from (printed in its header).
#[derive(Debug, Clone, PartialEq, Eq, Default)]
pub(crate) enum Source {
    /// `--since` was given.
    #[default]
    Given,
    /// The day after this record's period end.
    After(Which, String, i64),
    /// No record qualifies: `--until` minus 7 days.
    Fallback(Which),
}

impl Source {
    /// The report line, without a trailing newline.
    pub(crate) fn line(&self) -> String {
        let name = |w: &Which| match w {
            Which::Daily => "daily",
            Which::Weekly => "weekly",
        };
        match self {
            Self::Given => "Period: given (`--since`).".to_owned(),
            Self::After(w, path, end) => format!(
                "Period: {}, from the day after {path}'s `Period:` end ({}).",
                name(w),
                fmt_day(*end)
            ),
            Self::Fallback(w) => format!(
                "Period: {}, no retro record qualifies, so `--until` minus 7 days.",
                name(w)
            ),
        }
    }
}

/// Lines 2 and 3 of each file `git grep` listed, by path (None for a line the file lacks).
fn parse_heads(text: &str) -> Result<BTreeMap<&str, [Option<&str>; 2]>, String> {
    let mut out: BTreeMap<&str, [Option<&str>; 2]> = BTreeMap::new();
    for (i, line) in text.lines().enumerate() {
        let bad = || {
            format!(
                "retros.txt line {}: unexpected `{line}`",
                i.saturating_add(1)
            )
        };
        let rest = line.strip_prefix(TREE).ok_or_else(bad)?;
        // Only a record path (`docs/retros/NNNN.md`, a fixed 19 bytes) is split, so another
        // file's name (README.md, 0000-pilot.md, a name holding `:`) can't shift the fields;
        // its lines are skipped.
        let Some(path) = rest.get(..19).filter(|p| super::is_record(p, "retros")) else {
            continue;
        };
        let (no, body) = match rest.get(19..) {
            Some("") => return Err(bad()),
            Some(r) => match r.strip_prefix(':') {
                Some(r) => r.split_once(':').ok_or_else(bad)?,
                None => continue, // a longer name, such as `0004.md.bak`
            },
            None => continue,
        };
        if no.is_empty() || !no.bytes().all(|c| c.is_ascii_digit()) {
            return Err(bad());
        }
        let slot = out.entry(path).or_default();
        let cell = match no {
            "2" => &mut slot[0],
            "3" => &mut slot[1],
            _ => continue,
        };
        // A second line with the same number comes from another file whose name starts with
        // the record path and `:` (`0004.md:2:x`); refuse it rather than pick one.
        if cell.replace(body).is_some() {
            return Err(format!("{}: two lines {no} for {path}", bad()));
        }
    }
    Ok(out)
}

/// The day range of `Period: YYYY-MM-DD..YYYY-MM-DD`, first day not after the last.
fn dated_period(line: &str) -> Option<(i64, i64)> {
    let (a, b) = line.strip_prefix("Period: ")?.split_once("..")?;
    let (a, b) = (parse_date(a)?, parse_date(b)?);
    (a <= b).then_some((a, b))
}

/// Classifies every record `created` lists (index, commit day, path; from the first-parent
/// log) that was added on or before the day after `until` and is in origin/main's tree
/// (`heads`, the `git grep` output). A period ends yesterday, so a run on day T has `until`
/// T − 1 and sees the records added through T, a retro merged earlier that day included (so
/// an incident retro's period comes out empty, ADR 0018 The period); a record added later
/// is one that run couldn't have seen. A record missing from the tree is skipped; a `Kind:`
/// line that isn't one of the three forms, or a `Period:` line that doesn't fit its kind, is
/// an error.
pub(crate) fn records(
    heads: &str,
    created: &[(usize, i64, String)],
    until: i64,
) -> Result<Vec<Record>, String> {
    let heads = parse_heads(heads)?;
    let mut out = Vec::new();
    let seen = until.saturating_add(1);
    for (_, day, path) in created.iter().filter(|(_, d, _)| *d <= seen) {
        let Some([line2, line3]) = heads.get(path.as_str()) else {
            continue;
        };
        let bad = |n: u8, l: Option<&str>| {
            format!(
                "{path} line {n}: unexpected `{}` (ADR 0018 clause 6)",
                l.unwrap_or("")
            )
        };
        // No `Kind:` line (retros 0001–0003): weekly, ending the UTC day before its commit.
        let kind = match *line2 {
            Some("Kind: daily") => Kind::Daily,
            Some("Kind: weekly") => Kind::Weekly,
            Some("Kind: incident") => Kind::Incident,
            // A near miss (`kind: daily`, ` Kind: daily`, `Kind : daily`) is an error, not a
            // record with no `Kind:` line: retros 0001–0003 have an empty line 2.
            Some(l) if l.trim_start().to_ascii_lowercase().starts_with("kind") => {
                return Err(bad(2, Some(l)));
            }
            _ => {
                out.push(Record {
                    path: path.clone(),
                    kind: Kind::Weekly,
                    end: Some(day.saturating_sub(1)),
                });
                continue;
            }
        };
        let end = match (kind, *line3) {
            (Kind::Incident, Some("Period: none")) => None,
            (Kind::Daily | Kind::Weekly, Some(l)) => match dated_period(l) {
                Some((_, end)) => Some(end),
                None => return Err(bad(3, Some(l))),
            },
            (_, l) => return Err(bad(3, l)),
        };
        out.push(Record {
            path: path.clone(),
            kind,
            end,
        });
    }
    Ok(out)
}

/// The default `--since` for `which` and where it came from: the day after the newest dated
/// `Period:` end (any kind for a daily period, weekly records for a weekly one), else `until`
/// minus 7 days. A period that would start after `until` (a retro already covers it) is an
/// error: the caller gives `--since`.
pub(crate) fn default_since(
    records: &[Record],
    which: Which,
    until: i64,
) -> Result<(i64, Source), String> {
    let newest = records
        .iter()
        .filter(|r| which == Which::Daily || r.kind == Kind::Weekly)
        .filter_map(|r| r.end.map(|e| (e, &r.path)))
        .max();
    let Some((end, path)) = newest else {
        return Ok((until.saturating_sub(DEFAULT_DAYS), Source::Fallback(which)));
    };
    let since = end.saturating_add(1);
    if since > until {
        return Err(format!(
            "no default period: {path}'s `Period:` ends {}, not before --until {}; give --since",
            fmt_day(end),
            fmt_day(until)
        ));
    }
    Ok((since, Source::After(which, path.clone(), end)))
}

#[cfg(test)]
mod tests {
    use super::*;

    fn d(s: &str) -> i64 {
        parse_date(s).unwrap()
    }

    /// `git grep` output for (path, lines 1..=3) heads.
    fn grep(files: &[(&str, &[&str])]) -> String {
        let mut o = String::new();
        for (path, lines) in files {
            for (i, l) in lines.iter().enumerate() {
                o.push_str(&format!("{TREE}{path}:{}:{l}\n", i.saturating_add(1)));
            }
        }
        o
    }

    fn created(list: &[(&str, &str)]) -> Vec<(usize, i64, String)> {
        list.iter()
            .enumerate()
            .map(|(i, (p, day))| (i, d(day), (*p).to_owned()))
            .collect()
    }

    fn rec(kind: &str, period: &str) -> [String; 3] {
        ["# Retro".to_owned(), kind.to_owned(), period.to_owned()]
    }

    /// Records from (path, commit day, line 2, line 3), all in the tree.
    fn build(list: &[(&str, &str, &str, &str)], until: &str) -> Result<Vec<Record>, String> {
        let heads: Vec<(String, [String; 3])> = list
            .iter()
            .map(|(p, _, k, per)| ((*p).to_owned(), rec(k, per)))
            .collect();
        let refs: Vec<(&str, Vec<&str>)> = heads
            .iter()
            .map(|(p, l)| (p.as_str(), l.iter().map(String::as_str).collect()))
            .collect();
        let files: Vec<(&str, &[&str])> = refs.iter().map(|(p, l)| (*p, l.as_slice())).collect();
        let c: Vec<(&str, &str)> = list.iter().map(|(p, day, _, _)| (*p, *day)).collect();
        records(&grep(&files), &created(&c), d(until))
    }

    const R4: &str = "docs/retros/0004.md";
    const R5: &str = "docs/retros/0005.md";
    const R6: &str = "docs/retros/0006.md";

    #[test]
    fn daily_starts_after_the_newest_dated_end_even_two_days_back() {
        // ADR 0018 Verification: a Period: ending 2 days before yesterday.
        let r = build(
            &[(
                R4,
                "2026-12-06",
                "Kind: daily",
                "Period: 2026-12-05..2026-12-05",
            )],
            "2026-12-07",
        )
        .unwrap();
        let (since, src) = default_since(&r, Which::Daily, d("2026-12-07")).unwrap();
        assert_eq!(since, d("2026-12-06"));
        assert_eq!(
            src.line(),
            "Period: daily, from the day after docs/retros/0004.md's `Period:` end (2026-12-05)."
        );
    }

    #[test]
    fn weekly_reads_weekly_records_only_and_overlaps_the_dailies() {
        let list = [
            (
                R4,
                "2026-12-01",
                "Kind: weekly",
                "Period: 2026-11-24..2026-11-30",
            ),
            (
                R5,
                "2026-12-08",
                "Kind: daily",
                "Period: 2026-12-07..2026-12-07",
            ),
        ];
        let r = build(&list, "2026-12-08").unwrap();
        // Daily: 1 day after the daily record; weekly: 7 days after the weekly one.
        assert_eq!(
            default_since(&r, Which::Daily, d("2026-12-08")).unwrap().0,
            d("2026-12-08")
        );
        let (since, _) = default_since(&r, Which::Weekly, d("2026-12-07")).unwrap();
        assert_eq!(since, d("2026-12-01"));
        assert_eq!(d("2026-12-07") - since + 1, 7);
    }

    #[test]
    fn incident_records_are_skipped_by_both_lookups() {
        let list = [
            (
                R4,
                "2026-12-08",
                "Kind: weekly",
                "Period: 2026-12-01..2026-12-07",
            ),
            (
                R5,
                "2026-12-09",
                "Kind: daily",
                "Period: 2026-12-08..2026-12-08",
            ),
            (R6, "2026-12-09", "Kind: incident", "Period: none"),
        ];
        let r = build(&list, "2026-12-09").unwrap();
        assert_eq!(r[2].end, None);
        assert_eq!(
            default_since(&r, Which::Daily, d("2026-12-09")).unwrap().0,
            d("2026-12-09")
        );
        assert_eq!(
            default_since(&r, Which::Weekly, d("2026-12-09")).unwrap().0,
            d("2026-12-08")
        );
        // Only the incident record: no dated end, so the fallback.
        let only = build(
            &[(R6, "2026-12-09", "Kind: incident", "Period: none")],
            "2026-12-09",
        );
        let (since, src) = default_since(&only.unwrap(), Which::Daily, d("2026-12-09")).unwrap();
        assert_eq!(
            (since, src),
            (d("2026-12-02"), Source::Fallback(Which::Daily))
        );
    }

    #[test]
    fn a_record_without_kind_is_weekly_ending_before_its_commit_day() {
        let r = build(
            &[(R4, "2026-11-28", "", "- **When:** 2026-11-28")],
            "2026-12-01",
        )
        .unwrap();
        assert_eq!(
            r,
            vec![Record {
                path: R4.to_owned(),
                kind: Kind::Weekly,
                end: Some(d("2026-11-27")),
            }]
        );
        for which in [Which::Daily, Which::Weekly] {
            assert_eq!(
                default_since(&r, which, d("2026-12-01")).unwrap().0,
                d("2026-11-28")
            );
        }
        // Near misses of a Kind line are errors, not records with no Kind line.
        for k in [
            " Kind: daily",
            "kind: daily",
            "Kind : daily",
            "KIND: weekly",
            "Kinds",
        ] {
            let e = build(&[(R4, "2026-11-28", k, "x")], "2026-12-01").unwrap_err();
            assert!(
                e.starts_with(&format!("{R4} line 2: unexpected `")),
                "{k}: {e}"
            );
        }
        // Other text on line 2 (the When bullet one line early) is no Kind line.
        let r = build(&[(R4, "2026-11-28", "- **When:** x", "x")], "2026-12-01").unwrap();
        assert_eq!(r[0].end, Some(d("2026-11-27")));
    }

    #[test]
    fn records_after_until_or_missing_from_the_tree_are_skipped() {
        let list = [
            (
                R4,
                "2026-12-01",
                "Kind: daily",
                "Period: 2026-11-30..2026-11-30",
            ),
            (
                R5,
                "2026-12-03",
                "Kind: daily",
                "Period: 2026-12-02..2026-12-02",
            ),
        ];
        // A run on 2026-12-02 (until 2026-12-01) can't have seen 0005; one on 2026-12-03 has.
        let r = build(&list, "2026-12-01").unwrap();
        assert_eq!(r.len(), 1, "0005 was added two days after --until");
        assert_eq!(build(&list, "2026-12-02").unwrap().len(), 2);
        // 0006 was created in the log but is not in the tree (no grep lines).
        let files: Vec<(&str, &[&str])> = vec![(
            R4,
            &["# R", "Kind: daily", "Period: 2026-11-30..2026-11-30"][..],
        )];
        let c = created(&[(R4, "2026-12-01"), (R6, "2026-12-01")]);
        let r = records(&grep(&files), &c, d("2026-12-05")).unwrap();
        assert_eq!(r.len(), 1);
        assert_eq!(r[0].path, R4);
    }

    #[test]
    fn the_utc_commit_day_decides_whether_a_record_counts() {
        // Commit days come from %ct (utc_day); the boundary second of each side.
        let at = |secs: &str| super::super::utc_day(secs).unwrap();
        let before = at("1796169599"); // 2026-12-01T23:59:59Z
        let after = at("1796169600"); // 2026-12-02T00:00:00Z
        assert_eq!((before, after), (d("2026-12-01"), d("2026-12-02")));
        let files: Vec<(&str, &[&str])> = vec![(R4, &["# R", "", "x"][..])];
        let c = vec![(0, before, R4.to_owned())];
        // --until 2026-11-30: a run on 2026-12-01 sees records added through that day.
        let r = records(&grep(&files), &c, d("2026-11-30")).unwrap();
        assert_eq!(r[0].end, Some(d("2026-11-30")));
        let c = vec![(0, after, R4.to_owned())];
        assert!(
            records(&grep(&files), &c, d("2026-11-30"))
                .unwrap()
                .is_empty()
        );
    }

    #[test]
    fn an_empty_period_is_an_error() {
        // An incident retro on a day that already has one: yesterday is covered.
        let r = build(
            &[(
                R4,
                "2026-12-09",
                "Kind: daily",
                "Period: 2026-12-08..2026-12-08",
            )],
            "2026-12-09",
        )
        .unwrap();
        let e = default_since(&r, Which::Daily, d("2026-12-08")).unwrap_err();
        assert_eq!(
            e,
            "no default period: docs/retros/0004.md's `Period:` ends 2026-12-08, not before --until 2026-12-08; give --since"
        );
        // The day after is fine.
        assert!(default_since(&r, Which::Daily, d("2026-12-09")).is_ok());
    }

    #[test]
    fn malformed_kind_and_period_lines_are_errors() {
        let cases = [
            ("Kind: Daily", "Period: 2026-12-01..2026-12-01", 2),
            ("Kind: daily ", "Period: 2026-12-01..2026-12-01", 2),
            ("Kind:daily", "Period: 2026-12-01..2026-12-01", 2),
            ("Kind: monthly", "Period: 2026-12-01..2026-12-01", 2),
            ("Kind: daily", "Period: none", 3),
            ("Kind: weekly", "Period: 2026-12-02..2026-12-01", 3),
            ("Kind: daily", "Period: 2026-12-01", 3),
            ("Kind: daily", "Period: 2026-02-30..2026-03-01", 3),
            ("Kind: daily", "Period:  2026-12-01..2026-12-01", 3),
            ("Kind: incident", "Period: 2026-12-01..2026-12-01", 3),
            ("Kind: incident", "Period: None", 3),
        ];
        for (k, p, line) in cases {
            let e = build(&[(R4, "2026-12-03", k, p)], "2026-12-05").unwrap_err();
            assert!(
                e.starts_with(&format!("{R4} line {line}: unexpected `")),
                "{k} / {p}: {e}"
            );
        }
        // A one-day period and an exact incident line are fine (the nearest misses).
        assert!(
            build(
                &[(
                    R4,
                    "2026-12-03",
                    "Kind: daily",
                    "Period: 2026-12-01..2026-12-01"
                )],
                "2026-12-05"
            )
            .is_ok()
        );
        assert!(
            build(
                &[(R4, "2026-12-03", "Kind: incident", "Period: none")],
                "2026-12-05"
            )
            .is_ok()
        );
        // A Kind line with no line 3 at all.
        let files: Vec<(&str, &[&str])> = vec![(R4, &["# R", "Kind: daily"][..])];
        let e = records(
            &grep(&files),
            &created(&[(R4, "2026-12-03")]),
            d("2026-12-05"),
        );
        assert_eq!(
            e.unwrap_err(),
            format!("{R4} line 3: unexpected `` (ADR 0018 clause 6)")
        );
    }

    #[test]
    fn malformed_grep_lines_are_errors() {
        for bad in [
            "docs/retros/0004.md:2:Kind: daily",
            "origin/main:docs/retros/0004.md",
            "origin/main:docs/retros/0004.md:x:Kind: daily",
            "origin/main:docs/retros/0004.md::Kind: daily",
            "origin/main:docs/retros/0004.md:2",
        ] {
            let e = records(bad, &[], 0).unwrap_err();
            assert!(e.starts_with("retros.txt line 1: unexpected"), "{bad}: {e}");
        }
        // Text holding colons after the line number is kept whole.
        let h = parse_heads("origin/main:docs/retros/0004.md:3:Period: a:b\n").unwrap();
        assert_eq!(h.get(R4), Some(&[None, Some("Period: a:b")]));
        assert!(records("", &[], 0).unwrap().is_empty());
        // Other files' lines are skipped, a name holding `:` included.
        let h = parse_heads(
            "origin/main:docs/retros/README.md:2:x\n\
             origin/main:docs/retros/0000-pilot.md:2:Kind: x\n\
             origin/main:docs/retros/a:b.md:2:Kind: x\n\
             origin/main:docs/retros/0004.md.bak:2:Kind: x\n\
             origin/main:docs/retros/0004.md:2:Kind: daily\n",
        )
        .unwrap();
        assert_eq!(h.len(), 1);
        assert_eq!(h.get(R4), Some(&[Some("Kind: daily"), None]));
        // A file named after a record path and `:` gives a second line 2: refused (R2.2).
        let e = parse_heads(
            "origin/main:docs/retros/0004.md:2:Kind: daily\n\
             origin/main:docs/retros/0004.md:2:Kind: weekly:1:x\n",
        )
        .unwrap_err();
        assert!(e.starts_with("retros.txt line 2: unexpected"), "{e}");
        assert!(e.ends_with(": two lines 2 for docs/retros/0004.md"), "{e}");
        let e = parse_heads(
            "origin/main:docs/retros/0004.md:3:Period: none\n\
             origin/main:docs/retros/0004.md:3:x:1:y\n",
        )
        .unwrap_err();
        assert!(e.ends_with(": two lines 3 for docs/retros/0004.md"), "{e}");
    }

    #[test]
    fn the_grep_has_no_column_field() {
        // `grep.column=true` would print `<path>:<line>:<col>:<text>` (PR #1278 R1.2).
        // An option after the revision is read as a revision (PR #1278 R2.1).
        let at = |w: &str| RECORD_GREP_ARGS.iter().position(|a| *a == w);
        assert!(at("--no-column").is_some());
        assert!(at("--no-column") < at("-e"));
        assert_eq!(at("origin/main").map(|i| i + 1), at("--"));
        // Every option, and the values of `-m` and `-e`, before the revision (R3.2).
        let rev = at("origin/main").unwrap_or(0);
        for w in ["--no-color", "--no-column", "-n", "-m", "3", "-e", "^"] {
            assert!(at(w).is_some_and(|i| i < rev), "{w}");
        }
        let options = RECORD_GREP_ARGS
            .iter()
            .filter(|a| a.starts_with('-') && **a != "--");
        assert_eq!(options.count(), 5);
    }

    #[test]
    fn each_source_has_its_report_line() {
        assert_eq!(Source::Given.line(), "Period: given (`--since`).");
        assert_eq!(
            Source::Fallback(Which::Daily).line(),
            "Period: daily, no retro record qualifies, so `--until` minus 7 days."
        );
        assert_eq!(
            Source::Fallback(Which::Weekly).line(),
            "Period: weekly, no retro record qualifies, so `--until` minus 7 days."
        );
        assert_eq!(
            Source::After(Which::Weekly, R4.to_owned(), d("2026-12-04")).line(),
            "Period: weekly, from the day after docs/retros/0004.md's `Period:` end (2026-12-04)."
        );
    }

    #[test]
    fn ties_and_order_pick_the_latest_end() {
        // The newest end wins whatever the order of the records.
        let list = [
            (
                R5,
                "2026-12-08",
                "Kind: daily",
                "Period: 2026-12-07..2026-12-07",
            ),
            (
                R4,
                "2026-12-08",
                "Kind: weekly",
                "Period: 2026-11-30..2026-12-06",
            ),
        ];
        let r = build(&list, "2026-12-09").unwrap();
        assert_eq!(
            default_since(&r, Which::Daily, d("2026-12-09")).unwrap().0,
            d("2026-12-08")
        );
        assert_eq!(
            default_since(&r, Which::Weekly, d("2026-12-09")).unwrap().0,
            d("2026-12-07")
        );
    }
}
