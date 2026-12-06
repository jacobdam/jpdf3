# 26. Rust-source rules are decided by the compiler where it can decide them; a text scan of Rust only over-reads

Status: proposed (design issue #793; queued by the Planner of 2026-12-05, ops/TICK.md §9 step
2a). A design ADR merges 24 hours after the latest of: its PR marked ready, its last
`ai-review` success, the owner's last `/release`, unless the owner comments `/hold` (ADR 0011
§7; ops/TICK.md §8 step 5).
Amended 2026-12-06 (#944, #946, #949): CONSTITUTION 8 now binds the product dependency tree
only, so this ADR's citations of rule 8 for dependencies read as the product's. The trust its
Verification puts in third-party build scripts and proc macros ("trusted only by their
admission") is weaker for the dependencies of tooling members (`xtask`, `tools/*` other than
`jpdf-cli`), which also build in the judged clippy run: `safe-to-run` admission, no rule 8,
possibly through an owner trusted-publisher entry. Invariant 1 and the tasks are unchanged.

## The problem class
The judge (`ops/judge/policy.py`) and the guard (`.claude/hooks/guard.py`) enforce two
CONSTITUTION rules by reading Rust source and Cargo manifests as text:

- **Denied lints stay denied** (CONSTITUTION 5). `check_sources` reports an `allow(`, `expect(`
  or `warn(` that names a lint of `DENIED` by its own name, one line at a time (`_ALLOW`);
  `check_workspace` reads each `REQUIRED_CLIPPY` key of `[workspace.lints.clippy]` by its
  underscore spelling. On each Write or Edit, the guard's `check_rust` matches the same
  attribute shapes, and its `check_cargo_toml` matches a lint name set to `allow` or `warn` in
  any table of a `Cargo.toml`; both read the guard's own `DENIED_LINTS` list, which lacks
  `arithmetic_side_effects`.
- **No `unsafe` in first-party code** (CONSTITUTION 3), and none unlisted in dependencies
  (CONSTITUTION 8). `strip_rust` blanks comments and literals, and the scans look for the
  keyword in what is left (`check_sources`, `dep_file_hit`, the guard's `check_rust`).

Two follow-up chains came out of these scans, and retro 0007 counted both as forming:

- **Lint levels**, #105 → #547 → #747 (closed: #105, #547). #105 (PR #546) denied
  `clippy::arithmetic_side_effects` workspace-wide; #547 (PRs #746, #791) added it to
  `REQUIRED_CLIPPY`. PR #746's round 1 found #747: a `#[allow(` split across lines (rustfmt's
  shape for a long list) and a hyphenated manifest key at a higher `priority` both lower a
  denied lint unseen. Writing that proposal found #745: an allow of a lint group
  (`clippy::restriction`, `clippy::pedantic`) lowers every member, and the scan reads only
  member names.
- **The `unsafe` lexer**, #511 → #554 → #645 (closed: #511, #554). PR #553 (#511, 5 rounds,
  9 blocker or major findings) found that a string holding `//` hid the rest of its line from
  the scans (#554). PR #644 (3 rounds, 6 blocker or major findings) replaced the regex passes
  with a one-pass lexer, applied in PR #675. Its round 3 found #645: a second leading byte
  order mark keeps the lexer from dropping a shebang line. Audit 0008 found #783's CX.11: the
  lexer's edition 2015/2018 view reads the inside of an edition 2024 raw C string with
  embedded quotes as code, so a 2024 file gets a false `unsafe` report.

**The class:** a scan re-implements, as text matching, a part of rustc (its lint-level
resolution, its lexer). Each spelling rustc accepts and the scan doesn't model is a bypass, and
the set of such spellings is open: it grows with attribute shapes, `cfg_attr` nesting, lint
groups, manifest key normalization and `priority`, and with each toolchain.

**Checked on this machine** (rustc 1.100.1 and clippy 0.1.100, the pinned toolchain, on
aarch64 macOS; a scratch crate of edition 2024 under `target/scratch/`, not committed):

1. With `[lints.clippy]` holding `arithmetic_side_effects = "deny"`,
   `arithmetic-side-effects = { level = "allow", priority = 1 }` and `unwrap_used = "deny"`,
   `cargo clippy -q -- -D warnings` reports nothing for any of `#[allow(clippy::restriction)]`
   over `a + b.unwrap()`, `#[allow(` + newline + `clippy::unwrap_used` + newline + `)]` over
   `b.unwrap()`, `#[cfg_attr(all(), expect(clippy::unwrap_used))]` over `b.unwrap()`, and a
   bare `a + b`. So #745's and #747's variants, and a `cfg_attr`-wrapped `expect`, all lower a
   denied lint.
2. The same command with `-F clippy::unwrap_used -F clippy::arithmetic_side_effects` added
   after `--` fails with `error[E0453]: ... incompatible with previous forbid` at each of the
   three attributes, and, with the attributes removed, with the `arithmetic_side_effects` error
   at `a + b` despite the manifest's hyphenated allow. A `#[warn(clippy::unwrap_used)]` gets
   E0453 too. With `-Fclippy::unwrap_used -Fclippy::cast_possible_truncation`, a crate-level
   `#![allow(clippy::unwrap_used)]` and an `#[allow(clippy::pedantic)]` over `a as u8` each get
   E0453, and an `#[allow(clippy::all)]` gets no E0453 and the lint under it still reports:
   that group holds neither lint, so it lowers neither. An `#[allow(clippy::unwrap_used)]` on
   an item under `#[cfg(any())]` gets nothing: rustc never sees that item.
3. On main at c48b21b, `cargo clippy --workspace --all-targets --locked -q -- -D warnings` with
   `-Fclippy::<lint>` added for each of the 14 lints of `REQUIRED_CLIPPY` exits 0 with no
   output. The tree holds no relaxation of a denied lint, and `clippy.toml`'s
   `allow-unwrap-in-tests` and its siblings are configuration, not lint levels, so `-F`
   doesn't conflict with them.
4. rustc reports each backtick it lexes as code (`unknown start of token`) with its line and
   column, and keeps lexing, while a backtick inside a comment or literal is inert. For this
   four-line file:
   ```
   const A: &str = "a // `b"; `x
   const B: &CStr = cr#"say "`k" plainly"#; `y
   /* `c */ fn f() {} `z
   const C: &str = r"`q";
   ```
   `rustc --edition 2018 --crate-type lib --emit=metadata -o /dev/null` reports 1:28, 2:27,
   2:42 and 3:20, and `--edition 2024` reports 1:28, 2:42 and 3:20. So stable rustc, without
   nightly flags or new dependencies, says which bytes it reads as code in each edition: 2:27
   is CX.11's case, code in 2018 and literal in 2024.
5. **What `-F` doesn't reach** (round 1 of PR #795 found these; each reproduced here on a
   scratch workspace whose `[workspace.lints.clippy]` denies `arithmetic_side_effects`, with
   `-Fclippy::arithmetic_side_effects -Fclippy::unwrap_used`). clippy's configuration: a
   member's `.clippy.toml` holding `arithmetic-side-effects-allowed = ["u8"]` turns the lint
   off for `a + b` on `u8` (exit 0; 101 without the file), since clippy looks for its
   configuration from the crate's own directory upwards, and the root `clippy.toml` is the only
   one the judge protects and pins. With `CLIPPY_CONF_DIR` set to a directory holding the
   judge's `clippy.toml`, the member's file is ignored and the lint reports (exit 101). The
   `clippy` cfg: a function under `#[cfg(not(clippy))]` is never compiled by the clippy run, so
   its `a + b` passes, while the tests and builds compile it. Macro expansions: an `unwrap()`
   reached through a `macro_rules!` of the same crate (`u!(b)` expanding to `$e.unwrap()`)
   passes; the round 1 reviewer saw the same for `expect` and `panic!`, while
   `arithmetic_side_effects`, `cast_possible_truncation` and `indexing_slicing` still fired.
   Build scripts (round 2 found these, and its reviewer reproduced both on clippy 0.1.100): a
   first-party `build.rs` that prints `cargo::rustc-env=CLIPPY_CONF_DIR=<dir>` replaces the
   workflow's variable for its crate, with `<dir>` its `OUT_DIR` holding a `clippy.toml` it
   writes at build time; one that prints `cargo::rustc-env=CLIPPY_ARGS=` clears the
   arguments `cargo clippy` passes after `--`, the `-F` flags included. A build script or a
   proc macro is code of the package under test running inside the judged build, so no flag
   or variable the workflow sets binds it. Main has neither in first-party code
   (`tools/corpus/src/build.rs` is a module, not a package-root build script).

## Why point fixes don't converge
Each fix taught the matcher the shape the last review found: #547 one more lint name, #747's
proposal a multi-line attribute and the hyphenated key, #745's a list of groups. Nothing in the
scan says which spellings exist, so the next review finds the next one (a `cfg_attr`-wrapped
`expect`, item 1 above; a lint group that a future clippy adds). The lexer chain is the same
shape: PR #644's rounds each found one more literal form, then #645 a BOM case and CX.11 an
edition case, and its tests are a table of cases its authors thought of, with nothing to
measure the lexer against.

The missing decision is **who is the authority**. rustc decides what a lint level is and what a
comment or literal is; a text scan can only approximate it. Where the judge can ask rustc, it
should, and where it can't, the scan must be wrong only in the safe direction and be measured
against rustc.

## The invariant
1. **Lint levels are rustc's.** The judge's clippy run passes `-F clippy::<lint>` for every lint
   of `REQUIRED_CLIPPY`, from the protected workflow, and reads clippy's configuration only from
   the judge copy's `clippy.toml` (`CLIPPY_CONF_DIR`), so for code that run compiles no
   attribute, manifest spelling or clippy configuration file lowers a denied lint: rustc rejects
   the attribute (E0453) or lints the code. That holds because no first-party package runs its
   own code in that build: none has a build script or is a proc-macro crate (item 5), which a
   policy check reports. (`unsafe_code` is already forbidden in `[workspace.lints.rust]` and at
   the crate roots `check_packages` names, which rustc enforces the same way; the allocator and
   `bindings/` exceptions of CONSTITUTION 3 keep their own checks.) First-party code doesn't use
   the `clippy` cfg (item 5), which a policy check reports. The judge's and guard's text
   matching of lint attributes and manifest keys stay as early messages, not the gate.
2. **A Rust text scan only over-reads.** For every text rustc lexes without error in an edition,
   `strip_rust`'s view for that edition (the modern view for 2021 and 2024, `modern=False`
   for 2015 and 2018) blanks no byte that rustc reads as code. Reading as code what rustc reads
   as a comment or literal (a false positive, such as CX.11 in the 2015/2018 view of a 2024
   file) is allowed. A text rustc rejects is outside this invariant: it can't compile, so the
   judge's compile step fails it.
3. **The guard is best effort.** It sees one Write's text, or only an Edit's fragments, and no
   shell write, so it can't decide what a file will hold. A text it passes that the judge
   fails is not a bypass of the gate.

A reviewer can say "this diff breaks it" for a concrete input: a denied lint missing from
`REQUIRED_CLIPPY` while denied in `[workspace.lints.clippy]` (invariant 1), or a text and a byte
where rustc's backtick report and the view disagree in the unsafe direction (invariant 2).

## Enforcement
1. **Types:** not usable. The scans are Python over text, and the rules are about text an agent
   writes; no API stops it from writing a spelling.
2. **A lint or gate:** used for invariant 1. The `clippy` step of `.github/workflows/ci.yml`
   gains the `-F` flags, printed by the judge copy's `judge/ops/judge/policy.py` from
   `REQUIRED_CLIPPY` so one list feeds both the manifest check and the flags, and sets
   `CLIPPY_CONF_DIR` to the judge copy's directory holding `clippy.toml`. `policy.py` reports a
   first-party package with a target of kind `custom-build` (a build script) or `proc-macro`,
   read from what cargo resolves (`cargo metadata --no-deps`), not from manifest spellings, as a
   gate, since the flags and the variable bind no such code; and, as early messages, a clippy
   configuration file other than the root `clippy.toml` and the `clippy` cfg in first-party
   code. The workflow and `policy.py` are protected (CONSTITUTION 12), so task 1 is an
   `ops/proposals/` file the owner applies. The workflow itself runs from the PR's merge commit
   (`pull_request`), so a PR could edit the step; what fails such a PR is
   `check_protected_signatures` in the policy job, since `.github/` is protected and needs the
   owner's signed commits. The job already pins `.cargo/` and the root `clippy.toml` from the
   judge copy.
3. **A measurement:** used for invariant 2. A differential harness (task 2) runs each
   `strip_rust` target against the pinned rustc with backtick probes (item 4 above) in both
   edition views, and fails on any byte the view blanks that rustc reads as code. It lives in
   `ops/protected-tests/` as a manifest entry (ADR 0014, P5), which is in the strict lane but
   not protected, so it is a normal PR. rustc's lexer can't replace the scan itself, because the
   scan has to see what the judged compile doesn't: another crate's macro expansion, where
   rustc drops `unsafe_code` (#554's evidence), code under a `cfg` the judged run doesn't
   enable, first-party packages outside the workspace (`fuzz/` is excluded, and
   `check_packages` asks no `forbid` of it), and dependency source that is never compiled with
   `forbid` (CONSTITUTION 8).
4. **Reviewer vigilance:** P15's "Reviewers check" lines, for what the gate and the harness
   don't see (a new denied lint, a new Rust scan, a new edition).

## Verification
- **Task 1:** a fixture crate per variant fails the clippy step with the flags: an allow of a
  group holding a denied lint (`clippy::restriction`, `clippy::pedantic`), a multi-line allow,
  an `expect`, a `cfg_attr`-wrapped allow, a crate-level `#![allow(`, and the hyphenated
  manifest key at a higher `priority`; a member `.clippy.toml` and `clippy.toml` and a root
  `.clippy.toml` that switch a denied lint off (item 5); and code under `#[cfg(not(clippy))]`,
  which the policy check reports; and a member whose package-root `build.rs` prints
  `cargo::rustc-env=CLIPPY_ARGS=`, and one whose `build.rs` points `CLIPPY_CONF_DIR` at its
  `OUT_DIR` (item 5), each reported by the build-script check (each passes the clippy step
  itself, which is why the check is needed); and a proc-macro target in each spelling the
  reviewers of this PR found cargo 1.100.1 to accept (`[lib] proc-macro = true`; in editions up
  to 2021 `proc_macro = true` and `crate_type = ["proc-macro"]`; `crate-type = ["proc-macro"]`),
  each reported. The check reads target kinds, so a spelling missing from this list is caught
  too: `cargo metadata --no-deps` gives a package-root `build.rs` the kind `custom-build` and
  `crate_type = ["proc-macro"]` the kind `proc-macro` (checked here). Near misses pass: a
  package with `build = false`, a `src/build.rs` module (as `tools/corpus` has), an allow of a
  lint that isn't denied, an allow of a group holding no denied lint (`clippy::all`, item 2),
  and each fixture without its variant. Main passes with the flags (item 3 above, rerun on the
  PR's base). **What broken implementation still passes:** a denied lint left out of
  `REQUIRED_CLIPPY` gets no flag (the manifest check names the same list, so the two agree, but
  a lint denied only in the manifest isn't covered); code under a `cfg` or feature the judged
  run doesn't enable isn't linted, and the `clippy` cfg check is a text scan that a spelling it
  doesn't model passes; `unwrap`, `expect` and `panic!` reached through a macro, of the same
  crate (item 5) or another (rustc drops `unsafe_code` in another crate's expansion, #554), are
  not linted; third-party build scripts and proc macros run in the same build, trusted only by
  their admission (CONSTITUTION 8 and 9).
- **Task 2:** the harness runs over `test-strip.py`'s table, every first-party `.rs` file, and
  the one-edit neighbours (one character inserted, deleted or replaced, from an alphabet of the
  characters the lexer branches on) of each comment and literal form, in editions 2015, 2018,
  2021 and 2024, within
  a time budget the task sets for CI. It reports false positives without failing. Broken
  views it must catch, each a fixture of the harness's own test: the regex passes before PR
  #675, which blank code after a string holding `//` (#554), and a 2015/2018 view that reads
  `cr#"..."#` as a raw string, which blanks item 4's 2:27, code in edition 2018. **What broken
  implementation still passes:** a view wrong only on texts more than one edit from every
  corpus text and table case; a wrong read at a position the harness can't
  probe without changing how rustc lexes the text around it (the task lists those positions);
  and anything rustc's lexer accepts in a later toolchain until the harness runs on it (it runs
  on the pinned toolchain, which each audit updates).

## Issues in the group
| Issue | Outcome | Why |
|---|---|---|
| #745 | folded into task 1 | the group allow is one of task 1's fixtures; task 1's PR closes it |
| #747 | folded into task 1 | both items (the multi-line attribute, the hyphenated key) are task 1's fixtures; task 1's PR closes it |
| #645 | superseded (closed with a link to this ADR when the tasks are filed) | rustc rejects a second byte order mark, so the text can't compile and the judge fails it (invariant 2); the guard's miss is invariant 3's best effort |
| #783 | kept | CX.11 is a false positive of the 2015/2018 view, the direction invariant 2 allows; using the package's edition to drop that view is #783's own fix, and task 2's harness pins the case. CX.13 and CX.9 are not Rust scans |
| #554 | kept (closed) | fixed by the one-pass lexer (PRs #644, #675); task 2 measures that lexer |
| #511, #105, #547 | kept (closed) | the heads of the two chains; nothing left in them |

## Tasks
| # | Task (one issue, one PR, ≤ 1500 added lines, at most one new trait family, tool or crate) | Depends on |
|---|---|---|
| 1 | `ops/proposals/forbid-denied-lints.md` and its diffs: the `clippy` step of `.github/workflows/ci.yml` passes `-F clippy::<lint>` for each lint of `REQUIRED_CLIPPY`, printed by `ops/judge/policy.py` from that list, and sets `CLIPPY_CONF_DIR` to the judge copy; `policy.py` reports a first-party target of kind `custom-build` or `proc-macro` (from `cargo metadata`), clippy configuration files other than the root `clippy.toml` and the `clippy` cfg in first-party code; a test of the protected files (ADR 0014) with Verification's fixture crates and near misses, and a run on main. Closes #745 and #747. Strict lane (the judge). About 600 lines (an estimate) | #793 |
| 2 | `ops/protected-tests/rust-lexer-oracle/`: the differential harness of Verification, as a manifest entry for both `strip_rust` targets (`ops/judge/policy.py`, `.claude/hooks/guard.py`) on Linux and macOS, with `rustc` as a listed tool. An under-read it finds on main is filed as its own issue (graded by ADR 0009) with a fix proposal, not fixed in this PR. Strict lane (`ops/protected-tests/`). About 500 lines (an estimate) | #793 |

Each task issue carries `Designed in: #793` and `Depends on: #793` (ops/TICK.md §8 step 5).

## What reviewers check against
P15, added by this ADR to `docs/PRINCIPLES.md`, governing `ops/judge/policy.py`,
`ops/judge/selftest.py`, `.claude/hooks/guard.py`, `.github/workflows/ci.yml`, the root
`Cargo.toml`, `ops/protected-tests/rust-lexer-strip/`, `ops/protected-tests/rust-lexer-oracle/`
and the proposals `ops/proposals/forbid-denied-lints*` and `ops/proposals/rust-lexer*`.
In short (the entry's own text in `docs/PRINCIPLES.md` is the rule):

> **P15. Rust-source rules are rustc's where it can decide them; a Rust text scan only
> over-reads.** (1) once ADR 0026's task 1 is applied, the judge's clippy run forbids every lint
> of `REQUIRED_CLIPPY` and reads only the judge's clippy configuration, and no first-party
> package has a build script or a proc-macro target, so no attribute, manifest spelling or
> clippy configuration file lowers a denied lint in code that run compiles; the `clippy` cfg is
> not used; the text matching of lint attributes and manifest keys is early messages, not the
> gate. (2) No `strip_rust` view blanks a byte rustc reads as code in its editions. (3) The
> guard is best effort.

Its "Reviewers check" line is in `docs/PRINCIPLES.md`.

## Requirements on future callers
- **A new denied lint** goes into `REQUIRED_CLIPPY` (or, for a rustc lint, `DENIED` and a crate
  root or workspace `forbid`), so the flags and the manifest check cover it.
- **A new scan of Rust source or manifests for a rule rustc can enforce** asks rustc (a flag on
  the judged run, a fixture compile) instead of matching text; one that can't reads as code
  whatever it can't place, gets a case in task 2's harness, and says in its spec why rustc
  can't decide it.
- **A first-party build script or proc-macro crate** (none on main) comes with a `design`
  issue first: it runs inside the judged build, where it can replace the clippy step's flags
  and configuration for its crate (item 5).
- **First-party code under a `cfg` or feature the judged clippy run doesn't enable** (another
  target, a feature off by default) is linted by another judged run, or the PR that adds it
  says it isn't and files an issue.
- **The first first-party macro another crate expands** (`#[macro_export]`, a proc-macro crate;
  none on main) comes with a `design` issue, or a fixture showing that rustc and clippy lint its
  body where it is expanded, since rustc drops `unsafe_code` in another crate's expansion
  (#554). A macro of the same crate that reaches `unwrap`, `expect` or `panic!` hides them
  from clippy (item 5): its body uses the checked forms the lints ask for.
- **A new edition** gets its own view in `strip_rust` if it changes the lexer, and a run of
  task 2's harness in that edition.

## Consequences
- **Easier:** a lint-level finding against the text matchers (a new attribute shape, a group, a
  key spelling) is a minor once task 1 is applied, unless the clippy run with the flags also
  accepts it; the variant chase ends for lint levels and clippy configuration. A lexer change
  has a referee: task 2's harness, not only a table of cases.
- **Harder:** the clippy step's command grows by 14 flags, and a local `cargo clippy` without
  them accepts a relaxation that CI then fails (`cargo xtask ci linux` doesn't pass them; the
  failure arrives one CI run later). The harness costs CI time within its budget.
- **Not covered:** third-party build scripts and proc macros, which run inside the judged build
  and are trusted by admission (CONSTITUTION 8 and 9); code the judged run doesn't compile (another
  `cfg`; the `clippy` cfg is reported only by a text scan), and macro expansions where clippy
  skips a lint (item 5), for invariant 1; lexer texts more than one edit from the corpus, for
  invariant 2; and the guard, which stays best effort (invariant 3). Until task 1 is applied,
  the text matchers are still the gate for lint levels, and their misses keep their grades.
