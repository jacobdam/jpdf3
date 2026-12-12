# Lessons learned: the index (ADR 0028 clause 4; curated by retros, ≤ 60 entries in all files)

The lessons live in `ops/lessons/`, one file per audience: a session reads only the files for
its pick. Format: one bullet per entry, **situation → what to do** (link to the journal entry or
PR). Refine existing entries instead of adding near-duplicates. A new entry goes in the file of
the sessions that meet its situation (ops/tick/record.md, Lessons). Before ADR 0028 this file held
every entry, under six subject headings.
Retro 0001 promoted the guard (force push, CLI writes),
review-diff, `ai-review` order, arithmetic/step-cap and conformance-suite lessons into
ops/TICK.md and specs/_TEMPLATE.md; they are no longer listed here.
Retro 0002 promoted the checker/filter/parser/loop-rule lessons into the specs/_TEMPLATE.md self-check and
dropped entries ops/TICK.md §0 and ops/tick/review.md already state (background waits, "not proven" findings, post triggers).
Retro 0003 promoted the sizing-after-rustfmt lesson into ops/TICK.md §0 and the "walk a rule over GitHub state
through every case before round 1" lessons (PRs #289, #312, #479, #524, #528) into ops/tick/worker.md step 2, and
dropped stale or restated entries (judge calibration, the skipped-job verdict, settings bootstrap, "last X" from git,
the #25 harness size formula, and the #317 filter-bucket test, which the template's "replace each term with `true`" states).
Retro 0007 merged duplicates and dropped stale entries (108 → 60, with PR #768's four new entries folded in).
Retro 0014 merged duplicates into general entries with their cases as linked examples, dropped restated ones, folded
the two pending files, and promoted "probe the real tool first", the engine-table method and "check older text against
current main" into ops/tick/worker.md step 2, the platform, check-specs, policy and limits runs into its step 3, the
design invariant table into ops/tick/design-technical.md output 2, and the pick re-check and the sizing count into
ops/TICK.md (223 → 58).

| File | Who reads it |
|---|---|
| [lessons/all.md](lessons/all.md) | every session, in ops/TICK.md §1 (guard, tags, worktrees, dates, scratch files) |
| [lessons/review.md](lessons/review.md) | the `Lessons:` line of ops/tick/review.md (rounds, triage, the cap, mutants) |
| [lessons/record.md](lessons/record.md) | the `Lessons:` line of ops/tick/record.md (records, moving lessons) |
| [lessons/planner.md](lessons/planner.md) | the `Lessons:` line of ops/tick/planner.md |
| [lessons/design.md](lessons/design.md) | the `Lessons:` line of ops/tick/design-technical.md and design-product.md |
| [lessons/retro.md](lessons/retro.md) | the `Lessons:` line of ops/tick/retro.md |
| [lessons/engine.md](lessons/engine.md), [apps.md](lessons/apps.md), [specs.md](lessons/specs.md), [judge-ci.md](lessons/judge-ci.md), [tooling.md](lessons/tooling.md) | the brief's `Load:` list: the `lessons` key of the picked issue's `area:` in ops/areas.toml, and a fixed set by the pick's rule (b and e: judge-ci, tooling; f: tooling; specs/tooling/next-session.md, *Lesson files*) |

Pending lessons (found after a PR's last review round) wait in `ops/lessons/pending/`; its
README.md has the line format, which names the target file.
