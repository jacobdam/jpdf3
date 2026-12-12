## 6. AUDIT session (no feature work)

g. **AUDIT session due** (≥ 10 product merges since the last audit record, or 7 days; a product
   merge changes a path under `crates/`, `bindings/`, `apps/`, `fuzz/`, `tools/jpdf-cli/` or
   `tools/fsio/`, ADR 0011 §3) → this file.

- **Issue first:** file the audit's issue (title `Audit NNNN: …`, label `audit`), claim it (ops/TICK.md §2,
  Claim) and draft its PR with `Closes #<issue>` early: while that PR is open, `cargo xtask
  next-session` doesn't pick `audit due` again (#282).
- **Reviews:** a security review and a code review (fresh subagents) of everything merged since
  the last audit, plus a Codex security review of the same range (`ops/driver/codex-review.sh`,
  brief = the security reviewer's brief in `target/scratch/`). Findings are filed as Filing
  below says (protected-file findings without `owner-todo`, ops/TICK.md §0); mark Codex ones
  `(codex)`. Every security finding's `security` issue gets its `sev:*` label from ADR 0009's
  table, in its milestone (medium/low → M10), and the audit re-checks the labels of open
  `security` issues. Tell each reviewer what ops/tick/review.md tells its reviewer (public,
  repo-relative paths, one line per finding), with IDs `AS.<n>` (security) or `AC.<n>` (code).
  Post each report verbatim on the audit PR (draft it early) with ops/tick/review.md's mechanics, headed `🤖 jpdf-agent **Audit review (security)**` or `**Audit review
  (code)**` (no round number, so ops/tick/review.md's K is unaffected). Then post `**Audit findings → issues**`,
  the findings-to-issues map: each finding ID with its issue or the audit PR (both issues for a
  security finding that has its own `security` issue).
- **Filing** (ADR 0030 invariant 1; P19), for every finding this file sends to issues: file
  it where the change that fixes it is. Findings one change fixes share one issue: a new one, or
  an open issue that already makes that change (a tagged comment on it naming the finding IDs),
  or the audit PR when it makes the whole change. A finding the audit PR fixes in part also goes
  into the issue of the rest. A finding the audit PR fixes whole needs no issue, a security one
  included. **The one exception:** a security finding (ADR 0009's table grades it `sev:*`)
  whose change is in an issue that is not a `security` issue with that grade also gets its own
  `security` issue with its `sev:*` label, in the milestone ADR 0009 gives it (M10 for medium
  and low), so the release gate sees it; the map names both. Other labels, milestones and grades
  are those ADR 0009, ops/tick/record.md's Discoveries and ADR 0011 §4 give.
- **Groups** (ADR 0030 invariant 2): the record's Main findings names each root-cause group
  the audit sees, by its issues. File a `design` issue for a group, without `ready`, listing
  the group and naming its record `docs/audits/NNNN.md`, only when it meets
  ops/tick/planner.md step 2a's test (a full Planner run's step 2a then readies it): a
  follow-up chain of 3 or more issues, or 5 or more open issues on one subsystem, with no open
  `design` issue or merged design ADR covering it (else name the open one covering it). A
  group below that test stays plain issues, and no finding is held back for a design.
- **Test strength:** `cargo mutants` on changed crates; weak spots → issues, filed as in Filing.
- **Completeness:** compare journeys + PLAN §4 with PDFgear's feature inventory and platform
  conventions (Save As, unsaved-changes prompt, file changed on disk, recent files, shortcuts,
  drag & drop). Gaps → new journeys + issues, filed as in Filing.
- **Dogfooding:** run a rotating sample of journeys in our web app (Chrome DevTools) and macOS app
  (XCUITest), and the same journeys in PDFgear. Screenshot each step (PDFgear shots →
  `~/jpdf-research/`, never the repo). A fresh vision reviewer scores ours against `specs/ui/`
  and Apple HIG/Material. Findings → `ux` issues, filed as in Filing; scores → `docs/ux-scores.md`.
- **Lanes (ADR 0012 §1):** check every merged PR since the last audit whose description says
  `Lane: light` against the strict list (ops/tick/review.md Lanes, read from origin/main's `ops/areas.toml` at
  its merge); one that should have been strict is a finding.
- **Housekeeping:** revisit `blocked` issues and `ops/proposals/`; check every `owner-todo` label
  against §0 (add or remove it); reconcile PLAN and labels with reality; remove dead or
  duplicated code; refresh deps through admission; update `rust-toolchain.toml` to the latest
  stable.
- **Prune** (ADR 0031 invariant 6; P20): run ops/tick/planner.md step 2c's Prune (its test,
  exceptions, dependents rule, reopen rule and actions) over every other open issue: those in
  later milestones, in no milestone, and the `Ops` issues the queue never picks (not
  `ops-tier:1`, `ops-tier:2` or `ops-sev:high`). At most **25** an audit, in issue number order
  from the first above the cursor (`cursor #B` in the `Prune:` line of the newest audit record
  that names one; none yet: the lowest), wrapping past the highest. This is the audit's only
  test for closing an issue as no longer wanted. Record it in the audit record as one line
  (ops/tick/record.md): `- Prune: #A–#B (n tested): pruned <k> (<#N kind>, …), reframed <r>
  (…), asked <q> (…); cursor #B`, or `- Prune: none tested`, listing each prune, reframe and
  question with its issue; the audit PR's reviewer checks each as P20 says.
- **`Ops`, owner picks and pulls** (ADR 0019; P9): list in the audit record every open `Ops`
  issue whose subject is on the strict list (ops/tick/review.md Lanes), with its age in days. Ask the Planner
  for at most one of them, by a tagged comment on it
  `🤖 jpdf-agent Audit NNNN asks the Planner to pull this into <Mn>: <why>` (`<Mn>` the current
  milestone; ops/tick/planner.md step 2 makes the pull). Open the link of every `Owner pick:` marker on an open
  issue (`gh search issues --repo jacobdam/jpdf3 --state open --match comments "Owner pick"
  --limit 200`, then keep the issues with a comment whose first line starts with the marker;
  `gh` re-quotes a quoted phrase, so `'"Owner pick:" in:comments'` fails as invalid) and
  check it as ops/tick/planner.md step 2 does; and list every open issue that a `Pulled from Ops:` comment by
  `jacobdam` holds, with the pull it names. Read the untagged `jacobdam` comments of every open
  issue in the current milestone and in `Ops`, and of every other open issue whose milestone
  changed since the last audit (its `milestoned` and `demilestoned` events), for owner statements
  (ops/tick/planner.md step 2). A marker the Planner honored that fails the check, a pull that none of ops/tick/planner.md step
  2's pulls allows, and an open issue outside the milestone its owner pick names (a valid marker
  or an owner statement on the issue, read as ops/tick/planner.md step 2 does) are findings for the Planner,
  except a pick that ops/tick/planner.md step 1a moved under ADR 0009 (term 3) with a comment naming the pick.
- **Labels of ADR 0027** (P16): read every `exit-path` label against PLAN.md §8's row and
  `ops/judge/gates.toml` (ops/tick/planner.md step 2), every open `Ops` issue's tier against ops/tick/record.md's definitions,
  and every open `security` and `ops-security` issue's track against rule d's test; list the
  ones you would change, as findings for the Planner (a track or severity change you are sure of,
  you make yourself, with a tagged comment, as the security label re-check above does).
- **Record:** write `docs/audits/NNNN.md`, with the findings-to-issues map (Reviews, Filing) and
  the Main findings (Groups).

Next: ops/tick/review.md
