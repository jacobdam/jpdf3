# Proposal: owner feed rules from the #263 ruling (review bodies read once, endorsed bodies, done: URL match, same-second edits)

Status: proposed for #766 (route of the owner ruling
https://github.com/jacobdam/jpdf3/issues/263#issuecomment-7424165203), 2026-12-04.
`ops/driver/owner-issues.sh` is protected (CONSTITUTION 12), so the owner applies the diff
[`owner-feed-rules/owner-issues.diff`](owner-feed-rules/owner-issues.diff) with a signed commit.
It is made against main at 8a26941 (the newest change to the script is 66f4d3c); `git apply
--check` accepts it there. Its test replaces
`ops/protected-tests/owner-comment-tracking/test-owner-issues.sh` (ADR 0014) with
[`owner-feed-rules/test-owner-issues.sh`](owner-feed-rules/test-owner-issues.sh); hand mutants
are in [`owner-feed-rules/mutants.py`](owner-feed-rules/mutants.py). The unprotected text of the
ruling (ops/TICK.md §0 and §2 rule a, ADR 0011 §7, CLAUDE.md, specs/tooling/next-session.md) is
in the same PR.

**Rule 2 withdrawn (owner, #841 option 2; #860, 2026-12-05):** an owner comment no longer
endorses a tagged body, and no session reads `body_edited_after` or `body_last_edited_at`
(ops/TICK.md §2 rule a). #867 removes the GraphQL query, the two fields and their tests from
this proposal. Applied as it is, the diff adds two fields nothing reads: harmless, and #867
then proposes their removal.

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

**Rule 2: an endorsing comment pins the body.** ADR 0011 §7 makes a tagged issue (filed for the
owner by an interactive session) an instruction once the owner posts an untagged comment on it.
Nothing ties that comment to the body it endorsed, so an edit afterwards (by a session or by
the owner, one account) changes the instruction unseen (#260 was the live pattern). The rule
needs the body's edit time, which only GraphQL has (`Issue.lastEditedAt`; the REST issue's
`updated_at` moves on every comment and label). Sessions can't run GraphQL: the guard counts
`gh api graphql -f query=…` as a write outside `repos/jacobdam/jpdf3/` and blocks it (seen in
this session). So the script reads it, with one query for every issue a listed conversation
comment is on:

```
query { repository(owner: "jacobdam", name: "jpdf3") { i50: issue(number: 50) { author { login } body lastEditedAt } … } }
```

The numbers come from the digits of the comment URLs (`/issues/<N>#issuecomment-`), so the
query holds nothing else from the data; a PR's comments (`/pull/<N>#`) are left out. Each
`comment` record on an issue that the owner's account opened and whose body starts with the tag
(after leading whitespace, the script's own `untagged` test) gains two fields:
`body_last_edited_at` (`lastEditedAt`, null if never edited) and `body_edited_after`: `true`
when that edit is at or after the comment's `created_at` (string comparison of the two
`YYYY-MM-DDTHH:MM:SSZ` times; the same second counts as after, as item 5 reads it), else
`false`. A failed query fails the script (`set -e`), as every other call does, and so does a
reply without the repository or without an issue it asked for: a missing reply must never
look like "not edited". Other records are unchanged, and the scheduler ignores the new fields
(`parse_feed` reads `kind`, `url`, `created_at`, `number`, `is_pr`).

What a session does with the field is ops/TICK.md §2 rule a (in this PR): `true` means the body
it would read is not the one endorsed, and the earlier version is out of reach (`userContentEdits`
is GraphQL too), so it acts on none of the body and asks the owner to comment again
(a question back, §11). Sessions also stop editing such a body after the owner's comment unless
an owner instruction asks for the edit, which closes the hole on the agent's side even before
this proposal is applied.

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
| comment on a tagged owner-account issue, body never edited | no field | `body_edited_after: false`, `body_last_edited_at: null` | act on the body |
| … body last edited before the comment's second | no field | `false` | act on the body |
| … body edited in the comment's second or after | no field | `true` | a question back: comment again on the current body |
| … a newer owner comment after that edit | no field | that comment `false` | act on the body it endorses |
| comment on an untagged owner issue, a stranger's tagged issue, or a PR | no field | no field | as before (an owner issue's body is the owner's) |
| the issue is closed or reopened | listed | listed, fields as above (GraphQL reads closed issues) | as above |
| a listed comment's issue is gone from GraphQL's reply (transferred or deleted between the two reads: a deleted issue's comments go with it, and a transferred issue's move to the other repository, so the next run doesn't list them) | listed | the query fails, so the script fails | the scheduler exits 2 (`Unknown`: the session writes nothing); the next run reads both again |
| no listed conversation comment is on an issue | — | no query | none |

Title edits are not covered: `lastEditedAt` is the body's, and sessions act on the body.

### Security self-check (ops/TICK.md §3 step 2, for a PR with no spec)
- **Owner text (CONSTITUTION 1).** No new source of instructions: the fields only narrow when a
  tagged body counts. The author test reads GraphQL's `author.login`, the same account check as
  `owner` on REST records; a stranger's issue gets no field (it was never an instruction).
- **Repo scope (CONSTITUTION 2).** The query names `jacobdam/jpdf3` from the script's `R`.
- **Injection.** The query text is built from `R` and digit strings that a regex capture
  `[0-9]+` produced; no body or title text enters it. jq receives data on stdin as before.
- **Fail closed.** Every new failure (HTTP, no repository, a missing issue) exits non-zero;
  none prints a partial feed.
- **Cost.** One GraphQL call per run, aliased per issue: the issues of the pending conversation
  comments (5 on 2026-12-04's feed).
- **What broken script still passes the test:** see the mutants below; the one known masked
  case is a swallowed query failure (`|| echo '{}'`), which the reply checks still fail.

## Tests (ADR 0014)
The new `test-owner-issues.sh` is the old one plus cases; no assertion is removed or weakened.
Three fixture replies move to the conversation their URL names (207 to `pull/9`, 209 and 210
to `pull/5`), as TICK §0 has always asked, so the old `hide` assertions for comment 110, review
comment 301 and review 401 hold under the same-conversation rule. Its fake `gh` answers
`gh api graphql -f query=Q` from `fx/gql.json`, checks that each alias `i<N>` names issue `<N>`
and the repository line, logs the numbers, and fails on `FAIL_ON=graphql`; `GQL_DROP=<N>`
leaves an issue out of the reply. New cases: item 4 (another issue's reply for a comment, a
review comment and a review; `…extra`; `…-2`; each of `. , ; : ! ? )` and a tab after the URL), item 5 (edits in
the reply's second, one second after, one second before), rule 1 (review 412 with an
`updated_at` after its reply), rule 2 (the two fields on tagged owner-account issues 8, 10 and
12 at each edit time, none on stranger issue 11, untagged issue 7, PR 9's conversation, a review
comment or a review; exactly one query naming issues 7, 8, 10, 11 and 12; no query when no
issue comment is listed; failure when the query fails or leaves out an issue), and the
exact-output set grows by the new records.

Results on 2026-12-04 (macOS, jq 1.7.1, bash 3.2.57):

| Run | Result |
|---|---|
| new test, the proposed script | 135 passed, 0 failed |
| new test, main's script | 120 passed, 15 failed: the cases where the old rule was wrong (136, 137, 138, review comment 311 and review 413 for item 4; 140 for item 5), the rule 2 fields and the GraphQL query, failure and missing-issue cases; the other new cases (139, 141, 143, 144 to 149, review 412) pass on main too, as they should |
| main's test, the proposed script | setup fails: main's fake `gh` refuses the GraphQL call (so the test is replaced in the same commit) |
| `cargo xtask protected-tests --copy ops/driver/owner-issues.sh=<copy> --test owner-comment-tracking=ops/proposals/owner-feed-rules/test-owner-issues.sh` | every entry ok |
| the same without `--test` | `owner-comment-tracking: exit 1` (main's test, as above), every other entry ok |

Hand mutants (`mutants.py SCRIPT TEST`, 15 replacements): the same-conversation check dropped,
the URL end check dropped, only `.` and `)` ending the URL (round 1's R1.1), `-` or letters allowed after the URL, `>` for `>=` in `pending`,
reviews reading `updated_at`, `>` or `<=` for `>=` in `body_edited_after`, the author check
dropped, the tag check dropped, the tag check without leading whitespace, a missing issue
passed as `{}`, PR comments queried too, and no query at all. All 15 are killed.

## Apply steps (the owner, one signed commit on main)
1. Check that neither file changed since 8a26941:
   `git log --oneline 8a26941..origin/main -- ops/driver/owner-issues.sh ops/protected-tests/owner-comment-tracking/`
   prints nothing (else ask for a rebased diff).
2. Save today's feed for step 6: `ops/driver/owner-issues.sh > /tmp/feed-before.jsonl`.
3. `git apply ops/proposals/owner-feed-rules/owner-issues.diff`.
4. `git mv -f ops/proposals/owner-feed-rules/test-owner-issues.sh ops/protected-tests/owner-comment-tracking/test-owner-issues.sh`
   (committed as 100755; the manifest entry `owner-comment-tracking` is unchanged: same script,
   target, platform and tools).
5. `cargo xtask protected-tests` passes (`owner-comment-tracking: ok`, 135 passed).
6. `ops/driver/owner-issues.sh > /tmp/feed-after.jsonl`, then
   `diff <(jq -c 'del(.body_edited_after, .body_last_edited_at)' /tmp/feed-before.jsonl) <(jq -c 'del(.body_edited_after, .body_last_edited_at)' /tmp/feed-after.jsonl)`
   prints nothing unless one of three things happened: a done: reply breaks the new match, or a
   comment was edited in the second of its done: reply (both are pending again, by design), or
   the feed itself changed between steps 2 and 6 (a new owner comment or done: reply, or a
   comment leaving the 14-day window); and `jq -c 'select(has("body_edited_after")) | [.url, .body_edited_after]' /tmp/feed-after.jsonl`
   lists the comments on tagged owner-account issues.
7. Set this file's Status line to applied with the commit, and
   `git rm ops/proposals/owner-feed-rules/mutants.py` (P5: an applied proposal's directory keeps
   only its `.md` and `.diff`; the mutant results stay in this file). Update the links above:
   the test's to `ops/protected-tests/owner-comment-tracking/test-owner-issues.sh`, and
   `mutants.py`'s to "removed at apply; results under Tests".

After the apply, #263 gets its done: reply, and the next session that edits ops/TICK.md drops
the "once `ops/proposals/owner-feed-rules.md` is applied" clause from §0 (#860 removed rule a's).

## Risk if not applied
Rule 2 holds only on the agent's side (sessions don't edit an endorsed body); an owner edit, or
a session that breaks the rule, still changes an endorsed instruction unseen. A done: reply in
the wrong conversation or with a run-on URL still hides an owner comment, and an edit in the
reply's second is still lost. All need a session that breaks TICK §0's reply form or an edit
timed to the second; #263 grades them sev:medium.
