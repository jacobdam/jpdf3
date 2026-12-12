//! `cargo xtask reader-lint` (specs/tooling/reader-lint.md; ADR 0045 Enforcement 2,
//! docs/PRINCIPLES.md P30), also a step of `cargo xtask ci linux`: in the non-test code of
//! `jpdf-syntax`, `jpdf-cos` and `jpdf-engine`, an arm that names `NeedData` and does anything
//! but return it unchanged, a catch-all error arm with no earlier arm that returns `NeedData`
//! unchanged, and (in `jpdf-syntax` and `jpdf-cos`) a `Cell` or `RefCell` outside `DocState`'s
//! and `FileBytes`'s modules. Read-only.

mod lex;
#[cfg(test)]
mod tests;

use std::collections::BTreeSet;
use std::fs;
use std::path::{Path, PathBuf};
use std::process::ExitCode;

use lex::{Kind, Tok, Toks, lex};

/// The crates the lint reads, and whether the `cell` rule applies (spec items 1 and 5).
pub const SCOPE: [(&str, bool); 3] = [
    ("crates/jpdf-syntax", true),
    ("crates/jpdf-cos", true),
    ("crates/jpdf-engine", false),
];

/// The modules that may hold a `Cell` or `RefCell` (spec item 5).
pub const CELL_MODULES: [&str; 3] = [
    "crates/jpdf-syntax/src/doc_state.rs",
    "crates/jpdf-syntax/src/file_bytes.rs",
    "crates/jpdf-syntax/src/value_cache.rs",
];

/// Larger source files are an error (the largest on main is under 200 KiB).
const MAX_FILE: u64 = 4 << 20;
/// Files read per crate, at most.
const MAX_FILES: usize = 512;

/// What a site breaks.
#[derive(Clone, Copy, Debug, PartialEq, Eq, PartialOrd, Ord)]
pub enum Rule {
    /// Spec item 2.
    NeedDataArm,
    /// Spec item 4.
    CatchAll,
    /// Spec item 5.
    Cell,
    /// Code the lint can't read as it reads arms (spec, Errors); never allowed.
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
}

/// An entry: exactly `count` sites of `rule` in `function` of `file`.
#[derive(Clone, Copy, Debug)]
pub struct Entry {
    pub file: &'static str,
    pub function: &'static str,
    pub rule: Rule,
    pub count: usize,
    pub why: Why,
}

const fn entry(file: &'static str, function: &'static str, rule: Rule, why: Why) -> Entry {
    Entry {
        file,
        function,
        rule,
        count: 1,
        why,
    }
}

const XREF: &str = "crates/jpdf-syntax/src/xref.rs";
const TRY_FROM: Why = Why::Reason("a `try_from`, whose error is `TryFromIntError`");
const ENGINE: &str = "crates/jpdf-engine/src/lib.rs";
const SCAN: &str = "crates/jpdf-syntax/src/scan.rs";
/// A `ReadFailure` carries the error with the store to the engine's supply loop, which takes
/// `NeedData` out of it (ADR 0045 point 11; `From<ReadFailure> for Stop`).
const TO_LOOP: Why = Why::Reason("`Err(e)` goes on unchanged in a `ReadFailure` with the store");

/// The allow list (spec items 6 and 7).
pub const ENTRIES: [Entry; 19] = [
    entry(XREF, "compressed", Rule::CatchAll, TRY_FROM),
    entry(XREF, "read_chain", Rule::CatchAll, TRY_FROM),
    entry(XREF, "parse_section", Rule::CatchAll, TRY_FROM),
    entry(
        "crates/jpdf-syntax/src/lexer.rs",
        "reference_tail",
        Rule::CatchAll,
        Why::Reason("`classify_regular` reads a lexed word from memory, no byte of the file"),
    ),
    entry(
        XREF,
        "stopped",
        Rule::NeedDataArm,
        Why::Reason("ADR 0045 point 4's restore; it returns the `NeedData` unchanged after it"),
    ),
    entry(
        "crates/jpdf-syntax/src/error.rs",
        "fmt",
        Rule::NeedDataArm,
        Why::Reason("`Display` of the error itself: it writes the message, handles nothing"),
    ),
    entry(XREF, "read", Rule::CatchAll, TO_LOOP),
    entry(XREF, "rebuilt_by_scan", Rule::CatchAll, TO_LOOP),
    entry(
        XREF,
        "rebuild",
        Rule::CatchAll,
        Why::Reason("`Err(bytes)` holds the store when the scan finds no root, not an error"),
    ),
    entry(
        ENGINE,
        "fmt",
        Rule::NeedDataArm,
        Why::Reason("`Display` of `EngineError`: it writes the message, handles nothing"),
    ),
    Entry {
        count: 2,
        ..entry(
            ENGINE,
            "from",
            Rule::NeedDataArm,
            Why::Reason(
                "the supply loop's conversions: `NeedData` becomes `EngineError::NeedData` and \
                 `Stop::NeedData` with the same chunks",
            ),
        )
    },
    entry(
        ENGINE,
        "from",
        Rule::CatchAll,
        Why::Reason("`From<ReadFailure> for Stop`: the arm before it takes every `NeedData`"),
    ),
    entry(
        ENGINE,
        "walk",
        Rule::NeedDataArm,
        Why::Reason(
            "the supply loop: the walk's `NeedData` becomes `Stop::NeedData` with the store",
        ),
    ),
    entry(
        ENGINE,
        "walk",
        Rule::CatchAll,
        Why::Reason("`walk => Ok((xref, walk))`: the arm before it takes every `NeedData`"),
    ),
    entry(
        ENGINE,
        "run",
        Rule::NeedDataArm,
        Why::Reason(
            "the supply loop itself (`Opening::run`): `Stop::NeedData` asks for the chunks",
        ),
    ),
    entry(
        ENGINE,
        "run_once",
        Rule::NeedDataArm,
        Why::Reason("the supply loop's one run: `Step::NeedData` becomes `EngineError::NeedData`"),
    ),
    Entry {
        count: 2,
        ..entry(
            ENGINE,
            "open_store",
            Rule::CatchAll,
            Why::Reason(
                "`Err(_)` holds the store when the scan finds no root, not an error; \
                 `walk => (first, walk)` keeps a walk whose `NeedData` `walk` took out",
            ),
        )
    },
    entry(
        SCAN,
        "scan",
        Rule::NeedDataArm,
        Why::Reason(
            "ADR 0045 point 8's scan batch: the `NeedData` goes on naming every chunk it named \
             and the chunks not held forward from its read",
        ),
    ),
    entry(
        SCAN,
        "scan",
        Rule::CatchAll,
        Why::Reason("`Err(e)` after the arm that takes every `NeedData` (the batch)"),
    ),
];

/// What one run read and found.
#[derive(Debug, Default)]
pub struct Report {
    pub files: usize,
    /// `match` expressions read.
    pub matches: usize,
    pub sites: Vec<Site>,
}

/// What [`judge`] makes of a report: problems fail the run.
#[derive(Debug, Default, PartialEq, Eq)]
pub struct Verdict {
    pub problems: Vec<String>,
}

/// Runs the lint in `repo` and prints its findings (spec item 8); exit 0 or 1.
pub fn run(repo: &Path) -> ExitCode {
    let report = match lint(repo, &SCOPE) {
        Ok(r) => r,
        Err(e) => {
            eprintln!("reader-lint: {e}");
            return ExitCode::FAILURE;
        }
    };
    let v = judge(&report, &ENTRIES);
    for p in &v.problems {
        eprintln!("reader-lint: {p}");
    }
    if v.problems.is_empty() {
        let (f, m) = (report.files, report.matches);
        eprintln!("reader-lint: ok ({f} files, {m} matches)");
        ExitCode::SUCCESS
    } else {
        eprintln!("reader-lint: {} problem(s)", v.problems.len());
        ExitCode::FAILURE
    }
}

/// Holds each site against `entries` (spec items 6 and 7).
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
            .filter(|s| s.rule != Rule::Unreadable)
            .filter(|s| s.rule == e.rule && s.file == e.file && s.function == e.function)
            .collect();
        if hits.len() != e.count {
            let (f, n, r) = (e.file, e.function, e.rule.name());
            let (want, got, Why::Reason(why)) = (e.count, hits.len(), e.why);
            v.problems.push(format!(
                "entry `{f} {n} {r}` ({why}) expects {want} site(s), found {got}"
            ));
            continue;
        }
        covered.extend(hits);
    }
    let open = report.sites.iter().filter(|s| !covered.contains(s));
    v.problems.extend(open.map(show));
    v
}

fn show(s: &Site) -> String {
    let (f, l, n, r) = (&s.file, s.line, &s.function, s.rule.name());
    format!("{f}:{l}: {n}: {r}: {}", s.what)
}

/// Reads each crate of `scope` under `repo` from its `src/lib.rs`, following its non-test
/// `mod` declarations (spec item 1).
pub fn lint(repo: &Path, scope: &[(&str, bool)]) -> Result<Report, String> {
    lint_capped(repo, scope, MAX_FILE, MAX_FILES)
}

/// [`lint`] with the file-size and file-count caps given (the tests use small ones).
fn lint_capped(
    repo: &Path,
    scope: &[(&str, bool)],
    max_file: u64,
    max_files: usize,
) -> Result<Report, String> {
    let root = fs::canonicalize(repo).map_err(|e| format!("{}: {e}", repo.display()))?;
    let mut report = Report::default();
    for (krate, cell_rule) in scope {
        let mut todo = vec![PathBuf::from(format!("{krate}/src/lib.rs"))];
        let mut seen = BTreeSet::new();
        while let Some(rel) = todo.pop() {
            let name = rel.to_string_lossy().into_owned();
            if !seen.insert(rel.clone()) {
                return Err(format!("{name}: named by two `mod` declarations"));
            }
            if seen.len() > max_files {
                return Err(format!("{krate}: more than {max_files} files"));
            }
            let src = read(&root, &rel, max_file).map_err(|e| format!("{name}: {e}"))?;
            let file = lint_file(&name, &src, *cell_rule).map_err(|e| format!("{name}: {e}"))?;
            report.files = report.files.saturating_add(1);
            report.matches = report.matches.saturating_add(file.matches);
            report.sites.extend(file.sites);
            for m in file.mods {
                todo.push(resolve(repo, &rel, &m).map_err(|e| format!("{name}: {e}"))?);
            }
        }
    }
    report.sites.sort();
    Ok(report)
}

/// The file `rel` under `root` (canonical): a regular file, not a symlink, whose real path
/// stays under `root` (no symlinked directory on the way), of at most `max_file` bytes.
fn read(root: &Path, rel: &Path, max_file: u64) -> Result<String, String> {
    let p = root.join(rel);
    let meta = fs::symlink_metadata(&p).map_err(|e| e.to_string())?;
    let real = fs::canonicalize(&p).map_err(|e| e.to_string())?;
    if !meta.is_file() || real != p {
        return Err("not a regular file, or a symlink on its path".to_owned());
    }
    if meta.len() > max_file {
        return Err(format!("larger than {max_file} bytes"));
    }
    fs::read_to_string(p).map_err(|e| e.to_string())
}

/// A `mod NAME;` declaration and its `#[path]`, if any.
#[derive(Debug, PartialEq, Eq)]
pub struct ModDecl {
    pub name: String,
    pub path: Option<String>,
}

/// The file a `mod` of `from` names: its `#[path]` relative to `from`'s directory, else
/// `NAME.rs` or `NAME/mod.rs` in `from`'s module directory.
fn resolve(repo: &Path, from: &Path, m: &ModDecl) -> Result<PathBuf, String> {
    let parent = from.parent().unwrap_or(Path::new(""));
    if let Some(p) = &m.path {
        if p.contains("..") || p.starts_with('/') {
            return Err(format!("`#[path = \"{p}\"]` leaves the crate"));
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
        (true, true) => Err(format!("`mod {}` names two files", m.name)),
        (false, false) => Err(format!("`mod {}` names no file", m.name)),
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
    let toks = Toks::new(without_tests(&lex(src)?))?;
    let cx = Cx {
        file,
        fns: functions(&toks),
        t: &toks,
    };
    let mut out = FileLint {
        mods: mods(&toks)?,
        ..FileLint::default()
    };
    // Every `match` first, so the `if` of each guard it read is known below.
    let mut guards = BTreeSet::new();
    for i in 0..toks.len() {
        if toks.t(i).word("match") {
            out.matches = out.matches.saturating_add(1);
            cx.check_match(i, &mut out.sites, &mut guards);
        }
    }
    for i in 0..toks.len() {
        let t = toks.t(i);
        if (t.word("if") || t.word("while")) && !guards.contains(&i) {
            cx.check_let(i, &mut out.sites);
        } else if t.word("include") && toks.t(i.saturating_add(1)).is("!") {
            let what = "an `include!` the lint doesn't follow";
            out.sites.push(cx.site(i, Rule::Unreadable, what));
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

/// The tokens without each `#[cfg(test)]` item (spec item 1): the attribute, the attributes
/// after it, and the item up to its first `;` or `,`, the end of its first `{}` group, or the
/// end of the group it is in, whichever comes first.
fn without_tests(toks: &Toks) -> Vec<Tok> {
    let test = ["#", "[", "cfg", "(", "test", ")", "]"];
    let mut out = Vec::with_capacity(toks.len());
    let mut i = 0;
    while i < toks.len() {
        let at = |k: usize| toks.t(i.saturating_add(k));
        let cfg_test = test
            .iter()
            .enumerate()
            .all(|(k, w)| at(k).text == *w && at(k).kind != Kind::Str);
        if !cfg_test {
            out.push(toks.t(i).clone());
            i = i.saturating_add(1);
            continue;
        }
        let mut j = i;
        while toks.t(j).is("#") && toks.t(j.saturating_add(1)).is("[") {
            j = toks.skip(j.saturating_add(1));
        }
        i = item_end(toks, j);
    }
    out
}

/// Where the item starting at `j` ends (exclusive), as [`without_tests`] says.
fn item_end(toks: &Toks, mut k: usize) -> usize {
    while k < toks.len() {
        let t = toks.t(k);
        if t.is("{") {
            return toks.skip(k);
        } else if t.closes() {
            return k;
        } else if t.is(";") || t.is(",") {
            return k.saturating_add(1);
        }
        k = toks.skip(k);
    }
    k
}

/// Each `fn NAME` with a body: the body's opening and closing indexes, and the name.
fn functions(toks: &Toks) -> Vec<(usize, usize, String)> {
    let mut out = Vec::new();
    for i in 0..toks.len() {
        let name = toks.t(i.saturating_add(1));
        if !toks.t(i).word("fn") || name.kind != Kind::Ident {
            continue;
        }
        let mut k = i.saturating_add(2);
        while k < toks.len() && !toks.t(k).is(";") && !toks.t(k).closes() {
            if toks.t(k).is("{") {
                out.push((k, toks.pair(k), name.text.clone()));
                break;
            }
            k = toks.skip(k);
        }
    }
    out
}

/// The non-test `mod NAME;` declarations of a file, each with its `#[path]`. One inside a
/// block (an inline module's) is an error: the lint reads only a file's own level.
fn mods(toks: &Toks) -> Result<Vec<ModDecl>, String> {
    let mut out = Vec::new();
    let mut depth = 0usize;
    for i in 0..toks.len() {
        let t = toks.t(i);
        if t.opens() {
            depth = depth.saturating_add(1);
        } else if t.closes() {
            depth = depth.saturating_sub(1);
        }
        let name = toks.t(i.saturating_add(1));
        if !t.word("mod") || name.kind != Kind::Ident || !toks.t(i.saturating_add(2)).is(";") {
            continue;
        }
        if depth > 0 {
            return Err(format!(
                "line {}: a `mod` declaration inside a block",
                t.line
            ));
        }
        out.push(ModDecl {
            name: name.text.clone(),
            path: path_attr(toks, i),
        });
    }
    Ok(out)
}

/// The `#[path = "…"]` among the attributes before the `mod` at `i` (past its visibility).
fn path_attr(toks: &Toks, i: usize) -> Option<String> {
    let before = |j: usize| toks.t(j.wrapping_sub(1));
    let mut j = i;
    if before(j).is(")") && before(toks.pair(j.wrapping_sub(1))).word("pub") {
        j = toks.pair(j.wrapping_sub(1)).wrapping_sub(1);
    } else if before(j).word("pub") {
        j = j.wrapping_sub(1);
    }
    let mut found = None;
    while before(j).is("]") && before(toks.pair(j.wrapping_sub(1))).is("#") {
        let open = toks.pair(j.wrapping_sub(1));
        if let [p, eq, s] = toks.s(open.saturating_add(1), j.wrapping_sub(1))
            && p.word("path")
            && eq.is("=")
            && s.kind == Kind::Str
        {
            found = Some(s.text.clone());
        }
        j = open.wrapping_sub(1);
    }
    found
}

/// One arm: its pattern and body as index ranges, and whether it has a guard.
#[derive(Debug)]
struct Arm {
    pat: (usize, usize),
    /// The guard's `if` and the arm's `=>`, when it has a guard.
    guard: Option<(usize, usize)>,
    body: (usize, usize),
}

/// How an unchanged return may be written (spec items 3 and 4).
#[derive(Clone, Copy, PartialEq, Eq)]
enum Ret {
    /// `Err(b)` or `Err(b.into())`: `b` is the error inside an `Err` pattern.
    Err,
    /// Those, or `b` or `b.into()`: `b` binds the error itself.
    Error,
    /// `b`, `b?`, `Some(b?)` or `Ok(b?)`: `b` binds the whole `Result`.
    Whole,
}

/// A file's tokens and its functions.
struct Cx<'a> {
    file: &'a str,
    t: &'a Toks,
    fns: Vec<(usize, usize, String)>,
}

impl Cx<'_> {
    fn site(&self, i: usize, rule: Rule, what: &str) -> Site {
        let inner = self.fns.iter().filter(|(o, c, _)| *o < i && i < *c);
        let function = inner
            .max_by_key(|(o, _, _)| *o)
            .map_or("-", |f| f.2.as_str());
        Site {
            file: self.file.to_owned(),
            line: self.t.t(i).line,
            function: function.to_owned(),
            rule,
            what: what.to_owned(),
        }
    }

    /// The first `{` at this level from `k` before `end`, skipping `(…)` and `[…]` groups.
    fn brace(&self, mut k: usize, end: usize) -> Option<usize> {
        while k < end {
            let t = self.t.t(k);
            if t.is("{") {
                return Some(k);
            } else if t.closes() || t.is(";") {
                return None;
            }
            k = self.t.skip(k);
        }
        None
    }

    fn texts(&self, (a, b): (usize, usize)) -> Vec<&str> {
        self.t.s(a, b).iter().map(|x| x.text.as_str()).collect()
    }

    fn names_need_data(&self, (a, b): (usize, usize)) -> bool {
        self.t.s(a, b).iter().any(|x| x.word("NeedData"))
    }

    fn check_match(&self, i: usize, sites: &mut Vec<Site>, guards: &mut BTreeSet<usize>) {
        let after = i.saturating_add(1);
        let Some(open) = self.brace(after, self.t.len()) else {
            return sites.push(self.site(i, Rule::Unreadable, "a `match` with no arms block"));
        };
        let blocky = [
            "if", "match", "loop", "while", "for", "async", "const", "else",
        ];
        let mut odd = open == after;
        let mut k = after;
        while k < open {
            let t = self.t.t(k);
            odd |= t.kind == Kind::Life || blocky.iter().any(|w| t.word(w));
            k = self.t.skip(k);
        }
        if odd {
            let what = "a `match` whose scrutinee the lint can't delimit";
            return sites.push(self.site(i, Rule::Unreadable, what));
        }
        let arms = match self.arms(open, self.t.pair(open)) {
            Ok(a) => a,
            Err(e) => return sites.push(self.site(i, Rule::Unreadable, e)),
        };
        let starts = |a: &Arm, w: &[&str]| w.iter().any(|w| self.t.t(a.pat.0).word(w));
        let result = arms.iter().any(|a| starts(a, &["Ok", "Err"]));
        let error = arms.iter().any(|a| {
            starts(a, &["SyntaxError", "CosError"]) && self.t.t(a.pat.0.saturating_add(1)).is("::")
        });
        let mut handled = false;
        for a in &arms {
            // A guard's `let`s are read here, with the arm's body as theirs (spec item 2).
            if let Some((g, arrow)) = a.guard {
                guards.insert(g);
                self.lets((g.saturating_add(1), arrow), a.body, sites);
            }
            if self.names_need_data(a.pat) {
                let ok = self
                    .binding(a.pat)
                    .is_some_and(|(b, ret)| self.unchanged(a.body, b, ret));
                if ok {
                    handled |= a.guard.is_none();
                } else {
                    let what = "an arm naming `NeedData` that doesn't return it unchanged";
                    sites.push(self.site(a.pat.0, Rule::NeedDataArm, what));
                }
            } else if !handled && let Some(what) = self.catch_all(a, result, error) {
                sites.push(self.site(a.pat.0, Rule::CatchAll, &what));
            }
        }
    }

    /// Why arm `a` is a catch-all error arm that doesn't return the error unchanged, if it is
    /// (spec item 4).
    fn catch_all(&self, a: &Arm, result: bool, error: bool) -> Option<String> {
        let (p0, p1) = a.pat;
        for k in p0..p1 {
            let paren = k.saturating_add(1);
            if !self.t.t(k).word("Err") || !self.t.t(paren).is("(") {
                continue;
            }
            let c = self.t.pair(paren);
            let Some(b) = or_wildcard(self.t.s(paren.saturating_add(1), c)) else {
                continue;
            };
            let top = k == p0 && c.saturating_add(1) == p1;
            if top && !b.is_empty() && self.unchanged(a.body, &b, Ret::Err) {
                return None;
            }
            let x = self.texts((paren.saturating_add(1), c)).join(" ");
            return Some(format!(
                "a catch-all `Err({x})` arm with no earlier arm returning `NeedData` unchanged"
            ));
        }
        let b = wildcard(self.t.s(p0, p1)).filter(|_| result || error)?;
        let ret = if result { Ret::Whole } else { Ret::Error };
        if !b.is_empty() && self.unchanged(a.body, &b, ret) {
            return None;
        }
        let what = if result { "`Result`" } else { "error" };
        let x = self.texts(a.pat).join(" ");
        Some(format!(
            "a catch-all `{x}` arm over a {what} with no earlier arm returning `NeedData` unchanged"
        ))
    }

    /// The arms of the block `open..close`.
    fn arms(&self, open: usize, close: usize) -> Result<Vec<Arm>, &'static str> {
        let t = self.t;
        let mut out = Vec::new();
        let mut pos = open.saturating_add(1);
        loop {
            while t.t(pos).is("#") && t.t(pos.saturating_add(1)).is("[") {
                pos = t.skip(pos.saturating_add(1));
            }
            if pos >= close {
                return Ok(out);
            }
            let (mut k, mut guard) = (pos, None);
            while k < close && !t.t(k).is("=>") {
                if guard.is_none() && t.t(k).word("if") {
                    guard = Some(k);
                }
                k = t.skip(k);
            }
            let pat_end = guard.unwrap_or(k);
            if k >= close || pat_end == pos {
                return Err("a `match` arm the lint can't read");
            }
            let s = k.saturating_add(1);
            let e = self.body_end(s, close)?;
            let (pat, guard, body) = ((pos, pat_end), guard.map(|g| (g, k)), (s, e));
            out.push(Arm { pat, guard, body });
            pos = if t.t(e).is(",") {
                e.saturating_add(1)
            } else {
                e
            };
        }
    }

    /// Where the arm body starting at `s` ends (exclusive, before its `,`).
    fn body_end(&self, s: usize, close: usize) -> Result<usize, &'static str> {
        let t = self.t;
        let bad = "a `match` arm body the lint can't read";
        // A label (`'a: loop`, `'a: {`) or an `async` / `const` block is block-like too.
        let mut s = s;
        let labeled = t.t(s).kind == Kind::Life && t.t(s.saturating_add(1)).is(":");
        if labeled {
            s = s.saturating_add(2);
        }
        let mut k = s;
        while ["async", "move", "const"].iter().any(|w| t.t(k).word(w)) {
            k = k.saturating_add(1);
        }
        if k > s && t.t(k).is("{") {
            s = k;
        }
        let first = t.t(s);
        if labeled && !first.is("{") && !["loop", "while", "for"].iter().any(|w| first.word(w)) {
            return Err(bad);
        }
        let block_end = if s >= close {
            return Err(bad);
        } else if first.is("{") {
            Some(t.skip(s))
        } else if first.word("if") {
            let mut k = s;
            loop {
                k = t.skip(self.brace(k.saturating_add(1), close).ok_or(bad)?);
                if !t.t(k).word("else") {
                    break Some(k);
                }
                k = k.saturating_add(1);
                if t.t(k).is("{") {
                    break Some(t.skip(k));
                } else if !t.t(k).word("if") {
                    return Err(bad);
                }
            }
        } else if ["match", "loop", "while", "for"]
            .iter()
            .any(|w| first.word(w))
        {
            Some(t.skip(self.brace(s.saturating_add(1), close).ok_or(bad)?))
        } else {
            None
        };
        if let Some(e) = block_end {
            return if e < close && (t.t(e).is(".") || t.t(e).is("?")) {
                Err(bad)
            } else {
                Ok(e)
            };
        }
        let mut k = s;
        while k < close && !t.t(k).is(",") {
            k = t.skip(k);
        }
        Ok(k)
    }

    /// The binding of the whole error in a pattern naming `NeedData`: `b @ …` (the error) or
    /// `Err(b @ …)` spanning the pattern (spec item 3).
    fn binding(&self, (a, b): (usize, usize)) -> Option<(&str, Ret)> {
        match self.t.s(a, b) {
            [x, at, _, ..] if is_binding(x) && at.is("@") => Some((&x.text, Ret::Error)),
            [e, p, x, at, _, ..]
                if e.word("Err")
                    && p.is("(")
                    && self.t.pair(a.saturating_add(1)).saturating_add(1) == b
                    && is_binding(x)
                    && at.is("@") =>
            {
                Some((&x.text, Ret::Err))
            }
            _ => None,
        }
    }

    /// Whether the body `a..b` returns `name` unchanged, as `ret` allows (spec items 3, 4).
    fn unchanged(&self, (mut a, mut b): (usize, usize), name: &str, ret: Ret) -> bool {
        if self.t.t(a).is("{") && self.t.pair(a).saturating_add(1) == b {
            (a, b) = (a.saturating_add(1), b.saturating_sub(1));
        }
        if self.t.t(a).word("return") {
            a = a.saturating_add(1);
            if b > a && self.t.t(b.saturating_sub(1)).is(";") {
                b = b.saturating_sub(1);
            }
        }
        let got = self.texts((a, b)).join(" ");
        let forms: &[String] = &match ret {
            Ret::Err => vec![
                format!("Err ( {name} )"),
                format!("Err ( {name} . into ( ) )"),
            ],
            Ret::Error => vec![
                format!("Err ( {name} )"),
                format!("Err ( {name} . into ( ) )"),
                name.to_owned(),
                format!("{name} . into ( )"),
            ],
            Ret::Whole => vec![
                name.to_owned(),
                format!("{name} ?"),
                format!("Some ( {name} ? )"),
                format!("Ok ( {name} ? )"),
            ],
        };
        forms.contains(&got)
    }

    /// Item 2 for the `if` or `while` at `i` (not a match guard): its condition ends at its
    /// block.
    fn check_let(&self, i: usize, sites: &mut Vec<Site>) {
        let Some(open) = self.brace(i.saturating_add(1), self.t.len()) else {
            if self.t.t(i.saturating_add(1)).word("let") {
                sites.push(self.site(i, Rule::Unreadable, "an `if let` with no block"));
            }
            return;
        };
        let body = (open, self.t.pair(open).saturating_add(1));
        self.lets((i.saturating_add(1), open), body, sites);
    }

    /// Item 2 for each `let` of the condition `from..open` (an `if`'s, a `while`'s or a match
    /// guard's) whose code runs `body`.
    fn lets(&self, (from, open): (usize, usize), body: (usize, usize), sites: &mut Vec<Site>) {
        let mut k = from;
        while k < open {
            if !self.t.t(k).word("let") {
                k = self.t.skip(k);
                continue;
            }
            let mut e = k.saturating_add(1);
            while e < open && !self.t.t(e).is("=") {
                e = self.t.skip(e);
            }
            if e >= open {
                return sites.push(self.site(k, Rule::Unreadable, "a `let` with no `=`"));
            }
            let pat = (k.saturating_add(1), e);
            let ok = |(b, ret)| self.unchanged(body, b, ret);
            if self.names_need_data(pat) && !self.binding(pat).is_some_and(ok) {
                let what = "an `if let` naming `NeedData` that doesn't return it unchanged";
                sites.push(self.site(k, Rule::NeedDataArm, what));
            }
            k = e.saturating_add(1);
        }
    }
}

/// Whether `t` is a binding name: a lowercase or `_`-led identifier other than `_` itself and
/// the pattern keywords.
fn is_binding(t: &Tok) -> bool {
    let keyword = matches!(
        t.text.as_str(),
        "_" | "mut" | "ref" | "true" | "false" | "self"
    );
    t.kind == Kind::Ident && !keyword && t.text.starts_with(|c: char| c.is_lowercase() || c == '_')
}

/// [`wildcard`] of `inner`, or of any alternative of an or-pattern `inner` (`A | _`), which
/// binds nothing the lint reads.
fn or_wildcard(inner: &[Tok]) -> Option<String> {
    nested_wildcard(inner, 0)
}

/// The deepest level [`nested_wildcard`] reads below an `Err(…)` (spec, Limits). Removing a pair
/// of parentheses, splitting at `|` and reading past a `b @` each go one level down, so levels 0
/// to 8 are read: 9 levels, each at most three linear passes over its tokens (the
/// parenthesis check, the `|` split, then [`wildcard`] or the binding check). A pattern that
/// reaches level 9 is a catch-all to the lint (fail-closed).
const MAX_PATTERN_DEPTH: usize = 8;

fn nested_wildcard(inner: &[Tok], depth: usize) -> Option<String> {
    if depth > MAX_PATTERN_DEPTH {
        return Some(String::new());
    }
    let down = depth.saturating_add(1);
    if let [open, mid @ .., close] = inner
        && open.is("(")
        && close.is(")")
        && one_group(inner)
    {
        // `Err((A | _))`: the parentheses change nothing.
        return nested_wildcard(mid, down);
    }
    let mut alts: Vec<&[Tok]> = Vec::new();
    let (mut depth, mut from) = (0usize, 0usize);
    for (k, t) in inner.iter().enumerate() {
        if t.opens() {
            depth = depth.saturating_add(1);
        } else if t.closes() {
            depth = depth.saturating_sub(1);
        } else if depth == 0 && t.is("|") {
            alts.push(inner.get(from..k).unwrap_or(&[]));
            from = k.saturating_add(1);
        }
    }
    if alts.is_empty() {
        // `b @ (A | _)`, `b @ (_)`: the binding of a pattern that matches anything.
        let bare = match inner {
            [r, m, rest @ ..] if r.word("ref") && m.word("mut") => rest,
            [w, rest @ ..] if w.word("ref") || w.word("mut") => rest,
            _ => inner,
        };
        if let [b, at, rest @ ..] = bare
            && at.is("@")
            && is_binding(b)
            && nested_wildcard(rest, down).is_some()
        {
            return Some(b.text.clone());
        }
        return wildcard(inner);
    }
    alts.push(inner.get(from..).unwrap_or(&[]));
    // Each alternative is read the same way, so `A | (_)` is a catch-all too.
    alts.iter()
        .any(|a| nested_wildcard(a, down).is_some())
        .then(String::new)
}

/// Whether `toks` is one bracket group: its first bracket closes at its last token.
fn one_group(toks: &[Tok]) -> bool {
    let mut depth = 0usize;
    for (k, t) in toks.iter().enumerate() {
        if t.opens() {
            depth = depth.saturating_add(1);
        } else if t.closes() {
            depth = depth.saturating_sub(1);
            if depth == 0 {
                return k.saturating_add(1) == toks.len();
            }
        }
    }
    false
}

/// When `inner` matches anything (`_`, `..`, `b`, `mut b`, `ref b`, `ref mut b`, `b @ _`):
/// the binding's name, or an empty string when there is none.
fn wildcard(inner: &[Tok]) -> Option<String> {
    let words: Vec<&str> = inner.iter().map(|t| t.text.as_str()).collect();
    let bound = match (words.as_slice(), inner) {
        (["_"] | [".."], _) => return Some(String::new()),
        ([_] | ["mut", _] | ["ref", _] | ["ref", "mut", _], [.., b]) => b,
        ([_, "@", "_"], [b, ..]) => b,
        _ => return None,
    };
    is_binding(bound).then(|| bound.text.clone())
}
