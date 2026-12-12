## 3. Do the work
1. **Claim** the issue (ops/TICK.md §2, Claim).
2. **Spec first** (`specs/<area>/<feature>.md` from `specs/_TEMPLATE.md`, with every checklist
   section), then **failing tests**, then **code**. A change to `tools/jpdf-cli/` or to a
   `cargo xtask` command the judge calls (ops/judge/CONTRACT.md §1, §2) reads
   ops/judge/CONTRACT.md first: it binds there. Answer the template's Security
   self-check and Limits boundary list in the spec **before** the review; they are the
   reviewers' most frequent findings (retro 0001). A PR with no spec (an ADR, a proposal, a
   TICK or tooling change) answers the self-check items that apply in its description before
   round 1 (retro 0002: the filter, gate and loop-rule findings were mostly in such PRs). A
   **light-lane** PR (ops/tick/review.md, ADR 0012 §1) skips the template's filter, gate and parser items: each
   pick, trigger or rule it adds or changes gets one test that selects it and one that doesn't
   (the nearest miss you see), each new input one parse-error case, and its description answers
   one line: "if this is wrong, what wrong pick follows, and which session notices". A rule,
   count or check over GitHub state (owner-feed items, labels, events, windows, a PR that
   closes no issue) also gets, before round 1 and in its spec or description, a table of every
   case it meets, each with its next step: each record kind's lifetime (owner issues are
   listed open only, review bodies on open PRs only), the PR merging, closing unmerged or
   picked by rule c, a skip label, a reopen, a same-minute or same-second boundary (compare one
   recorded instant to `closedAt`, never a window; for a close, the three cases: closed by
   the judged commit, earlier in the same session, reopened and closed again), and each
   instruction rule keyed to an issue (ops/tick/review.md K and cap, ops/tick/review.md step 6, ops/tick/record.md `/hold`, ops/tick/design-technical.md's outputs). Every row
   names a next step (no `n/a`). Run it against one real day's timelines first and write the
   day and what it found under the table. GitHub's facts there: auto-merge shows as
   `auto_squash_enabled`, an issue closed by a merge has `commit_id` null (use
   `ClosedEvent.closer`), one owner action spans several events, and a journal `HHMM` is a
   minute that can start before the session's first second (retro 0003: PRs #289, #312,
   #479, #524 and #528 drew one missed case per round and reached the cap or design). Read
   the entries of docs/PRINCIPLES.md and ops/PRINCIPLES.md whose `Paths:` match the files you
   will change first, and
   keep their invariants. Before round 1, check every sentence the PR adds or changes in a
   spec, ADR, code comment or its description that says what the code, a test or a rule does
   against the diff: name to yourself the test that pins it or the line that does it, and fix
   or cut each sentence you can't (retro 0007: 124 of the week's 354 blocker and major
   findings named a file under `specs/` or `docs/adr/` or the PR description first). A claim,
   limit or parser over a set of cases (match arms, exit paths, tokenizer levels, block types,
   argument positions) gets, before round 1, the list of every member read from the code and
   one boundary test per member; otherwise each round finds one more (retro 0007, promoted from
   ops/LESSONS.md: PRs #142, #186, #232, #362, #540, #551, #593, #724, #729, #736, #737 and
   #755). In the light lane, the light-lane tests above replace this list.
   A claim about how a real tool, reference engine, host or runner behaves (a version, an
   output field, a reading, a rate, an exit status) is probed on the real thing, near misses
   included, before it goes into a spec, ADR, table or estimate; never take it from docs, ISO's
   tables, an older PR's numbers or one sample (retro 0014: PRs #43, #382, #444, #584, #734,
   #882, #982, #1222, #1432; #26, #650, #1181). An engine table (ADR 0025) gives each value it
   reads every shape the reader tells apart (absent, null, each object type, a direct object,
   near misses on both sides of each split, the entries the engines consult with it) and each
   candidate source a reading of its own, keeps its probes in a committed script with each
   engine's whole output, and its test pins the whole reading of every row a spec or comment
   cites (retro 0014: PRs #756, #870, #977, #1043, #1091, #1322, #1357, #1371). Work that starts
   from older text (a closed or parked PR's branch, a proposal's copy of a file, an issue's
   claim about main) is first checked against current origin/main: `git fetch`, `git diff <its
   base> origin/main -- <each file it reads, mirrors or copies>`, then the check it adds run on
   the merged tree (retro 0014: PRs #979, #1158, #1280; #632, #674).
3. **Local checks:**
   - `cargo fmt --all`
   - `cargo clippy --workspace --all-targets --locked -- -D warnings`
   - `cargo nextest run --workspace --locked`
   - plus whatever `cargo xtask` checks touch your change; CI runs these, nextest and the
     reviewers don't: `cargo xtask check-specs` for a new or moved spec,
     `/opt/homebrew/bin/python3.14 -I ops/judge/policy.py --root .` for a new `Cargo.toml` or a
     jpdf-alloc line (retro 0014: PRs #551, #836, #1243, #1290; #1030), and `cargo xtask limits
     --mib 64` for a change to what the engine allocates, copies, caches or reruns, compared case
     by case (counted peaks, footprints, times) with main's run on the same machine (retro 0014:
     PRs #1233, #1388, #1434; #1156)
   - code whose result depends on the platform (std layouts, shell tools, file-system calls,
     memory figures) reads a std capacity or layout from the value rather than hard-coding it,
     and is checked on each axis it depends on: x86_64 std layouts with
     `--target x86_64-apple-darwin` on the Mac mini, Linux behaviour (GNU tools, file-system
     calls) in the pinned `rust:<toolchain>` image under `colima start` (ops/lessons/tooling.md;
     that image is aarch64, so it checks no x86_64 layout) (retro 0014: PRs #171, #551, #1127,
     #1388; #366, #510, #519)
4. **PR:** `gh pr create --draft -t "..." -b "🤖 jpdf-agent ..."` early. The final description says `Closes #<issue>`, links the spec and ADRs,
   and **explains any change to an existing test assertion**. Mark it ready when local checks pass.

**A prune candidate** (ADR 0031 invariant 6; P20): an open issue that you or a reviewer see is
no longer wanted (moot, contradicted, off-goal or misframed, ops/tick/planner.md step 2c) gets
a tagged comment on it naming the kind and the authority, which the Planner, the audit or the
retro reads when its Prune reaches the issue. Don't close or edit it: only the Planner, the
audit and the weekly retro prune.

**M0 bootstrap.** While the milestone is M0, the backlog itself is the work (rule i; a–h
still come first). Do these in order, one per session:
1. Create the labels (`human, halt, owner-todo, ready, in-progress, blocked, deferred, bug, crash,
   security, perf, flaky, ux, discovery, spec-dispute, external, audit, retro`) and the milestones M0–M10.
2. Write the M0 issue backlog from PLAN.md §8 (M0 row), AUTOMATION.md and ops/judge/CONTRACT.md.
3. Then work the M0 issues. They include: the `jpdf-cli` stub (all commands exit 3 except `info`
   on trivial input); `specs/journeys/` covering **every** PDFgear feature, researched from PLAN §4
   and the installed `/Applications/PDFgear.app` (UI strings in `Contents/Resources/*.lproj`;
   inventory features, never copy text; at least 60 journeys); `specs/ui/` (PDFgear-style
   information architecture with macOS HIG + MUI wireframes); `cargo xtask ci linux|macos` with
   real E2E harnesses (Playwright, XCUITest); the metrics dashboard in the Pages site; backend
   crate selection through the admission rules.

Next: ops/tick/review.md
