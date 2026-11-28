# Memory charging: `crates/jpdf-mem`

Area: engine
ISO 32000-2 clauses: none (process memory, not PDF syntax)
Journeys: none (no UI; protects every journey that opens an untrusted file)
Status: implemented

## Behavior
Issue #510, ADR 0017 task 1 (docs/adr/0017-memory-architecture.md §2; principle P8). A new crate
`crates/jpdf-mem`, `#![forbid(unsafe_code)]`, with no dependencies. It is the one fallible path
through which the engine's non-test code will allocate runtime-sized buffers. No crate uses it
yet: tasks 4 and 5 migrate jpdf-syntax, jpdf-cos, jpdf-engine, jpdf-traits and jpdf-cli onto it,
task 6 adds the lint that makes it the only path, and task 7 adds the allocator (`jpdf-alloc`)
whose counter feeds it. Until task 7 no binary installs a gauge, so only `try_reserve` can
refuse (item 1).

1. **`Gauge`** (`pub trait Gauge: Sync`): `counted() -> usize`, the bytes the global allocator
   has handed out and not taken back, and `hard_cap() -> usize`, the hard cap `H` in bytes.
   `jpdf-alloc` implements it (task 7); tests implement a fake one.
   - **One-time install:** `install(&'static dyn Gauge) -> Result<(), AlreadyInstalled>`. The
     first call wins; every later call returns `AlreadyInstalled` and changes nothing. There is
     no uninstall.
   - **No gauge installed:** every soft-cap check passes, and only `try_reserve` (std's
     fallible allocation) can refuse.
2. **The soft cap** `S = H − SOFT_CAP_MARGIN`, `SOFT_CAP_MARGIN` = 128 MiB (134 217 728 bytes),
   saturating at 0 when `H` is smaller. A check of `request` bytes passes when
   `counted + reserved + request ≤ S` and returns `MemError::SoftCap { requested }` when the sum
   is larger. The sum saturates at `usize::MAX`, so an overflow is refused, never wrapped.
   `reserved` is the sum of live reservations (item 3).
3. **`admit(bytes) -> Result<Reservation, MemError>`:** checks `bytes` (item 2) and adds them to
   `reserved` with a compare-and-swap on the reserved total, retrying with a fresh check when
   another thread changed the total first. That keeps the reserved total exact; it doesn't make
   the check and the reservation one step. The gauge's count is read before the swap, so bytes
   allocated between that read and the swap (by another thread, with or without a reservation
   of its own taken and released meanwhile) aren't seen: an `admit` racing other threads can
   pass `S` by up to its own request (`stale_gauge_lets_admit_pass_s_by_its_request`). The same
   holds for `check`, `checkpoint` and the helpers of item 5, which read the counted and
   reserved bytes without reserving: a helper's check racing another thread can pass `S` by up
   to its request. ADR 0017 §2 gives such races the 128 MiB margin, which bounds only small
   requests; no code allocates on several threads today, and code that later does is a P8
   reviewer check.
   The `Reservation` (`#[must_use]`) holds the bytes until it is dropped, then subtracts exactly
   them. The reserved total is an exact sum: an `admit` that would overflow it returns
   `MemError::Overflow` and reserves nothing. A reservation is not drawn down while the code
   it admits allocates (ADR 0017 §2: the bytes count twice during the call, which can refuse a
   call early).
4. **`checkpoint() -> Result<(), MemError>`:** a check of 0 bytes: it fails once the counted and
   reserved bytes alone pass `S`. Input loops that allocate call it (P8; the callers come in
   tasks 4 and 5).
5. **Allocation helpers.** Each computes its request in bytes with checked arithmetic
   (`MemError::Overflow` on overflow), checks it (item 2), then allocates; where std has a
   fallible API it uses it, and its refusal is `MemError::Alloc`:

   | Helper | Request checked | Allocation |
   |---|---|---|
   | `try_with_capacity::<T>(n) -> Vec<T>` | `n × size_of::<T>()` | `try_reserve_exact(n)` |
   | `try_reserve(&mut Vec<T>, additional)` | the growth in bytes: `(new_cap − capacity) × size_of::<T>()`, nothing when `len + additional ≤ capacity` | `try_reserve_exact` to `new_cap` |
   | `try_push(&mut Vec<T>, x)` | `try_reserve(v, 1)` | `push` into reserved room |
   | `try_extend_from_slice(&mut Vec<T>, &[T])`, `T: Copy` | `try_reserve(v, s.len())` | `extend_from_slice` into reserved room |
   | `try_filled(x, n) -> Vec<T>`, `T: Copy` | `try_with_capacity(n)` | `resize(n, x)` into reserved room |
   | `try_collect(iter) -> Vec<T>` | `try_with_capacity(lower size hint)`, then `try_push` per item | as those |
   | `try_box(x) -> Box<T>` | `size_of::<T>()` | `Box::new` (std has no stable fallible `Box`) |
   | `try_arc(x) -> Arc<T>` | `size_of::<T>() + 2 × size_of::<usize>()` (the two counts) | `Arc::new` (no stable fallible `Arc`) |
   | `try_btree_insert(&mut BTreeMap, k, v) -> Option<V>` | one internal node: `11 × (size_of::<K>() + size_of::<V>()) + 13 × size_of::<usize>()` | `insert` (no fallible B-tree API) |
   | `try_hash_reserve(&mut HashMap, additional)` | 0 when `len + additional ≤ capacity`, else the new table: `buckets × (size_of::<(K, V)>() + 1)`, `buckets` the next power of two of `2 × (len + additional)`, at least 4, all saturating (an estimate only makes a refusal likelier) | `HashMap::try_reserve` |
   | `try_hash_insert(&mut HashMap, k, v) -> Option<V>` | `try_hash_reserve(map, 1)` | `insert` into reserved room |

   **Copies, not clones.** The two helpers that duplicate elements take `T: Copy`: a `Clone`
   element (a `Vec<u8>`, say) would allocate its own payload once per copy, outside the check.
   A deep copy of an owning value goes through these helpers one level down (a
   `try_extend_from_slice` per payload), and a `clone` of input-sized data outside them is a
   P8 reviewer check (ADR 0017 §3).

   **Growth** (`try_reserve`): when `len + additional` passes the capacity, the new capacity is
   the largest of `len + additional`, twice the capacity (saturating), and std's minimum
   non-zero capacity (8 for 1-byte elements, 4 up to 1024 bytes, else 1), so a `try_push` loop
   stays amortized linear. Zero-sized types never allocate: their capacity is `usize::MAX`.
   On refusal the vector or map is unchanged and the value passed in is dropped.

   **The node and table sizes are admission estimates.** A check charges nothing that lasts:
   the gauge counts the bytes really handed out once the allocation happens (task 7). For the
   structures without a fallible std API (B-tree nodes, `Box`, `Arc`), and for the bytes a
   B-tree split or a hash table's control bytes add beyond the estimate, the 128 MiB between
   `S` and `H` is the margin (ADR 0017 §2), and the measurement (task 8) checks it.
   `try_reserve` checks only the growth: while a moving reallocation copies, the old buffer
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
   `LimitExceeded("memory")` (tasks 4 and 5). `AlreadyInstalled` is its own type: installing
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
- **Arithmetic:** every product (`n × size_of`, the node formula, the growth) uses
  `checked_mul`/`checked_add` (overflow is `MemError::Overflow`), except the hash table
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
Per check: a read of the gauge's `OnceLock` and a load of the reserved total, plus the gauge's
`counted()` and `hard_cap()` when one is installed. An `admit` makes one check per attempt and
one compare-and-swap per attempt that passes it (a refused `admit` makes none; a swap that
loses to another thread retries); a release is one atomic update. Growth is amortized as std's.

## Tests
Unit tests in `crates/jpdf-mem/src/tests.rs` with a fake gauge on a local `Meter` (item 6), named
in Limits above; `crates/jpdf-mem/tests/global.rs` checks the global meter in one test: checks
pass and std refuses before any install, the first install succeeds, the second returns
`AlreadyInstalled`, and the free functions then refuse at `S + 1` and pass at `S`.
