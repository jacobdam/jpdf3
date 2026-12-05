//! `cargo xtask metrics --instructions` (specs/tooling/metrics.md, *Instructions per session
//! type*; ADR 0028 Enforcement 3): instruction bytes per session type, from the tree, and
//! median tokens per session type, from the driver's logs as retro 0003 and
//! ops/metrics/instruction-baseline.md read them. A report for the retro, not a gate.

use std::collections::{BTreeMap, BTreeSet};
use std::fmt::Write as _;
use std::path::{Path, PathBuf};

use jpdf_testgen::json::{self, Value};

/// Each session type and the files its session starts from besides the core and
/// ops/lessons/all.md (`fallback`: the core's fallback paragraph).
const TYPES: [(&str, &[&str]); 9] = [
    ("worker", &["ops/tick/worker.md"]),
    ("design-technical", &["ops/tick/design-technical.md"]),
    ("design", &["ops/tick/design-product.md"]),
    ("planner", &["ops/tick/planner.md"]),
    ("audit", &["ops/tick/audit.md"]),
    ("retro", &["ops/tick/retro.md"]),
    ("owner-feed", &["ops/tick/owner-feed.md"]),
    ("idle", &[]),
    (
        "fallback",
        &[
            "ops/tick/worker.md",
            "ops/lessons/judge-ci.md",
            "ops/lessons/tooling.md",
        ],
    ),
];
const AREA_FILES: [&str; 5] = ["engine", "apps", "specs", "judge-ci", "tooling"];
/// A pick logged up to this many seconds outside a session's run still counts as its own.
const SLACK: i64 = 5;

pub struct Options {
    pub checkout: PathBuf,
    pub since: i64,
    pub until: i64,
}

/// The arguments after `metrics --instructions`: `[--checkout DIR] [--since D] [--until D]`;
/// `--until` defaults to today (UTC), `--since` to 6 days before it (7 days in all).
pub fn parse(args: &[String]) -> Result<Options, String> {
    let (mut checkout, mut since, mut until) = (PathBuf::from("."), None, None);
    let mut it = args.iter();
    while let Some(flag) = it.next() {
        let value = it.next().ok_or_else(|| format!("{flag} needs a value"))?;
        let date = || super::parse_date(value).ok_or_else(|| format!("`{value}` is not a date"));
        match flag.as_str() {
            "--checkout" => checkout = PathBuf::from(value),
            "--since" => since = Some(date()?),
            "--until" => until = Some(date()?),
            other => return Err(format!("unknown argument `{other}`")),
        }
    }
    let until = match until {
        Some(u) => u,
        None => super::today()?,
    };
    let since = since.unwrap_or(until.saturating_sub(6));
    if since > until {
        return Err("--since is after --until".to_owned());
    }
    Ok(Options {
        checkout,
        since,
        until,
    })
}

/// The bytes of `start` and of every file their `Next:` and `Lessons:` lines reach, each once.
fn bytes(read: &dyn Fn(&str) -> Option<String>, start: &[&str]) -> u64 {
    let mut todo: Vec<String> = start.iter().map(|s| (*s).to_owned()).collect();
    let mut seen = BTreeSet::new();
    let mut total = 0u64;
    while let Some(f) = todo.pop() {
        if !seen.insert(f.clone()) {
            continue;
        }
        let text = read(&f).unwrap_or_default();
        total = total.saturating_add(u64::try_from(text.len()).unwrap_or(u64::MAX));
        for l in text.lines() {
            let next = l
                .strip_prefix("Next: ")
                .or_else(|| l.strip_prefix("Lessons: "));
            todo.extend(next.map(|n| n.trim().to_owned()));
        }
    }
    total
}

/// Unix seconds of `YYYYMMDDTHHMMSSZ` (the index) or `YYYY-MM-DDTHH:MM:SSZ` (the pick log).
fn secs(stamp: &str) -> Option<i64> {
    let d: String = stamp.chars().filter(char::is_ascii_digit).collect();
    let ok = stamp.ends_with('Z') && d.len() == 14 && stamp.len() <= 20;
    let num = |a: usize, b: usize| d.get(a..b)?.parse::<i64>().ok();
    let day = super::parse_date(&format!(
        "{}-{}-{}",
        d.get(..4)?,
        d.get(4..6)?,
        d.get(6..8)?
    ))?;
    let (h, m, s) = (num(8, 10)?, num(10, 12)?, num(12, 14)?);
    (ok && h < 24 && m < 60 && s < 60)
        .then(|| {
            let t = h.checked_mul(3600)?.checked_add(m.checked_mul(60)?)?;
            day.checked_mul(86_400)?.checked_add(t.checked_add(s)?)
        })
        .flatten()
}

/// A session's tokens from its log's last `result` line: input, cache read, cache creation and
/// output tokens of `usage`, summed.
fn tokens(log: &str) -> Option<u64> {
    let line = log
        .lines()
        .rev()
        .find(|l| l.contains("\"type\":\"result\""))?;
    let usage = json::parse(line).ok()?.get("usage")?.clone();
    let n = |k: &str| match usage.get(k) {
        Some(Value::Number(v)) => v.parse::<u64>().ok(),
        _ => None,
    };
    [
        "input_tokens",
        "cache_read_input_tokens",
        "cache_creation_input_tokens",
        "output_tokens",
    ]
    .iter()
    .try_fold(0u64, |a, k| a.checked_add(n(k)?))
}

/// The median, rounded to a whole token, half to even (the baseline's rule).
fn median(v: &mut [u64]) -> Option<u64> {
    v.sort_unstable();
    let mid = v.len() / 2;
    let hi = *v.get(mid)?;
    if v.len() % 2 == 1 {
        return Some(hi);
    }
    let lo = *v.get(mid.checked_sub(1)?)?;
    let sum = u128::from(lo).checked_add(u128::from(hi))?;
    let half = sum / 2;
    let half = if sum % 2 == 1 && half % 2 == 1 {
        half.checked_add(1)?
    } else {
        half
    };
    u64::try_from(half).ok()
}

/// The report. `read` reads a tree file, `index` and `picks` are the driver's files (`None`:
/// missing), `log` a session log by its start stamp.
pub fn report(
    read: &dyn Fn(&str) -> Option<String>,
    index: Option<&str>,
    picks: &str,
    log: &dyn Fn(&str) -> Option<String>,
    since: i64,
    until: i64,
) -> String {
    let base = ["ops/TICK.md", "ops/lessons/all.md"];
    let picks: Vec<(i64, String)> = picks
        .lines()
        .filter_map(|l| {
            let mut f = l.split('\t');
            let (t, code, pick) = (secs(f.next()?)?, f.next()?, f.next().unwrap_or_default());
            let kind = if code == "0" {
                pick.split_whitespace().next()?
            } else {
                "fallback"
            };
            Some((t, kind.to_owned()))
        })
        .collect();
    let mut by_type: BTreeMap<String, Vec<u64>> = BTreeMap::new();
    let (mut none, mut mixed, mut no_result) = (0u32, 0u32, 0u32);
    for l in index.unwrap_or_default().lines() {
        let mut f = l.split('\t');
        let (Some(stamp), Some(_), Some(_), Some(dur)) = (f.next(), f.next(), f.next(), f.next())
        else {
            continue;
        };
        let (Some(start), Some(d)) = (
            secs(stamp),
            dur.strip_suffix('s').and_then(|d| d.parse::<i64>().ok()),
        ) else {
            continue;
        };
        if !(since..=until).contains(&start.div_euclid(86_400)) {
            continue;
        }
        let (lo, hi) = (
            start.saturating_sub(SLACK),
            start.saturating_add(d).saturating_add(SLACK),
        );
        let kinds: BTreeSet<&String> = picks
            .iter()
            .filter(|(t, _)| (lo..=hi).contains(t))
            .map(|(_, k)| k)
            .collect();
        let kind = match (kinds.len(), kinds.first()) {
            (0, _) => {
                none = none.saturating_add(1);
                continue;
            }
            (1, Some(k)) => (*k).clone(),
            _ => {
                mixed = mixed.saturating_add(1);
                continue;
            }
        };
        match log(stamp).as_deref().and_then(tokens) {
            Some(t) => by_type.entry(kind).or_default().push(t),
            None => no_result = no_result.saturating_add(1),
        }
    }
    let mut out = format!(
        "## Instructions per session type (ADR 0028 Enforcement 3)\n\n\
         Bytes: ops/TICK.md, ops/lessons/all.md and the type's starting files with every file \
         their `Next:` and `Lessons:` lines reach, in this tree. Tokens: the sessions that \
         started {} to {} (UTC).\n\n| Type | Instruction bytes | Sessions | Median tokens |\n|---|---:|---:|---:|\n",
        super::fmt_day(since),
        super::fmt_day(until)
    );
    let mut rows: Vec<String> = TYPES.iter().map(|(t, _)| (*t).to_owned()).collect();
    rows.extend(
        by_type
            .keys()
            .filter(|k| !TYPES.iter().any(|(t, _)| t == k))
            .cloned(),
    );
    for t in rows {
        let b = TYPES
            .iter()
            .find(|(n, _)| *n == t)
            .map_or("–".to_owned(), |(_, s)| {
                bytes(read, &[&base[..], s].concat()).to_string()
            });
        let mut v = by_type.remove(&t).unwrap_or_default();
        let m = median(&mut v).map_or("–".to_owned(), |m| m.to_string());
        let _ = writeln!(out, "| {t} | {b} | {} | {m} |", v.len());
    }
    let areas: Vec<String> = AREA_FILES
        .iter()
        .map(|a| format!("{a} {}", bytes(read, &[&format!("ops/lessons/{a}.md")])))
        .collect();
    let _ = writeln!(
        out,
        "\nArea lesson files (bytes, added by a brief for its issue's area): {}.",
        areas.join(", ")
    );
    if index.is_none() {
        out.push_str("No session index: no token numbers.\n");
    } else {
        let _ = writeln!(
            out,
            "Left out: {none} with no pick, {mixed} with picks of two types, {no_result} with no result line."
        );
    }
    out
}

/// The live report: the tree is the current directory, the logs are under `--checkout`.
pub fn run(opts: &Options) -> String {
    let read = |p: &str| std::fs::read_to_string(p).ok();
    let logs = opts.checkout.join("ops/logs");
    let index = std::fs::read_to_string(logs.join("index.tsv")).ok();
    let picks =
        std::fs::read_to_string(opts.checkout.join("ops/state/picks.tsv")).unwrap_or_default();
    let log =
        |stamp: &str| std::fs::read_to_string(Path::new(&logs).join(format!("{stamp}.jsonl"))).ok();
    report(
        &read,
        index.as_deref(),
        &picks,
        &log,
        opts.since,
        opts.until,
    )
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn stamps_tokens_and_medians() {
        assert_eq!(secs("19700102T000001Z"), Some(86_401));
        assert_eq!(secs("1970-01-02T00:00:01Z"), Some(86_401));
        for bad in [
            "19700102T240000Z",
            "19700102T000001",
            "1970-01-02T00:00:01",
            "x",
            "19701302T000000Z",
        ] {
            assert_eq!(secs(bad), None, "{bad}");
        }
        let r = r#"{"type":"result","usage":{"input_tokens":1,"cache_read_input_tokens":20,"cache_creation_input_tokens":300,"output_tokens":4000,"service_tier":"x"}}"#;
        assert_eq!(
            tokens(&format!(
                "{{\"type\":\"assistant\"}}\n{r}\n{{\"type\":\"user\"}}"
            )),
            Some(4321)
        );
        assert_eq!(tokens(&r.replace("\"output_tokens\":4000,", "")), None);
        assert_eq!(tokens("{\"type\":\"assistant\"}"), None);
        // Half to even: 1.5 → 2, 2.5 → 2, and u64::MAX pairs don't overflow.
        assert_eq!(median(&mut [2, 1]), Some(2));
        assert_eq!(median(&mut [3, 2]), Some(2));
        assert_eq!(median(&mut [5, 1, 3]), Some(3));
        assert_eq!(median(&mut [u64::MAX, u64::MAX]), Some(u64::MAX));
        assert_eq!(median(&mut []), None);
    }

    #[test]
    fn the_report() {
        let tree: BTreeMap<&str, &str> = [
            ("ops/TICK.md", "1234567890"),
            ("ops/lessons/all.md", "12345"),
            ("ops/tick/worker.md", "Next: ops/tick/review.md\n"),
            (
                "ops/tick/review.md",
                "Lessons: ops/lessons/review.md\nNext: ops/tick/worker.md\n",
            ),
            ("ops/lessons/review.md", "xy"),
        ]
        .into_iter()
        .collect();
        let read = |p: &str| tree.get(p).map(|t| (*t).to_owned());
        let result = |n: u64| {
            format!(
                "{{\"type\":\"result\",\"usage\":{{\"input_tokens\":{n},\"cache_read_input_tokens\":0,\"cache_creation_input_tokens\":0,\"output_tokens\":0}}}}"
            )
        };
        let log = |s: &str| match s {
            "19700102T000000Z" => Some(result(10)),
            "19700102T010000Z" => Some(result(30)),
            "19700102T020000Z" => Some(result(7)),
            _ => None,
        };
        // Two workers (one pick 5 s before its start), an idle, a fallback with no result,
        // one with no pick, one with two types, one whose picks are 6 s outside its run (no
        // pick), and one on the day after the period.
        let index = "19700102T000000Z\t0\ta\t60s\n19700102T010000Z\t0\tb\t60s\n19700102T020000Z\t0\tc\t60s\n\
                     19700102T030000Z\t1\td\t60s\n19700102T040000Z\t0\te\t60s\n19700102T050000Z\t0\tf\t60s\n\
                     19700102T060000Z\t0\th\t60s\n\
                     19700103T000000Z\t0\tg\t60s\n";
        let picks = "1970-01-02T00:01:05Z\t0\tworker ready #1\t\t\n1970-01-02T00:59:55Z\t0\tworker own-pr #2\t\t\n\
                     1970-01-02T02:00:30Z\t0\tidle\t\t\n1970-01-02T03:00:10Z\t2\t\t\t\n\
                     1970-01-02T05:00:00Z\t0\tplanner\t\t\n1970-01-02T05:00:30Z\t0\tworker ready #3\t\t\n\
                     1970-01-02T05:59:54Z\t0\tidle\t\t\n1970-01-02T06:01:06Z\t0\tidle\t\t\n\
                     1970-01-03T00:00:10Z\t0\tworker ready #4\t\t\n";
        let out = report(&read, Some(index), picks, &log, 1, 1);
        // worker and fallback: 10 + 5 + 25 (worker.md) + 56 (review.md) + 2 = 98; idle: 15.
        assert!(out.contains("| worker | 98 | 2 | 20 |\n"), "{out}");
        assert!(out.contains("| idle | 15 | 1 | 7 |\n"), "{out}");
        assert!(out.contains("| fallback | 98 | 0 | – |\n"), "{out}");
        assert!(out.contains("| planner | 15 | 0 | – |\n"), "{out}");
        assert!(
            out.contains(
                "Left out: 2 with no pick, 1 with picks of two types, 1 with no result line."
            ),
            "{out}"
        );
        assert!(out.contains("started 1970-01-02 to 1970-01-02"), "{out}");
        let none = report(&read, None, picks, &log, 1, 1);
        assert!(
            none.contains("| worker | 98 | 0 | – |\n") && none.contains("No session index"),
            "{none}"
        );
    }
}
