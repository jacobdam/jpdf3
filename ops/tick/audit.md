## 6. AUDIT session (no feature work)

g. **AUDIT session due** (≥ 10 product merges since the last audit record, or 7 days; a product
   merge changes a path under `crates/`, `bindings/`, `apps/`, `fuzz/`, `tools/jpdf-cli/` or
   `tools/fsio/`, ADR 0011 §3) → this file.

- **Issue first:** file the audit's issue (title `Audit NNNN: …`, label `audit`), claim it (ops/TICK.md §2,
  Claim) and draft its PR with `Closes #<issue>` early: while that PR is open, `cargo xtask
  next-session` doesn't pick `audit due` again (#282).
- **Reviews:** a security review and a code review (fresh subagents) of everything merged since
  the last audit, plus a Codex security review of the same range (`ops/driver/codex-review.sh`,
  brief = the security reviewer's brief in `target/scratch/`). Findings → issues (protected-file
  findings without `owner-todo`, §0); mark Codex ones `(codex)`. Security findings get a `sev:*` label (ADR 0009; medium/low → M10), and the
  audit re-checks the labels of open `security` issues. Tell each reviewer what ops/tick/review.md tells its reviewer (public,
  repo-relative paths, one line per finding), with IDs `AS.<n>` (security) or `AC.<n>` (code).
  Post each report verbatim on the audit PR (draft it early) with ops/tick/review.md's mechanics, headed `🤖 jpdf-agent **Audit review (security)**` or `**Audit review
  (code)**` (no round number, so ops/tick/review.md's K is unaffected). Then post `**Audit findings → issues**`,
  mapping each finding to its issue.
- **Test strength:** `cargo mutants` on changed crates; weak spots → issues.
- **Completeness:** compare journeys + PLAN §4 with PDFgear's feature inventory and platform
  conventions (Save As, unsaved-changes prompt, file changed on disk, recent files, shortcuts,
  drag & drop). Gaps → new journeys + issues.
- **Dogfooding:** run a rotating sample of journeys in our web app (Chrome DevTools) and macOS app
  (XCUITest), and the same journeys in PDFgear. Screenshot each step (PDFgear shots →
  `~/jpdf-research/`, never the repo). A fresh vision reviewer scores ours against `specs/ui/`
  and Apple HIG/Material. Findings → `ux` issues; scores → `docs/ux-scores.md`.
- **Lanes (ADR 0012 §1):** check every merged PR since the last audit whose description says
  `Lane: light` against the strict list (ops/tick/review.md Lanes, read from origin/main's `ops/areas.toml` at
  its merge); one that should have been strict is a finding.
- **Housekeeping:** revisit `blocked` issues and `ops/proposals/`; check every `owner-todo` label
  against §0 (add or remove it); reconcile PLAN/issues/labels
  with reality; remove dead or duplicated code; refresh deps through admission; update
  `rust-toolchain.toml` to the latest stable.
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
- **Record:** write `docs/audits/NNNN.md`.

Next: ops/tick/review.md
