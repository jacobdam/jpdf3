Lessons: ops/lessons/design.md

## 10. DESIGN: PRODUCT session (ADR 0011 §1, §7; no code)

k. **Design: product** → this file. Picked at step 8 after the Planner's terms: `design product v1`
   or `design product v1 #N` (`docs/PRODUCT.md` is not on main) or `design product #N` (the lowest open issue labeled
   `design-product` and `ready`, once the file is on main); neither while an open agent PR
   links an open `design-product` issue.

Picked by §2 at step 8 (rule k). It decides what jpdf is for (`docs/PRODUCT.md`) and what users
do with it (`specs/journeys/`); Workers build it, and Design: technical decides how. Specs:
specs/tooling/next-session.md step 8.
1. **Issue first.** `design product v1 #N`: that issue (the lowest open `design-product` issue
   without `ready`: v1's; #311 for the first v1). `design product v1` with no number (no such
   issue): file `Product: docs/PRODUCT.md v1` with that label and no `ready`. `design product #N`:
   that issue. Claim it (ops/TICK.md §2, Claim; an owner issue gets the §0 replies) and draft its PR with
   `Closes #<issue>` early: while that PR is open, the scheduler picks no Design: product work.
2. **Load:** the issue and the record it came from (an audit or user-advocate finding, an
   owner comment); `docs/PRODUCT.md` (not for v1); PLAN.md §1 and §4 (the brief's `Load:` list); `specs/journeys/README.md`,
   the PDFgear inventory `specs/journeys/RESEARCH.md` and the journey files the issue names. No
   code.
3. **Allowed outputs:** `docs/PRODUCT.md`; journeys in `specs/journeys/`, append-only
   (CONSTITUTION 15: a new ID, or `superseded_by:` on an old one, never a deleted ID); and
   issues: Worker issues for new journeys (without `ready`, ops/tick/planner.md), `design` issues for technical
   questions (ADR 0011 §7: those don't go to the owner), `design-product` issues for gaps this
   session doesn't close, filed with `ready` (ops/tick/planner.md's opening: product-queue issues, like
   design-queue ones, don't wait for a Planner; any milestone or none). **No code, tests, other specs, ADRs or PLAN.md changes:** a reviewer
   grades any as a blocker. A change of scope in PLAN §4 is the owner's: put it in the PR as a
   question (step 6), not in the diff.
4. **`docs/PRODUCT.md`** says what is decided, in this order: who jpdf is for and the jobs they
   do with it; the scope, PLAN §4's features grouped by job, each with the journeys that cover
   it; non-goals; the promises users can rely on (security, fidelity, privacy, accessibility,
   offline use), each pointing to the CONSTITUTION rule, ADR or PLAN section that enforces it
   instead of restating it; the platforms; how the file changes (this section). It invents no
   scope: a feature PLAN and the journeys don't have is a question for the owner in the PR, and
   a journey gap is a `design-product` issue. Write the present tense only for what is on main
   (ops/lessons/specs.md: overview docs).
5. **Review** by ops/tick/review.md (no Codex: no `crates/` or `tools/` path). The brief adds this section, ADR
   0011 §1 and §7, PLAN.md §4 and the journey files the diff touches; ask the reviewer to check
   every claim against them (no invented scope, no feature without a journey, no false
   present tense) and every journey change against CONSTITUTION 15. Over the cap, ops/tick/review.md step 6
   applies as to any PR (Design: technical, ops/tick/design-technical.md, ADR 0011 §5); a finding there that is a scope or
   taste call is ops/tick/design-technical.md output 4, the owner's question (ADR 0011 §7). ops/tick/design-technical.md finishes a product PR here,
   at step 6, so it never merges without the owner's approval or window; a split keeps the
   `design-product` label on its issues; an ADR (output 2) files the product part again as a
   new `design-product` issue that depends on the design issue.
6. **Merge.**
   - **v1 merges only on the owner's explicit approval, with no timeout** (ADR 0011 §7). Never
     label it `design` or enable auto-merge. After `ai-review` success, mark the PR ready, add
     `owner-todo` to its issue and comment on the issue `ready for owner: docs/PRODUCT.md v1 in
     PR #N merges only on your approval (an untagged comment on the PR)`, listing the
     questions from step 4 if any. The owner's comment is an owner instruction (rule a): an
     approval → enable auto-merge, remove `owner-todo`, §0's replies; requested changes → work
     them in the PR (ops/tick/review.md rounds count for the issue), then ask again. **Any push after an
     approval** (a fix, a merge of origin/main) starts with `gh pr merge N --disable-auto`, and
     after the new `ai-review` success the PR asks again (`owner-todo` and the comment above):
     the approval covers only the commit it saw.
   - **A later change** gets the design ADR PR's 24-hour window: label the PR `design` when you
     open it (so every path to a merge, ops/tick/design-technical.md step 6 included, sees the label), and after
     `ai-review` success follow ops/tick/design-technical.md step 5 from "add `owner-todo`" on, with `ready for owner: docs/PRODUCT.md change
     in PR #N merges after 24 h unless you /hold it (/approve merges it sooner)`; the scheduler's `worker design-window #N`
     pick (§2 step 3) enables auto-merge. The owner's `/approve` ends the window early (ops/tick/design-technical.md
     step 5, #372). A record-only update keeps the window's start and the approval (ops/tick/design-technical.md
     step 5, #373); any other push starts a new one.
7. **Bound:** one PR per session and one product PR open at a time (the scheduler's rule). A
   product issue whose PR closed unmerged stays open and is picked again.
8. **Record** as ops/tick/record.md says (`Picked: rule k (Design: product)`).

Next: ops/tick/review.md
