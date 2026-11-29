//! `cargo xtask protected-tests [--copy TARGET=PATH]... [--test ENTRY=PATH]...`
//! (specs/tooling/protected-tests.md, ADR 0014, docs/PRINCIPLES.md P5): runs every test of a
//! protected file listed in `ops/protected-tests/manifest.toml` for the host platform against
//! its targets, and checks the manifest. Each step runs even when an earlier one failed, in the
//! order [`drive`] fixes (ADR 0013, P4); the exit code is `steps::exit_code` of the log.
//!
//! The runner never writes a file: it reads the manifest, `ops/judge/protected.txt` and the
//! directory listing, and runs each script with the targets' paths (or a copy's path) as its
//! arguments (CONSTITUTION 12, ADR 0014 invariant 2).

use crate::steps::{Log, Outcome};
use std::collections::{BTreeMap, BTreeSet};
use std::fs;
use std::path::{Path, PathBuf};

/// The tests' directory, relative to the repo root.
pub const DIR: &str = "ops/protected-tests";
/// The manifest, relative to the repo root.
pub const MANIFEST: &str = "ops/protected-tests/manifest.toml";
/// The protected paths (CONSTITUTION 12), relative to the repo root.
pub const PROTECTED: &str = "ops/judge/protected.txt";
/// Longest entry name, in bytes.
const MAX_NAME: usize = 64;
/// Most files and directories the listing of [`DIR`] visits; one more fails the `files` step.
pub const MAX_LISTED: usize = 4096;
/// Deepest file level under [`DIR`] (its own files are level 1); directories go down to one
/// level less, so a directory at this level fails the listing, even an empty one.
pub const MAX_DEPTH: usize = 8;

/// A platform an entry runs on (ADR 0014 invariant 3).
#[derive(Debug, Clone, Copy, PartialEq, Eq, PartialOrd, Ord)]
pub enum Platform {
    Linux,
    Macos,
}

impl Platform {
    fn parse(s: &str) -> Option<Platform> {
        match s {
            "linux" => Some(Platform::Linux),
            "macos" => Some(Platform::Macos),
            _ => None,
        }
    }

    fn name(self) -> &'static str {
        match self {
            Platform::Linux => "linux",
            Platform::Macos => "macos",
        }
    }

    /// The platform this binary was built for, if it is one.
    pub fn host() -> Option<Platform> {
        if cfg!(target_os = "macos") {
            Some(Platform::Macos)
        } else if cfg!(target_os = "linux") {
            Some(Platform::Linux)
        } else {
            None
        }
    }
}

/// Target prefixes and the platforms where a target under each runs (ADR 0014 invariant 3):
/// `ops/driver/` and the guard hook (`.claude/hooks/`) run on the Mac mini, and the workflows'
/// jobs run on `ubuntu-*`. The judge's scripts (`ops/judge/`) run in `ci.yml`'s jobs and on the
/// session machines too (`cargo xtask admit` imports `policy.py`, specs/tooling/admit.md). A
/// target no row matches fails its entry. No row's prefix starts another's, so at most one row
/// matches.
pub const PLATFORM_TABLE: &[(&str, &[Platform])] = &[
    ("ops/driver/", &[Platform::Macos]),
    (".github/workflows/", &[Platform::Linux]),
    ("ops/judge/", &[Platform::Linux, Platform::Macos]),
    (".claude/hooks/", &[Platform::Macos]),
];

/// A tool an entry needs: its key (the `JPDF_TOOL_<KEY>` variable the script reads) and the
/// program names tried on `PATH`, in order.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Tool {
    pub key: String,
    pub names: Vec<String>,
}

/// One `[[entry]]` of the manifest. Paths are as written: `script` and `helpers` relative to
/// [`DIR`], `targets` relative to the repo root.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Entry {
    pub line: usize,
    pub name: String,
    pub script: String,
    pub targets: Vec<String>,
    pub platforms: Vec<Platform>,
    pub tools: Vec<Tool>,
    pub helpers: Vec<String>,
}

/// The command line: copies that replace a target, and scripts that replace an entry's.
#[derive(Debug, Default, Clone, PartialEq, Eq)]
pub struct Opts {
    pub copies: Vec<(String, PathBuf)>,
    pub tests: Vec<(String, PathBuf)>,
}

/// Parses the arguments after `protected-tests`.
pub fn parse(args: &[String]) -> Result<Opts, String> {
    let mut opts = Opts::default();
    let mut it = args.iter();
    while let Some(flag) = it.next() {
        let list = match flag.as_str() {
            "--copy" => &mut opts.copies,
            "--test" => &mut opts.tests,
            other => return Err(format!("unknown argument {other:?}")),
        };
        let value = it.next().ok_or_else(|| format!("{flag} needs KEY=PATH"))?;
        let (key, path) = value
            .split_once('=')
            .filter(|(k, p)| !k.is_empty() && !p.is_empty())
            .ok_or_else(|| format!("{flag} {value:?}: expected KEY=PATH"))?;
        if list.iter().any(|(k, _)| k == key) {
            return Err(format!("{flag} {key:?} given twice"));
        }
        list.push((key.to_owned(), PathBuf::from(path)));
    }
    Ok(opts)
}

/// How the runner meets the host: finding a tool and running a script. The real one is
/// [`System`]; the tests record calls.
pub trait Host {
    /// The first of `names` that is an executable file in a `PATH` directory.
    fn resolve(&self, names: &[String]) -> Option<PathBuf>;
    /// Runs `script` from the repo root with `args` and the extra environment `env`; `Ok(())`
    /// when it exits 0, else why not.
    fn run(
        &mut self,
        script: &Path,
        args: &[PathBuf],
        env: &[(String, PathBuf)],
    ) -> Result<(), String>;
}

/// The real host: `PATH` lookup and a child process with the parent's stdout and stderr, so
/// the script's own lines show in the log.
pub struct System {
    pub root: PathBuf,
}

impl Host for System {
    fn resolve(&self, names: &[String]) -> Option<PathBuf> {
        use std::os::unix::fs::PermissionsExt as _;
        let path = std::env::var_os("PATH")?;
        names.iter().find_map(|n| {
            std::env::split_paths(&path)
                .filter(|d| d.is_absolute())
                .map(|d| d.join(n))
                .find(|p| {
                    fs::metadata(p)
                        .is_ok_and(|m| m.is_file() && m.permissions().mode() & 0o111 != 0)
                })
        })
    }

    fn run(
        &mut self,
        script: &Path,
        args: &[PathBuf],
        env: &[(String, PathBuf)],
    ) -> Result<(), String> {
        let status = std::process::Command::new(script)
            .args(args)
            .envs(env.iter().map(|(k, v)| (k, v)))
            .current_dir(&self.root)
            .status()
            .map_err(|e| format!("cannot run {}: {e}", script.display()))?;
        if status.success() {
            Ok(())
        } else {
            Err(match status.code() {
                Some(c) => format!("exit {c}"),
                None => "killed by a signal".to_owned(),
            })
        }
    }
}

/// `cargo xtask protected-tests` from the repo root `root`; returns the exit code.
pub fn run(root: &Path, opts: &Opts) -> u8 {
    let Some(platform) = Platform::host() else {
        eprintln!("xtask: protected-tests: this host is neither linux nor macos");
        return 1;
    };
    run_for(root, platform, opts)
}

/// The run of [`run`] for `platform`'s entries, whatever the host: `cargo xtask ci linux` runs
/// the Linux entries with it (ADR 0014 task 3, specs/tooling/ci-linux.md); returns the exit
/// code.
pub fn run_for(root: &Path, platform: Platform, opts: &Opts) -> u8 {
    // An absolute root, so the script path and the child's working directory agree.
    let root = match fs::canonicalize(root) {
        Ok(r) => r,
        Err(e) => {
            eprintln!("xtask: protected-tests: {}: {e}", root.display());
            return 1;
        }
    };
    let mut host = System { root: root.clone() };
    let log = drive(
        &root,
        platform,
        opts,
        &mut host,
        Log::printing("xtask: protected-tests: "),
    );
    crate::steps::exit_code(&log)
}

/// The run (specs/tooling/protected-tests.md, Behavior): `manifest`, then `arguments` (a bad
/// `--copy` or `--test` stops the run, so nothing runs against the wrong file), then `files`,
/// then one step per entry, in manifest order, each run whatever the earlier ones did.
pub fn drive(
    root: &Path,
    platform: Platform,
    opts: &Opts,
    host: &mut dyn Host,
    mut log: Log,
) -> Log {
    let Some((entries, protected)) = log.take("manifest", load(root)) else {
        return log;
    };
    if !log.proceed("arguments", arguments(root, &entries, opts)) {
        return log;
    }
    log.push("files", unlisted(root, &entries));
    for e in &entries {
        let outcome = match entry(root, platform, e, &protected, opts, host) {
            Ok(Ran::Passed) => {
                eprintln!("xtask: protected-tests: {}: ok", e.name);
                Outcome::Ok
            }
            Ok(Ran::NotHere) => {
                eprintln!(
                    "xtask: protected-tests: {}: not run (not listed for {})",
                    e.name,
                    platform.name()
                );
                Outcome::Ok
            }
            Err(why) => Outcome::Failed(format!("{}: {why}", e.name)),
        };
        log.push(e.name.clone(), outcome);
    }
    log
}

/// What an entry step did when it didn't fail.
#[derive(Debug, PartialEq, Eq)]
enum Ran {
    Passed,
    /// Its checks passed, and it isn't listed for this platform.
    NotHere,
}

fn failed(why: String) -> Outcome {
    Outcome::Failed(why)
}

/// The manifest's entries and the protected patterns.
fn load(root: &Path) -> Result<(Vec<Entry>, Vec<String>), Outcome> {
    let read = |rel: &str| {
        crate::specs::read_text(&root.join(rel)).map_err(|e| failed(format!("{rel}: {e}")))
    };
    let protected = read(PROTECTED)?
        .lines()
        .map(str::trim)
        .filter(|l| !l.is_empty() && !l.starts_with('#'))
        .map(str::to_owned)
        .collect();
    let entries =
        parse_manifest(&read(MANIFEST)?).map_err(|e| failed(format!("{MANIFEST}: {e}")))?;
    Ok((entries, protected))
}

/// `--copy` names a target of some entry and `--test` an entry, and each path is a regular
/// file (relative paths from the repo root).
fn arguments(root: &Path, entries: &[Entry], opts: &Opts) -> Outcome {
    let file = |p: &Path| fs::metadata(root.join(p)).is_ok_and(|m| m.is_file());
    for (target, path) in &opts.copies {
        if !entries.iter().any(|e| e.targets.contains(target)) {
            return failed(format!("--copy {target}: no entry lists that target"));
        }
        if !file(path) {
            return failed(format!("--copy {target}: {} is not a file", path.display()));
        }
    }
    for (name, path) in &opts.tests {
        if !entries.iter().any(|e| &e.name == name) {
            return failed(format!("--test {name}: no such entry"));
        }
        if !file(path) {
            return failed(format!("--test {name}: {} is not a file", path.display()));
        }
    }
    Outcome::Ok
}

/// Every file under [`DIR`] is the manifest, an entry's script, or a helper or inside one
/// (ADR 0014 Enforcement level 2). A symlink is a file here: it is not followed.
fn unlisted(root: &Path, entries: &[Entry]) -> Outcome {
    let mut files = Vec::new();
    if let Err(e) = list(&root.join(DIR), "", 1, &mut 0, &mut files) {
        return failed(format!("{DIR}: {e}"));
    }
    let covered = |f: &str| {
        f == "manifest.toml"
            || entries.iter().any(|e| {
                e.script == f
                    || e.helpers.iter().any(|h| {
                        f == h
                            || f.strip_prefix(h.as_str())
                                .is_some_and(|r| r.starts_with('/'))
                    })
            })
    };
    let stray: Vec<&str> = files
        .iter()
        .map(String::as_str)
        .filter(|f| !covered(f))
        .collect();
    if stray.is_empty() {
        Outcome::Ok
    } else {
        failed(format!(
            "{DIR}: listed by no entry as its script or a helper: {}",
            stray.join(", ")
        ))
    }
}

/// Appends the files under `dir` (paths relative to [`DIR`], `/`-separated) to `out`, in name
/// order; `depth` is the level of `dir`'s contents. `seen` counts every file and directory
/// read so far: one past [`MAX_LISTED`], or a directory at level [`MAX_DEPTH`] (even an empty
/// one), fails the listing.
fn list(
    dir: &Path,
    rel: &str,
    depth: usize,
    seen: &mut usize,
    out: &mut Vec<String>,
) -> Result<(), String> {
    if depth > MAX_DEPTH {
        return Err(format!("deeper than {MAX_DEPTH} levels at {rel}"));
    }
    let mut names = Vec::new();
    for item in fs::read_dir(dir).map_err(|e| format!("cannot list {}: {e}", dir.display()))? {
        *seen = seen.saturating_add(1);
        if *seen > MAX_LISTED {
            return Err(format!("more than {MAX_LISTED} files and directories"));
        }
        let item = item.map_err(|e| format!("cannot list {}: {e}", dir.display()))?;
        let name = item
            .file_name()
            .into_string()
            .map_err(|n| format!("a name that is not UTF-8 in {}: {n:?}", dir.display()))?;
        names.push(name);
    }
    names.sort();
    for name in names {
        let path = dir.join(&name);
        let rel = if rel.is_empty() {
            name
        } else {
            format!("{rel}/{name}")
        };
        let meta = fs::symlink_metadata(&path)
            .map_err(|e| format!("cannot read {}: {e}", path.display()))?;
        if meta.is_dir() {
            list(&path, &rel, depth.saturating_add(1), seen, out)?;
        } else {
            out.push(rel);
        }
    }
    Ok(())
}

/// One entry: its checks (script, helpers, targets, platforms), then, when it is listed for
/// `platform`, its tools and its run.
fn entry(
    root: &Path,
    platform: Platform,
    e: &Entry,
    protected: &[String],
    opts: &Opts,
    host: &mut dyn Host,
) -> Result<Ran, String> {
    let dir = root.join(DIR);
    let regular = |p: &Path| fs::symlink_metadata(p).is_ok_and(|m| m.is_file());
    if !regular(&dir.join(&e.script)) {
        return Err(format!("script {DIR}/{} is not a regular file", e.script));
    }
    for h in &e.helpers {
        if fs::symlink_metadata(dir.join(h)).is_err() {
            return Err(format!("helper {DIR}/{h} does not exist"));
        }
    }
    let mut needed = BTreeSet::new();
    for t in &e.targets {
        if !regular(&root.join(t)) {
            return Err(format!("target {t} is not a regular file"));
        }
        if !protected.iter().any(|p| is_protected(t, p)) {
            return Err(format!("target {t} matches no pattern of {PROTECTED}"));
        }
        let row = platforms_of(t).ok_or_else(|| format!("target {t}: no platform row matches"))?;
        needed.extend(row.iter().copied());
    }
    let missing: Vec<&str> = needed
        .iter()
        .filter(|p| !e.platforms.contains(p))
        .map(|p| p.name())
        .collect();
    if !missing.is_empty() {
        return Err(format!(
            "its targets run on {}, which platforms doesn't list",
            missing.join(", ")
        ));
    }
    if !e.platforms.contains(&platform) {
        return Ok(Ran::NotHere);
    }
    let mut env = Vec::with_capacity(e.tools.len());
    let mut absent = Vec::new();
    for t in &e.tools {
        match host.resolve(&t.names) {
            Some(p) => env.push((format!("JPDF_TOOL_{}", t.key.to_ascii_uppercase()), p)),
            None => absent.push(t.names.join("|")),
        }
    }
    if !absent.is_empty() {
        return Err(format!("missing tool: {}", absent.join(", ")));
    }
    let args: Vec<PathBuf> = e
        .targets
        .iter()
        .map(|t| {
            opts.copies
                .iter()
                .find(|(k, _)| k == t)
                .map_or_else(|| PathBuf::from(t), |(_, p)| p.clone())
        })
        .collect();
    let script = opts
        .tests
        .iter()
        .find(|(k, _)| k == &e.name)
        .map_or_else(|| Path::new(DIR).join(&e.script), |(_, p)| p.clone());
    host.run(&root.join(script), &args, &env)?;
    Ok(Ran::Passed)
}

/// `path` is under `pattern` (a line of [`PROTECTED`]): the same path, or inside it when the
/// pattern ends in `/`.
fn is_protected(path: &str, pattern: &str) -> bool {
    if pattern.ends_with('/') {
        path.starts_with(pattern)
    } else {
        path == pattern
    }
}

/// The platforms of the [`PLATFORM_TABLE`] row whose prefix `target` starts with.
fn platforms_of(target: &str) -> Option<&'static [Platform]> {
    PLATFORM_TABLE
        .iter()
        .find(|(prefix, _)| target.starts_with(prefix))
        .map(|(_, p)| *p)
}

// ---------------------------------------------------------------------------------------------
// The manifest: a strict TOML subset, like ops/areas.toml's (specs/tooling/protected-tests.md)

/// The keys of an entry and whether each takes an array (else one string).
const KEYS: [(&str, bool); 6] = [
    ("name", false),
    ("script", false),
    ("targets", true),
    ("platforms", true),
    ("tools", true),
    ("helpers", true),
];

/// One `[[entry]]` as read: its line, and each key's value (a string as a one-item list).
struct Table {
    line: usize,
    keys: BTreeMap<&'static str, Vec<String>>,
}

/// The entries of a manifest, in order.
pub fn parse_manifest(text: &str) -> Result<Vec<Entry>, String> {
    use crate::issue_lint::{array, string};
    let mut tables: Vec<Table> = Vec::new();
    let mut lines = (1usize..).zip(text.lines());
    while let Some((n, raw)) = lines.next() {
        let line = raw.trim();
        if line.is_empty() || line.starts_with('#') {
            continue;
        }
        if line == "[[entry]]" {
            tables.push(Table {
                line: n,
                keys: BTreeMap::new(),
            });
            continue;
        }
        let err = |m: &str| format!("line {n}: {m}");
        let (key, value) = line
            .split_once('=')
            .ok_or_else(|| err("expected [[entry]], a comment or key = value"))?;
        let (key, value) = (key.trim(), value.trim());
        let cur = tables
            .last_mut()
            .ok_or_else(|| err("a key before the first [[entry]]"))?;
        let &(key, is_array) = KEYS
            .iter()
            .find(|(k, _)| *k == key)
            .ok_or_else(|| err(&format!("unknown key {key:?}")))?;
        let items = if is_array {
            // An array may span lines: gather text up to its closing `]`.
            let mut acc = value.to_owned();
            while !acc.contains(']') {
                let (_, more) = lines
                    .next()
                    .ok_or_else(|| err(&format!("{key} array not closed")))?;
                acc.push(' ');
                acc.push_str(more.trim());
            }
            array(&acc).ok_or_else(|| err("expected [\"string\", …]"))?
        } else {
            vec![string(value).ok_or_else(|| err("expected one \"string\""))?]
        };
        if cur.keys.insert(key, items).is_some() {
            return Err(err(&format!("{key} repeated")));
        }
    }
    if tables.is_empty() {
        return Err("no [[entry]]".to_owned());
    }
    let mut names = BTreeSet::new();
    let mut entries = Vec::with_capacity(tables.len());
    for mut t in tables {
        let at = |m: String| format!("entry at line {}: {m}", t.line);
        let mut need = |key: &str| t.keys.remove(key).ok_or_else(|| at(format!("no {key}")));
        let [name, script] = [need("name")?, need("script")?].map(|v| v.concat());
        let targets = need("targets")?;
        let platforms = need("platforms")?;
        let tools = need("tools")?;
        let helpers = t.keys.remove("helpers").unwrap_or_default();
        if !valid_name(&name) {
            return Err(at(format!(
                "name {name:?} is not [a-z][a-z0-9-]* of at most {MAX_NAME} bytes"
            )));
        }
        if !names.insert(name.clone()) {
            return Err(at(format!("name {name:?} repeated")));
        }
        for path in std::iter::once(&script).chain(&targets).chain(&helpers) {
            if !clean(path) {
                return Err(at(format!("path {path:?} is not a clean relative path")));
            }
        }
        if targets.is_empty() {
            return Err(at("targets is empty".to_owned()));
        }
        if !distinct(&targets) || !distinct(&helpers) {
            return Err(at("a path listed twice".to_owned()));
        }
        let platforms = platforms
            .iter()
            .map(|s| {
                Platform::parse(s)
                    .ok_or_else(|| at(format!("platform {s:?} is not linux or macos")))
            })
            .collect::<Result<Vec<_>, _>>()?;
        if platforms.is_empty() || !distinct(&platforms) {
            return Err(at("platforms is empty or lists one twice".to_owned()));
        }
        let tools = tools
            .iter()
            .map(|s| tool(s).ok_or_else(|| at(format!("tool {s:?} is not NAME or KEY=NAME|NAME…"))))
            .collect::<Result<Vec<_>, _>>()?;
        if !distinct(&tools.iter().map(|t| &t.key).collect::<Vec<_>>()) {
            return Err(at("a tool key listed twice".to_owned()));
        }
        entries.push(Entry {
            line: t.line,
            name,
            script,
            targets,
            platforms,
            tools,
            helpers,
        });
    }
    Ok(entries)
}

/// `NAME` (key and program both `NAME`) or `KEY=NAME|NAME…`: a key of `[a-z][a-z0-9]*`, and
/// program names of `[A-Za-z0-9._+-]`, so each is looked up on `PATH`, never as a path.
fn tool(s: &str) -> Option<Tool> {
    let (key, names) = s.split_once('=').unwrap_or((s, s));
    let mut kb = key.bytes();
    let key_ok = key.len() <= MAX_NAME
        && kb.next().is_some_and(|b| b.is_ascii_lowercase())
        && kb.all(|b| b.is_ascii_lowercase() || b.is_ascii_digit());
    let names: Vec<String> = names.split('|').map(str::to_owned).collect();
    let names_ok = names.iter().all(|n| {
        !n.is_empty()
            && !n.starts_with('.')
            && n.bytes()
                .all(|b| b.is_ascii_alphanumeric() || matches!(b, b'.' | b'_' | b'+' | b'-'))
    });
    (key_ok && names_ok).then(|| Tool {
        key: key.to_owned(),
        names,
    })
}

fn valid_name(name: &str) -> bool {
    let mut bytes = name.bytes();
    name.len() <= MAX_NAME
        && bytes.next().is_some_and(|b| b.is_ascii_lowercase())
        && bytes.all(|b| b.is_ascii_lowercase() || b.is_ascii_digit() || b == b'-')
}

/// A relative path of non-empty components, none `.` or `..`, with no `\` and no whitespace
/// or control character.
fn clean(path: &str) -> bool {
    !path.is_empty()
        && !path
            .chars()
            .any(|c| c == '\\' || c.is_whitespace() || c.is_control())
        && path
            .split('/')
            .all(|c| !c.is_empty() && c != "." && c != "..")
}

fn distinct<T: Ord>(items: &[T]) -> bool {
    items.iter().collect::<BTreeSet<_>>().len() == items.len()
}

#[cfg(test)]
mod tests;
