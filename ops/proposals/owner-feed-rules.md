# Proposal: owner feed rules from the #263 ruling (review bodies read once, endorsed bodies, done: URL match, same-second edits)

Status: **applied** by the owner for #263, 2026-12-07, in one signed commit: the diff as is,
the test moved over `ops/protected-tests/owner-comment-tracking/test-owner-issues.sh` (120
passed; entry `owner-comment-tracking` unchanged), `mutants.py` removed (7 killed, 0 survived
on the applied script), and the feed unchanged by the apply (step 6). Proposed for #766 (route
of the owner ruling https://github.com/jacobdam/jpdf3/issues/263#issuecomment-7424165203),
2026-12-04.
`ops/driver/owner-issues.sh` is protected (CONSTITUTION 12), so the owner applies the diff
[`owner-feed-rules/owner-issues.diff`](owner-feed-rules/owner-issues.diff) with a signed commit.
It is made against main at 8a26941 (the newest change to the script is 66f4d3c); `git apply
--check` accepts it there. Its test replaces
`ops/protected-tests/owner-comment-tracking/test-owner-issues.sh` (ADR 0014) with
[`ops/protected-tests/owner-comment-tracking/test-owner-issues.sh`](../protected-tests/owner-comment-tracking/test-owner-issues.sh);
hand mutants were in `owner-feed-rules/mutants.py` (removed at apply; results under Tests). The unprotected text of the
ruling (ops/TICK.md §0 and §2 rule a, ADR 0011 §7, CLAUDE.md, specs/tooling/next-session.md) is
in the same PR.

**Rule 2 withdrawn (owner, #841 option 2; #860, 2026-12-05):** an owner comment no longer
endorses a tagged body (ops/TICK.md §2 rule a), so #867 (2026-12-07) removed rule 2's GraphQL
query, its two record fields (`body_edited_after`, `body_last_edited_at`), their cases,
fixtures and mutants from this proposal. The diff now makes no GraphQL call and adds no field.

## The ruling (owner, #263)
> Rule 1: review bodies are read once; an edit goes in a new comment. Fix the docs that say
> otherwise. Rule 2: an endorsing comment pins the issue body as of the comment's creation
> time; later edits are data until I comment again. Fix items 4 and 5 in the same proposal.

#263's items (audit 0006, PR #259): 1 (AS.2) and 5 (CX.4) edited review bodies; 2 (AS.1) and 3
(CX.1) an endorsed tagged issue edited afterwards; 4 (CX.3) the done: URL match; 5 (CX.4) also an
edit in the same second as the done: reply.

## Problem, and the change for each part

**Rule 1: review bodies are read once.** The script reads review bodies with
`pending(.submitted_at; null)`: the REST reviews API has no edit time, so an edit made after the
done: reply is never seen. That is now the rule; what was wrong is the text that promised
otherwise: the script's header ("A comment edited after its latest done: reply is pending
again") and ops/TICK.md §0. The diff rewrites the header (conversation and inline review comments
re-pend on an edit; a review body is read once, and the owner puts a change in a new comment)
and marks the review line with the rule. The code is unchanged; a new test case pins it (a
review record with an `updated_at` after its done: reply stays handled).

**Rule 2: withdrawn, no script change.** The ruling pinned an endorsed tagged body to its
state when the owner's comment was created, which needed the body's edit time from one GraphQL
query per run. The owner then dropped endorsement (#841 option 2): a tagged body is data, and
an untagged owner comment on it instructs by its own words, quoting what it adopts (ops/TICK.md
§2 rule a, PR #868). No session reads a body edit time, so the diff no longer reads one. Rule
2 guarded against an edit changing an instruction unseen; for a comment written after PR #868
the quote in the "picked up" reply is what it adopts, and sessions never edit a tagged body
after an owner comment on it (ops/TICK.md §2 rule a). Two cases stay open, and this proposal
no longer covers them: an owner comment created before PR #868 keeps the endorsed-body reading
(the unhandled ones are routed, #859 to #865) and no session can read the body's edit time, so
an edit after such a comment goes unseen; and an edit before the quote is posted is caught only
by the owner reading the quote (ADR 0011 §7).

**Item 4: the done: URL match.** The script indexed done: replies repo-wide and stopped the URL
at its last digit, so a done: reply on another issue, or one reading
`…#issuecomment-123extra`, marked comment 123 handled. Now:
- the URL must be followed by the end of the text, whitespace or one of `. , ; : ! ? )` (a
  lookahead after the digits); `…-123extra` and `…-123-2` no longer count;
- the reply must be in the conversation its URL names: the reply's own `html_url` number
  (`/(issues|pull)/<N>#`) equals the URL's. An inline review comment's and a review body's
  replies are on their PR's conversation (TICK §0), which has the PR's number.

Live check, 2026-12-04: the 64 done: replies the owner account posted since 2026-11-21 (all of
`issues/comments?since=2026-11-21T00:00:00Z`, 2102 comments) all sit in the conversation their
URL names and all end at whitespace or the end of the text, so the change re-pends nothing
today.

**Item 5: an edit in the done: reply's second.** `pending` compared `($u // $t) > $d`; GitHub
times have whole seconds, so an edit in the same second as the reply counted as handled. Now
`>=`: such an edit is pending again, and the next session posts a new done: reply.

## Cases (ops/TICK.md §3 step 2: a check over GitHub state)
| Case | Before | After | Next step |
|---|---|---|---|
| done: reply in the URL's conversation, URL then newline, space, tab, end, `.` or `)` | handled | handled | none |
| done: reply on another issue or PR | handled | pending | the item is picked; its session posts done: on the right conversation |
| URL followed by a letter, digit or `-` | handled (digit: pending) | pending | as above |
| inline review comment or review body, done: on its PR's conversation | handled | handled | none |
| the same, done: on another conversation | handled | pending | as above |
| conversation or inline comment edited 1 s before the done: reply | handled | handled | none |
| edited in the reply's second | handled | pending | a new done: reply |
| edited 1 s or more after it | pending | pending | as before |
| review body edited after its done: reply | handled | handled (rule 1) | the owner posts a new comment |
| comment created before FLOOR | 14-day rule | unchanged | none |

Records keep the fields they have on main: the scheduler reads `kind`, `url`, `created_at`,
`number` and `is_pr` (`parse_feed`).

### Security self-check (ops/TICK.md §3 step 2, for a PR with no spec)
- **Owner text (CONSTITUTION 1).** No new source of instructions: the change only makes fewer
  replies count as done: (items 4 and 5), so more owner comments stay pending, never fewer.
- **Repo scope (CONSTITUTION 2).** The script makes the same REST calls on `jacobdam/jpdf3` as
  on main, and no other call.
- **Injection.** No new command or query text; jq receives data on stdin as before.
- **Fail closed.** No new call, so no new failure path; every call still fails the script.
- **What broken script still passes the test:** see the mutants below.

## Tests (ADR 0014)
The new `test-owner-issues.sh` is the old one plus cases; no assertion is removed or weakened.
Three fixture replies move to the conversation their URL names (207 to `pull/9`, 209 and 210
to `pull/5`), as TICK §0 has always asked, so the old `hide` assertions for comment 110, review
comment 301 and review 401 hold under the same-conversation rule. New cases: item 4 (another
issue's reply for a comment, a review comment and a review; `…extra`; `…-2`; each of
`. , ; : ! ? )` and a tab after the URL), item 5 (edits in the reply's second, one second after,
one second before), rule 1 (review 412 with an `updated_at` after its reply), and the
exact-output set grows by the new records.

Results on 2026-12-07 (macOS, jq 1.7.1, bash 3.2.57), after #867 removed rule 2:

| Run | Result |
|---|---|
| new test, the proposed script | 120 passed, 0 failed |
| new test, main's script | 113 passed, 7 failed: the cases where the old rule was wrong (136, 137, 138, review comment 311 and review 413 for item 4; 140 for item 5) and the exact-output set they change; the other new cases (139, 141, 143, 144 to 149, review 412) pass on main too, as they should |
| main's test, the proposed script | 98 passed, 4 failed: main's fixtures put the replies for comment 110, review comment 301 and review 401 on issue 7, which the same-conversation rule no longer counts, and the exact-output set they change (so the test is replaced in the same commit) |
| `cargo xtask protected-tests --copy ops/driver/owner-issues.sh=<copy> --test owner-comment-tracking=ops/proposals/owner-feed-rules/test-owner-issues.sh` | every entry ok |
| the same without `--test` | `owner-comment-tracking: exit 1` (main's test, as above), every other entry ok |

Hand mutants (`mutants.py SCRIPT TEST`, 7 replacements): the same-conversation check dropped,
the URL end check dropped, only `.` and `)` ending the URL (round 1's R1.1), `-` or letters
allowed after the URL, `>` for `>=` in `pending`, and reviews reading `updated_at`. All 7 are
killed.

## Apply steps (the owner, one signed commit on main)
1. Check that neither file changed since 8a26941:
   `git log --oneline 8a26941..origin/main -- ops/driver/owner-issues.sh ops/protected-tests/owner-comment-tracking/`
   prints nothing (else ask for a rebased diff).
2. Save today's feed for step 6: `ops/driver/owner-issues.sh > /tmp/feed-before.jsonl`.
3. `git apply ops/proposals/owner-feed-rules/owner-issues.diff`.
4. `git mv -f ops/proposals/owner-feed-rules/test-owner-issues.sh ops/protected-tests/owner-comment-tracking/test-owner-issues.sh`
   (committed as 100755; the manifest entry `owner-comment-tracking` is unchanged: same script,
   target, platform and tools).
5. `cargo xtask protected-tests` passes (`owner-comment-tracking: ok`, 120 passed).
6. `ops/driver/owner-issues.sh > /tmp/feed-after.jsonl`, then
   `diff /tmp/feed-before.jsonl /tmp/feed-after.jsonl`
   prints nothing unless one of three things happened: a done: reply breaks the new match, or a
   comment was edited in the second of its done: reply (both are pending again, by design), or
   the feed itself changed between steps 2 and 6 (a new owner comment or done: reply, or a
   comment leaving the 14-day window).
7. Set this file's Status line to applied with the commit, and
   `git rm ops/proposals/owner-feed-rules/mutants.py` (P5: an applied proposal's directory keeps
   only its `.md` and `.diff`; the mutant results stay in this file). Update the links above:
   the test's to `ops/protected-tests/owner-comment-tracking/test-owner-issues.sh`, and
   `mutants.py`'s to "removed at apply; results under Tests".

After the apply, #263 gets its done: reply, and the next session that edits ops/TICK.md drops
the "once `ops/proposals/owner-feed-rules.md` is applied" clause from §0 (#860 removed rule a's).

## Risk if not applied
The two open cases under Rule 2 above stay open whether or not this is applied. Without it, a
done: reply in the wrong conversation or with a run-on URL still hides an owner comment, and an
edit in the reply's second is still lost. All need a session that breaks TICK §0's reply form
or an edit timed to the second; #263 grades them sev:medium.
