# Proposal: one-pass Rust lexer for the `unsafe` scans (#554)

Status: **applied**. The diffs in `ops/proposals/rust-lexer-strip/` (`policy.diff`,
`selftest.diff`, `guard.diff`) went in with 6c0cb7c (PR #675, #646); the test moved to
`ops/protected-tests/rust-lexer-strip/test-strip.py` as the manifest entries
`rust-lexer-strip-policy` and `rust-lexer-strip-guard` in the owner's signed commit for #677,
2026-12-05 (ADR 0014). Proposed for #554 (sev:high, rule d), 2026-11-29.

## Problem

The judge's `.rs` scan (`ops/judge/policy.py` `strip_rust`, used by `check_sources` for
first-party code and by `check_deps` for every registry package) and the guard's Rust check
(`.claude/hooks/guard.py` `strip_code`, run on every Write and Edit of a `.rs` file) blank
comments and literals with regexes applied one after another. Comments go first, then strings
(then, in the judge only, char literals). So:

- **A string that holds `//` hides the rest of its line.** The comment regex eats it, along
  with the closing quote. The string regex then pairs the quote left open with the next one,
  which may be lines later, and blanks all the code in between. The commonest trigger is a URL:
  `#![doc(html_root_url = "https://docs.rs/...")]`.
- **A char literal holding `"`** (`'"'`, `b'"'`) opens a string in the judge, which blanks
  strings before chars. The guard has no char rule at all.
- **Nested block comments** (`/* /* */ */`) close at the first `*/`, so a quote after it
  pairs with a later one.
- **Raw strings with hashes, raw identifiers, lifetimes and literal suffixes** are each read
  slightly differently from rustc, and every difference lets a quote pair up wrongly.

Text that rustc compiles as code is then blanked, so `unsafe` in it passes both scans. PR #553
(R1.2, R2.3, R4) showed why it matters even under `#![forbid(unsafe_code)]`: rustc doesn't
report `unsafe_code` in code that comes from another crate's macro (lints are dropped in
external macro expansions). An agent can therefore put an `unsafe` block, hidden behind a
`"//"`, in a `macro_rules!` body of crate x, and crate y compiles it under `forbid`. The same
string trick hides the keyword in a third-party crate from `check_deps` (CONSTITUTION 8), and
from `cargo xtask admit`, which runs `check_deps` on its probe (`xtask/src/admit.rs`,
`UNSAFE_SNIPPET`).

**Evidence.** On the 17,003 `.rs` files of this machine's cargo registry cache (208 MB, many
crate versions), main's `strip_rust` misses every `unsafe` in 18 files that hold real
`unsafe` code: `itoa` 1.0.18, `log` 0.4.17 and 0.4.25, `bitflags` 1.3.2, `either` 1.13.0,
1.16.0 and 1.19.0, `proc-macro2` 1.0.95, 1.0.106 and 1.0.107, `reqwest` 0.12.28
(`src/connect.rs`), `rustix` 1.1.2 and 1.1.4 (`src/buffer.rs`), `jobserver` 0.1.35,
`backtrace` 0.3.65, `wasm-bindgen` 0.2.130, `zmij` 1.0.21 and `fearless_simd` 1.3.0. In each,
a URL string in a doc attribute (`"https://docs.rs/..."`) or a `b"//! ..."` byte string opens
the gap. Those crates would pass `check_deps` and the admission's `unsafe` step today. None of
them is in the workspace now: `cargo metadata` lists no registry package, so `check_deps`
scans nothing on main, and `policy.py --root . --deps` passes before and after the change. The
first-party path (the guard and `check_sources`) is live on main. With the proposal, the 18
files are flagged, and the only other change in the whole cache is a false positive (below).

## The change

`strip_rust` becomes a lexer that finds comments and literals in **one left-to-right pass**
(Rust Reference, Tokens). The same code goes, word for word, into both files (the guard must
stay standalone and Python 3.9 compatible). It is about 165 lines with comments, and the
`policy.diff` hunk shows it in full. Its rules:

- `//` to the end of the line is a comment. `/* ... */` is a comment, and block comments nest.
- `"..."` takes escapes (a backslash skips the next character, a line break included).
  `b"..."`, and `c"..."` from edition 2021, do the same.
- `r"..."`, `r#"..."#`, `br##"..."##` and, from edition 2021, `cr"..."` are raw: no escapes,
  closed by `"` followed by as many `#` as opened them.
- A char literal is `'x'`, or `'` and one escape (`\n`, `\r`, `\t`, `\\`, `\0`, `\'`, `\"`,
  `\x` and two hex digits, or `\u{...}` holding hex digits and any number of `_`, so it has no
  length bound), then `'`. `b'x'` is a byte char. Any other `'` starts a lifetime or a label, and its
  name (also `'r#name` from edition 2021) is code. A lifetime's name never starts a literal.
- A literal prefix (`r`, `b`, `br`, `c`, `cr`) counts only at the start of an identifier.
  Identifier characters are ASCII letters, digits and `_`, plus every non-ASCII character
  except Rust's non-ASCII whitespace (U+0085, U+200E, U+200F, U+2028, U+2029). That is a
  superset of XID_Continue in any Unicode version, so an `r` inside an identifier is never read
  as a prefix where rustc sees an identifier. Outside literals and comments, rustc rejects the
  other characters.
- A raw identifier `r#name` is code, and so is a literal's suffix (`"x"r`, `'a'b`). Neither
  starts a literal.
- One leading byte order mark is dropped (rustc drops one; a second is an error there). A first line that starts with `#!` is dropped too
  (a shebang), unless the next token past whitespace and non-doc comments is `[`, which makes it
  an inner attribute (rustc's rule; a doc comment ends that search).
- Each comment becomes `" "`, each string `'""'` and each char `"' '"`, followed by the LF line
  breaks it held. `check_sources` reads each file with `newline=""` (`read_rust`), so a lone CR
  stays a CR, as rustc reads it (a `//` comment ends only at LF), and it counts lines at LF only
  (`split("\n")`, not `splitlines()`, which also breaks at FF, VT, U+2028 and other
  separators). Its line numbers then match rustc's; today a multi-line comment or string
  shifts every later line. `check_deps` reads with `read_rust` too.
- **Fail closed:** an unterminated comment or literal leaves the rest of the text as code.
- **Editions:** in editions 2015 and 2018, `c"x"` and `cr"x"` are the identifier `c` or `cr`
  followed by a string. `cr"\" "; unsafe {}; ""` hides the keyword under one reading and not
  the other. The scans don't know a file's edition, so every caller lexes both ways
  (`modern=True` and `modern=False`) and reports `unsafe` found in either: `rust_views` in
  `policy.py` (it returns one view when the two are equal), and `strip_code` in the guard (it
  joins both).
- **Linear time:** the loop jumps between interesting points with `re.search` over a single
  character class or fixed strings, with a one-character lookbehind, so no pattern backtracks.
  Main's regexes take minutes on hostile shapes such as `"/*" * 500000` (the test's `--skip-time`
  note). The new lexer takes about 12 s for both views over the 208 MB cache (main's regexes:
  2.6 s), and about 0.3 s per hostile megabyte.

Callers: `check_sources` scans each view and reports each message once. `check_deps` counts a
file as holding `unsafe` when any view does. `check_rust` in the guard is unchanged apart
from `strip_code`. Nothing else uses these functions.

`selftest.diff` adds a line to `policy_unit`'s fixture, `fn h(){ let u = "https://x"; unsafe
{ } let v = ""; }`, and expects `lib.rs:8`. `guard.diff` adds three cases to the guard's
self-test: a URL string, a `'"'` char (both must block) and a nested block comment holding the
keyword (must pass).

## Test plan

From the repo root of a checkout with the diffs applied:

```sh
python3 -I .claude/hooks/guard.py --selftest                     # 217/217 (main: 214)
python3.12 ops/judge/selftest.py                                 # the policy unit, in CI's judge
python3.12 ops/proposals/rust-lexer-strip/test-strip.py --policy ops/judge/policy.py
python3 -I ops/proposals/rust-lexer-strip/test-strip.py --guard .claude/hooks/guard.py
python3.12 ops/judge/policy.py --root . --deps                   # PASS, as before
```

`test-strip.py` takes the file under test as its argument (P5). Its 56 cases include each
hiding form above, controls that main's regexes already get right, the unterminated forms, and
the negatives (the keyword inside every comment and literal form must stay hidden). It also
checks line numbers, `check_sources`' report on files written as bytes (a lone CR in a
comment; FF, VT and U+2028 that are not line breaks), the guard's `check_rust` blocking each
visible case, and a time bound on fourteen hostile shapes of about 1 MB. On main's files (`--skip-time`, since
main's regexes take minutes on those shapes), the policy run fails 30 checks and the guard run
56. With the diffs applied, both pass. Checked in this PR's session on macOS: Python 3.9.6 for
the guard, 3.12 for the policy (`tomllib`). Main's `policy_unit` with the new fixture line
fails on `lib.rs:8`, and main's guard fails the two new blocking self-test cases.

Mutations checked: removing each rule (suffix skip, lifetime names, raw identifiers, the
non-ASCII identifier class, the whitespace exclusion, kept line breaks, nesting, fail closed,
the edition split, escaped chars, bounding `\u{...}` to six digits, the `\x` escape, the
shebang rule both ways, the doc-comment stop (`/**`, `/*!`, and `/**/` read as no doc
comment), the byte order mark, `newline=""`, LF-only line
counting) makes at least one case fail. One mutant survives: reading
`'''` or a char holding a line break as a char literal. rustc rejects both, so no compiled code
can hide that way.

## What it can't see

- **A false positive:** `r#unsafe` (a raw identifier, legal Rust) is flagged. In the cache, only
  `wasm-bindgen-macro-support` 0.2.130 `src/parser.rs` has one. This fails closed. A
  dependency that needs it goes through `ops/judge/unsafe-allowlist.txt` or a later change.
- **Files the scans don't read:** text pulled in by `include!`, or mounted with `#[path]` from
  a file not ending in `.rs`, and the directories `walk` prunes (`SKIP_DIRS`). For
  dependencies that is #629. This proposal doesn't change `walk`.
- **Tokens built at compile time:** a proc-macro or build script can produce the keyword from
  pieces. That is not text in any file. Admission and review see it, and the scans can't.
- **The guard's Edit check lexes `new_string` alone**, without the file around it. A fragment
  that closes a string open in the file, or a keyword split across two edits, still passes the
  guard. The guard is the first layer. The judge scans whole files.
- **rustc's external-macro lint gap** stays: `forbid(unsafe_code)` in crate y still doesn't see
  `unsafe` from crate x's macro. With this lexer, that `unsafe` is a code token in crate x's
  `.rs` text, which `check_sources` reports. Hiding it now needs one of the forms above.

## Interactions

- **`ops/proposals/allocator-exception.md` (#512, not applied):** its copy of `policy.py` keeps
  main's `strip_rust` and adds `strip_rust_lines`, which has the same order flaw (#632, AS.2).
  This lexer keeps line breaks, so `strip_rust_lines` can become `strip_rust`. If the owner
  applies that proposal first, re-cut `policy.diff` on top of it (the hunks that touch
  `strip_rust` and `check_sources` move). #632 is the place to change the allocator proposal's
  own copy.
- **#629** (the dependency walk prunes `build/`, `target/` and other `SKIP_DIRS`, and reads
  only `.rs`) is separate. Its fix changes `walk` and `check_deps`, and it can reuse
  `rust_views`.

## Apply

1. In one signed commit: `git apply ops/proposals/rust-lexer-strip/policy.diff
   ops/proposals/rust-lexer-strip/selftest.diff ops/proposals/rust-lexer-strip/guard.diff`,
   then run the test plan. The guard change takes effect on the next tool call (the hook reads
   the file each time).
2. Close #554 with the commit. The proposal's directory then keeps the `.md` and `.diff`
   records. Once ADR 0014's protected-test runner exists, `test-strip.py` moves into
   `ops/protected-tests/` (P5).

## Risk if not applied

Any agent session can write `unsafe` into a first-party crate behind a URL string. Neither the
guard nor the judge sees it, and when the code sits in a macro expanded by another crate,
`forbid(unsafe_code)` doesn't either. The first third-party crate to enter the workspace is
scanned by a check that misses `unsafe` in `itoa`, `log`, `bitflags` and other common crates.
