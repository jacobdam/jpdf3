//! The decision-record checks of `cargo xtask check-instructions` (ADR 0029 Enforcement;
//! ops/PRINCIPLES.md P18; specs/tooling/check-instructions.md, Behavior item 6): product ADRs
//! live in `docs/adr/` and process ADRs in `ops/adr/`, product principles in docs/PRINCIPLES.md
//! and process principles in ops/PRINCIPLES.md. One ADR number sequence and one principle ID
//! sequence span both folders, each folder's index lists its ADRs (and the product index the
//! process ADRs that ADR 0029 moved out of it), and no live file names an ADR, template or
//! principle where it is not. Read-only.

use std::collections::{BTreeMap, BTreeSet};

/// The two ADR folders (ADR 0029 clause 2).
const PRODUCT_ADR: &str = "docs/adr/";
const PROCESS_ADR: &str = "ops/adr/";
const FOLDERS: [&str; 2] = [PRODUCT_ADR, PROCESS_ADR];
/// Each folder's index (ADR 0029 clause 3).
const INDEX: &str = "README.md";
/// The two principles files (ADR 0029 clause 2).
const PRINCIPLES: [&str; 2] = ["docs/PRINCIPLES.md", "ops/PRINCIPLES.md"];
/// The process ADRs ADR 0029 moved out of `docs/adr/` (ADR 0026 included: PR #795 merged it
/// there while PR #832 was open): docs/adr/README.md lists each by its
/// `ops/adr/` path, so a record's old path resolves there. A later process ADR that
/// constrains only the process is listed only in ops/adr/README.md, so its PR changes no
/// product-area file (one that also constrains the product gets a cross-kind row there too,
/// which this check doesn't require: the kind is reviewer vigilance).
const MOVED: [&str; 13] = [
    "0001", "0009", "0010", "0011", "0012", "0014", "0015", "0018", "0019", "0020", "0026", "0027",
    "0028",
];

/// The folder and number of a numbered ADR path: a name of four digits, a hyphen and at least
/// one more character, ending `.md` (`0030-.md` counts), directly under one of the two
/// folders. `instructions::record` uses it, so both checks agree on which files are ADR
/// records.
pub fn numbered_adr(path: &str) -> Option<(&'static str, &str)> {
    let folder = FOLDERS.into_iter().find(|f| path.starts_with(f))?;
    let name = path.get(folder.len()..)?;
    (!name.contains('/') && name.ends_with(".md"))
        .then(|| adr_number(name).map(|n| (folder, n)))
        .flatten()
}

/// The number of a numbered ADR file name (`NNNN-<title>.md`).
fn adr_number(name: &str) -> Option<&str> {
    let n = name.get(..4)?;
    let rest = name.get(4..)?;
    (n.bytes().all(|b| b.is_ascii_digit()) && rest.starts_with('-') && rest.len() > 1).then_some(n)
}

/// The numbered ADRs of `files`: (folder, number, file name), in path order.
fn adrs(files: &BTreeMap<String, String>) -> Vec<(&'static str, &str, &str)> {
    files
        .keys()
        .filter_map(|p| {
            let (folder, n) = numbered_adr(p)?;
            Some((folder, n, p.get(folder.len()..)?))
        })
        .collect()
}

/// The principle IDs a principles file defines (`## P<n>. ` headings).
fn principle_ids(text: &str) -> Vec<String> {
    text.lines()
        .filter_map(|l| {
            let rest = l.strip_prefix("## P")?;
            let digits = rest.bytes().take_while(u8::is_ascii_digit).count();
            let n = rest.get(..digits).filter(|d| !d.is_empty())?;
            rest.get(digits..)?
                .starts_with(". ")
                .then(|| format!("P{n}"))
        })
        .collect()
}

/// The path characters of a reference.
fn path_char(c: char) -> bool {
    c.is_ascii_alphanumeric() || "_-./".contains(c)
}

/// Each `docs/adr/<x>` and `ops/adr/<x>` reference of `text`: (byte offset, folder, `<x>` with a
/// trailing full stop dropped). A reference preceded by a path character (`../ops/adr/`) counts
/// from the folder name.
fn adr_refs(text: &str) -> Vec<(usize, &'static str, &str)> {
    let mut out = Vec::new();
    for folder in FOLDERS {
        for (i, _) in text.match_indices(folder) {
            let before = text.get(..i).and_then(|b| b.chars().next_back());
            // `docs/adr/` inside `xdocs/adr/` is not this folder; `/docs/adr/` and `../ops/adr/`
            // are.
            if before.is_some_and(|c| path_char(c) && c != '/') {
                continue;
            }
            let rest = text.get(i.saturating_add(folder.len())..).unwrap_or("");
            let end = rest.find(|c: char| !path_char(c)).unwrap_or(rest.len());
            let x = rest.get(..end).unwrap_or("").trim_end_matches('.');
            out.push((i, folder, x));
        }
    }
    out.sort_unstable();
    out
}

/// Each `docs/PRINCIPLES.md P<n>` and `ops/PRINCIPLES.md P<n>` reference of `text`: (byte
/// offset, file, ID).
fn principle_refs(text: &str) -> Vec<(usize, &'static str, String)> {
    let mut out = Vec::new();
    for file in PRINCIPLES {
        let pattern = format!("{file} P");
        for (i, _) in text.match_indices(&pattern) {
            let rest = text.get(i.saturating_add(pattern.len())..).unwrap_or("");
            let digits = rest.bytes().take_while(u8::is_ascii_digit).count();
            if let Some(n) = rest.get(..digits).filter(|d| !d.is_empty()) {
                out.push((i, file, format!("P{n}")));
            }
        }
    }
    out.sort_unstable();
    out
}

/// Every problem in `files` (tracked path → text), in path order: `record` says which files
/// keep their references as written (ADR 0029 clause 3).
pub fn check(files: &BTreeMap<String, String>, record: impl Fn(&str) -> bool) -> Vec<String> {
    let mut out = Vec::new();
    let line = |t: &str, i: usize| {
        let before = t.get(..i).unwrap_or_default();
        before.matches('\n').count().saturating_add(1)
    };
    let all = adrs(files);
    // One number sequence across both folders.
    let mut seen: BTreeMap<&str, &str> = BTreeMap::new();
    for (folder, n, name) in &all {
        if let Some(first) = seen.insert(n, folder) {
            out.push(format!(
                "{folder}{name}: ADR {n} is also in {first} (one number sequence across both folders, ADR 0029 clause 3)"
            ));
        }
    }
    // Each folder's index lists its ADRs; the product index also lists the process ADRs that
    // ADR 0029 moved, so a record's old `docs/adr/` path resolves there.
    for folder in FOLDERS {
        let index = format!("{folder}{INDEX}");
        let Some(text) = files.get(&index) else {
            out.push(format!("{index}: missing (ADR 0029 clause 3)"));
            continue;
        };
        for (f, n, name) in &all {
            let own = *f == folder;
            let moved = folder == PRODUCT_ADR && *f == PROCESS_ADR && MOVED.contains(n);
            let listed = if own {
                text.contains(name)
            } else {
                text.contains(&format!("{f}{name}"))
            };
            if (own || moved) && !listed {
                let want = if *f == folder {
                    (*name).to_owned()
                } else {
                    format!("{f}{name}")
                };
                out.push(format!("{index}: does not list {want} (ADR 0029 clause 3)"));
            }
        }
    }
    // One principle ID sequence across both files.
    let mut where_id: BTreeMap<String, &str> = BTreeMap::new();
    for file in PRINCIPLES {
        let Some(text) = files.get(file) else {
            out.push(format!("{file}: missing (ADR 0029 clause 2)"));
            continue;
        };
        for id in principle_ids(text) {
            if let Some(first) = where_id.insert(id.clone(), file) {
                out.push(format!(
                    "{file}: {id} is also in {first} (one ID sequence across both files, ADR 0029 clause 3)"
                ));
            }
        }
    }
    let numbers: BTreeSet<(&str, &str)> = all.iter().map(|(f, n, _)| (*f, *n)).collect();
    let exists = |p: &str| {
        files.contains_key(p) || (p.ends_with('/') && files.keys().any(|f| f.starts_with(p)))
    };
    // Live files name an ADR, a folder file or a principle where it is.
    for (path, text) in files {
        if record(path) {
            continue;
        }
        for (i, folder, x) in adr_refs(text) {
            let problem = if let Some(n) = adr_number(x)
                .or_else(|| (x.len() == 4 && x.bytes().all(|b| b.is_ascii_digit())).then_some(x))
            {
                (!numbers.contains(&(folder, n))).then(|| {
                    let other = FOLDERS.into_iter().find(|f| numbers.contains(&(*f, n)));
                    match other {
                        Some(o) => format!("names ADR {n} in {folder}, but it is in {o}"),
                        None => format!("names ADR {n} in {folder}, which has no such ADR"),
                    }
                })
            } else if x.starts_with('_') || x == INDEX {
                let p = format!("{folder}{x}");
                (!exists(&p)).then(|| format!("names {p}, which does not exist"))
            } else {
                None
            };
            if let Some(why) = problem {
                out.push(format!(
                    "{path}:{}: {why} (ADR 0029 clause 3)",
                    line(text, i)
                ));
            }
        }
        for (i, file, id) in principle_refs(text) {
            match where_id.get(&id) {
                Some(f) if *f == file => {}
                Some(f) => out.push(format!(
                    "{path}:{}: names {file} {id}, but {id} is in {f} (ADR 0029 clause 3)",
                    line(text, i)
                )),
                None => out.push(format!(
                    "{path}:{}: names {file} {id}, which neither principles file defines (ADR 0029 clause 3)",
                    line(text, i)
                )),
            }
        }
    }
    out
}

#[cfg(test)]
mod tests {
    use super::*;

    /// The predicate `instructions::run` passes, so the tests pin the real one.
    fn record(p: &str) -> bool {
        crate::instructions::record(p)
    }

    /// `@d/` and `@o/` stand for the two ADR folders and `@DP` and `@OP` for the two principles
    /// files, so this file's own references stay clean.
    fn s(text: &str) -> String {
        let [dp, op] = PRINCIPLES;
        text.replace("@d/", PRODUCT_ADR)
            .replace("@o/", PROCESS_ADR)
            .replace("@DP", dp)
            .replace("@OP", op)
    }

    /// A clean tree: one ADR in each folder, both indexes, both principles files, the template
    /// and a live file and a record that cite them.
    fn base() -> BTreeMap<String, String> {
        let mut f = BTreeMap::new();
        let mut add = |p: &str, t: &str| {
            f.insert(s(p), s(t));
        };
        add("@d/0002-a.md", "# 2\nsee @o/0001-b.md and @DP P1");
        add("@o/0001-b.md", "# 1");
        add("@o/_TEMPLATE-design.md", "x");
        add("@d/README.md", "0002-a.md\n@o/0001-b.md\n");
        add("@o/README.md", "0001-b.md\n");
        add("@DP", "# P\n## P1. a\n## P3. c\n");
        add("@OP", "# P\n## P2. b\n");
        add(
            "specs/x.md",
            "@d/0002 item 1; @o/0001-b.md. @o/_TEMPLATE-design.md \
             @OP P2, @DP P3 (../../@o/0001-b.md) @d/NNNN-title.md",
        );
        add(
            "ops/journal/j.md",
            "@d/0001-b.md @DP P2 @d/_TEMPLATE-design.md",
        );
        f
    }

    #[test]
    fn the_base_is_clean() {
        assert_eq!(check(&base(), record), Vec::<String>::new());
    }

    /// Each change to `base()` gives exactly this problem.
    #[test]
    fn each_problem_alone() {
        let cases: [(&str, &str, &str); 11] = [
            (
                "@o/README.md",
                "nothing",
                "@o/README.md: does not list 0001-b.md",
            ),
            (
                "@d/README.md",
                "0002-a.md\n0001-b.md\n",
                "@d/README.md: does not list @o/0001-b.md",
            ),
            ("@OP", "## P2. b\n## P1. again\n", "@OP: P1 is also in @DP"),
            (
                "@OP",
                "## P2. b\n## P2. again\n",
                "@OP: P2 is also in @OP (one ID sequence",
            ),
            (
                "specs/y.md",
                "x\nsee @d/0001-b.md",
                "specs/y.md:2: names ADR 0001 in @d/, but it is in @o/",
            ),
            (
                "specs/y.md",
                "see @o/0002",
                "specs/y.md:1: names ADR 0002 in @o/, but it is in @d/",
            ),
            (
                "specs/y.md",
                "see @o/0009-z.md",
                "specs/y.md:1: names ADR 0009 in @o/, which has no such ADR",
            ),
            (
                "specs/y.md",
                "see `@d/_TEMPLATE-design.md`",
                "specs/y.md:1: names @d/_TEMPLATE-design.md, which does not exist",
            ),
            (
                "specs/y.md",
                "see @DP P2",
                "specs/y.md:1: names @DP P2, but P2 is in @OP",
            ),
            (
                "specs/y.md",
                "see @OP P9",
                "specs/y.md:1: names @OP P9, which neither",
            ),
            ("@d/0002-a.md", "a record: @d/0001-b.md", ""),
        ];
        for (path, text, want) in cases {
            let mut f = base();
            f.insert(s(path), s(text));
            let got = check(&f, record);
            if want.is_empty() {
                assert_eq!(got, Vec::<String>::new(), "{path}");
            } else {
                assert_eq!(got.len(), 1, "{path}: {got:?}");
                assert!(got.iter().all(|g| g.starts_with(&s(want))), "{got:?}");
            }
        }
    }

    #[test]
    fn a_number_in_both_folders() {
        let mut f = base();
        f.insert(s("@d/0001-c.md"), "# dup".to_owned());
        f.insert(s("@d/README.md"), s("0002-a.md\n0001-c.md\n@o/0001-b.md\n"));
        assert_eq!(
            check(&f, record),
            [s(
                "@o/0001-b.md: ADR 0001 is also in @d/ (one number sequence across both folders, ADR 0029 clause 3)"
            )]
        );
    }

    #[test]
    fn a_number_twice_in_one_folder() {
        // R2.2 of PR #832: the same number twice in one folder is reported, once (0030: not a
        // moved number, so the product index needn't list it).
        let mut f = base();
        f.insert(s("@o/0030-c.md"), "# 30".to_owned());
        f.insert(s("@o/0030-d.md"), "# dup".to_owned());
        f.insert(
            s("@o/README.md"),
            "0001-b.md\n0030-c.md\n0030-d.md\n".to_owned(),
        );
        assert_eq!(
            check(&f, record),
            [s(
                "@o/0030-d.md: ADR 0030 is also in @o/ (one number sequence across both folders, ADR 0029 clause 3)"
            )]
        );
    }

    #[test]
    fn moved_is_the_adrs_adr_0029_moved_and_the_spec_lists_them() {
        // R2.4 of PR #832: MOVED is the thirteen process ADRs ADR 0029 moved, kept in step with
        // the spec's item 6 list.
        assert_eq!(
            MOVED.map(|n| n.parse::<u32>().unwrap_or(0)),
            [1, 9, 10, 11, 12, 14, 15, 18, 19, 20, 26, 27, 28]
        );
        let spec = include_str!("../../specs/tooling/check-instructions.md");
        let list = MOVED.join(", ");
        let at = spec.find("(0001, 0009,").unwrap_or(0);
        let flat: String = spec
            .get(at..)
            .unwrap_or("")
            .split_whitespace()
            .collect::<Vec<_>>()
            .join(" ");
        assert!(flat.starts_with(&format!("({list})")), "{flat:.120}");
    }

    #[test]
    fn a_missing_index_or_principles_file() {
        // Each removal gives exactly these lines: a missing principles file also leaves the
        // live references to its IDs (specs/x.md's) pointing at no definition.
        for (path, want) in [
            (
                "@d/README.md",
                vec!["@d/README.md: missing (ADR 0029 clause 3)"],
            ),
            (
                "@o/README.md",
                vec!["@o/README.md: missing (ADR 0029 clause 3)"],
            ),
            (
                "@DP",
                vec![
                    "@DP: missing (ADR 0029 clause 2)",
                    "specs/x.md:1: names @DP P3, which neither principles file defines (ADR 0029 clause 3)",
                ],
            ),
            (
                "@OP",
                vec![
                    "@OP: missing (ADR 0029 clause 2)",
                    "specs/x.md:1: names @OP P2, which neither principles file defines (ADR 0029 clause 3)",
                ],
            ),
        ] {
            let mut f = base();
            f.remove(&s(path));
            let want: Vec<String> = want.iter().map(|w| s(w)).collect();
            assert_eq!(check(&f, record), want, "{path}");
        }
        // A live reference to a missing index.
        let mut f = base();
        f.remove(&s("@o/README.md"));
        f.insert("specs/y.md".to_owned(), s("see @o/README.md"));
        assert_eq!(
            check(&f, record),
            [
                s("@o/README.md: missing (ADR 0029 clause 3)"),
                s("specs/y.md:1: names @o/README.md, which does not exist (ADR 0029 clause 3)"),
            ]
        );
    }

    #[test]
    fn a_later_process_adr_needs_only_its_own_index() {
        // R1.1 of PR #832: only the ADRs ADR 0029 moved (MOVED) are listed in the product
        // index; a new process ADR that constrains only the process changes no product-area file.
        let mut f = base();
        f.insert(s("@o/0030-c.md"), "# 30".to_owned());
        f.insert(s("@o/README.md"), "0001-b.md\n0030-c.md\n".to_owned());
        assert_eq!(check(&f, record), Vec::<String>::new());
        f.insert(s("@o/README.md"), "0001-b.md\n".to_owned());
        assert_eq!(
            check(&f, record),
            [s(
                "@o/README.md: does not list 0030-c.md (ADR 0029 clause 3)"
            )]
        );
    }

    #[test]
    fn only_numbered_adrs_directly_in_a_folder_are_records() {
        for (p, want) in [
            ("@d/0002-a.md", true),
            ("@o/0029-x.md", true),
            ("@o/0030-x/notes.md", false),
            ("@o/0030-x.txt", false),
            ("@o/0030-.md", true),
            ("@o/0030.md", false),
            ("@o/README.md", false),
            ("@o/_TEMPLATE-design.md", false),
            ("x@d/0002-a.md", false),
            ("ops/journal/a.md", true),
        ] {
            let p = s(p);
            assert_eq!(record(&p), want, "{p}");
        }
        // A file under a numbered name's folder is live: its references are checked.
        let mut f = base();
        f.insert(s("@o/0030-x/notes.md"), s("see @d/0001-b.md"));
        assert_eq!(
            check(&f, record),
            [s(
                "@o/0030-x/notes.md:1: names ADR 0001 in @d/, but it is in @o/ (ADR 0029 clause 3)"
            )]
        );
    }

    #[test]
    fn references_and_ids() {
        assert_eq!(adr_number("0011-x.md"), Some("0011"));
        assert_eq!(adr_number("0011"), None);
        assert_eq!(adr_number("0011-"), None);
        assert_eq!(adr_number("_TEMPLATE-design.md"), None);
        assert_eq!(
            principle_ids("## P1. a\n## P17. b\n## P. c\n## Px. d\n### P2. e"),
            ["P1", "P17"]
        );
        let t = s("x @d/0002 y xdocs/adr/0001 ../@o/0001-b.md. @o/");
        let refs: Vec<(&str, &str)> = adr_refs(&t).into_iter().map(|(_, f, x)| (f, x)).collect();
        assert_eq!(
            refs,
            [
                (PRODUCT_ADR, "0002"),
                (PROCESS_ADR, "0001-b.md"),
                (PROCESS_ADR, "")
            ]
        );
    }
}
