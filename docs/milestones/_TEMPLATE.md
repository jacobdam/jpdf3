# Milestone Mn: pre-close checklist

<!-- Written by the Planner session that runs ops/tick/planner.md step 4's checklist, in its
Planner PR. Every item links its evidence (a run, a file or directory at the judged commit, a
command, an issue or PR). Write only what is true when the PR merges: the owner pushes the tag
later, when closing the milestone (#859), so say where it goes, not that it exists. -->

- Checklist run: <YYYY-MM-DDTHH:MM:SSZ, taken when (c)'s lists are read>, session <journal entry>
- Judged commit: <sha> (the owner tags `mN` on it when closing the milestone)

## (a) Fresh gate
- Run: <URL of the `ci.yml` schedule or workflow_dispatch run>, head <sha>, concluded success
- `gates.<Mn>.pass`: true
- Commits on origin/main after the judged commit: none / only record commits: <shas>

## (b) Deliverables (PLAN.md §8, the Mn row)
| Deliverable | Evidence on main |
|---|---|
| <deliverable as PLAN names it> | <path, command, test or closed issue and its PR> |

## (c) Issues that left Mn
| Issue | Now | How it left | Reason (link) | On the exit path? |
|---|---|---|---|---|
| #<n> | <milestone, or closed> | <moved / closed not planned / duplicate / closed with no merged PR> | <comment link> | no |

## (d) Exit criteria not measured by the gate
| Criterion (PLAN.md §8) | Evidence |
|---|---|
| <criterion> | <file, run or closed issue> |
