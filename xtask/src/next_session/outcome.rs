//! The pick log's outcome line (#711, the owner's #668 ask 2; specs/tooling/next-session.md,
//! Persistence). A session that changed nothing writes no journal (ops/tick/record.md), so its pick
//! line alone would look like a session that died midway. Before it exits it runs
//! `cargo xtask next-session --outcome noop`, which appends one outcome line naming the pick it
//! closes, by that pick's time. It never rewrites an earlier line, and it is evidence only: the
//! log is unprotected and forgeable (Security), so no scheduler term reads it.

use super::valid_floor;

/// The one outcome word (`--outcome noop`).
pub(super) const NOOP: &str = "noop";

/// The time of the pick an outcome closes: the first field of the newest line of `log` that is
/// a pick line, one whose time is `YYYY-MM-DDTHH:MM:SSZ` and whose exit code is `0`, `1` or `2`.
/// Outcome lines (their second field is a word) are passed over, so a second `noop` names the
/// same pick. `None` when the log holds no pick line.
pub(super) fn closes(log: &str) -> Option<&str> {
    log.lines().rev().find_map(|l| {
        let mut f = l.split('\t');
        let at = f.next()?;
        let code = f.next()?;
        (valid_floor(at) && matches!(code, "0" | "1" | "2")).then_some(at)
    })
}

/// The outcome line written at `now` (Unix seconds) after `log` (the tail read, `None` when
/// there is no log): three tab-separated fields, the UTC time, `noop` and the time of the pick
/// it closes (empty when [`closes`] finds none), and a newline. A newline goes first when `cut`
/// (the file's last byte, read apart from the tail, is not a newline: a cut write), so the
/// outcome stays a line of its own even when the tail read failed or came back empty (PR #713
/// R1.3).
pub(super) fn line(now: i64, log: Option<&str>, cut: bool) -> String {
    let log = log.unwrap_or("");
    let lead = if cut { "\n" } else { "" };
    format!(
        "{lead}{}\t{NOOP}\t{}\n",
        super::iso(now),
        closes(log).unwrap_or("")
    )
}

#[cfg(test)]
mod tests {
    use super::*;

    const T: i64 = 1_795_500_000; // 2026-11-24T06:00:00Z

    #[test]
    fn closes_the_newest_pick_line() {
        let log =
            "2026-11-24T05:00:00Z\t0\tworker ready #1\t\t\n2026-11-24T05:10:00Z\t0\tplanner\t\t\n";
        assert_eq!(closes(log), Some("2026-11-24T05:10:00Z"));
        // Exit 1 and 2 lines are picks too; an outcome line after them is passed over.
        for code in "1 2".split(' ') {
            let l = format!("{log}2026-11-24T05:20:00Z\t{code}\t\t\t\n");
            assert_eq!(closes(&l), Some("2026-11-24T05:20:00Z"), "{code}");
        }
        let after = format!("{log}2026-11-24T05:11:00Z\tnoop\t2026-11-24T05:10:00Z\n");
        assert_eq!(closes(&after), Some("2026-11-24T05:10:00Z"));
        // A partial last line (a cut write) that is a pick line counts.
        assert_eq!(
            closes("2026-11-24T05:30:00Z\t0\twork"),
            Some("2026-11-24T05:30:00Z")
        );
    }

    #[test]
    fn closes_nothing_without_a_pick_line() {
        // Empty, outcome lines only, and near misses: another code, a bad time, one field.
        let none = [
            "",
            "\n",
            "2026-11-24T05:11:00Z\tnoop\t2026-11-24T05:10:00Z\n",
            "2026-11-24T05:00:00Z\t3\tplanner\t\t\n",
            "2026-11-24T05:00:00Z\t00\tplanner\t\t\n",
            "2026-11-24T05:00:00Z\t\tplanner\t\t\n",
            "2026-11-24 05:00:00Z\t0\tplanner\t\t\n",
            "2026-11-24T05:00:00Z\n",
            "x\u{fffd}\t0\n",
        ];
        for log in none {
            assert_eq!(closes(log), None, "{log:?}");
        }
    }

    #[test]
    fn outcome_lines() {
        let pick = "2026-11-24T05:10:00Z\t0\tworker owner-routed #711\t\t\n";
        assert_eq!(
            line(T, Some(pick), false),
            "2026-11-24T06:00:00Z\tnoop\t2026-11-24T05:10:00Z\n"
        );
        // No log, an empty one, or no pick in it: the third field is empty.
        for log in [None, Some(""), Some("2026-11-24T05:00:00Z\tnoop\t\n")] {
            assert_eq!(
                line(T, log, false),
                "2026-11-24T06:00:00Z\tnoop\t\n",
                "{log:?}"
            );
        }
        // A file that ends inside a line: a newline first, also with no tail read (R1.3).
        assert_eq!(
            line(T, Some(pick.trim_end()), true),
            "\n2026-11-24T06:00:00Z\tnoop\t2026-11-24T05:10:00Z\n"
        );
        assert_eq!(line(T, None, true), "\n2026-11-24T06:00:00Z\tnoop\t\n");
    }
}
