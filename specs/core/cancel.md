# Cancellation: the cancel signal at every budget checkpoint

Area: syntax (`crates/jpdf-syntax/src/cancel.rs`, `crates/jpdf-syntax/src/doc_state.rs`,
`crates/jpdf-filters/src/lib.rs`, `crates/jpdf-engine/src/lib.rs`)
ISO 32000-2 clauses: none (how the engine bounds a job's time, not what it reads)
Journeys: J-RD-26 (a document kept open for hours: a job the user leaves is cancelled; no
journey step changes here)
Status: implemented (#1108, ADR 0046 task 4)

Decided in ADR 0046 point 7 and Requirements on future callers points 2 and 3; P31 ("no code
reads a clock to decide a result, and each new input loop's checkpoint checks the cancel
signal"). ADR 0046 task 4 also names the decode counter as tally events; that part is its part 2,
#1242, after ADR 0049 task 1 (#1024): item 7.

## Behavior
1. **The signal.** `jpdf_syntax::CancelSignal` is what a host sets: a `Send + Sync` trait with
   one method, `is_set`, implemented for `std::sync::atomic::AtomicBool` (a relaxed load: a
   flag with no data behind it). `jpdf_syntax::Cancel` is the signal a job checks, or none:
   `Cancel::never()` (also its `Default`) passes every check, `Cancel::new(Arc<dyn
   CancelSignal>)` checks that signal, and a clone shares it. `Cancel::check` is
   `Err(SyntaxError::Cancelled)` once the signal is set. `jpdf-engine` re-exports both. No
   engine code reads the time.
2. **The checkpoints in `jpdf-syntax`.** The lexing budget's two checks are the reader's budget
   checkpoints, so each also checks the signal:
   - `LexBudget::check`, every input loop's checkpoint (P8): the lexing budget, then the signal,
     then the memory checkpoint;
   - `LexBudget::charge_object`, at every object built: the object count, then the signal.

   The limit comes first: at a checkpoint where both the limit is passed and the signal is
   set, the result is the limit's `LimitExceeded`.
3. **Which signal a reader checks.** The budget holds it, outside the tally: no restore,
   `begin`, `commit`, `end` or `cancel` changes it, and the rebuilds (the chain read's and the
   used-entry one) keep it with the budget. `XrefDocument::parse_bytes_with_cancel(bytes,
   limits, cancel)` is the open as a job that checks `cancel`; `parse`, `parse_bytes`, `open`
   and `open_bytes` check none. `XrefDocument::set_cancel(cancel)` gives every later
   checkpoint a new signal (the next job's); `Cancel::never()` removes it.
4. **`Cancelled` passes through.** `SyntaxError::Cancelled` is not a result about the bytes.
   Like `NeedData`, every reader passes it on unchanged: the reader's tolerance and fallback
   paths catch only `Malformed` (for example the chain read's rebuild and its `/Prev 0`
   tolerance, the used-entry rebuild, the scan's resync, the lexer's resume, an unusable
   indirect `/Length`, the look-ahead for a cross-reference stream at a section offset, and
   jpdf-cos's reads for the report), and a hybrid file's `/XRefStm` read catches `Malformed` and
   `Unsupported` (the `XRefStmIgnored` tolerance). So a cancel never starts a rebuild or a
   tolerance. Before this part the `/XRefStm` read ignored every error but a limit; it now
   returns `NeedData` and `Cancelled` as it returns a limit (ADR 0049 point 6 names the two
   kinds it ignores).
5. **After `Cancelled`, the caller cancels the job** (ADR 0045 point 5): `XrefDocument::cancel`
   puts `DocState` back to the operation's last commit point (the tally included) and ends it.
   The same call again is a new job: `begin` of the operation (no longer in progress) sets the
   tally to zero, and it gives the uncancelled result. The values the job cached stay cached
   (ADR 0046 point 9 (c); the caches are out of the undo log since #1239,
   specs/core/resolve-cache.md item 8): the cancel takes back the job's admissions, so they are
   evictable, and a later job's read of one replays its record.
6. **The checkpoints in `jpdf-filters`.** `DecodeBudget` (a jpdf-syntax type since ADR 0049
   task 1, #1024) holds the job's signal:
   `DecodeBudget::new(&limits)` has none, `DecodeBudget::with_cancel(&limits, cancel)` checks
   `cancel`. Every stage's budget checkpoint, where the stage reads its cap from the budget
   before it does any work (the counting stages, FlateDecode before `inflate` is called, and a
   predictor step), checks the signal first; a set signal is `FilterError::Cancelled`, with
   nothing charged for that stage and the charges of the stages before it kept. A chain of
   `n` stages and predictor steps makes `n` checks; an empty chain, and the image filters that
   stop the pipeline, make none.
7. **The decode counter in the tally comes later.** ADR 0049 task 1 (#1024) moved
   `DecodeBudget` into jpdf-syntax's document state (ADR 0049 point 2): the document's one
   counter is built with the lexing budget, restored with the other counters, and checks the
   reader's signal (`XrefDocument::set_cancel` and `parse_bytes_with_cancel` set both; test
   `the_documents_budget_is_restored_with_the_other_counters`), keeping item 6's checkpoint. No
   engine path decodes yet (every caller passes `NoDecoder` until ADR 0049 task 3). #1242
   (part 2 of #1108) then puts the counter in the tally (zero at `begin`, so per job).
   ADR 0046 Verification's one-job decode test (a command over two Flate pages) waits for an
   engine path that decodes too.
8. **`jpdf-engine`.** `EngineError::Cancelled` maps `SyntaxError::Cancelled` (and
   `CosError::Syntax(Cancelled)`). `Document::open_vec_with_cancel(bytes, limits, cancel)` is
   the open as one job that checks `cancel`: the chain read, both page tree walks and the
   used-entry scan (specs/core/job-tally.md item 5). The open begins no operation, so its
   cancel is dropping the reader it built: no document is returned, and opening the same
   bytes again is a new job. `Document::open`, `open_slice` and `open_vec` check no signal.
9. **`jpdf-cli`** opens with no signal (a host with no user to cancel its work runs each
   command as one job, ADR 0046 point 2), so it never sees `Cancelled`; its exit-code match
   maps it to 2 with the other errors.

## Persistence
None: a signal lives as long as the host keeps it.

## Undo
A cancel is ADR 0045's restore (item 5); nothing new.

## Errors
| Call | Error | When |
|---|---|---|
| any read with a signal | `SyntaxError::Cancelled` ("cancelled") | the signal is set at a checkpoint (item 2) whose limit is not passed |
| `jpdf_filters::decode` | `FilterError::Cancelled` ("cancelled") | the signal is set at a stage's checkpoint (item 6) |
| `Document::open_vec_with_cancel` | `EngineError::Cancelled` ("cancelled") | the reader returned `Cancelled` |

No exit code changes: `jpdf-cli` never passes a signal.

## Limits
- **No new limit, and none changes.** A cancel only ends a job early; every check a limit
  makes is unchanged. At a jpdf-syntax checkpoint the limit is checked before the signal
  (item 2); a decode stage checks the signal before it reads its cap (item 6), so a cancelled
  stage does no work, even one whose budget is spent.
- **How late a cancel is seen.** Between two lexing checkpoints the reader does at most one
  token's or one loop step's work; between two decode checkpoints one stage's work, which the
  per-stream cap bounds. A loop with no checkpoint sees a cancel only at the next one; P31's
  reviewers check each new input loop.
- **Exact boundaries.** For a job of k checkpoints, a signal set at checkpoint j, for every j
  from 1 to k, is `Cancelled`, and one set at k + 1 is never seen (the uncancelled result).
- No new allocation in the product: `Cancel` is an `Option<Arc<…>>` the host built, cloned by
  reference count.

## Security
Self-check before review:
- **Arithmetic on input- or caller-derived values.** None added in the product. The tests'
  fake signals count with `saturating_add`.
- **What broken implementation still passes?**
  - A checkpoint kind that skips the signal: the every-k tests count the checks a run makes,
    so they prove that each check made stops the job, not which kinds check. The kinds are
    pinned on their own: `a_spent_budget_wins_over_the_signal` calls `check` and
    `charge_object` on a budget alone (by hand: dropping either one's signal check fails it,
    and dropping `check`'s also fails `the_open_stops_at_every_checkpoint`), and the decode
    test asserts exactly three checks.
  - The signal checked before the limit: `a_spent_budget_wins_over_the_signal` fails.
  - A cancel caught as `Malformed` and tolerated (a rebuild started on it): the broken-chain
    fixture's every k must be `Cancelled`, not a rebuilt reader.
  - A signal dropped by a rebuild: in jpdf-syntax the open makes checks after the chain read
    alone (the scan checks the signal), and a signal set one check past the open's last stops
    the returned reader's next resolve (the rebuilt reader keeps it). In jpdf-engine the open
    makes checks after the chain read and first walk (the scan) and after those and the
    rebuild measured alone (the second walk). By hand (R1.2 and its round 2 check, PR #1243):
    `Cancel::never()` set before the scan, after it, or on the rebuilt reader before the
    second walk each fails a test.
  - A signal reset by `begin` or a restore: `begin_and_restore_keep_the_signal`.
  - A reader that swallows `Cancelled` (a tolerance or fallback that catches it): every fake
    signal is set at its k-th check only, so a swallowed cancel reads on and returns `Ok`. The
    hybrid fixture reads an `/XRefStm` stream, whose read ignored every error but a limit
    before R1.1 of PR #1243 (by hand: the old catch-all fails at k = 187).
  - A decode stage that works before its checkpoint: the decode test asserts the backend is
    not called and nothing is charged at that stage.
  - A loop with no checkpoint at all passes every test (ADR 0046, What broken implementations
    still pass): only reviewers (P31) and M4's latency journeys see it.
- **Each rule, its refusal and its near miss:**

  | Rule | `Cancelled` | Near miss |
  |---|---|---|
  | `check` | signal set, budget not passed | budget passed too: `LimitExceeded` |
  | `charge_object` | signal set, count not passed | count passed too: `LimitExceeded` |
  | a decode stage | signal set at its checkpoint | set one check later: the stage runs and is charged |
  | no signal | — | `Cancel::never()`, `parse`, `Document::open`: every check passes |
  | one check past the job's last | — | the uncancelled result |

- **What these tests can't see.** How late a cancel is seen on a real file (a timing); the
  web, where a running job sees no cancel (ADR 0046 point 7: the host terminates the Worker).

## Accessibility
None (no UI).

## Platforms
On native platforms the host's signal is an `AtomicBool` it sets from another thread. On the
web a running job sees no cancel (no shared memory without COOP/COEP, #1052 option 1): the
host drops queued jobs and terminates a Worker whose job is past its deadline (ADR 0046 point
7). The code is the same everywhere.

## Performance
One relaxed atomic load per checkpoint when a signal is given; none without one.

## Tests
- `crates/jpdf-syntax/src/cancel_tests.rs`: `never_and_a_flag`,
  `the_open_stops_at_every_checkpoint` (a chain read, a rebuild's scan with checks after the
  chain read's, and a hybrid file's `/XRefStm` stream; every k),
  `a_job_cancelled_at_every_checkpoint_restores_its_begin` (every k of a four-object job:
  `Cancelled`, then `cancel` leaves the state as at `begin`, and the same job again gives the
  same values and state), `begin_and_restore_keep_the_signal`,
  `a_spent_budget_wins_over_the_signal`.
- `crates/jpdf-filters/src/tests_flate.rs`: `the_cancel_signal_is_checked_before_every_stage`
  (ASCIIHexDecode, FlateDecode and its predictor: three checkpoints, the charges and backend
  calls before each).
- `crates/jpdf-engine/tests/cancel.rs`: `the_open_stops_at_every_checkpoint_and_opens_again`
  (a two-page file and its used-entry rebuild, with checks after the first walk's; every k,
  then the same open as a new job),
  `a_flag_set_before_the_open`.
