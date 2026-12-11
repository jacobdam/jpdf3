# Lessons: specs

Read by a pick whose issue's `area:` lists `specs` in ops/areas.toml (the brief's `Load:` list). The index, format and cap are in ops/LESSONS.md;
journal links are relative to `ops/`, as they were there.

- Writing journeys (append-only gates) → give every step one checkable result and a test
  mechanism Playwright/XCUITest can drive; never use browser-reserved keys (Ctrl+Tab/W/N/T/R,
  F11, Alt+Left); keep timing/fps targets in the bench, not E2E; web file handles go behind a
  test adapter; no "X or Y" outcomes; state the fixture and exact counts; every disabled UI
  control also gets a direct binding call expecting the engine's typed error; a security
  promise must hold for incremental saves (old revisions stay in the file); permission checks
  cover every path that takes pages out of a file (copy, extract, merge/insert source); assert
  a state only after the step that saves it; "remove what we added" needs a private marker
  ([journal](journal/2026-11-20.md), PR #30, PR #32, [PR #39](journal/2026-11-20.md)).
  Asserting with an external tool in a journey (qpdf, mutool, pdftotext, pdfimages, pyHanko) →
  check that the tool really prints that field: `qpdf --show-encryption` has no V or key
  length (use `qpdf --json --json-key=encrypt`); pyHanko decrypts but doesn't extract text
  (pipe its output to `pdftotext`); `qpdf --json` lists AcroForm fields once per widget
  ([journal](journal/2026-11-20.md), PR #43). Signature or network journeys → give approval signatures a default
  change policy (shadow attacks are legal edits), keep certificate-derived URLs off loopback/private
  addresses, check web limits (CORS, mixed content, CSP, `fetch` redirect modes) and macOS ATS
  before promising a request, and draw the fixture PKI's expiry timeline before writing
  clock steps ([journal](journal/2026-11-20.md), PR #46). PKCS#12 fixtures on macOS: `/usr/bin/openssl` is LibreSSL,
  so pass `-keypbe AES-256-CBC -certpbe AES-256-CBC -macalg sha256`; pyHanko `SimpleSigner.load_pkcs12(file,
  passphrase=...)` takes the password by keyword (the 2nd positional argument is the CA chain) (bootstrap).
- Writing text that restates another source → a spec that restates journeys (UI spec, feature spec) quotes the
  journeys' exact UI strings (empty states, option names, page-field format, notice wording) instead of
  paraphrasing, and checks new web keys against `specs/ui/shortcuts.md` rule 3 (the
  browser-reserved list) ([journal](journal/2026-11-20.md), PR #40). A review fix that moves a journey check to new
  UI elements → check that each element is on screen at that step (specs/ui/information-architecture.md), and on
  macOS whether the system or the app draws it ([journal](journal/2026-11-27/1318-334-languages.md), R2.1, R3.1).
  An overview doc (README, digest) written from PLAN.md → PLAN describes the target, so "runs in a worker", "is
  published", "every limit is enforced" come out in the present tense; check each against the tree and open issues
  first (PR #169 round 1: 2 majors, 2 minors) ([journal](journal/2026-11-22.md), PR #169). Same for a cleanup's
  "one copy", "only", "every" claims: grep the whole tree for the duplicated shape before writing them (PR #212 spent
  rounds 1 and 2 on such a sentence) ([journal](journal/2026-11-22.md), PR #212).
- Writing a spec's near-miss or self-check table before the tests are final → re-check every row against a test that runs it, and state a directory-depth limit as the deepest file and the deepest directory separately; PR #662 round 1 found a row with no test (R1.2) and a depth stated one level off (R1.1) ([journal](journal/2026-11-29/1405-424-protected-tests.md)).
- A spec or test comment that cites an engine table's cell as an example or a finding ("every engine refuses `r2.U:ab`", "mutool reads `an` as `n`") → pin that cell's whole reading in the test, per engine and password: the table's relational checks (repeat equals last entry, split equals split) pass a table with those cells swapped, and PR #1091's second reviewer showed it twice (S2.3, S3.2) ([journal](journal/2026-12-08/0130-975-repeated-keys-encrypt.md)).
- A script that adds rows to a table inside a numbered spec item by replacing one indented row → give every new row the item's indent (GFM ends the table at an unindented row and renders the rest as a paragraph) and keep the rows in the code's order; PR #1146 R1.2 ([journal](journal/2026-12-08/1248-588-limits-rebuild.md)).
- Adding a feature spec (`specs/<area>/<feature>.md`) → `cargo xtask check-specs`, a step of `ci linux`, fails until specs/TRACE.md lists the spec in a requirement row (with its tests in that row's Other tests cell): add the row entry with the spec and run `cargo xtask check-specs` before round 1; PR #1243's specs/core/cancel.md passed three review rounds and then failed project-linux and both judge verdicts on it ([journal](journal/2026-12-09/1633-1243-own-pr.md)).
- Rewriting or shrinking a spec that other files cite (specs/core/memory-budget.md when the model went) → grepping for the deleted identifiers is not enough. Before round 1, list every file that cites the spec (`git grep -n <spec path>`) and check that each one's cited fact (a derivation, a number, a quoted sentence) is still in the new text. Where it is not, move it to the citing file or reword it as history. PR #1291's round 1 found a citation that became circular (R1.1, the cache entry overhead) and a stale 272-byte reason (R1.2) ([journal](journal/2026-12-10/1050-520-memory-model.md)).
- A journey fixture requirement written so a render comparison tells a right drawing from a wrong one (glyph advances that differ by N pixels) → first read how the comparison decides (ops/judge/lib/common.py `diff_fraction`: 2× downscale, channel delta over 64, at most 2% of the page's pixels) and check the wrong drawing exceeds it; a whole text line is under 1% of a page, so PR #1432's round-1 fix drew a major (R2.1) and was removed ([journal](journal/2026-12-11/1342-1058-fa01-refs.md)).
