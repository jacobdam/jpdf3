# Lessons: apps

Read by a pick whose issue's `area:` lists `apps` in ops/areas.toml (the brief's `Load:` list). The index, format and cap are in ops/LESSONS.md;
journal links are relative to `ops/`, as they were there.

- What reaches the artifact (licenses, imports, a file walk) → a text scan leaks through every indirection (node_modules
  paths, `../`, symlinks, `#` subpath imports, aliases) and every decoding layer (JS escapes, entities, `%`, CR and
  U+2028/9, `data:`/`file:` modules, configs the tool loads): fail closed, allow-list characters and shapes, and prove
  the property on the resolved graph (the bundler's, or `cargo tree --workspace -e normal,build -i <crate>`)
  ([journal](journal/2026-11-21.md), PR #98, PR #102; [journal](journal/2026-11-22.md), PR #121); a walk needs one
  fixture per root × kind, skips by exact path, and a bounded non-blocking read (PR #227, #229); run `npm run licenses`
  on a candidate tree first, and `npm ci --ignore-scripts` before any `npx` (it fetched an unrelated `biome@0.3.3`)
  ([journal](journal/2026-11-20.md), PR #49; [journal](journal/2026-11-22.md), PR #121).
- UI components and UI tests → check each component's real constraints before writing sizes or behavior (MUI small
  fields 40 px, `Tab` `minWidth` 90, no focusable control in `role="tab"`, modal temporary drawers; SwiftUI
  `.disabled()` leaves Full Keyboard Access, silent NSDocument autosave, no overlay sidebar) (PR #44); in Playwright
  assert `toHaveCSS` and await `el.getAnimations()` after pointer or focus actions, and check disabled hover and
  focused-hover states (PR #49); `project-macos` skips PRs and runs no Rust tests, so run `gh workflow run ci.yml
  --ref <branch>` for UI tests, query SwiftUI by `accessibilityIdentifier` + `.element`, and check entitlements on
  Release only (PR #51; Automation Mode needs the owner's sudo locally, #52) ([journal](journal/2026-11-20.md)).
