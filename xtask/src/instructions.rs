//! `cargo xtask check-instructions` (specs/tooling/check-instructions.md; ADR 0028 Enforcement
//! 2, ops/PRINCIPLES.md P17), also a step of `cargo xtask ci linux`: references to the moved
//! sections of ops/TICK.md, the paths that route a session to its instruction and lesson files,
//! and the instruction files no session reaches; the run adds the decision-record checks of
//! `decisions` (ADR 0029). Read-only.

use std::collections::{BTreeMap, BTreeSet};
use std::path::Path;
use std::process::ExitCode;

const SECTION: char = '§';
const CORE: &str = "ops/TICK.md";
const TICK_DIR: &str = "ops/tick/";
const LESSONS_DIR: &str = "ops/lessons/";
const PENDING_DIR: &str = "ops/lessons/pending/";
const ALL: &str = "ops/lessons/all.md";
const TABLE_START: &str = "<!-- former-sections -->";
const TABLE_END: &str = "<!-- /former-sections -->";
/// The type files whose session type has lessons of its own, and their first line's file
/// (ADR 0028 clause 4).
const LESSONS_LINES: [(&str, &str); 6] = [
    ("ops/tick/review.md", "ops/lessons/review.md"),
    ("ops/tick/record.md", "ops/lessons/record.md"),
    ("ops/tick/planner.md", "ops/lessons/planner.md"),
    ("ops/tick/retro.md", "ops/lessons/retro.md"),
    ("ops/tick/design-technical.md", "ops/lessons/design.md"),
    ("ops/tick/design-product.md", "ops/lessons/design.md"),
];
/// Tracked files larger than this are not read (no instruction or source file comes close).
const MAX_FILE: u64 = 8 << 20;

/// A record keeps its references as written (ADR 0028, The invariant; ADR 0029 clause 3): a
/// numbered ADR in either folder is one.
pub fn record(p: &str) -> bool {
    let adr = ["docs/adr/", "ops/adr/"].iter().any(|f| {
        p.strip_prefix(f).is_some_and(|n| {
            n.get(..4)
                .is_some_and(|d| d.bytes().all(|b| b.is_ascii_digit()))
                && n.get(4..)
                    .is_some_and(|r| r.len() > 1 && r.starts_with('-'))
        })
    });
    adr || [
        "ops/journal/",
        PENDING_DIR,
        "docs/retros/",
        "docs/audits/",
        "ops/proposals/",
    ]
    .iter()
    .any(|d| p.starts_with(d))
}

/// The instruction files: the core, `ops/tick/`, `ops/lessons/` outside `pending/`.
fn instruction(p: &str) -> bool {
    p == CORE
        || p.starts_with(TICK_DIR)
        || (p.starts_with(LESSONS_DIR) && !p.starts_with(PENDING_DIR))
}

/// Who a run of `§N` items belongs to, by the word before it.
#[derive(Debug, PartialEq, Eq)]
enum Owner {
    Tick,
    Other,
    Bare,
}

fn owner(before: &str) -> Owner {
    let trim = |w: &str| {
        w.trim_matches(|c: char| "()[]`*\"',;:§".contains(c))
            .to_owned()
    };
    // The last word that is more than punctuation: an opening parenthesis or a doubled `§`
    // between `TICK` and the run doesn't hide it.
    let mut words = before
        .split_whitespace()
        .rev()
        .skip_while(|w| trim(w).is_empty());
    let mut w = trim(words.next().unwrap_or_default());
    if let Some(s) = w.strip_suffix("'s") {
        w = trim(s);
    }
    let base = w.strip_suffix(".md").unwrap_or(&w);
    if base == "TICK" || base.ends_with("/TICK") {
        Owner::Tick
    } else if (w.len() == 4
        && w.bytes().all(|b| b.is_ascii_digit())
        && words.next().map(trim).as_deref() == Some("ADR"))
        || ["PLAN", "AUTOMATION", "CONTRACT", "CONSTITUTION"].contains(&base)
        || w.contains('/')
        || [".md", ".rs", ".toml", ".py", ".sh", ".yml", ".json"]
            .iter()
            .any(|e| w.ends_with(e))
    {
        Owner::Other
    } else {
        Owner::Bare
    }
}

/// One `§N` item at the start of `s`: the text after it and whether it names a moved section
/// (N from 3 to 11, or `§2` followed by rule g, h, j or k, with or without `rule`).
fn item(s: &str) -> Option<(&str, bool)> {
    let rest = s.strip_prefix(SECTION)?;
    let digits = rest.bytes().take_while(u8::is_ascii_digit).count();
    let n: u32 = rest.get(..digits)?.parse().ok()?;
    let mut rest = rest.get(digits..)?;
    // Sub-sections (`§4.1`) and a possessive belong to the item.
    while let Some(sub) = rest
        .strip_prefix('.')
        .filter(|t| t.starts_with(|c: char| c.is_ascii_digit()))
    {
        rest = sub.trim_start_matches(|c: char| c.is_ascii_digit());
    }
    rest = rest.strip_prefix("'s").unwrap_or(rest);
    let mut moved = (3..=11).contains(&n);
    if n == 2 {
        // `§2 rule g`, `§2 g`, `§2's rules d and g`, `§2 rules i, j`: every letter of the list
        // counts, and the item ends after the last one.
        let t = rest.trim_start();
        let mut t = ["rules ", "rule "]
            .iter()
            .find_map(|w| t.strip_prefix(w))
            .map_or(t, str::trim_start);
        loop {
            let mut chars = t.chars();
            let Some(c) = chars.next().filter(|c| ('a'..='k').contains(c)) else {
                break;
            };
            if chars.clone().next().is_some_and(char::is_alphanumeric) {
                break;
            }
            moved |= "ghjk".contains(c);
            rest = chars.as_str();
            let sep = rest.trim_start();
            let sep = sep.strip_prefix(',').unwrap_or(sep).trim_start();
            t = ["and ", "or "]
                .iter()
                .find_map(|w| sep.strip_prefix(w))
                .unwrap_or(sep);
            if t.len() == rest.len() {
                break;
            }
        }
    }
    Some((rest, moved))
}

/// The text from the next item of a run on, when `s` starts with a separator (`, `, ` and `,
/// `, or `, ` …) and an item follows it.
fn separator(s: &str) -> Option<&str> {
    let t = s.trim_start();
    let t = t.strip_prefix(',').unwrap_or(t).trim_start();
    let t = ["and ", "or "]
        .iter()
        .find_map(|w| t.strip_prefix(w))
        .unwrap_or(t)
        .trim_start();
    (t.len() < s.len() && item(t).is_some()).then_some(t)
}

/// The runs of `text` (ADR 0028 Enforcement 2): (byte offset, the run's text, who owns it)
/// for each run with a moved item. Line breaks are white space, so a run whose document name
/// ends the previous line belongs to that document.
fn moved_runs(text: &str) -> Vec<(usize, &str, Owner)> {
    let mut out = Vec::new();
    let mut rest = text;
    while let Some(start) = rest.find(SECTION).and_then(|i| rest.get(i..)) {
        let (mut end, mut moved) = (start, false);
        while let Some((after, m)) = item(end) {
            moved |= m;
            end = separator(after).unwrap_or(after);
            if end == after {
                break;
            }
        }
        if end.len() == start.len() {
            rest = start.get(SECTION.len_utf8()..).unwrap_or_default();
            continue;
        }
        let at = text.len().saturating_sub(start.len());
        let run = start.get(..start.len().saturating_sub(end.len()));
        if let (true, Some(run)) = (moved, run) {
            out.push((at, run, owner(text.get(..at).unwrap_or_default())));
        }
        rest = end;
    }
    out
}

/// `text` with the former-section table blanked, its line breaks kept, so the problems' line
/// numbers (counted in this text) stay those of the file.
fn without_table(text: &str) -> String {
    match (text.find(TABLE_START), text.find(TABLE_END)) {
        (Some(a), Some(b)) if a < b => {
            let blank: String = text
                .get(a..b)
                .unwrap_or_default()
                .chars()
                .map(|c| if c == '\n' { c } else { ' ' })
                .collect();
            let (head, tail) = (text.get(..a), text.get(b..));
            format!(
                "{}{blank}{}",
                head.unwrap_or_default(),
                tail.unwrap_or_default()
            )
        }
        _ => text.to_owned(),
    }
}

/// The `"ops/tick/…"` and `"ops/lessons/…"` string literals of a Rust source, up to the first
/// white space or quote.
fn literals(src: &str) -> Vec<&str> {
    src.match_indices('"')
        .filter_map(|(i, _)| {
            let rest = src.get(i.saturating_add(1)..)?;
            let end = rest
                .find(|c: char| c.is_whitespace() || c == '"' || c == '\\')
                .unwrap_or(rest.len());
            (rest.starts_with(TICK_DIR) || rest.starts_with(LESSONS_DIR))
                .then(|| rest.get(..end))
                .flatten()
        })
        .collect()
}

/// Every problem in `files` (tracked path → text, UTF-8 files only), in path order.
pub fn check(files: &BTreeMap<String, String>) -> Vec<String> {
    let mut out = Vec::new();
    let exists = |p: &str| {
        files.contains_key(p) || (p.ends_with('/') && files.keys().any(|f| f.starts_with(p)))
    };
    let line = |t: &str, i: usize| {
        let before = t.get(..i).unwrap_or_default();
        before.matches('\n').count().saturating_add(1)
    };
    // The roots a session reads from (next-session literals, `lessons` names, §1's all.md),
    // and each type file's `Next:` and `Lessons:` targets, followed from the roots only.
    let mut reached: BTreeSet<String> = BTreeSet::new();
    let mut edges: BTreeMap<&str, Vec<String>> = BTreeMap::new();
    for (path, raw) in files {
        if record(path) {
            continue;
        }
        let text = if path == CORE {
            without_table(raw)
        } else {
            raw.clone()
        };
        for (i, run, own) in moved_runs(&text) {
            let why = match own {
                Owner::Tick => "cites a moved section of ops/TICK.md: name its ops/tick/ file",
                Owner::Bare if instruction(path) => {
                    "is a bare run citing a moved section: name the file"
                }
                _ => continue,
            };
            out.push(format!(
                "{path}:{}: `{run}` {why} (ADR 0028 invariant 3)",
                line(&text, i)
            ));
        }
        let source =
            path == "xtask/src/next_session.rs" || path.starts_with("xtask/src/next_session/");
        if source {
            for lit in literals(raw) {
                reached.insert(lit.to_owned());
                if !exists(lit) {
                    out.push(format!("{path}: literal \"{lit}\" names no file"));
                }
            }
        }
        if path.starts_with(TICK_DIR) {
            for (n, l) in (1..).zip(raw.lines()) {
                for key in ["Next: ", "Lessons: "] {
                    if let Some(target) = l.strip_prefix(key).map(str::trim) {
                        edges.entry(path).or_default().push(target.to_owned());
                        if !exists(target) {
                            out.push(format!("{path}:{n}: `{key}{target}` names no file"));
                        }
                    }
                }
            }
        }
    }
    for (file, lessons) in LESSONS_LINES {
        let want = format!("Lessons: {lessons}");
        let text = files.get(file).map_or("", String::as_str);
        let first = text.lines().next() == Some(want.as_str());
        let once = text.lines().filter(|l| l.starts_with("Lessons:")).count() == 1;
        if !(first && once) {
            out.push(format!(
                "{file}: its first line, and no other, must be `{want}` (ADR 0028 clause 4)"
            ));
        }
    }
    match files
        .get("ops/areas.toml")
        .map(|t| crate::issue_lint::parse_config(t))
    {
        Some(Ok((areas, _))) => {
            for a in &areas {
                for l in a.lessons.iter().flatten() {
                    let f = crate::issue_lint::lesson_file(l);
                    if !exists(&f) {
                        out.push(format!(
                            "ops/areas.toml: lessons name {l} of area {} names no file {f}",
                            a.name
                        ));
                    }
                    reached.insert(f);
                }
            }
        }
        Some(Err(e)) => out.push(format!("ops/areas.toml: {e}")),
        None => out.push("ops/areas.toml: missing".to_owned()),
    }
    // §1 of the core reads ops/lessons/all.md.
    let core = files.get(CORE).map_or("", String::as_str);
    let orient = core
        .split("\n## 1.")
        .nth(1)
        .and_then(|s| s.split("\n## 2.").next());
    if orient.is_some_and(|s| s.contains(ALL)) {
        reached.insert(ALL.to_owned());
    }
    let mut todo: Vec<String> = reached.iter().cloned().collect();
    while let Some(f) = todo.pop() {
        for t in edges.get(f.as_str()).into_iter().flatten() {
            if reached.insert(t.clone()) {
                todo.push(t.clone());
            }
        }
    }
    for path in files.keys() {
        let dir = [TICK_DIR, LESSONS_DIR]
            .into_iter()
            .find(|d| path.starts_with(d));
        let direct = dir.is_some_and(|d| path.get(d.len()..).is_some_and(|r| !r.contains('/')));
        if direct && path.ends_with(".md") && !reached.contains(path) {
            out.push(format!("{path}: no session reaches it (no next-session literal, Next:, Lessons:, lessons key, or §1 for all.md)"));
        }
    }
    out
}

/// The live check over `git ls-files` in `root`: prints each problem, then `check-instructions:
/// ok` or the count. Exit 0 clean, 1 with problems, 2 when it can't run.
pub fn run(root: &Path) -> ExitCode {
    match read_tree(root) {
        Ok(files) => {
            let mut problems = check(&files);
            problems.extend(crate::decisions::check(&files, record));
            for p in &problems {
                eprintln!("check-instructions: {p}");
            }
            if problems.is_empty() {
                eprintln!("check-instructions: ok ({} files)", files.len());
                ExitCode::SUCCESS
            } else {
                eprintln!("check-instructions: {} problem(s)", problems.len());
                ExitCode::from(1)
            }
        }
        Err(e) => {
            eprintln!("check-instructions: {e}");
            ExitCode::from(2)
        }
    }
}

/// A tracked file of this size is read (at most [`MAX_FILE`] bytes).
fn read_size(len: u64) -> bool {
    len <= MAX_FILE
}

fn read_tree(root: &Path) -> Result<BTreeMap<String, String>, String> {
    let args = crate::issue_lint::git_args(&root.to_string_lossy());
    let argv: Vec<&str> = args.iter().map(String::as_str).collect();
    let (out, _) =
        crate::macos::capture("git", &argv, None).map_err(|e| format!("git ls-files: {e}"))?;
    let tree = crate::issue_lint::tree_from_z(&out)?;
    let mut files = BTreeMap::new();
    for p in tree.lines() {
        let full = root.join(p);
        let small =
            std::fs::symlink_metadata(&full).is_ok_and(|m| m.is_file() && read_size(m.len()));
        // A file deleted in the working tree, a symlink or a large file is listed empty, so a
        // path to it still exists; a file that isn't UTF-8 likewise.
        let text = if small {
            std::fs::read(&full)
                .ok()
                .and_then(|b| String::from_utf8(b).ok())
        } else {
            None
        };
        files.insert(p.to_owned(), text.unwrap_or_default());
    }
    if files.is_empty() {
        return Err("the tracked-file list is empty".to_owned());
    }
    Ok(files)
}

#[cfg(test)]
mod tests {
    use super::*;

    /// `§` built at run time, so this file holds no forbidden reference of its own.
    fn s(text: &str) -> String {
        text.replace('$', "§")
    }

    #[test]
    fn who_owns_a_run() {
        for (before, want) in [
            ("see TICK ", Owner::Tick),
            ("ops/TICK.md ", Owner::Tick),
            ("`ops/TICK.md` ", Owner::Tick),
            ("TICK's ", Owner::Tick),
            ("ADR 0011 ", Owner::Other),
            ("Order (ADR 0011\n", Owner::Other),
            ("ADR 0011's ", Owner::Other),
            ("PLAN.md ", Owner::Other),
            ("AUTOMATION ", Owner::Other),
            ("specs/x.md ", Owner::Other),
            ("x.rs ", Owner::Other),
            ("CONTRACT.md ", Owner::Other),
            ("CONSTITUTION ", Owner::Other),
            ("ops/areas.toml ", Owner::Other),
            ("a.py ", Owner::Other),
            ("b.sh ", Owner::Other),
            ("ci.yml ", Owner::Other),
            ("x.json ", Owner::Other),
            ("the ", Owner::Bare),
            ("see (", Owner::Bare),
            ("", Owner::Bare),
            ("rule 0011 ", Owner::Bare),
            ("ADR 011 ", Owner::Bare),
            ("TICKET ", Owner::Bare),
            ("ops/TICK.md (", Owner::Tick),
            ("TICK §", Owner::Tick),
            ("PLAN.md [", Owner::Other),
            ("PLANS ", Owner::Bare),
        ] {
            assert_eq!(owner(before), want, "{before:?}");
        }
    }

    #[test]
    fn moved_items() {
        // N from 3 to 11, and §2 with rule g, h, j or k; d and i stayed in the core.
        for (text, len, moved) in [
            ("$2 x", 3, false),
            ("$3", 3, true),
            ("$11", 4, true),
            ("$12", 4, false),
            ("$0", 3, false),
            ("$4.1 x", 5, true),
            ("$4's x", 5, true),
            ("$2 rule g", 10, true),
            ("$2 h.", 5, true),
            ("$2 rules j and k", 17, true),
            ("$2's rule k", 12, true),
            ("$2 rule d", 10, false),
            ("$2 i", 5, false),
            ("$2 a pick", 5, false),
            ("$2 gh", 3, false),
            ("$2 rules d and g", 17, true),
            ("$2 rules i, j.", 14, true),
            ("$2 rules d and i", 17, false),
            ("$2 rules d, or k", 17, true),
        ] {
            let t = s(text);
            let got = item(&t).map(|(r, m)| (t.len().saturating_sub(r.len()), m));
            assert_eq!(got, Some((len, moved)), "{text}");
        }
        for bad in ["$", "$x", "$99999999999", "x$3"] {
            assert_eq!(item(&s(bad)), None, "{bad}");
        }
    }

    #[test]
    fn runs_join_items_and_take_their_owner_across_lines() {
        let runs = |t: &str| {
            let t = s(t);
            moved_runs(&t)
                .into_iter()
                .map(|(i, r, o)| (i, r.replace('§', "$"), o))
                .collect::<Vec<_>>()
        };
        assert_eq!(
            runs("PLAN.md $1 and $4"),
            [(8, "$1 and $4".into(), Owner::Other)]
        );
        assert_eq!(
            runs("ADR 0012 $3's and $4's x"),
            [(9, "$3's and $4's".into(), Owner::Other)]
        );
        assert_eq!(
            runs("Order (ADR 0011\n$3) x"),
            [(16, "$3".into(), Owner::Other)]
        );
        assert_eq!(runs("TICK $0, $4"), [(5, "$0, $4".into(), Owner::Tick)]);
        assert_eq!(
            runs("see $1, or $5."),
            [(4, "$1, or $5".into(), Owner::Bare)]
        );
        // Words break a run: the second part starts bare.
        assert_eq!(runs("ADR 0011 $5's cycle, $6's")[1].2, Owner::Bare);
        assert!(runs("$1 and $2, TICK $0 $12").is_empty());
    }

    fn base() -> BTreeMap<String, String> {
        let mut f = BTreeMap::new();
        let mut add = |p: &str, t: &str| f.insert(p.to_owned(), s(t));
        add(
            CORE,
            "# core\n## 1. Orient\ncat ops/lessons/all.md\n## 2. Pick\n$2 rule a\n<!-- former-sections -->\n| $4 | x |\n<!-- /former-sections -->\n",
        );
        add("ops/tick/worker.md", "## 3.\nNext: ops/tick/review.md\n");
        for (file, lessons) in LESSONS_LINES {
            add(file, &format!("Lessons: {lessons}\n\nbody\n"));
            add(lessons, "- x\n");
        }
        add(ALL, "- x\n");
        add("ops/lessons/engine.md", "- x\n");
        add("ops/lessons/pending/README.md", "orphan is fine; $4\n");
        add(
            "ops/areas.toml",
            "[[area]]\nname = \"process\"\nkind = \"process\"\nlessons = [\"engine\"]\npaths = [\"ops/\"]\n[[area]]\nname = \"records\"\nkind = \"process\"\npaths = [\"ops/journal/\"]\n",
        );
        let types: Vec<String> = LESSONS_LINES
            .iter()
            .map(|(t, _)| format!("\"{t}\""))
            .collect();
        add(
            "xtask/src/next_session.rs",
            &format!(
                "const W: &str = \"ops/tick/worker.md\";\nlet t = \"ops/tick/\";\n{}",
                types.join(";")
            ),
        );
        add("ops/adr/0001-x.md", "TICK $4 and $5");
        add("ops/journal/a.md", "TICK $4");
        add("specs/x.md", "bare $4; PLAN.md $9");
        f
    }

    #[test]
    fn read_size_boundary() {
        assert!(read_size(MAX_FILE));
        assert!(!read_size(MAX_FILE.saturating_add(1)));
    }

    #[test]
    fn the_base_is_clean() {
        assert_eq!(check(&base()), Vec::<String>::new());
    }

    /// Each change to `base()` gives exactly the problem that starts with `want`.
    #[test]
    fn each_problem_alone() {
        let cases: [(&str, &str, &str); 18] = [
            (
                "specs/x.md",
                "TICK.md $4 x",
                "specs/x.md:1: `§4` cites a moved section",
            ),
            (
                "ops/adr/_TEMPLATE-design.md",
                "x\nTICK $2 rule h",
                "ops/adr/_TEMPLATE-design.md:2: `§2 rule h` cites",
            ),
            (
                "ops/tick/worker.md",
                "Next: ops/tick/review.md\nsee $4 x",
                "ops/tick/worker.md:2: `§4` is a bare run",
            ),
            (
                ALL,
                "- x\nsee\n$3 step 1",
                "ops/lessons/all.md:3: `§3` is a bare run",
            ),
            (
                CORE,
                "# c\n## 1.\nops/lessons/all.md\n## 2.\n<!-- former-sections -->\n<!-- /former-sections -->$10",
                "ops/TICK.md:6: `§10` is a bare run",
            ),
            (
                "ops/tick/worker.md",
                "Next: ops/tick/reviews.md\n",
                "ops/tick/worker.md:1: `Next: ops/tick/reviews.md` names no file",
            ),
            (
                "ops/tick/review.md",
                "Lessons: ops/lessons/review.md\nNext: ops/tick/x.md\n",
                "ops/tick/review.md:2: `Next: ops/tick/x.md` names no file",
            ),
            (
                "ops/tick/record.md",
                "\nLessons: ops/lessons/record.md\n",
                "ops/tick/record.md: its first line",
            ),
            (
                "ops/tick/planner.md",
                "Lessons:  ops/lessons/planner.md\n",
                "ops/tick/planner.md: its first line",
            ),
            (
                "ops/tick/retro.md",
                "# retro\nLessons: ops/lessons/retro.md\n",
                "ops/tick/retro.md: its first line",
            ),
            (
                "ops/tick/design-product.md",
                "Lessons: ops/lessons/design.md\nLessons: ops/lessons/design.md\n",
                "ops/tick/design-product.md: its first line",
            ),
            (
                "xtask/src/next_session/x.rs",
                "\"ops/lessons/judge-ci.md\"",
                "xtask/src/next_session/x.rs: literal \"ops/lessons/judge-ci.md\" names no file",
            ),
            (
                "xtask/src/next_session/y.rs",
                "\"ops/tick/x/\"; \"ops/tick/worker.md\"",
                "xtask/src/next_session/y.rs: literal \"ops/tick/x/\"",
            ),
            (
                "ops/areas.toml",
                "[[area]]\nname = \"process\"\nkind = \"process\"\nlessons = [\"engine\", \"apps\"]\npaths = [\"ops/\"]\n[[area]]\nname = \"records\"\nkind = \"process\"\npaths = [\"ops/journal/\"]\n",
                "ops/areas.toml: lessons name apps of area process names no file",
            ),
            (
                "ops/tick/audit.md",
                "x",
                "ops/tick/audit.md: no session reaches it",
            ),
            (
                "ops/tick/audit.md",
                "Next: ops/tick/audit.md\nLessons: ops/lessons/review.md",
                "ops/tick/audit.md: no session reaches it",
            ),
            (
                "ops/lessons/apps.md",
                "- x",
                "ops/lessons/apps.md: no session reaches it",
            ),
            (
                CORE,
                "# c\n## 1.\ncat x\n## 2.\nops/lessons/all.md\n",
                "ops/lessons/all.md: no session reaches it",
            ),
        ];
        for (path, text, want) in cases {
            let mut f = base();
            f.insert(path.to_owned(), s(text));
            let got = check(&f);
            assert!(
                got.len() == 1 && got[0].starts_with(want),
                "{path}: {got:?}"
            );
        }
        // Records: pending lessons, proposals, audits.
        for path in [
            "ops/lessons/pending/a.md",
            "ops/proposals/a.md",
            "docs/audits/a.md",
        ] {
            let mut f = base();
            f.insert(path.to_owned(), s("TICK $4, bare $5"));
            assert_eq!(check(&f), Vec::<String>::new(), "{path}");
        }
    }
}
