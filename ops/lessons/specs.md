# Lessons: specs

Read by a pick whose issue's `area:` lists `specs` in ops/areas.toml (the brief's `Load:` list). The index, format and cap are in ops/LESSONS.md;
journal links are relative to `ops/`, as they were there.

- Writing journeys (append-only gates) → one checkable result and a drivable test mechanism per step; no
  browser-reserved keys; timing targets in the bench; no "X or Y" outcomes; exact fixtures and counts; a direct binding
  call for every disabled control; security promises that hold for incremental saves; permission checks on every path
  that takes pages out; "remove what we added" needs a private marker ([journal](journal/2026-11-20.md), PR #30, PR #32,
  [PR #39](journal/2026-11-20.md)). External-tool assertions use fields the tool prints (`qpdf --json
  --json-key=encrypt` for V and key length; pyHanko doesn't extract text) (PR #43); signature journeys need a default
  change policy, no loopback URLs, web and ATS limits checked, and the fixture PKI's expiry drawn (PR #46); macOS
  PKCS#12 needs `-keypbe AES-256-CBC -certpbe AES-256-CBC -macalg sha256` (bootstrap); a render comparison
  (`diff_fraction`: at most 2% of the page) can't see a text line's width (PR #1432, [journal](journal/2026-12-11/1342-1058-fa01-refs.md)).
- Writing text that restates another source → quote the journeys' exact UI strings and check new web keys against
  `specs/ui/shortcuts.md` rule 3 ([journal](journal/2026-11-20.md), PR #40); check a moved journey check's elements are
  on screen at that step ([journal](journal/2026-11-27/1318-334-languages.md)); an overview from PLAN.md checks each
  present-tense claim against the tree (PR #169, [journal](journal/2026-11-22.md)) and grep backs each "only"/"every"
  (PR #212); before shrinking a cited spec, `git grep -n <spec path>` and keep each cited fact (PR #1291,
  [journal](journal/2026-12-10/1050-520-memory-model.md)); rows added inside a numbered item keep its indent (PR #1146,
  [journal](journal/2026-12-08/1248-588-limits-rebuild.md)).
