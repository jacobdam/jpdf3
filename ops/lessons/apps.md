# Lessons: apps

Read by a pick whose issue's `area:` lists `apps` in ops/areas.toml (the brief's `Load:` list). The index, format and cap are in ops/LESSONS.md;
journal links are relative to `ops/`, as they were there.

- Writing a check that "nothing from set X reaches the artifact" (licenses, imports) → a text
  scan leaks through every indirection: paths into node_modules, `../` out of the scanned
  directory, symlinks (resolved from their real path), `#` subpath imports, bundler aliases.
  Fail closed on all of them up front, and prove the real property on the resolved graph:
  the bundler's module graph (#99), or for Rust `cargo tree --workspace -e normal,build -i
  <crate>` (a manifest grep misses `[dependencies.x]` tables and transitive paths)
  ([journal](journal/2026-11-21.md), PR #98, PR #102). Every decoding layer is a bypass too:
  JS escapes and line continuations, HTML entities, `%`, quotes of the other kind, line
  terminators other than LF (CR, U+2028/9), plus `data:`/`file:` modules and config files the
  tool loads on its own (tsconfig, PostCSS, up the tree). Allow-list characters and file
  shapes instead of decoding or deny-listing; the #112 review took 3 rounds
  ([journal](journal/2026-11-22.md), PR #121). A file-tree walk (the #115 Arlington scan) needs, before the first
  review, one fixture per root × kind (regular file, symlink, unreadable, other metadata error), skip
  directories by exact path rather than name (a `src/test-results/` module ships), a bounded non-blocking read with
  a counted-bytes test, and "never blocks" written as "a FIFO open doesn't wait for a writer where the flags are
  known"; each of these was a finding in rounds 1 to 4 (a non-EACCES fixture and the EACCES root message are still open, #229) ([journal](journal/2026-11-22.md), PR #227).
- Drawing wireframes, naming UI components or asserting their styles → check each component's real constraints
  before writing sizes or behavior: MUI small fields are 40 px, `Tab` has `minWidth` 90, no focusable
  control inside `role="tab"`, temporary drawers are modal; SwiftUI `.disabled()` drops out of
  Full Keyboard Access, NSDocument autosave writes silently, the macOS split view has no
  overlay sidebar ([journal](journal/2026-11-20.md), PR #44). In Playwright use a `toHaveCSS` assertion, not your
  eye (MUI 9 ignores Typography `color`); after a pointer or focus action, await `el.getAnimations()` first (MUI
  transitions take 250 ms). Check a disabled control's hover and focused-hover states: an sx
  `&:hover` override ties with the theme's focus-visible rule and wins, so set only the
  property you mean ([journal](journal/2026-11-20.md), PR #49).
- Choosing npm packages (web app, test tools) → run `npm run licenses` in apps/web on the
  candidate tree first: Vite 8, ESLint, Babel-based plugins and axe-core failed it before CONSTITUTION 10's
  test/build-tool list ([journal](journal/2026-11-20.md), PR #49). `npx <tool>` before `npm ci` downloads whatever
  registry package has that name (it fetched an unrelated `biome@0.3.3`): run `npm ci --ignore-scripts` in the
  worktree first and call `./node_modules/.bin/<tool>` ([journal](journal/2026-11-22.md), PR #121).
- macOS XCUITest → Automation Mode must work without a password: locally that needs the
  owner's sudo (#52), GitHub runners have it; `project-macos` skips PRs and runs no Rust tests
  (macOS-only Rust paths are checked locally only), so verify UI tests
  with `gh workflow run ci.yml --ref <branch>` before merging. Query SwiftUI elements by
  `accessibilityIdentifier` + `.element` (the title bar is a static text too; `firstMatch`
  failed with count 1), read static text from `value` when `label` is empty; check
  entitlements on Release only (Debug test builds inject read access to `/`)
  ([journal](journal/2026-11-20.md), PR #51).
