# 0049. The open path decodes stream data through one seam, one budget and the engine's backends

Status: proposed (design issue #1093; queued by the Worker session of 2026-12-08 02:15 UTC on
#1024, readied by the Planner of 2026-12-09). Constrains the product only. A design ADR merges
24 hours after the latest of: its PR marked ready, its last `ai-review` success, the owner's
last `/release`, unless the owner comments `/hold` (ADR 0011 §7; ops/tick/design-technical.md
step 5).

## The problem class
Decoding a stream's data while a document is being read: the cross-reference streams the chain
read meets (#1024) and the object streams a resolve meets (#1037). Both are refused today when
filtered: `Unsupported("filtered cross-reference streams")` at a section offset
(crates/jpdf-syntax/src/xref_stream.rs) and `Unsupported("filtered object streams")`
(crates/jpdf-syntax/src/objstm.rs). Real files almost always write both with FlateDecode and a
PNG predictor, so most of them exit 3 at open. #1024's worker found five questions no existing
principle settles (the body of #1093), all about where decoding sits in the crate graph:

1. jpdf-filters depends on jpdf-syntax, so jpdf-syntax can't call `jpdf_filters::decode`.
2. `jpdf_filters::DecodeBudget` (crates/jpdf-filters/src/lib.rs) is a per-document counter with
   no owner: no product code constructs one today, and ADR 0046 point 2 makes the decoded
   bytes a per-job count kept in jpdf-syntax's tally (its task 4, #1108).
3. jpdf-engine depends on jpdf-syntax and jpdf-cos only, and nothing on the open path holds an
   `Inflate` backend.
4. `tools/jpdf-cli/tests/dependency_gate.rs` allows only the parse-only crates on the jpdf-cli
   graph until the first decode phase brings its own hostile cases to the limits harness and
   passes them on Linux and macOS (ADR 0017, Requirements on future callers; P8;
   specs/core/memory-budget.md, Gate).
5. Where the memory reservation around the backend call sits, and what a refused charge leaves.

The same questions come back for #581 (decrypted stream data, decrypted before it is decoded)
and for every later decoder of stream data (content streams, images: ADR 0045 Requirements on
future callers point 2). One class: **a reader in a lower crate needs a decoder that lives in a
higher crate, with a backend only the top of the graph may choose, charged to a budget the
lower crate owns.**

## Why point fixes don't converge
No fix has been tried: #1024 stopped before code, which is what ADR 0011 §1 asks of a worker
that meets an open architecture question. The point fixes available each break a principle:
- jpdf-syntax depending on jpdf-filters is a cycle; moving the filters into jpdf-syntax puts
  the whole decode pipeline (and its `Inflate` parameter) into the parser crate, which every
  tool and fuzz target links.
- Each front end passing an `Inflate` into `Document::open` makes the bindings name
  jpdf-backends, below jpdf-engine (P1: no binding calls a layer below the engine), and puts the
  choice of a backend in Swift and TypeScript (CONSTITUTION 6).
- A `DecodeBudget` built inside the cross-reference read gives the open its own fresh budget,
  separate from the one later decodes use: the "fresh budget" mutant that the lessons of PR
  #947 name, and two counters where ADR 0046 wants one per job.
- Lifting the jpdf-cli gate in #1024 without its harness cases breaks ADR 0017's condition;
  waiting for every decoder before lifting it leaves #1024 unable to land.

The missing decision is the seam's shape and who owns each of its three parts (the decoder, the
backend, the budget), once, for every stream decode.

## Decision
1. **The seam is a jpdf-syntax trait that jpdf-filters implements.** jpdf-syntax defines
   `StreamDecoder: fmt::Debug + Send`, shaped like ADR 0022 point 7's `Decryptor`, with one
   method that takes the stream dictionary (`&Dict`), the stream's raw bytes (`&[u8]`, read
   whole through `stream_data`, so ADR 0045's `NeedData` happens before decoding starts, its
   Requirements on future callers point 2), the stream's offset (for errors) and the document's
   decode budget (point 2), and returns the decoded bytes (a `Vec<u8>` allocated through
   `jpdf-mem`) or a `SyntaxError`. jpdf-filters implements it for a decoder that owns
   the `Inflate` backend its builder hands in (a `Box<dyn Inflate + Send>`), by calling its own
   `decode`. The method decodes the whole `/Filter` chain or fails: an image
   filter (CCITTFaxDecode, JBIG2Decode, DCTDecode, JPXDecode) is `Malformed` (a cross-reference
   or object stream holds no image), and a `Crypt` stage is `Malformed` in a cross-reference
   stream (§7.6.2: cross-reference streams are not encrypted) and, in an object stream, is
   #581's (point 5).
2. **The decode budget lives in jpdf-syntax, one per document, beside the lexing budget.**
   `DecodeBudget` moves from jpdf-filters to jpdf-syntax as an interior counter, like
   `LexBudget` (crates/jpdf-syntax/src/lexer.rs), still neither `Copy` nor `Clone`, with its
   constructor `pub(crate)`. `XrefDocument` holds the document's one budget from the chain read
   on (the chain read charges it before the document exists) and passes `&DecodeBudget` through
   the seam; `jpdf_filters::decode` takes `&DecodeBudget` and charges it as it charges today
   (specs/core/filters.md). Every later decode of the document's stream data (content streams
   and images in M2) goes through the document's seam, so it charges the same counter
   (Requirements on future callers point 1). ADR 0046 task 4 (#1108) then makes this counter a
   per-job tally event and adds the cancel check at its charges; this ADR fixes where it lives,
   not its kind.
3. **jpdf-engine builds the backends and attaches the decoder.** jpdf-engine depends on
   jpdf-filters and on jpdf-backends with its default `miniz-oxide` feature, builds the
   `Inflate` adapter (`MinizFlate`, a zero-sized value) in one function, and passes the
   jpdf-filters decoder to `XrefDocument::parse` and `XrefDocument::open`, which take it as a
   required `Box<dyn StreamDecoder>` argument: every caller chooses, and no open reads a
   filtered stream without one. jpdf-syntax also defines `NoDecoder`, whose every call returns
   the `Unsupported` kind the reader returns today for that stream kind, for the tests and
   tools that read unfiltered streams only. Front ends pass no backend: P1's "bindings enter
   only through jpdf-engine" and CONSTITUTION 6 hold, and P3 holds (the third-party crate is
   still reached only through jpdf-backends).
4. **The jpdf-cli gate lifts with the first decode on its path, in one PR, with two harness
   cases; a third comes with object streams.** ADR 0017's condition names "#146's history with
   a maximal decode after it". On the open path the cross-reference streams are all read by the
   chain read, before any object is resolved, so with #1024 alone the only reachable order is
   a decode first and the history after it. The PR that wires the engine's decoder (task 2)
   therefore changes the gate's allowed set (jpdf-filters, jpdf-backends, miniz_oxide 0.8.9 and
   adler2 2.0.1, the packages `cargo tree` resolves for jpdf-backends today) and adds to the
   limits harness (specs/tooling/limits.md) the cases that order allows: (a) the most decoded
   bytes a cross-reference stream can produce within the limits, then `cache-history`'s pages;
   (b) a chain of cross-reference streams whose decodes together reach the per-document decode
   budget, each within the per-stream cap. Both pass against their baselines on Linux (in
   `cargo xtask ci linux`) and on macOS (the worker runs `cargo xtask ci macos`'s limits step on
   the mini and posts its output on the PR, since CI runs it on pushes to main only). The
   history-then-decode order becomes reachable with filtered object streams, so task 3 adds
   case (c): `cache-history`'s pages, then a page whose objects are in an object stream that
   decodes to the per-stream cap. This amends ADR 0017's condition only in when each order's
   case lands: each lands in the PR that makes its order reachable.
5. **Decryption comes before decoding, in jpdf-syntax, through the Decryptor.** For an object
   stream of an encrypted document, jpdf-syntax hands the raw bytes to the attached
   `Decryptor` first (#581 adds its stream method and decides a leading `Crypt` stage, §7.4.10,
   §7.6.6), then the decrypted bytes to the `StreamDecoder` with the chain after that stage.
   The `StreamDecoder` never decrypts, and the `Decryptor` never decodes. Until #581, task 3
   keeps `Unsupported("compressed objects in an encrypted document")`.
6. **No reservation around the Flate call; a refused charge fails the read and caches
   nothing.** The miniz adapter allocates its output through `jpdf-mem` and keeps its
   decompressor state (10,504 bytes in 0.8.9) on the stack (crates/jpdf-backends/src/flate.rs),
   so P8's `admit` is not needed for it; a backend that allocates on its own (a later image
   decoder) still runs inside one (P8). A `LimitExceeded`, the memory refusal included, fails
   the read that met it: at a section offset the open fails with it (a limit is final, ADR 0021
   point 3, never a rebuild trigger), and at an `/XRefStm` it propagates too (only a decode
   `Malformed` or `Unsupported` there is `XRefStmIgnored`). A decode `Malformed` at a section
   offset is the section's `Malformed`, as any malformed section is today (ADR 0021's chain
   rules decide what follows). The failed decode's charges stay in the budget (specs/core/
   filters.md's per-stage rule), so repeated failing reads stay bounded; nothing of a failed
   read is cached.
7. **Decoded object-stream data is part of the object-stream table's cached value.** Its
   retained cost includes the decoded buffer's capacity and is admitted under
   `max_retained_bytes_per_document` like the table today (ADR 0046 point 5 once task 2 of
   that ADR lands); a table that doesn't fit isn't cached, and each later read decodes it
   again, charging the decode budget again.

## The invariant
Every decode of a document's stream data in the product runs `jpdf_filters::decode` through the
document's one `StreamDecoder`, which jpdf-engine built over jpdf-backends, and charges the
document's one `DecodeBudget` in jpdf-syntax; a cross-reference or object stream either decodes
its whole chain or fails with `Malformed` at its offset, a `LimitExceeded` with the limit's own
kind, or `Unsupported`, and a failed decode caches nothing. Concretely: a FlateDecode stream
with `/Predictor 12` at `startxref` opens through `jpdf-cli info` with exit 0; a file whose
decodes together pass `max_decoded_bytes_per_document` exits 2 with "decoded bytes per
document" whichever stream kinds the decodes came from.

## Enforcement
1. **Types:** the seam trait and the required `Box<dyn StreamDecoder>` argument of
   `XrefDocument::parse` and `open` (point 3): no open exists without a decoder chosen.
   `DecodeBudget`'s `pub(crate)` constructor: outside jpdf-syntax no code can build a second
   budget, so a decode can't charge a fresh one. Types can't tell the engine's decoder from
   `NoDecoder`; Verification's engine test does.
2. **A gate:** the jpdf-cli dependency gate (tools/jpdf-cli/tests/dependency_gate.rs, not
   protected) with its new allowed set, so a further crate on the path still fails it, and the
   limits harness's new cases (point 4). No CI file changes: `cargo xtask ci linux` already runs
   both.
3. **Measurement:** the limits harness cases (a), (b) and (c) against their baselines (P8).
4. **Reviewer vigilance:** P34 (docs/PRINCIPLES.md, added by this ADR) for what the types and
   the harness don't see: a decode that bypasses the seam, an engine function that builds a
   second backend set, a caught `LimitExceeded`.

## Verification
- Task 1's tests in jpdf-syntax with a fake `StreamDecoder` that counts calls and returns fixed
  bytes or each error kind: the error mapping per kind at a section offset and at an
  `/XRefStm`, a failed decode caching nothing (a second open or resolve fails the same way), and
  the budget shared between two decodes in one open (the second fails at the remaining budget,
  a fresh-budget mutant passes the first and fails this).
- jpdf-filters' integration test (crates/jpdf-filters/tests/, with the jpdf-backends
  dev-dependency it already has) opens a FlateDecode + `/Predictor 12` cross-reference stream
  file through `XrefDocument::parse` with the jpdf-filters decoder, the file verified once with
  qpdf and mutool.
- Task 2's engine and jpdf-cli tests open the same file through `Document::open` and
  `jpdf-cli info` (exit 0); the `NoDecoder` mutant of the engine's open fails them.
- The harness cases (a) to (c) on Linux and macOS.
- **What still passes:** a later decode written straight against `jpdf_filters::decode` with
  some budget borrowed from the document still charges the one budget but skips the seam's
  error mapping; only P34's reviewer check sees it. A backend that allocates outside `jpdf-mem`
  without an `admit` is seen only by the harness, and only on the inputs it runs. #1008's buffer
  growth (the miniz adapter doubling up to the cap) is measured by case (a), not prevented.

## Issues in the group
| Issue | Outcome | Why |
|---|---|---|
| #1093 | the design issue, closed by this ADR's PR | — |
| #1024 | folded into task 1 (its body's scope, the seam and budget of points 1 and 2, and its folded nits from #1029) | It is the first reader through the seam; the jpdf-cli path waits for task 2 |
| #1037 | kept as task 3, narrowed to plain documents (point 5) with harness case (c) (point 4) | Object streams through the same seam |
| #581 | kept; gains the decrypt-then-decode order for object streams (point 5) and `Depends on:` task 3 | Its fixtures (qpdf object streams) are Flate-filtered |
| #1108 | kept | ADR 0046 task 4 makes this ADR's counter per job (point 2) |
| #1008 | kept | Measured by harness case (a); its fix is its own |

## Tasks
| # | Task (one issue, one PR, ≤ 1500 added lines, at most one new trait family, tool or crate) | Depends on |
|---|---|---|
| 1 | #1024, rewritten: `jpdf-syntax` and `jpdf-filters`: the `StreamDecoder` trait and `NoDecoder` (point 1), `DecodeBudget` moved into jpdf-syntax (point 2), the required decoder argument of `parse` and `open` (every existing caller passes `NoDecoder`; the engine too, until task 2), jpdf-filters' decoder, the cross-reference stream and filtered `/XRefStm` reads through the seam with point 6's error rules, #1024's tests and #1029's nits; specs/core/xref.md and specs/core/filters.md. Estimate: about 450 lines of code, 1,100 with tests and the mechanical call-site changes. | #1093 |
| 2 | `jpdf-engine` and `jpdf-cli`: the engine builds `MinizFlate` and attaches jpdf-filters' decoder (point 3), the dependency gate's allowed set and specs/tooling/cli-dependency-gate.md, harness cases (a) and (b) with their baselines on Linux and the macOS run posted (point 4), the engine and jpdf-cli tests of Verification; specs/core/memory-budget.md's Gate text. Estimate: about 200 lines of code, 500 with tests and fixtures. | task 1 |
| 3 | #1037, narrowed: filtered object streams of plain documents through the seam, the decoded data in the table's cached value (point 7), harness case (c); specs/core/xref.md, Object streams. Estimate: about 300 lines of code, 700 with tests. | task 2 |

#581's comment (filed with the tasks) adds `Depends on:` task 3 and point 5's order to its scope.
Each task issue carries `Designed in: #1093` and `Depends on:` lines
(ops/tick/design-technical.md step 5).

## What reviewers check against
P34, added to docs/PRINCIPLES.md by this ADR; its text is there and is not repeated here. Paths:
`crates/jpdf-syntax/`, `crates/jpdf-filters/`, `crates/jpdf-engine/`, `crates/jpdf-backends/`,
`tools/jpdf-cli/`, `bindings/`, `specs/core/`.

## Requirements on future callers
1. **Every later decoder of stream data** (the content interpreter, image decoders, embedded
   font programs) decodes through the document's `StreamDecoder` and its one `DecodeBudget`,
   and adds its own filters' rules (an image filter is the image's, not `Malformed`) as a
   parameter of the seam's call, never a second decoder or budget.
2. **A new backend on the decode path** (an image codec) is built in the same jpdf-engine
   function as `MinizFlate`, and its first PR on the jpdf-cli path extends the gate's allowed set
   with its own harness case, as point 4 did.
3. **The bindings** pass no backend and no decoder; they get both from jpdf-engine.

## Consequences
- Easier: #1024, #1037 and #581 each have a fixed place to plug in, and M2's content and image
  decodes inherit the budget and the error mapping.
- Harder: jpdf-engine now links jpdf-filters, jpdf-backends and miniz_oxide, so the jpdf-cli and
  binding graphs grow, and every jpdf-syntax test that opens a document names a decoder.
- Not covered: the memory model's "largest phase counted twice" is not re-derived for a decode
  inside the parse phase; P8 rests on the harness cases, not on a model. The per-job kind of the
  budget and its cancel check are #1108's.
