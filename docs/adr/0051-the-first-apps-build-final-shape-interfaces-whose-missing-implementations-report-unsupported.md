# 0051. The first apps build final-shape interfaces whose missing implementations draw a reported placeholder, behind one versioned byte protocol

Status: proposed (design issue #1380; queued by the Planner of 2026-12-11 for owner issue #1051,
whose owner comment chose option 1,
https://github.com/jacobdam/jpdf3/issues/1051#issuecomment-7489894633). Constrains the product:
the display list, colour, fonts, the renderer, the square annotation, the command protocol, both
bindings and both apps. Its tasks 22, 23 and 24 write `ops/proposals/` files for the owner's
protected changes (the two `abi.rs` files and CI); it decides nothing about the process. A design ADR merges 24 hours after the latest of: its PR
marked ready, its last `ai-review` success, the owner's last `/release`, unless the owner
comments `/hold` (ADR 0011 §7; ops/tick/design-technical.md step 5). The owner's `/approve`
ends the window early.

## The problem class
PLAN.md §8 makes the first apps an M1 deliverable: "a thin viewer in both apps, through
`jpdf-engine` and both bindings, on final-shape interfaces (Flate only, no images, TrueType
outlines + one fallback font, Gray/RGB/naive CMYK, no functions or shadings, a basic rasterizer,
protocol v0, one annotation type, undo, incremental save)", and M1's exit criteria include
J-FA-01 (specs/journeys/first-apps.md) green on web and macOS. Nothing in the queue builds it:
#1051 holds the deliverable with no task issues, and the owner's option 1 on it ("Do it in M1,
after the #1050 design is accepted") became due when ADR 0046 (PR #1069) closed #1050.

**Scope source.** #1051's body is tagged, so it is data (ADR 0011 §7); the owner's comment
adopts option 1's text only. The scope here is PLAN §8's M1 row and J-FA-01, both on main.
Where a choice below matches a line of #1051's body, it is this design's own choice, made for
the reason given with it.

What the slice needs that no ADR has decided:
- **The engine's render path has no shape.** `jpdf-content`, `jpdf-color`, `jpdf-font`,
  `jpdf-render` and `jpdf-annot` are empty crates (2 lines each). The backend traits exist
  (`Rasterizer`, `FontEngine`, `FontFace` in crates/jpdf-traits/src/raster.rs and font.rs, with
  conformance suites in crates/jpdf-traits/src/conformance/), and ADR 0016 point 2 makes their
  implementations our own (#451 FontEngine, #453 Rasterizer, both M2 umbrellas).
- **Partial implementations have no rule.** PLAN §8's "later milestones add implementations
  without changing callers" needs an interface each milestone extends and a rule for what the
  slice does with content it doesn't implement. J-FA-01 states the rule for its fixture ("drawn
  as a visible placeholder and reported by the engine as unsupported, never silently left out
  or misdrawn"), and CONSTITUTION 19 needs it for every file.
- **The command protocol has no encoding.** ADR 0037 makes protocol bytes the only typed
  interface across both bindings and leaves "its versioning and encoding … decided before M4
  with the first binding (a Design: technical issue then)". The first binding is this slice.
- **The bindings and apps have no plan.** No `bindings/` crate exists; `abi.rs` in each is
  protected and written by the owner (CONSTITUTION 3 and 12, ADR 0037). apps/web has a start
  screen and a dashboard; apps/macos has a start view and an XPC helper that answers `ping`.
- **The edit path is M5's.** ADR 0046's overlay (task 8, #1112) and incremental save (task 9,
  #1113) are filed in M5; its Tasks section leaves their milestone to the split of #1051.

## Why point fixes don't converge
There is nothing to fix yet: the risk is the one #1051 was filed against. Each layer built to
its gate before its caller exists is designed against callers that don't exist (ADR 0042 and
#1050 were found late that way). Without one decision, each of about 36 task PRs would choose on
its own whether an unimplemented case returns an error, draws nothing or draws an approximation,
where the protocol's bytes come from, and what a later milestone may change. A Worker on the
interpreter would drop an image it can't draw; one on the renderer would fail the whole page
for one unknown colour space; the Swift and TypeScript sides would each read the protocol from
prose. The missing decisions are: what is final now, how "not implemented" travels from a
backend to the screen, and how three languages agree on one byte format.

## Decision

### A. The render path and its final shapes
1. **Crates and direction** (PLAN §2.3; `engine` → feature crates → `content/font/color` → `cos`
   → `syntax` → `traits`):
   - `jpdf-cos` gains the page objects: a page's inherited attributes (`/MediaBox`, `/CropBox`,
     `/Rotate`, `/Resources`, ISO 32000-2 §7.7.3.4), its `/Contents` streams, its `/Annots`, and
     the **view transform** (CropBox and `/Rotate` to ops/judge/CONTRACT.md's view space: PDF
     points, origin at the top-left of the rendered page).
   - `jpdf-color` holds `ColorSpace` and `Paint`.
   - `jpdf-font` holds the font dictionary model (simple and composite kinds, encodings,
     widths) and the fallback font.
   - `jpdf-content` holds the display list and the content-stream interpreter that builds it.
   - `jpdf-render` turns a display list into the `Rasterizer`'s `DrawCommand`s at a scale and
     draws placeholders.
   - `jpdf-annot` holds the square annotation (point 9).
   - Our own `Rasterizer` and TrueType `FontEngine` live in `jpdf-backends`, one Cargo feature
     each (ADR 0016 point 2), and only `jpdf-engine` builds them (P3, P34).
2. **The display list has every item kind now.** `jpdf_content::DisplayItem` is an enum with a
   variant for each thing a page can paint, whether or not M1 draws it: fill, stroke, clip push
   and pop, glyph run, image XObject, inline image, shading (`sh` and shading patterns),
   transparency group push and pop (blend mode, opacity, soft mask reference, isolated and
   knockout flags), optional-content begin and end, and an annotation appearance boundary. Each
   item carries ADR 0046 point 17's provenance, taken by its constructor. Paints name a
   `ColorSpace` and components, or a pattern. The list has its own limits (items, path segments
   and glyphs per page, the list's bytes with its provenance counted, as ADR 0046 Requirements
   point 6 asks, and the nesting of forms and groups: PLAN §2.2), each a `Limits` field with
   P1's clamp and an exact-boundary test (at the limit passes, one past fails with
   `LimitExceeded`). M2 adds no kind: it draws kinds M1 placeholders.
3. **`ColorSpace` is an enum of every family** of ISO 32000-2 §8.6 (DeviceGray, DeviceRGB,
   DeviceCMYK, CalGray, CalRGB, Lab, ICCBased, Indexed, Pattern, Separation, DeviceN), parsed
   from resources in M1 with each family's operands kept, a tint transform as an object
   reference that M2's function module resolves. One function converts a colour to device RGB:
   M1 implements DeviceGray, DeviceRGB, DeviceCMYK by the naive formula (r = 1 − min(1, c + k),
   and likewise for g, b, §10.4.2.4), and ICCBased through its alternate (§8.6.5.5 lets a reader
   use it) when that is one of those three, its `/N` device family when `/Alternate` is absent,
   and the render's report counts it as an `alternate colour space` substitution (point 6);
   every other family returns `Unsupported`. There is no function interface in M1:
   no M1 code evaluates a function (no shadings, no Separation or DeviceN drawing).
4. **Fonts: one model, one face per program.** `jpdf-font` reads every font dictionary kind
   (Type1, MMType1, TrueType, Type3, Type0 with CIDFontType0 or CIDFontType2) into one model
   whose widths and code lengths the interpreter reads through one function, so M2's CID widths
   (`/W`) and code-space ranges change no caller. M1 gets glyph outlines for an embedded TrueType
   program (`/FontFile2`, glyph selection by §9.6.5.4) through our own `FontEngine`, and for a
   non-embedded standard 14 font from one bundled OFL-1.1 TrueType (`glyf`) font (CONSTITUTION
   10), glyphs chosen by name and advanced by the font dictionary's `/Widths` (or the fallback's
   own advances when it has none); a glyph the fallback lacks draws a placeholder. Every other
   program (Type 1, CFF, Type 3, CID) yields no
   outlines in M1: its glyph runs draw as placeholders, advanced by the dictionary's widths so the
   rest of the line stays in place. The fallback font is vendored with its license and pinned by
   SHA-256, checked by a `cargo xtask` check, on ADR 0007's precedent.
5. **The rasterizer is ours, partial and honest.** M1's `Rasterizer` (a part of #453) fills with
   nonzero and even-odd rules, anti-aliases by coverage, clips, and strokes with butt and square
   caps and miter (falling back to bevel at the miter limit) and bevel joins. Round caps and
   joins, dashes, images, layers, soft masks and blend modes other than Normal return
   `BackendError::Unsupported` before drawing anything. Since one `render` call takes the whole
   list, the `Rasterizer` trait gains one required method (no default, so every backend must
   answer it), `supports(&self, command: &DrawCommand) -> bool`, and its conformance suite checks
   that a command is supported exactly when the smallest valid list holding it (a pop after an
   opening command the backend supports) doesn't fail with `Unsupported`; `jpdf-render` asks it for each command
   before building the list and draws a placeholder for each unsupported one, so one round cap
   never fails the page (task 11). A backend that reports `Unsupported` for a list whose every
   command it said it supports fails the render with `Internal`, a bug. M1's TrueType `FontEngine` (a part of
   #451) reads `head`, `maxp`, `hhea`, `hmtx`, `loca`, `glyf` (simple and composite glyphs),
   `cmap` formats 0, 4, 6 and 12, and `post`; a CFF or CFF2 program is `Unsupported`. Each runs
   its `jpdf_traits::conformance` suite, and its test lists the cases that fail with
   `Unsupported`: every other case passes, and the list only shrinks (CONSTITUTION 14). Each gets
   a fuzz target (ADR 0016 point 2).
6. **No content is lost without a report.** Whatever M1 can't draw (an item kind, a colour space,
   a font program, a filter other than Flate on a content, form or font stream, a text rendering
   mode that clips, any backend `Unsupported`) is drawn as a **placeholder**: a grey fill with a
   darker diagonal cross over the item's device-space bounds (an image's unit square under its
   matrix, a glyph run's extent from its widths and the font's bounding box, a shading's
   `/BBox` or else the current clip, a path's bounds), clipped by the current clip. Each
   placeholder adds one count to the render's **report**, keyed by an `UnsupportedKind`; a
   standard 14 font drawn in the fallback font adds a `substituted font` count and ICCBased
   drawn through its alternate an `alternate colour space` count, not placeholders (the
   substitutions). The renderer's per-item function returns `Drawn`, `Substituted(kind)` or
   `Placeholder(kind)`, and the report is built from those returns, so no path can skip it.
   `UnsupportedKind` is the report's vocabulary, not a final-shape interface: M2 retires a kind
   when it implements it. On the wire each kind is a u16 code that is never reused, and a host
   shows a code it doesn't know as a generic "unsupported content".
   **Brackets M1 doesn't implement** draw their contents and report themselves: an
   optional-content group draws its contents whatever its state and counts `optional content`;
   a transparency group draws its contents as if opacity 1, blend Normal and no soft mask, and
   counts `transparency group`; a clipping text rendering mode (4 to 7) draws the text's fill or
   stroke part, leaves the clip unchanged and counts `text clip`.
   A content stream that fails to parse past some operator keeps what was drawn before it and
   reports `damaged content` (CONSTITUTION 17).
   **Limits.** A limit on one item's own input (a glyph outline's points or operations, a font
   program's size, an image's pixels) makes that item a placeholder counted `item over a
   limit`, as consensus engines skip the glyph (CONSTITUTION 17); the check itself is never
   removed or raised (CONSTITUTION 4). A limit on the page or the job (items, segments, glyphs
   and bytes per page, decoded bytes, canvas pixels, point 6a's raster work) fails the render
   with that `LimitExceeded`: this design's choice, so a hostile page costs at most its budget.
6a. **A render's time is bounded by a work budget, not by cancellation, in M1.** Before calling
   the rasterizer, `jpdf-render` sums each command's device-space bounding-box area clipped to
   the canvas (each clip push counted too) and fails the render with
   `LimitExceeded("raster work")` when the sum passes a new `Limits::max_raster_work_pixels`
   (task 14 sets its default from a measured page time, with an exact-boundary test). This
   departs from ADR 0046 point 7 and Requirements point 4, which bound a job's time by
   cancellation and, on the web, by terminating the Worker: in M1 a Worker that holds edits is
   never terminated (point 10), so the budget bounds every render up front. M4's tiles and
   cancellation (#73) take over from it; the budget stays as a limit.
7. **No caches beyond today's.** M1 renders a whole page at one scale on one thread and loads
   each font program again for each render. A content, face or glyph cache is a new cache under
   ADR 0046 Requirements on future callers point 1 (`read(key)`, records), which is M2's speed
   work, not this slice's.
8. **Page renders draw annotation appearances.** After the page's content, each annotation's
   normal appearance (`/AP /N`, or when `/N` is a dictionary of states the entry `/AS` names,
   §12.5.5's mapping of `/BBox` and `/Matrix` onto `/Rect`) is
   interpreted as a form and drawn, skipping annotations flagged Hidden or NoView (§12.5.3).
   An annotation without an `/AP /N` is not drawn and adds `annotation without appearance` to
   the report. This is how a reopened file shows the square.

### B. Edits and saving
9. **The square annotation is one transaction on ADR 0046's overlay.** `jpdf-annot` builds a
   Square annotation (§12.5.6.8: `/Rect`, `/C`, `/BS /W`, `/F` with Print set, `/P`) and its
   normal appearance stream (a form with `/BBox` and a `re` stroke in the colour and width), and
   commits them with the page's `/Annots` change (the page dictionary, or the array object when
   `/Annots` is indirect) as one transaction (ADR 0046 point 13). Undo and redo are the
   overlay's. ADR 0046 tasks 8 (#1112) and 9 (#1113) are therefore on M1's exit path: the
   overlay and the plain incremental save are this slice's prerequisites, and their milestone is
   M1 (the Planner moves them under the owner's option 1, which ADR 0046's Tasks section left to
   this split). Saving an encrypted document returns `Unsupported` until #1114 (M5).
10. **One replica per document in M1.** Each app runs one engine instance per open document (one
    Worker on the web, one helper connection on macOS), so ADR 0046 point 16's deltas (#1115,
    M5) are not needed. A host never terminates an instance that holds edits; M1's apps cancel
    nothing but a request waiting for data (point 12), and point 6a bounds each render.
    On the web, a panic is not caught: the stable toolchain's standard library for
    `wasm32-unknown-unknown` is built to abort, so `catch_unwind` there catches nothing and a
    panic (an arithmetic overflow included: the workspace sets `overflow-checks`) traps the
    instance. The web host treats a trap as the instance lost: it shows a typed error saying the
    engine stopped and unsaved changes are lost, discards the Worker and offers to reopen the
    file. Task 27 tests this with a test-only build of `jpdf-wasm` whose `test-panic` feature
    adds a message that panics. A trap is a bug (CONSTITUTION 5) that fuzzing (task 21) hunts;
    keeping edits across one is #1115's replicas.

### C. The command protocol, v0
11. **Framing.** Every request and response is one frame: the 4 bytes `JPDF`, the protocol
    version (u16), the message kind (u16), the job id (u64, chosen by the host, echoed in the
    response; ADR 0046 point 1's `JobId`), the body length (u32), then the body. Integers are
    little-endian and fixed width; coordinates and scales are f64 and must be finite; byte
    strings are a u32 length and the bytes; text is a byte string that must be UTF-8; lists are a
    u32 count and the items. Each kind's body is a fixed sequence of fields. The engine decodes
    every frame as hostile input (CONSTITUTION 5, PLAN §2.1): a frame longer than its kind's
    bound (a `Limits`-derived maximum), a short or trailing byte, an unknown kind or version, a
    non-finite number, a handle not in the engine's tables or an out-of-range page gives a typed
    `Error` response and leaves every state unchanged.
12. **v0's messages.** `Hello` (versions; the engine answers with its own and with the zoom
    steps and the scale range it accepts, so the engine owns them and clamps nothing a host
    chose: a `Render` scale outside the range is an `Error`); `Open` (declared length, and a list
    of `Limits` overrides as (limit id, value) pairs, each clamped by P1 so a host can only
    tighten; M1's apps send none) answered by `Opened` (document handle, page count, recovery
    kind, overlay version 0); `PageInfo` (page, overlay version) answered by `PageSize` (the
    view-space size in points); `Render` (page, pixels per point, overlay version) answered by `Rendered` (width,
    height, premultiplied RGBA, the report); `AddSquare` (page, overlay version, two corner points
    in view-space points, colour, border width; the engine orders, clamps to the page and checks
    the rectangle and decides the annotation) and `Undo`, `Redo` (each with the overlay version),
    answered by `Edited` (overlay version, the pages
    changed, the new annotation's handle for `AddSquare`) or `Nothing` (no step to undo or redo);
    `Save` (overlay version) answered by `Saved` (the tail to append, ADR 0046 point 14);
    `Close`; `MemoryStats`
    (the allocator's current and peak bytes and its cap, ADR 0017), which J-FA-01's error branch
    reads. Every request on an open document that reads it (`PageInfo`, `Render`, `AddSquare`,
    `Undo`, `Redo`, `Save`) carries an overlay version field, and one whose version is not the
    document's gets `StaleVersion` (ADR 0046 point 16 and Requirements point 2: every job that
    reads pages carries the version); `Open` has none, its document starting at version 0. **Any request that reads file bytes may be answered `NeedData`**
    (chunk ranges, ADR 0045 Requirements point 3) instead of its result, since the engine holds
    only the chunks it asked for and may have evicted (#1160): the host then sends one
    `SupplyData` per chunk, each answered `Supplied` or, for a chunk the engine refuses, an
    `Error` as ADR 0045 points 8 to 10 give it (nothing stored; `SourceChanged` also poisons the
    document, point 10), after which the request is still open and the host sends `Continue` or
    `Cancel`; then `Continue` (the job id), answered by the
    request's own answer or another `NeedData`, or `Cancel` (the job id), answered `Cancelled`
    with the job's state restored (ADR 0045 point 5). A host has one request open per engine
    instance at a time: while it is open the host sends only that job's `SupplyData`,
    `Continue` and `Cancel`, each after the previous frame's answer, and starts another request
    only after the open one's final answer (ADR 0045 Requirements point 3).
    **Host geometry** (a departure from PLAN §2.1's "native code draws … overlay primitives that
    the engine sends", which is M4's): a host lays out its own page images (the page stack,
    scrolling, which image a pointer is over), turns pointer pixels into view-space points by
    dividing by the scale it asked for, and draws the live outline between the two pointer
    corners while the user drags. Everything about the content (view space to user space,
    `/Rotate`, CropBox, the annotation's rectangle) is the engine's, and M4's overlay
    primitives replace the drag outline.
13. **Versioning.** A frame's version is v0 until a v0 layout must change. A new message is a
    new kind number in v0; a field is never added to, removed from or reordered in an existing
    kind. A kind that a later milestone needs in another shape is superseded by a new kind, and
    the engine keeps decoding the old one until v1. A change that can't be made that way is v1,
    and an engine that speaks v1 answers a v0 `Hello` with the versions it accepts.
14. **One schema, three codecs, one set of vectors.** The schema's home is a spec,
    `specs/core/protocol-v0.md` (one table per kind). The engine's codec is in `jpdf-engine`; the
    TypeScript and Swift codecs are hand-written in the apps (encoding is not PDF logic,
    CONSTITUTION 6). A committed set of **golden vectors** (one frame per kind and per error
    case, with the decoded fields) is decoded and re-encoded by the Rust tests, the web app's
    tests and the macOS app's tests; a test in each fails when a kind has no vector.
15. **Every request is a job.** The engine brackets each request with ADR 0045's `begin` and
    `end` (ADR 0046 point 1), a panic inside it becomes an `Internal` error and poisons that
    document (PLAN §2.1), and the macOS binding catches any panic that escapes the engine (on
    the web a panic traps the instance: point 10).

### D. Bindings and apps
16. **Bindings.** `bindings/jpdf-wasm` (a `cdylib` for `wasm32-unknown-unknown`) and
    `bindings/jpdf-ffi` (a `staticlib` for the macOS helper) each hold, in safe Rust under
    ADR 0037's lint rules, the engine instance and one entry `fn call(request: &[u8]) -> Vec<u8>`
    that runs the protocol under `catch_unwind` (which catches only on macOS, point 10), and use jpdf-alloc's `CappedAlloc` as the
    global allocator (task 22 checks that jpdf-alloc builds for the WASM target; if its protected
    `sys.rs` needs a change, that is a further owner proposal). The task that writes each crate also writes `ops/proposals/abi-<binding>.md`
    with the proposed `abi.rs` (buffer allocation and release, `call`, at most 150 lines, ADR
    0037 point 2) for the owner, who writes the file with a signed commit; the binding's app
    tasks wait for that owner step. `cargo xtask ci linux` builds the WASM target (named in
    `rust-toolchain.toml`'s `targets`) and `cargo xtask ci macos` the static library; neither
    needs a protected change.
17. **Web.** One Worker per document holds the engine and exchanges protocol frames with the
    page by `postMessage` (transferring buffers). The policy in apps/web/csp.ts is a `<meta>`
    tag of the page, and a Worker loaded from its own URL takes its policy from its response
    headers, which GitHub Pages doesn't send. So the Worker is built as one self-contained
    script; the page fetches it and the WASM bytes from `'self'`, starts the Worker from a
    `blob:` URL of that script (a Worker from a local scheme inherits its creator's policy, CSP
    Level 3) and transfers the WASM bytes to it, so the Worker fetches nothing itself and runs
    under the page's `connect-src`. The `Worker` constructor's URL is a Trusted Types sink, and
    the policy requires Trusted Types with no policies (`trusted-types 'none'`,
    specs/ui-web/app-skeleton.md), so the page creates one named policy, `jpdf-worker`, whose
    `createScriptURL` returns its input only when it is the `blob:` URL the page itself just
    made for the Worker script and throws otherwise. The CSP changes in exactly three places:
    `'wasm-unsafe-eval'` in `script-src`, `worker-src blob:`, and `trusted-types jpdf-worker` in
    place of `trusted-types 'none'` (`require-trusted-types-for 'script'` stays); this ADR is
    the ADR csp.ts's comment asks for. Task 25 tests that the Worker starts with no Trusted Types
    violation (and updates specs/ui-web/app-skeleton.md's Trusted Types behavior to the named
    policy), that the policy refuses any other URL, and that a `fetch` to another origin from
    inside the Worker is refused. Files open from the local disk through a file input, and the Worker answers `NeedData`
    from `File.slice`, so the file never leaves the device (PLAN R11) and a file over the
    resident cap opens. Save downloads the file's bytes followed by every tail saved so far; a
    file changed on disk since it was opened fails `File.slice`'s read (the browser refuses a
    changed file), and save reports that error.
18. **macOS.** The app reads the user-selected file and forwards chunks to the XPC helper as
    `Data`; the helper, which has no file entitlement (PLAN §2.1), links `jpdf-ffi` and calls the
    C ABI through a bridging header. Save first checks that the file's size and modification
    date are still what the app recorded at open (or at its last save), and refuses with a typed
    error if not. That is a heuristic (a same-size rewrite that keeps the date passes it). The
    engine's own check, #1163's per-chunk digests, refuses only a chunk supplied again with other
    bytes (ADR 0045 point 10 records a digest at the first supply), so a chunk first read after
    such a rewrite, and the bytes the app writes at save, are this residual. It then writes the
    original bytes and the tails to a file in the replacement directory that
    `FileManager.url(for: .itemReplacementDirectory, in: .userDomainMask, appropriateFor:
    create:)` gives for the document, and swaps it in with `replaceItemAt`, so a failed save
    leaves the old file whole and the sandbox's user-selected entitlement suffices (task 30
    tests it under the App Sandbox).
19. **Both apps' UI** is PLAN §8's slice: open, a page list, continuous scroll, fixed zoom steps
    with Actual Size, Zoom In and Zoom Out and a percentage indicator, a square tool (drag a
    rectangle), undo and redo, save, and a typed error message after which the app stays usable.

### E. Testing
20. **J-FA-01's fixtures are generated** by `jpdf-testgen` (never corpus files): the 3-page
    fixture, with its TrueType line in a font the generator synthesizes (glyphs of distinct
    shapes, so a fallback can't pass for it); a **twin** of page 1 in which the Helvetica line's
    font is the bundled fallback font embedded with the same `/Widths`, which MuPDF draws as our
    engine should draw the original; a file that is not a PDF; and a file larger than the
    resident cap whose page 1 is small. Page 1's reference render is MuPDF's (`mutool draw`)
    render of the twin at 72 dpi, made in the test run, so our renderer is never its own
    reference. The prefix check, `qpdf --check` and the MuPDF and Poppler renders of the
    reopened file's `/Rect` area are external programs in the same run (CONSTITUTION 16:
    reference engines only as programs). The tolerance's one home is task 31's: it writes the
    value J-FA-01 calls "the render-ratchet tolerance" into one test-data file beside the
    fixtures, with its numbers checked against the comparison ops/judge's render ratchet makes
    and the reason for each, and tasks 32 and 33 read it from there.
21. **`jpdf-cli render` stays unimplemented in M1** (exit 3, ops/judge/CONTRACT.md §1). The judge
    runs it on corpus files with a 30 s limit and grades a timeout as a crash; M1's renderer has
    no caches, tiles or time budget, so wiring it would risk M1's "0 panics/timeouts" gate for a
    metric M2 grades. Engine tests render through the engine's API.

## The invariant
1. Every display item a render can't draw with an implementation is drawn as a placeholder over
   its bounds and counted in the render's report by its `UnsupportedKind`; a render drops no
   item and approximates none without a report (the substitutions and the brackets of point 6
   are reported by their own kinds). A limit on one item's input makes that item a placeholder;
   a limit on the page or the job, raster work included, fails the render.
2. The interfaces listed in P36 have their final shape: adding an implementation (a colour
   family, a font program kind, an item drawn, a filter, a protocol message) adds a variant, a
   case, a method with a default or a message kind and changes no existing signature, variant's
   fields or frame layout. The code that matches over an enum gains an arm in the same PR (the
   matches are exhaustive so that it must).
3. Every frame a host sends is decoded by the engine under a bound, and a frame that fails
   validation gets a typed error with every state unchanged. The Rust, TypeScript and Swift
   codecs decode and encode every golden vector identically, and every message kind has one.

## Enforcement
1. **Types.** The renderer's per-item function returns `Drawn`, `Substituted(kind)` or
   `Placeholder(kind)`, and the
   report is the fold of those returns (point 6); its `match` over `DisplayItem` and
   `ColorSpace` is exhaustive (no `_` arm), so a new variant doesn't compile until it is drawn or
   placeholdered. Display items take their provenance in the constructor (ADR 0046). The
   protocol decoder is the only producer of the engine's request type, and handles are newtypes
   checked against the engine's tables.
2. **Gates.** The golden vectors run in `cargo xtask ci linux` (the Rust and web tests) and
   `cargo xtask ci macos` (the Swift tests), each with its "every kind has a vector" test; the
   backend tests' `Unsupported` lists are exact (a case that starts passing fails the test until
   it is removed from the list, so the list only shrinks); the fallback font's pin check; four
   fuzz targets (TrueType, rasterizer, content to render, protocol) under the nightly time
   budget.
3. **Measurement.** J-FA-01 on both platforms (the judge reads `e2e.json`), with its reference
   renders from external programs, and each render task's fixtures, which compare the report
   with the placeholders drawn.
4. **Reviewer vigilance:** P36's "Reviewers check" for what the above don't see (a placeholder
   at the wrong bounds, an approximation with no report, a host doing content geometry).

## Verification
- **The report:** a fixture with one item of each `UnsupportedKind` renders a placeholder at each
  item's bounds (pixels sampled inside and outside) and a report with each count 1. Still
  passes: a placeholder drawn with the right count but at bounds a pixel off where no sample
  falls; an item that M1 draws approximately on a path no fixture reaches.
- **Final shape:** the exhaustive matches; review of M2 PRs against P36. Still passes: a change
  of a variant's fields that every caller happens to follow in the same PR (only review sees it).
- **The protocol:** the vectors in three test suites, the fuzz target on the decoder and the
  session (no panic, typed errors, state unchanged after an error checked by a following
  request's answer), and J-FA-01's error branch. Still passes: two codecs that agree on every
  vector and differ on a field value no vector holds (the vectors include each field's bounds:
  0, the maximum, and one past it).
- **Limits:** each new display-list limit and `max_raster_work_pixels` has an exact-boundary
  test (at the limit renders, one past fails with its `LimitExceeded`); an item-input limit
  (a glyph one point over `max_outline_points`) gives a placeholder and `item over a limit`.
  Still passes: a work sum that undercounts one command kind against the time it really takes
  (task 14's measured default is the check on that).
- **Rasterizer support:** the conformance case that `supports` agrees with `render` on the
  smallest valid list holding each command (point 5). Still passes: a backend whose `supports` is right for single commands and
  wrong for a combination (render then fails with `Internal`, visible, not a silent misdraw).
- **J-FA-01:** green on both platforms. Still passes: a TrueType glyph drawn from the fallback
  instead of the embedded program, if the fallback's glyph had the same shape (the synthesized
  font's glyphs are shapes no text font has, which closes it).

## Issues in the group
| Issue | Outcome | Why |
|---|---|---|
| #1051 | kept, closes after its tasks | The deliverable; its tasks are this ADR's, filed as sub-issues of #1380, itself a sub-issue of #1051. |
| #1380 | closed by this ADR's PR | The design issue. |
| #1112 | kept, moved to M1 by the Planner | ADR 0046 task 8, the overlay: point 9 needs it. |
| #1113 | kept, moved to M1 by the Planner | ADR 0046 task 9, the plain incremental save: point 9 needs it. |
| #1114 | kept, M5 | Encrypted tails: M1's apps refuse that save (point 9). |
| #1115 | kept, M5 | Deltas: one replica per document in M1 (point 10). |
| #1110 | kept; its dependency becomes task 6 | ADR 0046 task 6 named "the display list's first issue (#1051's split or M2)"; the Planner may move it to M1. |
| #451 | kept, M2 | Tasks 7 to 9 are its M1 part (TrueType); CFF and CFF2 stay. |
| #453 | kept, M2 | Tasks 11 to 13 are its M1 part; round joins, dashes, layers, blends stay. |
| #73 | kept, M2 | One `Rasterizer::render` call within the job budget: M1 bounds it by point 6a's work budget and cancels no render (point 10). |
| #1050 | closed already | The document-lifetime gaps, decided by ADR 0046; the owner's option 1 on #1051 waited for it. |
| #1162 | kept, M1 | The resumable page tree walk: task 2 builds on the `jpdf-cos` code it rewrites. |
| #1163 | kept, M1 | Per-chunk digests: task 20 depends on it, so a chunk supplied again with other bytes is refused (point 18 states the residual: chunks first read after a rewrite, and the save's bytes). |
| #1161 | kept, M1, not a dependency | The resumable rebuild scan: J-FA-01's files need no rebuild, and a broken file whose rebuild would read past the resident cap is `LimitExceeded` until it lands (ADR 0045 Requirements point 7). |
| #1160 | kept, M1 | The resident cap: J-FA-01's over-cap branch needs it (tasks 32, 33). |
| #1203 | kept, M1 | The engine's decoder: content and font streams decode through it (tasks 4, 15). |
| #1335 | kept, owner | qpdf in the project jobs: J-FA-01's `qpdf --check` needs it (tasks 32, 33). |
| #1111 | kept, M1 | PLAN's WASM replica text; point 10 is consistent with it (one replica until #1115). |

## Tasks
Each task issue carries `Designed in: #1380` and `Depends on:` lines, and is a sub-issue of
#1380 (ops/tick/design-technical.md step 5). Sizes are ops/TICK.md §0's: code × 2 for its tests,
plus its spec and fixtures. Tasks 7 to 9 and 11 to 13 name #451 and #453 in their bodies as the
parts they implement; they are not sub-issues of them (one parent).

| # | Task (one issue, one PR, at most one new trait family, tool or crate) | Size | Depends on |
|---|---|---|---|
| 1 | `jpdf-color`: `ColorSpace` (every family), `Paint`, parsing from resources, device RGB for Gray, RGB and naive CMYK, ICCBased through its alternate or `/N` with the substitution it reports, `Unsupported` otherwise (point 3); specs/core/color.md | about 300 code, 660 in all | #1380 |
| 2 | `jpdf-cos`: page objects, inherited attributes, `/Contents` and `/Annots` lists, the view transform with its `/Rotate` and CropBox cases (point 1); specs/core/pages.md | about 300 code, 660 | #1380, #1162 |
| 3 | `jpdf-content` 1/3: `DisplayItem` with every kind, provenance (ADR 0046 point 17), the list's limits (items, segments, glyphs, bytes with provenance, nesting) as `Limits` fields with P1's clamp and their exact-boundary tests (point 2); specs/core/display-list.md | about 300 code, 700 | task 1 |
| 4 | `jpdf-content` 2/3: the interpreter's operator reader (inline images skipped to `EI`), graphics state, paths, clipping, colour and optional-content operators to items; the content-stream kind of the `StreamDecoder` seam (ADR 0049 Requirements point 1); damaged content (point 6) | about 450 code, 980 | tasks 2, 3, #1203 |
| 5 | `jpdf-font` 1/2: the font dictionary model of every kind, widths and code lengths through one function, standard 14 names, which programs yield outlines (point 4); specs/core/fonts.md | about 300 code, 660 | #1380 |
| 6 | `jpdf-content` 3/3: text state and operators to glyph runs advanced by task 5's widths, Form XObjects (nesting limit at its boundary, cycles), `Do` of images, `sh`, inline images, groups and pattern paints to their items | about 450 code, 960 | tasks 4, 5 |
| 7 | `jpdf-backends` TrueType 1/2 (#451's M1 part): the sfnt directory, `head`, `maxp`, `hhea`, `hmtx`, `cmap` 0/4/6/12, `post`; every `FontFace` method but `outline` | about 400 code, 840 | #1380 |
| 8 | `jpdf-backends` TrueType 2/2: `loca` and `glyf` outlines (simple, composite, limits), the conformance run with its exact `Unsupported` list (point 5) | about 350 code, 760 | task 7 |
| 9 | Fuzz target for the TrueType `FontEngine` (target, `jpdf-testgen` template and seeds, the xtask seed list, the nightly time budget) | about 300 | task 8 |
| 10 | `jpdf-font` 2/2: encodings (Standard, WinAnsi, MacRoman, Symbol's built-in, `/Differences`; ISO 32000-2 Annex D), TrueType glyph selection (§9.6.5.4), the vendored fallback font with its license, the xtask pin check and glyph choice by name (point 4) | about 300 code and 250 table lines, 950 | tasks 5, 8 |
| 11 | `jpdf-backends` Rasterizer 1/2 (#453's M1 part): `Rasterizer::supports` in jpdf-traits with its conformance case (point 5), fills (nonzero, even-odd), coverage anti-aliasing, the clip stack, `Unsupported` for the rest, the conformance run with its exact list | about 450 code, 950 | #1380 |
| 12 | `jpdf-backends` Rasterizer 2/2: strokes (flattening, butt and square caps, miter with bevel fallback and bevel joins) | about 300 code, 640 | task 11 |
| 13 | Fuzz target for the Rasterizer (as task 9's parts) | about 300 | task 12 |
| 14 | `jpdf-render` 1/3: a page at a scale (view transform, white background), fills, strokes and clips in device RGB, the `supports` check, placeholders, brackets, item limits and the report (point 6), the raster work budget with its measured default and boundary test (point 6a); `jpdf-engine` builds the Rasterizer; specs/core/render.md | about 450 code, 1,000 | tasks 4, 12 |
| 15 | `jpdf-render` 2/3: glyph runs through faces loaded per render (embedded TrueType through a new font-program kind of the seam, the fallback), text rendering modes 0 to 7 as point 6 says, the substitution count | about 300 code, 640 | tasks 6, 10, 14 |
| 16 | `jpdf-render` 3/3: annotation normal appearances (§12.5.5, `/AS` for a state dictionary), Hidden and NoView, `annotation without appearance` (point 8) | about 200 code, 440 | task 15 |
| 17 | Fuzz target from content-stream bytes through the interpreter and a small render (as task 9's parts) | about 300 | task 16 |
| 18 | `jpdf-annot`: the Square annotation and its appearance as one transaction (point 9); specs/core/annot-square.md | about 300 code, 660 | task 2, #1112 |
| 19 | `jpdf-engine` protocol v0 1/2: framing, the codec of every v0 kind (`Continue`, `Cancel`, `StaleVersion`, `Open`'s limit list and `Hello`'s zoom steps included), the bounds and typed errors (points 11 to 13), the golden vectors and their Rust test; specs/core/protocol-v0.md | about 450 code, 150 spec and 100 vector lines, 1,100 | #1380 |
| 20 | `jpdf-engine` protocol v0 2/2: the session (handle tables, a job per request, `NeedData` on any request with `SupplyData`, `Continue` and `Cancel`, the overlay version and `StaleVersion`, `Render`, `AddSquare`, `Undo`, `Redo`, `Save`, `Close`, `MemoryStats`, poisoning; point 15) | about 450 code, 960 | tasks 16, 18, 19, #1113, #1160, #1163 |
| 21 | Fuzz target for the protocol: frames into a session, an error leaving the state unchanged (as task 9's parts) | about 300 | task 20 |
| 22 | `bindings/jpdf-wasm`: the safe crate, the WASM build in `cargo xtask ci linux` and `rust-toolchain.toml`'s target, `bindings/` in ops/areas.toml's engine area, and `ops/proposals/abi-wasm.md` (point 16) | about 250 code, 650 | task 20 |
| 23 | `bindings/jpdf-ffi`: the safe crate, the static library in `cargo xtask ci macos`, and `ops/proposals/abi-ffi.md` (point 16) | about 250 code, 600 | task 20 |
| 24 | `ops/proposals/first-apps-ci-tools.md`: MuPDF (`mutool`) and Poppler (`pdftoppm`) in the project jobs on Linux and macOS (point 20) | about 150 | #1380 |
| 25 | Web 1/3: the Worker started from a `blob:` URL with the WASM bytes transferred, the CSP change and the test that the Worker can't fetch another origin, open by file input with the `NeedData` loop from `File.slice`, the error message (point 17); specs/ui-web/viewer.md | about 850 | tasks 22 (and its owner step), 35 |
| 26 | Web 2/3: page list, continuous scroll, renders on canvases, zoom steps and indicator (point 19) | about 900 | task 25 |
| 27 | Web 3/3: the square tool with its drag outline, undo and redo, save as a download (a changed file refused), reopen, and the trap handling with its `test-panic` build (point 10) | about 900 | task 26 |
| 28 | macOS 1/3: the helper links `jpdf-ffi`, chunks over XPC, open with the `NeedData` loop, the error message (point 18); specs/ui-macos/viewer.md | about 850 | tasks 23 (and its owner step), 36 |
| 29 | macOS 2/3: page list, scroll, zoom steps and indicator | about 900 | task 28 |
| 30 | macOS 3/3: the square tool with its drag outline, undo and redo, save through the replacement directory with the changed-file check, tested under the App Sandbox (point 18), reopen | about 900 | task 29 |
| 31 | `jpdf-testgen`: J-FA-01's fixtures, the synthesized TrueType font, the twin, the not-a-PDF file, the over-cap file and the tolerance file (point 20) | about 300 code, 700 | task 10 |
| 32 | `e2e.web.fa_first_apps`: J-FA-01 on the web app with its external checks (point 20) | about 700 | tasks 27, 31, 24's and #1335's owner steps, #1160 |
| 33 | `e2e.macos.fa_first_apps`: J-FA-01 on the macOS app | about 700 | tasks 30, 31, 24's and #1335's owner steps, #1160 |
| 34 | docs/retros/: the first apps' write-up, each interface this slice invented or bent and the design issue or requirement it became | about 100 | tasks 32, 33 |
| 35 | Web: the TypeScript codec of protocol v0 and its golden-vector test with "every kind has a vector" (point 14) | about 300 code, 650 | task 19 |
| 36 | macOS: the Swift codec of protocol v0 and its golden-vector test with "every kind has a vector" (point 14) | about 300 code, 650 | task 19 |

A `Depends on:` line names issues, and an owner step's issue doesn't exist when the tasks are
filed. So a task that waits for one names the proposal task on its `Depends on:` line and carries
a body line `Waits for the owner: <the file or change> on main`. ops/tick/planner.md step 2
readies an issue only when every prerequisite is an issue on its `Depends on:` line, so the
Planner adds the owner's part issue (filed when the proposal merges, ops/TICK.md §0) to that line
before readying the task.

**Owner steps** (each filed as the usual "part 2: owner applies" issue when its proposal merges,
ops/TICK.md §0): `abi.rs` of `jpdf-wasm` (task 22's proposal; task 25 waits for it), `abi.rs`
of `jpdf-ffi` (task 23's; task 28 waits), the CI tools (task 24's; tasks 32 and 33 wait), and #1335's qpdf,
already filed (tasks 32 and 33 wait).

## What reviewers check against
P36, added to docs/PRINCIPLES.md by this ADR; its text is there and is not repeated here. Paths:
`crates/jpdf-content/`, `crates/jpdf-color/`, `crates/jpdf-font/`, `crates/jpdf-render/`,
`crates/jpdf-annot/`, `crates/jpdf-cos/`, `crates/jpdf-backends/`, `crates/jpdf-engine/`,
`crates/jpdf-traits/`, `crates/jpdf-syntax/`, `tools/jpdf-cli/`, `bindings/`, `apps/web/`,
`apps/macos/`, `specs/core/`.

## Requirements on future callers
1. **M2's implementations** draw kinds M1 placeholders and retire the `UnsupportedKind`s and the
   backend `Unsupported` list entries they cover (a retired kind's wire code is never reused);
   they add no display item kind, colour family or font kind, and change no signature, variant's
   fields or frame layout of the interfaces P36 lists.
2. **M2's caches** (content, faces, glyphs, images) go through `read(key)` (ADR 0046 Requirements
   point 1); task 15's per-render face load is replaced, not wrapped by a second cache.
3. **`jpdf-cli render`** is wired only by a PR that shows the smoke corpus rendering under the
   30 s limit with no crash; until then it exits 3.
4. **M4's protocol** adds message kinds to v0 (cancellation of renders, tiles, more documents
   per instance, the delta message of ADR 0046 Requirements point 2), supersedes a kind it needs
   in another shape by a new kind (point 13), and never changes a v0 layout; every new kind gets
   its golden vectors in the same PR.
5. **A second replica** of a document (parallel rendering, cancelling a render by terminating a
   Worker) waits for #1115's deltas; until then a host never terminates an instance holding
   edits.
6. **M5's annotation types** reuse task 18's transaction path and task 16's appearance drawing;
   the CONTRACT's `jpdf-cli annotate` is M5's.
7. **The apps** keep content geometry in the engine (CONSTITUTION 6): a host's geometry is the
   layout of its own page images, pointer pixels divided by its scale, and the live drag outline
   (point 12), which M4's overlay primitives replace.

## Consequences
- **Easier:** M2 fills in implementations behind interfaces that already have callers, so a
  missing interface shows up now; the apps, bindings and protocol exist from M1, so M4 extends
  them; every unsupported case is visible on screen and countable in the report.
- **Harder:** 36 tasks and four owner steps sit on M1's exit path; the slice is slow (no
  caches, a font load per render); a web Worker holding edits can't be terminated to cancel a
  render, so a page over the raster work budget fails instead; a panic on the web loses the
  unsaved edits (point 10); three codecs must be kept in step by the vectors; the bundled font
  adds about 400 KiB to the WASM module.
- **Not covered:** speed and the bench (PLAN §5); every filter but Flate; images, shadings,
  functions and fonts other than TrueType (M2); cancellation of a running render; multi-document
  engine instances; the judge's render metrics, which stay "not implemented" through M1 (point
  21); saving encrypted documents (#1114).
