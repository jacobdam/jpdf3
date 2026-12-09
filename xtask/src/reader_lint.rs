//! `cargo xtask reader-lint` (specs/tooling/reader-lint.md; ADR 0045 Enforcement 2, docs/PRINCIPLES.md
//! P30), also a step of `cargo xtask ci linux`: in the non-test code of `jpdf-syntax`,
//! `jpdf-cos` and `jpdf-engine`, an arm that names `NeedData` and does anything but return it
//! unchanged, a catch-all error arm with no earlier arm that returns `NeedData` unchanged, and
//! (in `jpdf-syntax` and `jpdf-cos`) a `Cell` or `RefCell` outside `DocState`'s and
//! `FileBytes`'s modules. Read-only.

mod lex;
#[cfg(test)]
mod tests;

use std::collections::BTreeSet;
use std::fs;
use std::path::{Path, PathBuf};
use std::process::ExitCode;

use lex::{Kind, Tok, closes, lex, opens, pairs};

/// The crates the lint reads, and whether the `Cell` rule applies to each (spec item 2).
pub const SCOPE: [(&str, bool); 3] = [
    ("crates/jpdf-syntax", true),
    ("crates/jpdf-cos", true),
    ("crates/jpdf-engine", false),
];

/// The modules that may hold a `Cell` or `RefCell`: `DocState`'s, and `FileBytes`'s pins and
/// recency (ADR 0045 point 8, Enforcement 2). ADR 0046 task 2 adds the value cache's module.
pub const CELL_MODULES: [&str; 2] = [
    "crates/jpdf-syntax/src/doc_state.rs",
    "crates/jpdf-syntax/src/file_bytes.rs",
];

/// Source files larger than this are an error (the largest on main is under 200 KiB).
const MAX_FILE: u64 = 4 << 20;
/// Files read per crate, at most: a module tree that names more is an error.
const MAX_FILES: usize = 512;

/// What a site breaks.
#[derive(Clone, Copy, Debug, PartialEq, Eq, PartialOrd, Ord)]
pub enum Rule {
    /// An arm (of a `match`, `if let` or `while let`) that names `NeedData` and does anything
    /// but return it unchanged.
    NeedDataArm,
    /// A catch-all error arm in a `match` with no earlier arm that returns `NeedData` unchanged.
    CatchAll,
    /// A `Cell` or `RefCell` outside [`CELL_MODULES`].
    Cell,
    /// Code the lint can't read the way it reads arms; never allowed.
    Unreadable,
}

impl Rule {
    pub fn name(self) -> &'static str {
        match self {
            Self::NeedDataArm => "need-data-arm",
            Self::CatchAll => "catch-all",
            Self::Cell => "cell",
            Self::Unreadable => "unreadable",
        }
    }
}

/// One finding: where, in which function (`-` outside any), which rule, and what it saw.
#[derive(Clone, Debug, PartialEq, Eq, PartialOrd, Ord)]
pub struct Site {
    pub file: String,
    pub line: usize,
    pub function: String,
    pub rule: Rule,
    pub what: String,
}

/// Why an entry's sites are not problems.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Why {
    /// Allowed, for this reason (spec item 6).
    Reason(&'static str),
    /// A known finding the open issue `#N` removes; printed on every run (spec item 7).
    Open(u32),
}

/// An allow-list entry: exactly `count` sites of `rule` in `function` of `file`.
#[derive(Clone, Copy, Debug)]
pub struct Entry {
    pub file: &'static str,
    pub function: &'static str,
    pub rule: Rule,
    pub count: usize,
    pub why: Why,
}

/// The allow list and the known findings (spec items 6 and 7).
pub const ENTRIES: [Entry; 8] = [
    Entry {
        file: "crates/jpdf-syntax/src/xref.rs",
        function: "compressed",
        rule: Rule::CatchAll,
        count: 1,
        why: Why::Reason("`u16::try_from`: its error is `TryFromIntError`, not a `SyntaxError`"),
    },
    Entry {
        file: "crates/jpdf-syntax/src/xref.rs",
        function: "read_chain",
        rule: Rule::CatchAll,
        count: 1,
        why: Why::Reason("`usize::try_from` of `/XRefStm`: its error is `TryFromIntError`"),
    },
    Entry {
        file: "crates/jpdf-syntax/src/xref.rs",
        function: "parse_section",
        rule: Rule::CatchAll,
        count: 1,
        why: Why::Reason("`u32::try_from` of an entry's offset: its error is `TryFromIntError`"),
    },
    Entry {
        file: "crates/jpdf-syntax/src/lexer.rs",
        function: "reference_tail",
        rule: Rule::CatchAll,
        count: 1,
        why: Why::Reason(
            "`classify_regular` reads a word already lexed, from memory: it reads no byte of the \
             file, so it can't return `NeedData`",
        ),
    },
    Entry {
        file: "crates/jpdf-engine/src/lib.rs",
        function: "open_bytes",
        rule: Rule::CatchAll,
        count: 1,
        why: Why::Reason(
            "`walk => (first, walk)` keeps the walk's `Result` whole; the `walk?` after the \
             `match` returns its error unchanged",
        ),
    },
    Entry {
        file: "crates/jpdf-syntax/src/xref.rs",
        function: "stopped",
        rule: Rule::NeedDataArm,
        count: 1,
        why: Why::Reason(
            "the restore of ADR 0045 point 4: it puts `DocState` back and returns the `NeedData` \
             unchanged after the `if let`",
        ),
    },
    Entry {
        file: "crates/jpdf-syntax/src/error.rs",
        function: "fmt",
        rule: Rule::NeedDataArm,
        count: 1,
        why: Why::Reason("`Display` of the error itself: it writes the message, handles nothing"),
    },
    Entry {
        file: "crates/jpdf-engine/src/lib.rs",
        function: "from",
        rule: Rule::NeedDataArm,
        count: 1,
        why: Why::Open(1159),
    },
];

/// What one run read and found.
#[derive(Debug, Default)]
pub struct Report {
    pub files: usize,
    /// `match` expressions read (arms checked).
    pub matches: usize,
    pub sites: Vec<Site>,
}

/// What [`judge`] makes of a report: problems fail the run, known findings are printed.
#[derive(Debug, Default, PartialEq, Eq)]
pub struct Verdict {
    pub problems: Vec<String>,
    pub known: Vec<String>,
}

/// Runs the lint in `repo` and prints its findings; exit 0 or 1.
pub fn run(repo: &Path) -> ExitCode {
    let report = match lint(repo, &SCOPE) {
        Ok(r) => r,
        Err(e) => {
            eprintln!("reader-lint: {e}");
            return ExitCode::FAILURE;
        }
    };
    let v = judge(&report, &ENTRIES);
    for k in &v.known {
        eprintln!("reader-lint: known: {k}");
    }
    for p in &v.problems {
        eprintln!("reader-lint: {p}");
    }
    if v.problems.is_empty() {
        eprintln!(
            "reader-lint: ok ({} files, {} matches)",
            report.files, report.matches
        );
        ExitCode::SUCCESS
    } else {
        eprintln!("reader-lint: {} problem(s)", v.problems.len());
        ExitCode::FAILURE
    }
}

/// Holds each site against `entries` (spec items 5 to 7).
pub fn judge(report: &Report, entries: &[Entry]) -> Verdict {
    let mut v = Verdict::default();
    if report.matches == 0 {
        v.problems
            .push("no `match` read: nothing was checked".to_owned());
    }
    let mut covered = BTreeSet::new();
    for e in entries {
        let hits: Vec<&Site> = report
            .sites
            .iter()
            .filter(|s| {
                s.rule != Rule::Unreadable
                    && s.rule == e.rule
                    && s.file == e.file
                    && s.function == e.function
            })
            .collect();
        let key = format!("{} {} {}", e.file, e.function, e.rule.name());
        if hits.len() != e.count {
            v.problems.push(format!(
                "entry `{key}` expects {} site(s), found {}",
                e.count,
                hits.len()
            ));
            continue;
        }
        for s in hits {
            covered.insert(s.clone());
            if let Why::Open(n) = e.why {
                v.known.push(format!("{} (open issue #{n})", show(s)));
            }
        }
    }
    for s in &report.sites {
        if !covered.contains(s) {
            v.problems.push(show(s));
        }
    }
    v
}

fn show(s: &Site) -> String {
    format!(
        "{}:{}: {}: {}: {}",
        s.file,
        s.line,
        s.function,
        s.rule.name(),
        s.what
    )
}

/// Reads each crate of `scope` under `repo` from its `src/lib.rs`, following its non-test
/// `mod` declarations (spec item 1).
pub fn lint(repo: &Path, scope: &[(&str, bool)]) -> Result<Report, String> {
    let mut report = Report::default();
    for (krate, cell_rule) in scope {
        let mut todo = vec![PathBuf::from(format!("{krate}/src/lib.rs"))];
        let mut seen = BTreeSet::new();
        while let Some(rel) = todo.pop() {
            if !seen.insert(rel.clone()) {
                return Err(format!(
                    "{}: named by two `mod` declarations",
                    rel.display()
                ));
            }
            if seen.len() > MAX_FILES {
                return Err(format!("{krate}: more than {MAX_FILES} files"));
            }
            let name = rel.to_string_lossy().into_owned();
            let src = read(&repo.join(&rel)).map_err(|e| format!("{name}: {e}"))?;
            let file = lint_file(&name, &src, *cell_rule).map_err(|e| format!("{name}: {e}"))?;
            report.files += 1;
            report.matches += file.matches;
            report.sites.extend(file.sites);
            for m in file.mods {
                todo.push(resolve(repo, &rel, &m)?);
            }
        }
    }
    report.sites.sort();
    Ok(report)
}

fn read(p: &Path) -> Result<String, String> {
    let meta = fs::symlink_metadata(p).map_err(|e| e.to_string())?;
    if !meta.is_file() {
        return Err("not a regular file".to_owned());
    }
    if meta.len() > MAX_FILE {
        return Err(format!("larger than {MAX_FILE} bytes"));
    }
    fs::read_to_string(p).map_err(|e| e.to_string())
}

/// A `mod NAME;` declaration and its `#[path]`, if any.
#[derive(Debug, PartialEq, Eq)]
pub struct ModDecl {
    pub name: String,
    pub path: Option<String>,
}

/// The file a `mod` declaration of `from` (repo-relative) names: `#[path]` relative to
/// `from`'s directory, else `NAME.rs` or `NAME/mod.rs` in its module directory.
fn resolve(repo: &Path, from: &Path, m: &ModDecl) -> Result<PathBuf, String> {
    let parent = from.parent().unwrap_or(Path::new(""));
    if let Some(p) = &m.path {
        if p.contains("..") || p.starts_with('/') {
            return Err(format!(
                "{}: `#[path = \"{p}\"]` leaves the crate",
                from.display()
            ));
        }
        return Ok(parent.join(p));
    }
    let stem = from.file_stem().and_then(|s| s.to_str()).unwrap_or("");
    let dir = if matches!(stem, "lib" | "main" | "mod") {
        parent.to_path_buf()
    } else {
        parent.join(stem)
    };
    let flat = dir.join(format!("{}.rs", m.name));
    let nested = dir.join(&m.name).join("mod.rs");
    match (repo.join(&flat).exists(), repo.join(&nested).exists()) {
        (true, false) => Ok(flat),
        (false, true) => Ok(nested),
        (true, true) => Err(format!(
            "{}: both {} and {}",
            from.display(),
            flat.display(),
            nested.display()
        )),
        (false, false) => Err(format!(
            "{}: `mod {}` names no file",
            from.display(),
            m.name
        )),
    }
}

/// What one file holds.
#[derive(Debug, Default)]
pub struct FileLint {
    pub matches: usize,
    pub sites: Vec<Site>,
    pub mods: Vec<ModDecl>,
}

/// Lints one file's source; `file` is its repo-relative name.
pub fn lint_file(file: &str, src: &str, cell_rule: bool) -> Result<FileLint, String> {
    let all = lex(src)?;
    let toks = without_tests(&all)?;
    let close = pairs(&toks)?;
    let cx = Cx {
        file,
        toks: &toks,
        close: &close,
        fns: functions(&toks, &close),
    };
    let mut out = FileLint {
        mods: mods(&toks, &close)?,
        ..FileLint::default()
    };
    for i in 0..toks.len() {
        let t = &toks[i];
        if t.word("match") {
            out.matches += 1;
            cx.check_match(i, &mut out.sites);
        } else if t.word("if") || t.word("while") {
            cx.check_let(i, &mut out.sites);
        } else if t.word("include") && toks.get(i + 1).is_some_and(|n| n.is("!")) {
            out.sites
                .push(cx.site(i, Rule::Unreadable, "an `include!` the lint doesn't follow"));
        } else if cell_rule
            && (t.word("Cell") || t.word("RefCell"))
            && !CELL_MODULES.contains(&file)
        {
            let what = format!(
                "`{}` outside `DocState`'s and `FileBytes`'s modules",
                t.text
            );
            out.sites.push(cx.site(i, Rule::Cell, &what));
        }
    }
    Ok(out)
}

/// `toks` without each `#[cfg(test)]` item (spec item 1): the attribute, the attributes after
/// it, and the item up to its first `;` or `,`, the end of its first `{}` group, or the end of
/// the group it is in, whichever comes first. An item cut short is linted on (more, never
/// less); `cfg(test)` written any other way is not test code.
fn without_tests(toks: &[Tok]) -> Result<Vec<Tok>, String> {
    let close = pairs(toks)?;
    let mut out = Vec::with_capacity(toks.len());
    let mut i = 0;
    while i < toks.len() {
        if !cfg_test(toks, i) {
            out.push(toks[i].clone());
            i += 1;
            continue;
        }
        let mut j = i;
        while toks.get(j).is_some_and(|t| t.is("#")) && toks.get(j + 1).is_some_and(|t| t.is("[")) {
            j = close[j + 1] + 1;
        }
        i = item_end(toks, &close, j);
    }
    Ok(out)
}

/// Whether `#[cfg(test)]` starts at `i`.
fn cfg_test(toks: &[Tok], i: usize) -> bool {
    let want = ["#", "[", "cfg", "(", "test", ")", "]"];
    want.iter().enumerate().all(|(k, w)| {
        toks.get(i + k)
            .is_some_and(|t| t.text == *w && t.kind != Kind::Str)
    })
}

/// Where the item starting at `j` ends (exclusive), as [`without_tests`] says.
fn item_end(toks: &[Tok], close: &[usize], j: usize) -> usize {
    let mut k = j;
    while let Some(t) = toks.get(k) {
        if t.is("{") {
            return close[k] + 1;
        }
        if opens(t) {
            k = close[k] + 1;
            continue;
        }
        if closes(t) {
            return k;
        }
        if t.is(";") || t.is(",") {
            return k + 1;
        }
        k += 1;
    }
    k
}

/// Each `fn NAME` with a body: the body's opening and closing indexes, and the name.
fn functions(toks: &[Tok], close: &[usize]) -> Vec<(usize, usize, String)> {
    let mut out = Vec::new();
    for i in 0..toks.len() {
        let named = toks[i].word("fn") && toks.get(i + 1).is_some_and(|t| t.kind == Kind::Ident);
        if !named {
            continue;
        }
        let mut k = i + 2;
        while let Some(t) = toks.get(k) {
            if t.is("{") {
                out.push((k, close[k], toks[i + 1].text.clone()));
                break;
            }
            if t.is(";") || closes(t) {
                break;
            }
            k = if opens(t) { close[k] + 1 } else { k + 1 };
        }
    }
    out
}

/// The non-test `mod NAME;` declarations of a file, each with its `#[path]`. One inside a
/// block (an inline module's) is an error: the lint reads only a file's own level.
fn mods(toks: &[Tok], close: &[usize]) -> Result<Vec<ModDecl>, String> {
    let mut open_of = vec![usize::MAX; toks.len()];
    for (o, c) in close.iter().enumerate() {
        if *c != usize::MAX {
            open_of[*c] = o;
        }
    }
    let mut out = Vec::new();
    let mut depth = 0usize;
    for (i, t) in toks.iter().enumerate() {
        if opens(t) {
            depth += 1;
        } else if closes(t) {
            depth = depth.saturating_sub(1);
        }
        let decl = t.word("mod")
            && toks.get(i + 1).is_some_and(|n| n.kind == Kind::Ident)
            && toks.get(i + 2).is_some_and(|s| s.is(";"));
        if !decl {
            continue;
        }
        if depth > 0 {
            return Err(format!(
                "line {}: a `mod` declaration inside a block",
                t.line
            ));
        }
        out.push(ModDecl {
            name: toks[i + 1].text.clone(),
            path: path_attr(toks, &open_of, i),
        });
    }
    Ok(out)
}

/// The `#[path = "…"]` among the attributes before the `mod` at `i` (past its visibility).
fn path_attr(toks: &[Tok], open_of: &[usize], i: usize) -> Option<String> {
    let mut j = i;
    if j > 0 && toks[j - 1].is(")") && open_of[j - 1] > 0 && toks[open_of[j - 1] - 1].word("pub") {
        j = open_of[j - 1] - 1;
    } else if j > 0 && toks[j - 1].word("pub") {
        j -= 1;
    }
    let mut found = None;
    while j > 1 && toks[j - 1].is("]") {
        let o = open_of[j - 1];
        if o == usize::MAX || o == 0 || !toks[o - 1].is("#") {
            break;
        }
        let a = &toks[o + 1..j - 1];
        if a.len() == 3 && a[0].word("path") && a[1].is("=") && a[2].kind == Kind::Str {
            found = Some(a[2].text.clone());
        }
        j = o - 1;
    }
    found
}

/// One arm: its pattern, guard and body, as index ranges.
#[derive(Debug)]
struct Arm {
    pat: (usize, usize),
    guard: bool,
    body: (usize, usize),
}

/// How an unchanged return may be written (spec item 3).
#[derive(Clone, Copy, PartialEq, Eq)]
enum Ret {
    /// `Err(b)` or `Err(b.into())`: `b` is the error inside an `Err` pattern.
    Err,
    /// Those, or `b` or `b.into()`: `b` binds the error itself.
    Error,
    /// `b`, `b?`, `Some(b?)` or `Ok(b?)`: `b` binds the whole `Result`.
    Whole,
}

/// A file's filtered tokens and what is known about them.
struct Cx<'a> {
    file: &'a str,
    toks: &'a [Tok],
    close: &'a [usize],
    fns: Vec<(usize, usize, String)>,
}

impl Cx<'_> {
    fn site(&self, i: usize, rule: Rule, what: &str) -> Site {
        let function = self
            .fns
            .iter()
            .filter(|(o, c, _)| *o < i && i < *c)
            .max_by_key(|(o, _, _)| *o)
            .map_or("-", |(_, _, n)| n.as_str());
        Site {
            file: self.file.to_owned(),
            line: self.toks[i].line,
            function: function.to_owned(),
            rule,
            what: what.to_owned(),
        }
    }

    /// The first `{` at this level from `k` up to `end`, skipping `(…)` and `[…]` groups.
    fn brace(&self, mut k: usize, end: usize) -> Option<usize> {
        while k < end {
            let t = &self.toks[k];
            if t.is("{") {
                return Some(k);
            }
            if closes(t) || t.is(";") {
                return None;
            }
            k = if opens(t) { self.close[k] + 1 } else { k + 1 };
        }
        None
    }

    fn names(&self, (a, b): (usize, usize), w: &str) -> bool {
        self.toks[a..b].iter().any(|t| t.word(w))
    }

    fn check_match(&self, i: usize, sites: &mut Vec<Site>) {
        let n = self.toks.len();
        let Some(open) = self.brace(i + 1, n) else {
            sites.push(self.site(i, Rule::Unreadable, "a `match` with no arms block"));
            return;
        };
        let blocky = [
            "if", "match", "loop", "while", "for", "async", "const", "else",
        ];
        let mut k = i + 1;
        let mut odd = open == i + 1;
        while k < open {
            let t = &self.toks[k];
            odd |= t.kind == Kind::Life || blocky.iter().any(|w| t.word(w));
            k = if opens(t) { self.close[k] + 1 } else { k + 1 };
        }
        if odd {
            let what = "a `match` whose scrutinee the lint can't delimit";
            sites.push(self.site(i, Rule::Unreadable, what));
            return;
        }
        let arms = match self.arms(open, self.close[open]) {
            Ok(a) => a,
            Err(e) => {
                sites.push(self.site(i, Rule::Unreadable, &e));
                return;
            }
        };
        let result = arms.iter().any(|a| {
            let t = &self.toks[a.pat.0];
            t.word("Ok") || t.word("Err")
        });
        let error = arms.iter().any(|a| {
            let t = &self.toks[a.pat.0..a.pat.1];
            t.len() > 1 && (t[0].word("SyntaxError") || t[0].word("CosError")) && t[1].is("::")
        });
        let mut handled = false;
        for a in &arms {
            if self.names(a.pat, "NeedData") {
                let ok = self
                    .binding(a.pat)
                    .is_some_and(|(b, ret)| self.unchanged(a.body, &b, ret));
                if ok {
                    handled |= !a.guard;
                } else {
                    let what = "an arm naming `NeedData` that doesn't return it unchanged";
                    sites.push(self.site(a.pat.0, Rule::NeedDataArm, what));
                }
                continue;
            }
            if handled {
                continue;
            }
            if let Some(what) = self.catch_all(a, result, error) {
                sites.push(self.site(a.pat.0, Rule::CatchAll, &what));
            }
        }
    }

    /// Why arm `a` is a catch-all error arm that doesn't return the error unchanged, if it is.
    fn catch_all(&self, a: &Arm, result: bool, error: bool) -> Option<String> {
        let (p0, p1) = a.pat;
        let pat = &self.toks[p0..p1];
        for k in p0..p1 {
            let is_err =
                self.toks[k].word("Err") && self.toks.get(k + 1).is_some_and(|t| t.is("("));
            if !is_err {
                continue;
            }
            let c = self.close[k + 1];
            let Some(b) = wildcard(&self.toks[k + 2..c]) else {
                continue;
            };
            let top = k == p0 && c + 1 == p1;
            if top && !b.is_empty() && self.unchanged(a.body, &b, Ret::Err) {
                return None;
            }
            return Some(format!(
                "a catch-all `Err({})` arm with no earlier arm returning `NeedData` unchanged",
                self.toks[k + 2..c]
                    .iter()
                    .map(|t| t.text.as_str())
                    .collect::<Vec<_>>()
                    .join(" ")
            ));
        }
        if !(result || error) {
            return None;
        }
        let b = wildcard(pat)?;
        let ret = if result { Ret::Whole } else { Ret::Error };
        if !b.is_empty() && self.unchanged(a.body, &b, ret) {
            return None;
        }
        Some(format!(
            "a catch-all `{}` arm over a {} with no earlier arm returning `NeedData` unchanged",
            pat.iter()
                .map(|t| t.text.as_str())
                .collect::<Vec<_>>()
                .join(" "),
            if result {
                "`Result`"
            } else {
                "`SyntaxError` or `CosError`"
            }
        ))
    }

    /// The arms of the block `open..close`.
    fn arms(&self, open: usize, close: usize) -> Result<Vec<Arm>, String> {
        let t = self.toks;
        let mut out = Vec::new();
        let mut pos = open + 1;
        loop {
            while pos < close && t[pos].is("#") && t.get(pos + 1).is_some_and(|x| x.is("[")) {
                pos = self.close[pos + 1] + 1;
            }
            if pos >= close {
                return Ok(out);
            }
            let mut k = pos;
            let mut guard = None;
            while k < close && !t[k].is("=>") {
                if guard.is_none() && t[k].word("if") {
                    guard = Some(k);
                }
                k = if opens(&t[k]) {
                    self.close[k] + 1
                } else {
                    k + 1
                };
            }
            let pat_end = guard.unwrap_or(k);
            if k >= close || pat_end == pos {
                return Err("a `match` arm the lint can't read".to_owned());
            }
            let s = k + 1;
            let e = self.body_end(s, close)?;
            out.push(Arm {
                pat: (pos, pat_end),
                guard: guard.is_some(),
                body: (s, e),
            });
            pos = if e < close && t[e].is(",") { e + 1 } else { e };
        }
    }

    /// Where the arm body starting at `s` ends (exclusive, before its `,`).
    fn body_end(&self, s: usize, close: usize) -> Result<usize, String> {
        let t = self.toks;
        let bad = || Err("a `match` arm body the lint can't read".to_owned());
        if s >= close {
            return bad();
        }
        let block_end = if t[s].is("{") {
            Some(self.close[s] + 1)
        } else if t[s].word("if") {
            let mut k = s;
            loop {
                let Some(o) = self.brace(k + 1, close) else {
                    return bad();
                };
                k = self.close[o] + 1;
                if k < close && t[k].word("else") {
                    if t.get(k + 1).is_some_and(|x| x.word("if")) {
                        k += 1;
                        continue;
                    }
                    if t.get(k + 1).is_some_and(|x| x.is("{")) {
                        k = self.close[k + 1] + 1;
                    } else {
                        return bad();
                    }
                }
                break Some(k);
            }
        } else if ["match", "loop", "while", "for"]
            .iter()
            .any(|w| t[s].word(w))
        {
            match self.brace(s + 1, close) {
                Some(o) => Some(self.close[o] + 1),
                None => return bad(),
            }
        } else {
            None
        };
        if let Some(e) = block_end {
            if e < close && (t[e].is(".") || t[e].is("?")) {
                return bad();
            }
            return Ok(e);
        }
        let mut k = s;
        while k < close && !t[k].is(",") {
            k = if opens(&t[k]) {
                self.close[k] + 1
            } else {
                k + 1
            };
        }
        Ok(k)
    }

    /// The binding of the whole error in a pattern naming `NeedData`: `b @ …` (the error) or
    /// `Err(b @ …)` spanning the pattern.
    fn binding(&self, (a, b): (usize, usize)) -> Option<(String, Ret)> {
        let t = &self.toks[a..b];
        if t.len() > 2 && is_binding(&t[0]) && t[1].is("@") {
            return Some((t[0].text.clone(), Ret::Error));
        }
        let spans = t.len() > 4 && t[0].word("Err") && t[1].is("(") && self.close[a + 1] + 1 == b;
        if spans && is_binding(&t[2]) && t[3].is("@") {
            return Some((t[2].text.clone(), Ret::Err));
        }
        None
    }

    /// Whether the body `a..b` returns `name` unchanged, as `ret` allows (spec item 3).
    fn unchanged(&self, (mut a, mut b): (usize, usize), name: &str, ret: Ret) -> bool {
        let t = self.toks;
        if b > a && t[a].is("{") && self.close[a] + 1 == b {
            a += 1;
            b -= 1;
        }
        let returned = a < b && t[a].word("return");
        if returned {
            a += 1;
            if b > a && t[b - 1].is(";") {
                b -= 1;
            }
        }
        let got: Vec<&str> = t[a..b].iter().map(|x| x.text.as_str()).collect();
        let err = [
            vec!["Err", "(", name, ")"],
            vec!["Err", "(", name, ".", "into", "(", ")", ")"],
        ];
        let bare = [vec![name], vec![name, ".", "into", "(", ")"]];
        match ret {
            Ret::Err => err.contains(&got),
            Ret::Error => err.contains(&got) || bare.contains(&got),
            Ret::Whole => [
                vec![name],
                vec![name, "?"],
                vec!["Some", "(", name, "?", ")"],
                vec!["Ok", "(", name, "?", ")"],
            ]
            .contains(&got),
        }
    }

    /// Rule 1 for `if let` and `while let` (and each `let` of a chain): a pattern naming
    /// `NeedData` needs a binding whose block returns it unchanged.
    fn check_let(&self, i: usize, sites: &mut Vec<Site>) {
        if !self.toks.get(i + 1).is_some_and(|t| t.word("let")) {
            return;
        }
        let Some(open) = self.brace(i + 1, self.toks.len()) else {
            sites.push(self.site(i, Rule::Unreadable, "an `if let` with no block"));
            return;
        };
        let mut k = i + 1;
        while k < open {
            if !self.toks[k].word("let") {
                k = if opens(&self.toks[k]) {
                    self.close[k] + 1
                } else {
                    k + 1
                };
                continue;
            }
            let mut e = k + 1;
            while e < open && !self.toks[e].is("=") {
                e = if opens(&self.toks[e]) {
                    self.close[e] + 1
                } else {
                    e + 1
                };
            }
            if e >= open {
                sites.push(self.site(k, Rule::Unreadable, "a `let` pattern with no `=`"));
                return;
            }
            let pat = (k + 1, e);
            if self.names(pat, "NeedData") {
                let body = (open, self.close[open] + 1);
                let ok = self
                    .binding(pat)
                    .is_some_and(|(b, ret)| self.unchanged(body, &b, ret));
                if !ok {
                    let what = "an `if let` naming `NeedData` that doesn't return it unchanged";
                    sites.push(self.site(k, Rule::NeedDataArm, what));
                }
            }
            k = e + 1;
        }
    }
}

/// Whether `t` is a binding name: a lowercase or `_`-led identifier other than `_` itself
/// and the pattern keywords.
fn is_binding(t: &Tok) -> bool {
    t.kind == Kind::Ident
        && t.text != "_"
        && !matches!(t.text.as_str(), "mut" | "ref" | "true" | "false" | "self")
        && t.text.starts_with(|c: char| c.is_lowercase() || c == '_')
}

/// When `inner` matches anything (`_`, `..`, `b`, `mut b`, `ref b`, `ref mut b`, `b @ _`):
/// the binding's name, or an empty string when there is none.
fn wildcard(inner: &[Tok]) -> Option<String> {
    let words: Vec<&str> = inner.iter().map(|t| t.text.as_str()).collect();
    match words.as_slice() {
        ["_"] | [".."] => Some(String::new()),
        [_] | ["mut", _] | ["ref", _] | ["ref", "mut", _] => {
            let last = inner.last()?;
            is_binding(last).then(|| last.text.clone())
        }
        [_, "@", "_"] if is_binding(&inner[0]) => Some(inner[0].text.clone()),
        _ => None,
    }
}
