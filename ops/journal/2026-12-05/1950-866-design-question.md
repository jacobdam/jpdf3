## 19:50 UTC #859 Design question: how PR #866 finishes after its final check (R5.1, R5.2)
- Session: design-technical needs-design #866
- Picked: step 6 because PR #866 (#859, owner closes the milestone) was escalated to design after its round-5 final check reported R5.1 [major] and R5.2 [minor]
- Did: claimed #859 (resume checks: no Design question, no Design ruling, no `Designed in: #859` issue). Took output 4: R5.1 (a false doc comment in `step8_close_term_with_a_notice_an_undated_record`, half its boundary untested) is a major by ADR 0010's rubric that no principle puts out of scope, so no ruling; a split would drop the CI fix e306bb6's ratchet tests; no ADR fits a test defect. Posted the Design question on #859 (https://github.com/jacobdam/jpdf3/issues/859#issuecomment-7444352513): 1 one more round fixing R5.1 and R5.2 then a delta review (recommended), 2 merge as is and defer both, 3 drop the two cases, 4 close and redo. Added `owner-todo` to #859, removed `needs-design` from PR #866 (still a draft with `ai-review` failure). Removed the merged worktree `t/877-records` (brief's Notes).
- Result: waiting on owner: a comment on #859 naming the option. `cargo xtask status` now picks `design-technical needs-design #870`. This records PR: `ai-review` success posted on its record commit, auto-merge on.
- Cost: about 15% of context; review rounds n/a; regraded 0, overturned by the next reviewer 0; deferred: none
- Codex: skipped (no `crates/` or `tools/` change)
- Lesson: none
- Ignored: none
