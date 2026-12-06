# 0036. A judge check trusts only state the PR can't write, fails closed on what it can't classify, and has a CI-run test that reaches each failing branch

Status: proposed (design issue #919, queued by the Planner of 2026-12-06, ops/tick/planner.md
step 2a, for the judge policy group retro 0007 saw forming). A process decision: it constrains
the judge (`ops/judge/`, the judge jobs of `.github/workflows/ci.yml`) and the tests of those
files in `ops/protected-tests/`, all in the process area `judge` (`ops/areas.toml`). It decides
no product rule: the product rules the judge checks (CONSTITUTION 3, 5, 8, 10) stay where they
are. Every fix it asks for in a protected file is an `ops/proposals/` file (CONSTITUTION 12).
It is about the judge, so its PR and its task run in the strict lane (ops/tick/review.md Lanes).
A design ADR merges 24 hours after the latest of: its PR marked ready, its last `ai-review`
success, the owner's last `/release`, unless the owner comments `/hold` (ADR 0011 §7;
ops/tick/design-technical.md step 5).
Amended 2026-12-06 (#944, #946, #949): line 7's list of product rules the judge checks
leaves out CONSTITUTION 9, which the judge also checks (no exemptions or own audits) and which
since #946 has a product part (`safe-to-deploy`, required by CI's `cargo vet`). The deciding
lines #946 and #949 added to `ops/judge/policy.py` are reached only by protected tests that
rerun under `python3 -I` (`tooling-deps/`, `dep-scan-every-file/`; task 1's input, on #938); the
open-by-default tooling set and the unpinned `--all-features` are #951, fixed in the owner PR for
#944's follow-ups (tooling is the closed set `tools/*` but `SHIPPED_TOOLS`, and `xtask/`; both
tests pin the `cargo metadata` arguments).

## The problem class
The Planner's group (#919): the open issues on the judge with no design covering them.

- #252: the trusted `judge-verdict` job restores `corpus-smoke-…`, `ref-smoke-v1-…` and, on
  nightlies, `exam-${{ github.run_id }}` with `actions/cache`, from the PR's cache scope, which
  the run's PR-code jobs (`untrusted`, `project-linux`) hold a token for. The judge grades
  against reference results PR code could have written.
- #817 CX.1: the records fast path (ci.yml `classify`) runs `records_only.py` on the test
  merge's diff against its first parent. A PR that repeats a protected-file edit already on
  main, plus a journal entry, has a test-merge diff of records only, so the fast path skips the
  full policy, whose signature check reads the PR's own commits. CX.14 is the guard's
  case-sensitive comparison of protected allocator paths.
- #633 CX.5: `sev_counts.py` gives an open security issue labeled `sev:urgent` (any `sev:`
  label outside the counted names) no count and doesn't count it as unlabeled, so the M4 and
  M10 gates pass with it open. CX.11: a copy of `gate.py` that publishes each milestone's own
  result as its `pass` passes every gate self-test, though it breaks the cumulative rule.
- #778 AS.5 (product `security`, `sev:medium`, M10): `policy.py`'s `walk` prunes every
  directory named `build`, `dist`, `worktrees`, `target`, `.build` or `DerivedData` at any
  depth, so a first-party crate under `tools/build/` is never read and gets `Policy: PASS`.
  #629 had fixed the same pruning for dependency packages only (`scan_dep`).
- #754: the reference cases of `ops/proposals/m1-decrypt-probe/test-unlock.py` print SKIP
  without qpdf, which the CI project jobs lack, so in CI a broken `reference.py` passes them.
- #783 CX.13: no test run by CI reaches `check_alloc_unsafe`, `check_alloc_crate` or the
  allocator branch of `check_packages` (selftest.py has no jpdf-alloc fixture; the
  proposal's `test-policy.py` has no manifest entry). CX.9 (a nightly rerun's artifact name)
  and CX.11 (a false positive in a raw C string) are in the same issue.
- #753: `reference.py` picks probe inputs by position, so a smoke-corpus change moves each probe
  id to another file and the ratchet compares unlike things (false `probe regressed`, and a
  regression on a file whose id moved goes unjudged).
- #648: polish of the applied dep-scan proposal (R4.1 non-UTF-8 paths fail closed with a
  traceback instead of a named line; R4.2 a whitespace test that covers one character of the
  set; R4.3 a nit).
- #759: the owner's apply of ops/proposals/m1-decrypt-probe.md.
- The chain #105 → #547 → #747 and #745 (closed): lint-level text matching, which ADR 0026
  decided (P15).

What the open ones share, #759 and the closed chain aside: the judge has no stated rule for three
things each check must get right, so each proposal got its own case right and the next finding
was the same gap one case over.

1. **What it may trust.** #252 trusts a cache scope PR code can write; #817 CX.1 lets a
   shortcut decide on a diff other than the one the full check reads.
2. **What it does with what it can't classify.** #633 CX.5 counts an unknown label nowhere;
   #778 AS.5 skips a directory by name and passes what it never read; #754 turns a missing
   tool into SKIP; #817 CX.1's fast path is wider than the check it skips; #753 compares ids
   whose meaning changed.
3. **Whether a test reaches each way it can fail.** #633 CX.11 and #783 CX.13 are failing
   branches that no CI-run test reaches or pins; #754 is a test that doesn't run in CI.

The class: a judge check whose verdict can pass on input it didn't trust, didn't read or didn't
classify, with nothing that fails when one of its failing branches is lost.

## Why point fixes don't converge
Each fix stated its own case. #629 made the dependency scan read every file of a package and
left `walk`'s pruning of first-party directories as it was (#778 AS.5). `sev_counts.py` gained
"no or several `sev:` labels count as unlabeled" and nothing about a label outside the names
(#633 CX.5). The records fast path (#564) was restricted to PRs into the default branch in
its own review, where a stacked PR could pass it (PR #709 R1.1, ops/lessons/judge-ci.md), and
audit 0008 found the mirrored edit (#817 CX.1). The gate self-test asserts the failing criteria of
each milestone but not the published `pass` (#633 CX.11). Each proposal brought tests for the
lines it changed; none had to show that the failing branches it didn't change were still
reached. The missing decision is what every judge check owes on these three points, so a
reviewer can hold the next proposal (#252, #817, #753, #754 are ready now, and each fix is one)
to it instead of to its own finding.

## The invariant
For every check whose result reaches a judge verdict (a policy violation, a gate criterion, a
ratchet regression, the fast path's skip):

1. **Trusted inputs.** Every input that decides the result is the judge's copy of the base
   commit, a protected file, GitHub data read with the judge's token, the PR's own commits as the
   full check reads them, or an output under test. Outputs under test are what PR code produces
   for grading (the `untrusted` job's CLI results and nextest JUnit, the `e2e-*` journey results
   of a project job): they are written by PR code by nature, so the judge reads each only from a
   job that ran in this run and is expected to produce it on this event, grades it against the
   inputs above, and never uses it as a reference, baseline, threshold, plan or set of what to
   grade (its platforms, its ids). Anything else that code of the run's PR-code jobs could have
   written (a cache entry, another artifact, a file in a shared directory) is used only after it
   is checked against one of the inputs above (a hash in a protected manifest), or is recomputed
   in the trusted job.
2. **Closed classification.** The check sorts what it reads into a named, finite set of cases.
   A value outside the set (an unknown label, an unreadable or undecodable path, a missing
   tool, an id the base plan doesn't know) fails the check, or is reported by name and fails
   the result; it never counts as a pass or as nothing. A skip, a pruned directory or a fast
   path never passes what the full check would fail: it applies only when every view the full
   check reads also qualifies.
3. **A test reaches each failing branch.** Each place where the check can turn its result to
   fail has a case, run by CI on every PR that runs the judge, that reaches it with input
   otherwise valid and asserts the published result (the `pass` field and the list of
   failures, not only a log line). A case that skips in CI doesn't count.

A reviewer can test a diff against it: "with input X the check passes / skips / never reaches
line N" is a violation.

## Enforcement
1. **Types:** can't be used. The judge is Python scripts run as separate
   processes from the base commit's copy, with no type checker in CI, and the inputs (labels,
   paths, caches) are strings from outside. A `match` with a failing `case _` is a pattern a
   reviewer checks, not a guarantee.
2. **A lint or gate:** clause 3 gets one (task 1). An `ops/protected-tests/` entry runs
   `selftest.py`'s `gate_unit` and `policy_unit`, which need only the standard library (its other
   unit checks import Pillow and numpy, which only the trusted judge jobs install, and `--e2e`
   needs the corpus; `policy_unit` also runs `signed_unit`, which needs `git` and `ssh-keygen`,
   so the entry lists them as tools, P5), with a line recorder from Python's standard library
   loaded into every Python process they start, over `policy.py`, `gate.py` and `sev_counts.py`.
   It fails when a deciding line never ran, unless an allowlist file in the entry names that line
   with the issue that will cover it, or the CI-run protected test that does. A deciding line is
   the statement that records one failure case: the append of that case's message (a
   `msgs.append` in `check_sources` or `check_alloc_unsafe`, a `fails.append` in `gate.py`, a
   counter increment in `sev_counts.py`), a `Report.add` that only one case reaches, or a
   non-zero exit; a `Report.add` shared by several cases (`check_sources`' `r.add(msg)`) is not
   one, since any case reaches it. `ops/protected-tests/` is not protected (P5), so this is a
   strict-lane PR, not a proposal; its Linux entry runs in `cargo xtask ci linux` on every PR
   (P5). `verdict.py`, `reference.py` and `records_only.py` stay outside it: the first two need
   Pillow, numpy or the corpus, and `records_only.py`'s failing outcome is a `false` on stdout,
   which its own protected test (`ci-records-fast-path`) asserts; extending it to them needs a
   proposal that installs Pillow and numpy in the project jobs (ci.yml is protected). Clauses 1
   and 2 get no general gate: whether an input is trusted, or a set is closed, depends on what
   the check reads, and a text rule over ci.yml or the scripts would be the kind of matcher ADR
   0026 warns about. Each fix in the group brings its own test for its case (clause 3 holds them
   to it), and the measurement shows the branch exists and runs.
3. **A measurement:** task 1's report is also the measurement: the allowlist lines that name an
   issue count the deciding lines of the three files that no CI-run test reaches.
4. **Reviewer vigilance:** P24 (below) for the rest: clause 1 and 2 in every proposal for a
   judge file or a judge job, and the case each fix adds for clause 3.

## Verification
- **Task 1 on main:** before its allowlist is written, a run against main's `ops/judge/` must
  report the deciding lines of the three parts #783 CX.13 names (`check_alloc_unsafe`'s
  appends, `check_alloc_crate`'s `Report.add` calls, and the two `Report.add` calls of
  `check_packages`' allocator branch; selftest.py has no jpdf-alloc fixture), which shows it
  sees a real gap; the allowlist then lists them under #783. A scratch copy of `selftest.py`
  without its denied-lint attribute case (the policy fixture that makes `check_sources`
  append "relaxing denied lint(s)") must fail the entry, though the shared `r.add(msg)` still
  runs for the `unsafe` case.
- **What still passes it:** a test that reaches a failing line but doesn't assert its result
  (#633 CX.11's copy reached every line of `gate.py` and passed); a check that never had the
  failing branch at all (#633 CX.5's missing "unknown label" case and #778 AS.5's pruning are
  absent branches, not unreached ones); a case whose deciding line is a shared statement the
  definition above misses (two cases appending through one helper); lines reached only by
  `--e2e`, by a protected test that runs `python3 -I` (the recorder can't load there), or by a
  workflow step, which the allowlist names; and every file outside the three. Clause 2's absent
  branches and clause 1 are reviewer vigilance, checked against P24 in the proposals the group's
  issues produce.

## Issues in the group
| Issue | Outcome | Why |
|---|---|---|
| #252 | kept (its own pick, `ops-sev:high`) | Clause 1's instance. Its proposal checks each restored cache against a protected hash or recomputes it in the trusted job, covering the `exam-${{ github.run_id }}` key too, with a test (clause 3). The same session found that `judge-verdict` downloads `pattern: e2e-*`, which on a PR run (where `project-macos` doesn't run) also takes an `e2e-macos` artifact PR code might upload with the run's token, the step #252 argues: an output under test from a job that didn't run (clause 1); and the `probe-plan` artifact, the plan of what `verdict.py` grades, is downloaded by name with no check against a protected source (clause 1's "another artifact"). Both are commented on #252, whose proposal covers them. |
| #930 | filed by this design (PR #929 R2.1; `ops-security`, `ops-sev:medium`) | Clause 1's instance: `verdict.py` takes the set of e2e platforms from the e2e results' own keys, so a Linux report written by PR code can mark macOS journeys passed on a PR run. |
| #817 | kept (its own pick, `ops-sev:high`) | CX.1 is clause 2's instance: its proposal runs the fast path only when the PR's merge-base diff and the test merge's diff are both records only, with a test of the mirrored edit. CX.14 is in the guard, outside this ADR (the guard is not the judge; the judge's signature check is the gate), and stays #817's own fix. |
| #633 | kept (`ops-sev:medium`, not picked by rule i) | CX.5 is clause 2's instance (a `sev:` label outside the counted names counts as unlabeled), CX.11 clause 3's (assert the published `pass` with a high-issue fixture that fails M4 and every later gate). Its grade is its own (ADR 0027 clause 7); this ADR doesn't change it. |
| #778 | kept (product `security`, `sev:medium`, M10) | AS.5 is clause 2's instance (a prune wider than the full check). The track and milestone stay ADR 0009's and ADR 0027's. |
| #754 | kept (its own pick, after #566) | Clause 3's instance: a case that skips in CI doesn't count, so qpdf goes into the project jobs, or the reference cases get an entry on a platform that has it. |
| #783 | kept (`ops-tier:3`) | CX.13 is clause 3's instance; task 1's allowlist names its lines under #783 until its move and manifest entry land. CX.9 (artifact naming) and CX.11 (a false positive, which P15 clause 2 allows) are independent of this class. |
| #753 | kept (its own pick) | Clause 1 and 2: probe ids are derived from the input's content (its blob hash), not its position; an id may be "not judged" only because its file left the smoke manifest, which is protected (clause 1), and an id the base plan still lists but the run lacks fails (clause 2). |
| #648 | kept (`ops-tier:3`) | R4.1 already fails closed; naming the path is clause 2's "reported by name". R4.2 strengthens a test, R4.3 is a nit. Independent work. |
| #759 | kept (`owner-todo`) | The owner's apply; nothing here changes it. #754 and #753 build on it. |
| #629 | closed | Its fix (`scan_dep` reads every file of a dependency) is the history #778 AS.5 repeats for first-party directories; nothing open. |
| #105, #547, #747, #745 | closed | Lint-level text matching, decided by ADR 0026 (P15). |

No issue is superseded: each is a concrete fix this ADR only states the rule for. None is
frozen (no `design-pending`): the group's ready issues keep their picks, and P24 applies to
their PRs from this ADR's merge.

## Tasks
| # | Task (one issue, one PR, ≤ 1500 added lines, at most one new trait family, tool or crate) | Depends on |
|---|---|---|
| 1 | `ops/protected-tests/judge-failing-lines/`: the clause-3 measurement over `policy.py`, `gate.py` and `sev_counts.py` through `gate_unit` and `policy_unit` only (Enforcement 2: no Pillow or numpy in the project jobs; tools `git` and `ssh-keygen`), its Linux and macOS manifest entries, the allowlist with an issue or test per line, the manifest count in `the_committed_manifest_passes_its_checks` and specs/tooling/protected-tests.md's "entries on main" paragraph (ops/lessons/judge-ci.md), and the Verification runs recorded in the PR (about 500 lines). Strict lane. It is a stricter check of the judge's own tests, so `ops-tier:3` (ops/tick/record.md Discoveries). | #919 |

Each task issue carries `Designed in: #919` and `Depends on:` lines
(ops/tick/design-technical.md step 5).

## What reviewers check against
P24, added to ops/PRINCIPLES.md:

> **P24. A judge check trusts only state the PR can't write, fails closed on what it can't
> classify, and has a CI-run test that reaches each failing branch**
> - **Invariant:** for every check whose result reaches a judge verdict (a policy violation, a
>   gate criterion, a ratchet regression, the records fast path's skip): (1) each input that
>   decides it is the judge's copy of the base commit, a protected file, GitHub data read with
>   the judge's token, the PR's own commits as the full check reads them, or an output under test
>   (CLI results, test and journey reports), read only from a job that ran in this run and is
>   expected on this event, and never used as a reference, baseline, threshold, plan or set of
>   what to grade; anything else PR code in the run could have written is checked against one of
>   those or recomputed in the trusted job; (2) a value outside the check's named cases fails it
>   or is reported by name and fails the result, and a skip, prune or fast path applies only when
>   every view the full check reads also qualifies; (3) each place that can turn the result to
>   fail has a case run by CI on every PR that runs the judge, with otherwise valid input,
>   asserting the published result; a case that skips in CI doesn't count.

with its Decided in, Enforced by, Reviewers check and Paths lines (`ops/judge/`,
`.github/workflows/ci.yml`, `ops/proposals/`, `ops/protected-tests/`). Reviewers of a PR on those
paths get it in their brief (ops/tick/review.md). P15 still decides how the judge reads Rust
source and lint levels; P24 doesn't reopen it.

## Requirements on future callers
- A new judge check, gate criterion or ratchet key states its named cases and what an input
  outside them does, and adds a case for each failing branch and for one outside value.
- A new cache, artifact or shared file read by `judge-verdict` or another trusted job names the
  protected source it is checked against, or is recomputed there.
- A new fast path, skip list or pruned directory says which full check it stands in for and
  shows, with a test, that it passes nothing that check fails.
- A new protected test of a judge file that needs a tool lists the tool (P5) and runs in CI, or
  says which CI-run test covers the same branches.
- A proposal that touches `policy.py`, `gate.py` or `sev_counts.py` keeps task 1's entry
  passing once it exists, adding to its allowlist only with an issue or test named; one that
  touches `verdict.py`, `reference.py` or `records_only.py` meets clause 3 with its own CI-run
  test.

## Consequences
- Easier: a judge proposal has one rule to be reviewed against, so its review rounds stop
  finding the neighbouring case one at a time; the allowlist makes the unreached failing
  branches countable.
- Harder: each judge proposal carries a test per failing branch and an outside-value case, a
  little more work for each of #252, #817, #753, #754 and #633.
- Not covered: how honest an output under test is: a PR's own test and journey reports are
  written by its code, so clause 1 bounds only which of them the judge reads and what it uses
  them for, and their content is as honest as the PR (CONSTITUTION 14, the review); the guard
  (`.claude/hooks/guard.py`), which is best effort before the judge (P15 clause 3 for Rust text;
  #817 CX.14 for protected paths); the driver; whether a check tests the right property (a check
  can be closed, trusted and fully reached and still miss a rule); assertions on reached lines
  (Verification); and the e2e corpus runs, which only the trusted `reference` job can do. Task 1
  is `ops-tier:3`, which rule i doesn't pick: until the owner or the tier rules move it, P24's
  reviewer checks are the whole enforcement.
