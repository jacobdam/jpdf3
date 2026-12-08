# Memory charging: `crates/jpdf-mem`

Area: engine
ISO 32000-2 clauses: none (process memory, not PDF syntax)
Journeys: none (no UI; protects every journey that opens an untrusted file)
Status: implemented

## Behavior
Issue #510, ADR 0017 task 1 (docs/adr/0017-memory-architecture.md §2; principle P8). A new crate
`crates/jpdf-mem`, `#![forbid(unsafe_code)]`, with no dependencies. It is the one fallible path
through which the engine's non-test code will allocate runtime-sized buffers. jpdf-syntax uses
it (task 4, #513, specs/core/syntax-memory.md), and so do jpdf-traits' runtime modules,
jpdf-cos and jpdf-cli's file read and argument list (task 5, #514, specs/core/runtime-memory.md;
jpdf-engine has no runtime-sized allocation); task 6 adds the lint that makes it the only path, and task 7 adds the allocator (`jpdf-alloc`)
whose counter feeds it: jpdf-cli installs it (#516, specs/core/allocator.md). A binary that
installs no gauge (the test binaries) passes every soft-cap check (item 1).

1. **`Gauge`** (`pub trait Gauge: Sync`): `counted() -> usize`, the bytes the global allocator
   has handed out and not taken back, and `hard_cap() -> usize`, the hard cap `H` in bytes.
   `jpdf-alloc` implements it (task 7); tests implement a fake one.
   - **One-time install:** `install(&'static dyn Gauge) -> Result<(), AlreadyInstalled>`. The
     first call wins; every later call returns `AlreadyInstalled` and changes nothing. There is
     no uninstall.
   - **No gauge installed:** every soft-cap check passes. A helper can still refuse: with
     `MemError::Overflow` when a size in bytes doesn't fit `usize` (item 5), and with
     `MemError::Alloc` when std's fallible allocation (`try_reserve`) refuses.
2. **The soft cap** `S = H − SOFT_CAP_MARGIN`, `SOFT_CAP_MARGIN` = 128 MiB (134 217 728 bytes),
   saturating at 0 when `H` is smaller. A check of `request` bytes passes when
   `counted + reserved + request ≤ S` and returns `MemError::SoftCap { requested }` when the sum
   is larger. The sum saturates at `usize::MAX`, so an overflow is refused, never wrapped.
   `reserved` is the sum of live reservations (item 3).
3. **`admit(bytes) -> Result<Reservation, MemError>`:** checks `bytes` (item 2) and adds them to
   `reserved`. Admissions run one at a time: a lock in the meter covers the gauge read, the
   check and the reservation, so two `admit` calls never pass on the same room, even when a
   reservation is taken and released between another admit's read and its reservation
   (`admits_never_pass_on_the_same_room`). The lock guards no data, so a poisoned lock is
   taken as it is. An admit tries the lock first, and in test builds counts the times it found
   it taken before waiting for it (`waited`), so a test knows a thread is blocked on it. Releases don't take it: they only lower the total, and a compare-and-swap
   that loses to one retries with the lower value. The helpers of item 5 admit their request
   and hold the reservation while they allocate (`helpers_hold_their_reservation_while_allocating`),
   so concurrent helpers never pass on the same room either: once a helper's allocation
   returns, the gauge counts it (task 7's allocator counts synchronously) and the reservation
   drops; until then it counts twice, which can refuse another call early.
   **What the lock can't see:** bytes allocated outside this crate (std internals, code not yet
   migrated, a backend past its admission) between an admit's gauge read and its reservation.
   The bytes past `S` are then those outside allocations plus at most the admitted request:
   each admit adds at most its own size to the excess
   (`allocation_outside_the_path_passes_s_by_one_request`: a 10-byte outside allocation and a
   10-byte admit end exactly 10 past `S`). On one meter the windows don't overlap, since the
   lock serializes them. The outside allocations are what ADR 0017 §2 gives the 128 MiB margin,
   and the measurement (task 8) checks it. `check` and `checkpoint` take no lock and reserve
   nothing: they read the reserved total and the gauge's count at two different instants, so
   their answer is advisory and can match no single instant (a reservation taken and counted
   bytes freed between the two reads can make a check pass that no instant would).
   The guarantee between helpers rests on an order: `admit` loads the reserved total before it
   reads the gauge, and a helper allocates before it releases, so a release the total misses
   follows an allocation the gauge read counts. No test pins that order; a comment in `admit`
   states it. In `admit` (and so in every helper) a gauge runs under the lock and must not call
   back into a meter; `check`, `checkpoint` and `soft_cap` call it without the lock.
   The `Reservation` (`#[must_use]`) holds the bytes until it is dropped, then subtracts exactly
   them. The reserved total is an exact sum: an `admit` that would overflow it returns
   `MemError::Overflow` and reserves nothing. A reservation is not drawn down while the code
   it admits allocates (ADR 0017 §2: the bytes count twice during the call, which can refuse a
   call early).
4. **`checkpoint() -> Result<(), MemError>`:** a check of 0 bytes: it fails once the counted and
   reserved bytes alone pass `S`. Input loops that allocate call it (P8): jpdf-syntax's from
   its lexing-budget check (specs/core/syntax-memory.md item 3), the others' at each loop
   (specs/core/runtime-memory.md).
5. **Allocation helpers.** Each computes its request in bytes with checked arithmetic
   (`MemError::Overflow` on overflow), admits it (item 3), allocates, then releases it; where std has a
   fallible API it uses it, and its refusal is `MemError::Alloc`:

   | Helper | Request admitted | Allocation |
   |---|---|---|
   | `try_with_capacity::<T>(n) -> Vec<T>` | `n × size_of::<T>()` | `try_reserve_exact(n)` |
   | `try_reserve(&mut Vec<T>, additional)` | the growth in bytes: `(new_cap − capacity) × size_of::<T>()`, nothing when `len + additional ≤ capacity` | `try_reserve_exact` to `new_cap` |
   | `try_reserve_exact(&mut Vec<T>, additional)` | the growth to exactly `len + additional`: `(len + additional − capacity) × size_of::<T>()`, nothing when it fits | `try_reserve_exact` (the vector's own reallocation; a moving one briefly holds both, as below) |
   | `try_push(&mut Vec<T>, x)` | `try_reserve(v, 1)` | `push` into reserved room |
   | `try_extend_from_slice(&mut Vec<T>, &[T])`, `T: Copy` | `try_reserve(v, s.len())` | `extend(s.iter().copied())` into reserved room |
   | `try_filled(x, n) -> Vec<T>`, `T: Copy` | `try_with_capacity(n)` | `resize_with(n, || x)` into reserved room |
   | `try_collect(iter) -> Vec<T>` | `try_with_capacity(lower size hint)`, then `try_push` per item | as those |
   | `try_box(x) -> Box<T>` | `size_of::<T>()` | `Box::new` (std has no stable fallible `Box`) |
   | `try_arc(x) -> Arc<T>` | the strong and weak counts (`2 × size_of::<usize>()`), then `T` at its alignment, padded to the larger alignment: std's `ArcInner`, `repr(C)` in that order (a 64-byte value aligned to 64 is 128 bytes, not 80) | `Arc::new` (no stable fallible `Arc`) |
   | `try_btree_insert(&mut BTreeMap, k, v) -> Option<V>` | an estimate of one internal node: a leaf (the parent pointer, two `u16` fields `parent_idx` and `len`, 11 keys, 11 values), then 12 edge pointers, each part placed as `repr(C)` places it (`Layout::extend`, padded): 240 bytes for `(u32, u64)`, std's node size there (audit 0007); std doesn't fix a leaf's field order, so its size can differ for other types | `insert` (no fallible B-tree API) |
   | `try_hash_reserve(&mut HashMap, additional)` | 0 when `len + additional ≤ capacity`, else the new table: `buckets × (size_of::<(K, V)>() + 1)`, `buckets` the next power of two of `2 × (len + additional)`, at least 4, all saturating (an estimate: hashbrown's control bytes and alignment can make the table larger, below) | `HashMap::try_reserve` |
   | `try_hash_insert(&mut HashMap, k, v) -> Option<V>` | `try_hash_reserve(map, 1)` | `insert` into reserved room |

   **Copies, not clones.** The two helpers that duplicate elements take `T: Copy` and copy with
   `resize_with(n, || x)` and `extend(s.iter().copied())`, never calling `Clone`: a `Clone`
   element (a `Vec<u8>`, say), or a `Copy` type with a hand-written `Clone`, would run its own
   code once per copy, outside the check.
   A deep copy of an owning value goes through these helpers one level down (a
   `try_extend_from_slice` per payload), and a `clone` of input-sized data outside them is a
   P8 reviewer check (ADR 0017 §3).

   **Growth** (`try_reserve`): when `len + additional` passes the capacity, the new capacity is
   the largest of `len + additional`, twice the capacity (saturating), and std's minimum
   non-zero capacity (8 for 1-byte elements, 4 up to 1024 bytes, else 1), so a `try_push` loop
   stays amortized linear. Zero-sized types never allocate: their capacity is `usize::MAX`.
   On refusal the vector or map is unchanged and the value passed in is dropped.

   **The node and table sizes are admission estimates.** The `Box` and `Arc` requests are
   their allocation's layout; the B-tree node and the hash table are estimates, which a node
   laid out differently, a split's second node or a table's control bytes can pass (an
   empty `HashMap<u32, u32>`'s first insert: 36 bytes admitted, 44 to 52 used, audit 0007
   AC.3). A check charges nothing that lasts:
   the gauge counts the bytes really handed out once the allocation happens (task 7). For the
   structures without a fallible std API (B-tree nodes, `Box`, `Arc`), and for the bytes a
   B-tree split or a hash table's control bytes add beyond the estimate, the 128 MiB between
   `S` and `H` is the margin (ADR 0017 §2), and the measurement (task 8) checks it.
   `try_reserve` and `try_reserve_exact` check only the growth: while a moving reallocation copies, the old buffer
   and the new one are both live, so the bytes handed out can briefly pass the checked sum by
   the old capacity. How the allocator counts a reallocation is task 7's, and whether that
   passes the margin is a measurement (task 8, #517), not a term here (P8).
6. **`Meter`**: the state above (an installed gauge, the reserved total) as a value. The free
   functions use one global `Meter<'static>`; `Meter::new()` gives tests (and a front end that
   divides the cap among documents later, ADR 0017 Requirements 2) their own with
   `Meter::install(&dyn Gauge)`. Every free function is the method of the global meter.
7. **`MemError`** (`Clone`, `Copy`, `Eq`): `SoftCap { requested }`, `Alloc`, `Overflow`.
   Display: `memory: soft cap reached (<requested> bytes requested)`, `memory: allocation
   refused`, `memory: size overflow`. Callers map every variant to their own
   `LimitExceeded("memory")` (jpdf-syntax: `SyntaxError::LimitExceeded("memory")`, task 4;
   jpdf-traits: `BackendError::LimitExceeded("memory")`, jpdf-cos:
   `CosError::LimitExceeded("memory")`, jpdf-cli: `limit exceeded: memory`, exit 2; task 5). `AlreadyInstalled` is its own type: installing
   twice is a setup bug, not a memory limit.

## Persistence
None: in-process accounting only.

## Undo
Not applicable.

## Errors
`MemError` (item 7) from every helper, `AlreadyInstalled` from `install`. No helper panics on
any argument: sizes use checked arithmetic, the reserved total uses compare-and-swap with checked
addition, a reservation's release uses saturating subtraction (it can't underflow, since the
total is exact), and std's fallible APIs take the place of the panicking ones.

## Limits
- **The soft cap** `S`: exact-boundary tests with a fake gauge, `counted + reserved + request =
  S` passes and `S + 1` is refused, for the check, `admit`, `checkpoint` and each helper of
  item 5 through its own request formula (`soft_cap_boundary_*` tests).
- **`H` below the margin:** `S` = 0, a request of 0 passes and of 1 is refused
  (`hard_cap_below_margin`).
- **Saturation:** a gauge reporting `usize::MAX` counted bytes (or a `usize::MAX` request) is
  refused, not wrapped (`sums_saturate`).
- **The reserved total:** an `admit` that would overflow it is `Overflow` and leaves it
  unchanged (`reserved_total_is_exact`).
- **std's refusal:** `try_with_capacity`, `try_reserve`, `try_filled`, `try_collect` and
  `try_hash_reserve` each return `Alloc` with no gauge installed for a request std refuses
  before calling the allocator (`isize::MAX` elements of `u16`, past `isize::MAX` bytes; for
  the map, `isize::MAX` entries) (`std_refusal_*` tests; `try_collect`'s iterator claims
  `isize::MAX` items but yields 3, so a `try_collect` that skipped its size-hint reservation
  returns them and fails the test), so a helper that checks the gauge and then allocates
  infallibly panics in its test. `try_push`, `try_extend_from_slice` and `try_hash_insert` reach
  std only through `try_reserve` and `try_hash_reserve`; `try_box`, `try_arc` and
  `try_btree_insert` have no fallible std API, so only their gauge refusal is tested.
- No loop in this crate runs over input except `try_collect`'s, which is bounded by the
  iterator and charges every growth.

## Security
Self-check:
- **Arithmetic:** every product (`n × size_of`, the growth) uses
  `checked_mul`/`checked_add`, and the node and `Arc` layouts use `Layout::extend`, which
  refuses a size past `isize::MAX` (each is `MemError::Overflow`;
  `layouts_past_isize_are_overflow`), except the hash table
  estimate and the doubled capacity, which saturate; the soft-cap sum saturates
  (item 2); the reserved total uses `checked_add` and its release `saturating_sub`. The crate
  inherits the workspace's `arithmetic_side_effects = "deny"`.
- **What broken implementation still passes?**
  - A helper that checks the cap but then allocates infallibly: caught by the `std_refusal_*`
    tests for the helpers with a fallible std API (they would panic); not caught for the three
    without one (`try_box`, `try_arc`, `try_btree_insert`), which by construction allocate
    infallibly after the check.
  - A check that compares with `<` instead of `≤`, or against `H` instead of `S`: caught by the
    exact-boundary tests (`S` passes, `S + 1` is refused) with `H` not a multiple of the margin.
  - A check that ignores `reserved`: caught by `reservation_counts_until_dropped` (a request that
    fits alone is refused while a reservation lives, and passes after the drop).
  - A helper that charges length instead of the growth in capacity: caught by
    `soft_cap_boundary_try_reserve`, which sets the gauge so that the growth fits exactly and one
    byte less doesn't.
  - A copy helper that calls `Clone` again (`resize`, `extend_from_slice`, `cloned`): caught by
    `try_filled_never_calls_clone` and `try_extend_from_slice_never_calls_clone`, which copy a
    `Probe<u8>`, a `Copy` type whose hand-written `Clone` counts its calls, and expect 0 calls
    (`probe_counts_its_clones` checks that a call is counted). The `Clone` impl is generic over
    `T: Copy` while `Copy` also needs `T: CopyOnly` (`u8` only), so clippy's
    `non_canonical_clone_impl`, which tests the impl under its own bounds, doesn't apply and no
    lint is allowed. `try_filled` copies 3 elements: `resize(1, x)` moves `x` without a call,
    so a 1-element test passes that mutant.
  - A helper that checks instead of holding its reservation: caught for `try_btree_insert`
    (its key's `Ord` runs inside the insert and records the reserved total); not tested for
    `try_hash_reserve`, whose rehash runs the caller's hasher and could be observed the same
    way; the `Vec`, `Box` and `Arc` helpers run no caller code while they allocate, so nothing
    observes the hold there. All of them share `admit` with the tested path.
  - A meter without the admission lock: caught by `admits_never_pass_on_the_same_room` (a
    gauge that pauses the first admit's read until the second admit has either counted itself
    as waiting for the lock (`waited`, item 3) or finished; with the lock it waits and is
    refused, without it it finishes first and the first admit passes on its stale read). The
    test waits on events, not on time: each wait fails the test after 10 s instead of hanging
    it, also when the gauge is never read (no gauge installed, a check that skips the gauge).
    A meter that takes the lock but never counts a wait fails it after the 10 s.
  - Nothing here sees whether the gauge's `counted()` is true: that is `jpdf-alloc`'s tests
    (task 7) and the measurement (task 8).
- **Filters, gates, parsers:** `install`'s once rule has a should-reject case (the second call)
  and a should-accept case (the first); the soft-cap check has its near-miss pair at `S` and
  `S + 1`; a meter with no gauge passes every check (`no_gauge_passes_every_check`), the stated
  behavior before task 7, and still refuses through std.
- **What the tests can't see:** the real allocator's bytes and the OS peak (tasks 7 and 8);
  whether callers use this path (task 6's lint and P8's reviewer checks).

## Accessibility
Not applicable.

## Platforms
Same on every target. On wasm32 (later) `usize` is 32 bits, so the checked arithmetic matters
more there; no test runs on wasm32 yet.

## Performance
A `check`: a load of the reserved total and a read of the gauge's `OnceLock`, plus the gauge's
`counted()` and `hard_cap()` when one is installed. An `admit` takes the meter's lock, loads the
reserved total once, then per attempt reads the gauge as a check does and, if the attempt passes,
tries one weak compare-and-swap (an attempt refused by its check tries none; earlier attempts of
the same call may have); a failed swap, because a release lowered the total or the weak swap
failed spuriously, retries with the value it returned. A release is an atomic update loop that
retries when its weak swap fails, because another thread changed the total or spuriously. Every growing allocation through item 5 pays
one admission (so one lock); growth is amortized as std's, so a `try_push` loop takes it about
log₂ n times.

## Tests
Unit tests in `crates/jpdf-mem/src/tests.rs` with fake gauges on local meters (item 6; the
lock test's meter is a static its gauge reads), named in Limits and Security above, plus
`meter_debug_shows_the_gauge_and_the_reserved_total`; `crates/jpdf-mem/tests/global.rs`
checks the global meter in one test: checks pass and std refuses before any install, the
first install succeeds, the second returns `AlreadyInstalled`, and the free functions then
refuse at `S + 1` and pass at `S`. In the same test each free function shows its effect with
room (the element pushed, the entry inserted, the capacity grown, amortized or exact) and its
refusal with none, the vector or map unchanged, so a free function that returns `Ok` without
calling its method fails (the `cargo mutants` survivors of audit 0007, #637).
