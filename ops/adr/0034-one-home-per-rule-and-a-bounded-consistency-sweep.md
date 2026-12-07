# 0034. Each rule has one normative home; drift is caught by lints, a write-time line and a bounded sweep, and only mechanical cases are fixed without the owner

Status: proposed (design issue #865, the route of the owner's endorsement of #857,
https://github.com/jacobdam/jpdf3/issues/857#issuecomment-7440896925, made before PR #868
reached main, so it endorses #857's body as it stood then; and #901, the route of the owner's
ruling on #865, https://github.com/jacobdam/jpdf3/issues/865#issuecomment-7450327489, which
names option 3 of the Design question there). A process decision; also product: its lints and
its sweep read the product's descriptive docs (PLAN.md, `specs/`) and fix them in the mechanical
cases. Amends ADR 0011 §1's Audit row (the audit also runs the consistency sweep). Touches no
protected path. It decides which side of a contradiction a session may change by itself, so it
is about which text instructs: its PR and every task that writes its rule into an instruction
file run in the strict lane (ops/tick/review.md Lanes). A design ADR merges 24 hours after the
latest of: its PR marked ready, its last `ai-review` success, the owner's last `/release`,
unless the owner comments `/hold` (ADR 0011 §7; ops/tick/design-technical.md step 5).
Amended 2026-12-06 (the owner's ruling on #958, option 2): ADR 0014 invariant 5 is the one
exception to invariant 1's records rule. An applied proposal's Status line is edited once, to
name the commit and PR that applied it and the manifest entries that test it, and its copies
of protected files are deleted; nothing else in an applied proposal changes. ADR 0014 task 5
(#427) carries it out for the older proposals.

## The problem class
On 2026-12-05 the owner swept the instruction files, ADRs, principles and product docs by hand
for contradictions (#857's body lists what it found). It produced #845 and #846 (fixed in PRs
#849 and #850), four owner rulings (#840, #841, #842, #843), a protected-file proposal (#844,
PR #851, applied in #855) and a design question (#848, now ADR 0030). The findings fall into
five patterns:
- **stale conditions:** "takes effect when #807 lands" with #807 closed;
- **wrong paths and citations:** `ops/driver.sh`; "TICK rule j" for what is now
  ops/tick/planner.md step 4 (a), its Fresh gate item; a step 4a deferral that doesn't exist;
  CONSTITUTION §4 cited for rule 5;
- **missing amendment notes:** ADRs 0001, 0010, 0011 and 0015 amended by later ADRs whose
  Status lines didn't say so (ADR 0030, merged after the sweep, amends ADR 0011 §1 and ADR
  0011's Status still doesn't name it; #890, ADR 0030's task 1, adds the note);
- **one rule stated in several files, one copy updated:** P16 against ADR 0027 clause 6;
  ops/tick/review.md's state table against ops/tick/design-technical.md step 5; AUTOMATION.md
  against ops/TICK.md (the `human` label, the guard list, the `owner-todo` list);
  ops/tick/retro.md against AUTOMATION.md §11;
- **docs against code:** specs/cli/jpdf-cli.md on `/Encrypt null` against
  crates/jpdf-engine/tests/open.rs; "last 20 sessions" in ops/tick/planner.md against the work
  records of `xtask/src/next_session.rs`; a thrash detector AUTOMATION.md §8 describes and
  nothing implements.

The class: **one rule has several homes, and nothing notices when they part.** A change updates
the copy its author was looking at, the others go stale, and every later session reads both
sides and picks one.

## Why point fixes don't converge
Each fix (PRs #849 and #850, the rulings on #840 to #843) corrected the copies the sweep had
found; the next rule change starts the next drift, because:
- no session type looks for it. The audit reviews only what merged since the last audit, and
  its "reconcile PLAN/issues/labels with reality" line (ops/tick/audit.md, Housekeeping) has no
  procedure. The retro curates `ops/lessons/` and measures instruction bytes. `cargo xtask
  check-instructions` checks section references and where decisions are filed (P17, P18), not
  what two files say;
- the author of a rule change is never asked where else the rule is stated. P17 says a rule a
  session type follows lives in one instruction file, but descriptive docs (AUTOMATION.md,
  PLAN.md, spec prose) restate rules freely, and nothing asks a PR to list them;
- nothing decides which side wins, so a session that notices a contradiction either asks the
  owner or guesses. The missing decision was the precedence rule, and the owner has now made
  it: option 3 of the Design question on #865.

## The invariant
1. **One normative home.** Every rule has one normative home: the CONSTITUTION, an owner
   instruction, a numbered ADR (either folder), a principle (docs/PRINCIPLES.md,
   ops/PRINCIPLES.md), an instruction file (ops/TICK.md, `ops/tick/`, `ops/lessons/` outside
   `pending/`, CLAUDE.md) or docs/PRODUCT.md. These are the **normative files**. AUTOMATION.md,
   PLAN.md, the README files and the prose of `specs/` are **descriptive docs**: they describe
   or point to a rule and never decide one. Records (P17's list: journals, pending lessons,
   retros, audits, `ops/proposals/`, and the bodies of numbered ADRs) keep what they say; only
   an ADR's Status lines are edited, to note an amendment. P17 already keeps one home per rule
   among the instruction files; this extends it to the descriptive docs.
2. **The precedence rule (the owner's ruling, option 3).** The CONSTITUTION and the owner's
   untagged instructions win over every file. Otherwise, when two homes disagree:
   - **a session fixes by itself** only the mechanical cases: a descriptive doc that disagrees
     with a normative file or with the code (the doc is changed to match, or its restatement
     replaced by a link); a stale condition (a condition on an issue that closed as completed;
     an issue closed as not planned leaves a condition that never held, which is not
     mechanical); a wrong path or citation (one whose intended target is not in doubt); a
     missing amendment note (a later ADR says it amends an earlier one, or an instruction line
     carries out an owner instruction, and the earlier ADR's Status doesn't say so: the note is
     added to the Status, nothing else changes);
   - **the owner rules** on any disagreement between two normative files (ADR against ADR, ADR
     against principle, ADR or principle against an instruction file, two instruction files),
     through one issue per contradiction with options, as #840 to #843 did;
   - a docs-against-code case where the code may be wrong becomes a `bug` issue, not a doc
     edit; a protected file changes only through `ops/proposals/` (as #844);
   - a mechanical fix never edits a line that carries out an owner ruling: that case goes to
     the owner too, so no session reverts a ruling. A line carries out an owner ruling when the
     last PR that changed its meaning (found with `git log -L` or blame, then `gh pr view`) has
     an `Owner instruction:` line, or its body says it applies an owner ruling or was made at
     the owner's request in an owner interactive session (PR #850's "at the owner request"),
     or it has a commit signed with the owner's key (`ops/judge/allowed_signers`). The commit
     author proves nothing: the agent commits as the owner's account (CONSTITUTION 1). When the
     verifier can't tell, the case goes to the owner.
3. **Verified before changed.** A fresh verifier (a subagent that did not find it, or Codex
   through `ops/driver/codex-review.sh`) confirms each sweep finding, and its class under
   clause 2, before any file changes. Each fix is in a PR with the usual review.
4. **Every rule change names its other homes.** A PR that changes a rule in a normative file
   has an `Other homes:` line in its body: each other file that states the rule, updated in the
   PR or left with a reason, or `none`.

## Enforcement
1. **types:** none. The homes are prose, and no type can say what two paragraphs mean.
2. **a lint or gate:** four checks in `cargo xtask check-instructions` (tasks 1 to 4), so CI
   catches the mechanical patterns at the PR that introduces them. The paths, references and
   conditions checks read the live files (the check's existing definition: every file but the
   records) that are Markdown, except the protected files (`ops/judge/protected.txt`), which
   no session may edit or opt out. The amendments check reads only the Status paragraph (from
   `Status:` to the first blank line) of each numbered ADR; the other checks never read an
   ADR, since a record keeps the paths and citations it was written with (P17, P18):
   - **paths:** a backticked token that starts with the name of a tracked top-level directory
     followed by `/`, or is the name of a tracked root file, and names no tracked file or
     directory and nothing `git check-ignore` matches (runtime state and build output such as
     `ops/state/picks.tsv`, `ops/HALT` or `apps/web/dist/` are untracked on purpose). Tokens
     holding `<`, `>`, `*`, `{`, `…`, a space, or a placeholder (`YYYY`, `MM`, `DD`, `HHMM`,
     `NNNN`, or a path segment or file stem that is lowercase letters followed by one `N`, as
     in `mN.md`, so that CamelCase names such as `ActionNamed.tsv` are still checked) are
     skipped. Misreads: a path a
     task will create, an example. A first count of the rule on this branch, before these
     exclusions, found about 87 hits (round 1 of PR #903); task 1 counts them again with the
     exclusions and fixes or opts out each, and if that would take it over the size rule it
     is split, the check reporting without failing until the part with the fixes merges;
   - **references:** `<path under ops/tick/> step <n>[letter]` whose file has no step `<n>`
     (a top-level numbered item, or a lettered sub-step the file names); `CONSTITUTION <n>` and
     `CONSTITUTION rule <n>` with no rule `<n>`, and `CONSTITUTION §<n>` with no section `<n>`;
     a bare `P<n>` defined in neither principles file; `ADR <four digits>` held by neither ADR
     folder. Misreads: a step number of another file named earlier in the sentence (only the
     path immediately before `step` decides), a `P<n>` that means something else (a phase, a
     priority). It catches only targets that don't exist: a citation of a target that exists but
     is the wrong one needs the meaning, so it is no lint's: the sweep finds it in the Markdown
     files it reads, and one outside them (CONSTITUTION §4 cited for rule 5, in Cargo.toml) is
     not covered (Consequences). So are TICK rule letters: rules a to k all exist, and "TICK
     rule j" for what now lives in ops/tick/planner.md step 4 (a) was wrong by meaning; a moved
     `§2` rule cited by TICK section is already P17's check;
   - **amendments:** an ADR X whose Status paragraph has a sentence starting `Amends` that
     names ADR Y (up to the sentence's end), while Y's Status paragraph doesn't name ADR X.
     Only that form states X's own amendments: a sentence with another subject ("ADR 0028
     amends §3", in ADR 0011's Status, reporting an amendment of ADR 0011) is not read as one.
     Misreads: an amendment stated another way ("and amends ADR 0011 §1", ADR 0030) or only in
     the body, which is not checked, so task 3 first rewrites each such statement as an
     `Amends` sentence in the Status (an amendment note, which invariant 1 allows);
   - **conditions on issues** (`--issues`, needs GitHub, so not a CI step): "until #N", "when
     #N lands", "once #N lands", "takes effect when #N", "before #N" (and `merges`, `closes`
     for `lands`) in a live file, where #N is closed. It prints the close reason, since clause
     2 treats completed and not planned apart. It runs at the start of every sweep (3 below).
     Misreads: a condition that is history ("before #N, the rule was ...").

   A line opts out of a check with `<!-- lint-ok: <check> <reason> -->` at its end or alone on
   the line before it; the check lists the opt-outs it honoured, so a reviewer sees them. Not
   a judge gate: a CI gate is protected and these checks are the agent's own tooling, in `cargo
   xtask ci linux` as `check-instructions` already is.
3. **a measurement:** the **consistency sweep**, run by every audit (task 5), with the counts
   of 5 below:
   - **merge-triggered part:** for each normative file changed by a PR merged since the last
     audit, a fresh sweeper subagent reads the changed rule and every file that cites it (by
     the ADR number, the principle ID, or the file and step) or that the PR's `Other homes:`
     line names, and lists each disagreement with both passages quoted;
   - **rotating slice:** one slice of `ops/sweep-slices.md` (task 5 writes it): the slice after
     the one the newest audit record's `Sweep slice:` line names, so the list itself never
     changes to advance. Every live Markdown file the lints read, every numbered ADR's body
     (normative, though no lint reads it), both principles files and the protected Markdown
     files (CONSTITUTION.md, ops/judge/CONTRACT.md and the others of `ops/judge/protected.txt`,
     read though no lint reads them; a finding against one goes through `ops/proposals/`) are in
     exactly one slice, each slice fits one sweeper subagent (about 60% of its context), and
     there are at most 10 slices, so every file is swept within 10 audits (an audit is due every
     10 product merges or 7 days);
   - **bound:** the sweeper's list is candidates, not findings. At most 15 candidates per
     audit go to the verifier, in this order: those an earlier audit carried over, then the
     merge-triggered part's, then the slice's. The rest are listed in the audit record as
     carried candidates for the next audit. A candidate the verifier confirms is a finding:
     it goes into the posted `**Audit review (consistency)**` report (IDs `AD.<n>`), so
     ops/PRINCIPLES.md P19 holds for it unchanged. Each finding is filed by the change that
     fixes it (ADR 0030): a mechanical fix in the audit PR or one issue per change, an owner
     ruling as one issue with options and `owner-todo`, a `bug` issue, or a protected change
     with its `ops/proposals/` file (ops/TICK.md §0). Every issue the sweep or a lint files for a
     contradiction carries the label `drift`: the issue that states the contradiction, never a
     route of an owner ruling on it or a task that fixes it.

   The audit, not a new session type: the audit already reads the merged range on a cadence of
   at most 7 days, so the merge-triggered part costs one subagent in a session that exists, and
   a new pick would add a type file, scheduler code and a routing row (P17) for work that fits
   the audit's bound. Drift where one home cites the other lives at most until the next
   audit; a restatement with no citation waits for its slice, up to 10 audits (Consequences).
   The lints and the `Other homes:` line catch part of it at the PR.
4. **reviewer vigilance:** the `Other homes:` line (invariant 4) is stated once, in
   ops/tick/review.md, which every autonomous session that opens a work PR reaches by its
   `Next:` lines; owner interactive sessions, which don't load it, get it from a CLAUDE.md
   line (task 5). Its form:
   `Other homes: none` or `Other homes: <path> updated; <path> left: <reason>; ...`. The
   reviewer brief quotes the line and asks the reviewer to search the repository for the
   changed rule's key terms and report a home the line misses (a minor; a home that now
   contradicts the change, a major). The light lane's `AUTOMATION.md now false:` lines (ADR
   0012 §1) stay as they are and count as the AUTOMATION.md entries of the `Other homes:` line.
   Existing restatements in descriptive docs are replaced by a link as they are touched (a PR
   that changes a rule and finds it restated in a descriptive doc), or by the sweep when one
   disagrees, never in one large PR: AUTOMATION.md alone restates most of the core.
5. **the measure** (ADR 0018: measured, never a gate): each audit record has a `## Consistency
   sweep` table: findings by layer (lint, missed at write time, sweep part), by pattern (the
   five above), by outcome (fixed, owner ruling, `bug`, proposal, rejected by the verifier),
   and the count of `drift` issues with `origin:owner` created since the last audit (the
   contradictions the owner found first). `cargo xtask metrics` reports `drift` issues per week
   by origin (task 6). Success: the owner-found count trends to zero, and a pattern a lint
   covers stops appearing in the sweep's findings.

## Verification
- Each lint task tests a fixture per misread, and per pattern instance from #857's body that its
  check can catch (the `ops/driver.sh` path, "takes effect when #807 lands", ADR 0011 without
  ADR 0030 in its Status), plus a made-up reference to a step that doesn't exist for the
  references check; it fixes every hit on main in the same PR (the mechanical classes) or files
  it under clause 2. A lint that never fires still passes a clean main; the fixtures catch that.
  The instances that are wrong by meaning are no lint's: two are in Markdown (ops/tick/record.md
  citing a step 4a deferral that doesn't exist, "TICK rule j" across AUTOMATION.md lines 449 and
  450 at 6588d6d), and the replay below counts them; the third (CONSTITUTION §4 cited for rule
  5) is in Cargo.toml, which no slice holds (Consequences).
- Task 5 replays the sweep once, over the slices that hold ops/tick/record.md and AUTOMATION.md
  (one or two), on the tree at the parent of PR #850's merge commit (PR #850 merged two minutes
  before PR #849, so that tree has neither fix), and records in its PR how many of #845's and
  #846's findings in the files those slices hold the sweeper found and the verifier kept, the
  two wrong-by-meaning citations above among them. A sweeper that reports only what the lints
  find, or a verifier that confirms everything, still passes that replay; the measure (5) shows
  them over time, as owner-found `drift` issues and verifier rejections.
- A session that edits a normative side of a normative-against-normative contradiction breaks
  invariant 2; the reviewer of its fix PR checks the class against the verifier's output,
  which the PR quotes.

## Issues in the group
| Issue | Outcome | Why |
|---|---|---|
| #857 | superseded (closed by this ADR's PR) | its three layers and measure are this ADR's Enforcement; its precedence ladder is replaced by the owner's option 3 |
| #865 | closed by this ADR's PR | the design issue |
| #901 | closed by this ADR's PR | the route of the owner's ruling, invariant 2 |
| #845, #846 | kept closed | fixed in PRs #849 and #850; their findings are the verification fixtures |
| #840, #841, #842, #843 | kept as they are | owner rulings, the model for invariant 2's owner issues (#842 still open for its own work) |
| #844 | kept closed | the model for protected-file findings (applied in #855) |
| #890 | kept | ADR 0030 task 1: adds ADR 0011's Status note for ADR 0030 and rewrites ops/tick/audit.md's filing text; tasks 3 and 5 depend on it |
| #848 | kept closed | ADR 0030, which says how the sweep's findings are filed |
| #856, #837 | kept, out of scope | pruning issues (ADR 0031's design) and compressing instruction bytes are not consistency |
| #238 | kept | the umbrella; this ADR is its consistency part |

## Tasks
| # | Task (one issue, one PR, ≤ 1500 added lines, at most one new trait family, tool or crate) | Depends on |
|---|---|---|
| 1 | `check-instructions`: the paths check and the `lint-ok` opt-out, its spec section in specs/tooling/check-instructions.md, fixtures, and every hit on main fixed or filed (about 700 lines) | #865 |
| 2 | `check-instructions`: the references check (steps, CONSTITUTION rules, principle IDs, ADR numbers), spec section, fixtures, hits fixed or filed (about 700 lines) | #865, task 1 |
| 3 | `check-instructions`: the amendments check, spec section, fixtures, and the missing Status notes added (ADR 0011 for ADR 0034 at least; the note for ADR 0030 is #890's), and each amendment stated another way or only in a body rewritten as an `Amends` sentence in its Status (ADR 0030's "and amends" at least) (about 500 lines) | #865, task 1, #890 |
| 4 | `check-instructions --issues`: the conditions check against GitHub (not a CI step; exit 2 on a `gh` error), spec section, fixtures with a stubbed issue list (about 600 lines) | #865, task 1 |
| 5 | Instructions (strict lane): the sweep in ops/tick/audit.md (both parts, the bound, the verifier, invariant 2's classes, filing, the `Sweep slice:` line and the `## Consistency sweep` table), `ops/sweep-slices.md`, the `Other homes:` line in ops/tick/review.md and its brief, the `drift` label where ops/tick/record.md defines labels, CLAUDE.md's line for owner interactive sessions (an `Other homes:` line in a PR that changes a rule; `drift` on a contradiction filed for the owner), AUTOMATION.md's audit section pointing to them; plus the replay of Verification (about 300 lines) | #865, #890 (it edits ops/tick/audit.md first) |
| 6 | `cargo xtask metrics`: `drift` issues per week by origin, spec section and test (about 300 lines) | #865, task 5 |

Each task issue carries `Designed in: #865` and `Depends on:` lines (ops/tick/design-technical.md
step 5).

## What reviewers check against
ops/PRINCIPLES.md P23 (added by this ADR):

> **P23. A rule has one normative home; a session fixes a contradiction by itself only in the
> mechanical cases**
> - **Invariant:** each rule is decided in one normative file (the CONSTITUTION, an owner
>   instruction, a numbered ADR, a principle, an instruction file or docs/PRODUCT.md);
>   descriptive docs (AUTOMATION.md, PLAN.md, README files, spec prose) point to it or match
>   it. When two homes disagree, a session changes one by itself only when the case is
>   mechanical (a descriptive doc against a normative file or the code, a stale condition, a
>   wrong path or citation, a missing amendment note) and the line it edits carries out no
>   owner ruling; a disagreement between two normative files goes to the owner as one issue
>   with options; a doc against code that may be wrong is a `bug` issue; a protected file
>   changes through `ops/proposals/`. A fresh verifier confirms each sweep finding and its
>   class first. A PR that changes a rule in a normative file names its other homes in an
>   `Other homes:` line.

That is the entry's Invariant, verbatim; its Decided in, Enforced by, Reviewers check and
Paths lines are in ops/PRINCIPLES.md. `specs/` is not among its paths, so that a product
Worker's brief doesn't carry it; the sweep covers spec prose.

## Requirements on future callers
- A new normative file kind (a new folder of rules) is added to invariant 1's list, P23 and the
  lints' scope in the same PR.
- A new descriptive doc links to the rules it describes instead of restating them.
- A new lint or sweep pattern states what it misreads and honours the `lint-ok` opt-out.
- A new slice, or a new live file outside every slice, is added to `ops/sweep-slices.md` in the
  PR that creates it, so the rotation still covers every file.
- A session that resolves an owner ruling on a contradiction makes the fix in both homes (or
  replaces one by a link) in the PR that carries the ruling.

## Consequences
- Easier: the stale-condition, path, citation and amendment patterns are caught at the PR, for
  free; a rule change says where else it lives; drift found by the loop is fixed by the loop in
  the mechanical cases, and nothing the owner ruled is reverted.
- Harder: every real rule conflict costs the owner a ruling (4 from the 2026-12-05 sweep), and
  sessions keep reading both sides until the owner rules; each audit carries one or two more
  subagents. The measure shows whether widening the mechanical cases would save rulings.
- Not covered: a contradiction inside one file; a rule that is wrong but stated consistently;
  records, which keep what they said; a citation or restatement in a file that is not Markdown
  (a code comment, Cargo.toml), which no slice holds; drift between two homes that no slice puts
  together and no rule change touches, until a sweep reads both.
