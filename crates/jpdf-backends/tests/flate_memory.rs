//! `MinizFlate` charges every allocation it makes through `jpdf-mem` (specs/core/backend-flate.md,
//! Limits): the compressor's admitted working bytes and its boxed value, each output buffer as
//! it is created (deflate's also as it grows; inflate's never grow). It installs the process's
//! global gauge, so it is its own test binary, with one test, so the order holds under any
//! runner.
//!
//! Its global allocator is `jpdf_alloc::CappedAlloc`, whose peak shows the bytes inflate holds
//! at once (#1008: its first buffer is dropped before the exact one exists). The test reads it
//! first, before any other large allocation in the process.
//!
//! The fake gauge reports 0 counted bytes except at one read, chosen per call, where it reports
//! a set value: each charge is refused or granted alone (a refusal from read k on would also
//! pass if a later charge were the one refused), and the count of reads pins the number of
//! charging calls per operation, so a charge moved off the path or added to it fails. That
//! count assumes each `admit` reads the gauge once: its `compare_exchange_weak` can fail
//! spuriously on a load-linked/store-conditional target and retry with a second read, which
//! x86_64 and Apple aarch64 (an atomic compare-and-swap) don't do.
#![cfg(feature = "miniz-oxide")]

use jpdf_alloc::{CappedAlloc, HARD_CAP, MIB};
use jpdf_backends::MinizFlate;
use jpdf_mem::{Gauge, SOFT_CAP_MARGIN};
use jpdf_traits::{BackendError, CompressionLevel, DecodeLimits, Deflate, FlateFormat, Inflate};
use miniz_oxide::deflate::core::CompressorOxide;
use std::sync::atomic::{AtomicUsize, Ordering};

struct Fake {
    /// Reads of `counted` since the last [`run`].
    reads: AtomicUsize,
    /// The read (1-based) that reports `value`; 0 for none.
    at: AtomicUsize,
    value: AtomicUsize,
}

impl Gauge for Fake {
    fn counted(&self) -> usize {
        let read = self.reads.fetch_add(1, Ordering::SeqCst).saturating_add(1);
        if read == self.at.load(Ordering::SeqCst) {
            self.value.load(Ordering::SeqCst)
        } else {
            0
        }
    }
    fn hard_cap(&self) -> usize {
        SOFT_CAP_MARGIN.saturating_add(S)
    }
}

/// The soft cap `S` the gauge sets (its hard cap minus `SOFT_CAP_MARGIN`): 1 GiB.
const S: usize = 1 << 30;

/// `DEFLATE_HEAP_BYTES`, the compressor's admitted working bytes (320 KiB).
const HEAP: usize = 320 * 1024;

static GAUGE: Fake = Fake {
    reads: AtomicUsize::new(0),
    at: AtomicUsize::new(0),
    value: AtomicUsize::new(0),
};

/// Runs `call` with the gauge reporting `value` counted bytes at read `at` (0 for no read),
/// and returns its result with the number of gauge reads it made.
fn run<T>(at: usize, value: usize, call: impl FnOnce() -> T) -> (T, usize) {
    GAUGE.reads.store(0, Ordering::SeqCst);
    GAUGE.at.store(at, Ordering::SeqCst);
    GAUGE.value.store(value, Ordering::SeqCst);
    let result = call();
    GAUGE.at.store(0, Ordering::SeqCst);
    (result, GAUGE.reads.load(Ordering::SeqCst))
}

/// Bytes that don't compress (xorshift), `n` bytes.
fn noise(n: usize, seed: u32) -> Vec<u8> {
    let mut x = seed | 1;
    (0..n)
        .map(|_| {
            x ^= x << 13;
            x ^= x >> 17;
            x ^= x << 5;
            x.to_le_bytes().first().copied().unwrap_or(0)
        })
        .collect()
}

/// Text that compresses well, `n` bytes.
fn text(n: usize) -> Vec<u8> {
    b"jpdf flate memory test line\n"
        .iter()
        .copied()
        .cycle()
        .take(n)
        .collect()
}

fn deflate(input: &[u8]) -> Result<Vec<u8>, BackendError> {
    MinizFlate.deflate(
        input,
        FlateFormat::Zlib,
        CompressionLevel::Default,
        &DecodeLimits::default(),
    )
}

fn inflate(input: &[u8], cap: usize) -> Result<Vec<u8>, BackendError> {
    let limits = DecodeLimits {
        max_output_bytes: cap,
        ..DecodeLimits::default()
    };
    MinizFlate
        .inflate(input, FlateFormat::Zlib, &limits)
        .map(|d| d.value)
}

const MEMORY: BackendError = BackendError::LimitExceeded("memory");
const OUTPUT: BackendError = BackendError::LimitExceeded("output");

#[global_allocator]
static ALLOC: CappedAlloc = CappedAlloc::new(HARD_CAP);

/// #1008: an inflate whose output passes its first buffer drops that buffer before the exact
/// one exists, so the call holds the input and one output buffer, never both buffers. The
/// stream is 3 MiB of noise in non-final stored blocks (written here, so no plaintext of the
/// whole output exists) and then 16 MiB of zeros deflated as raw data: an input of about 3 MiB,
/// so a first buffer of about 6 MiB, and an output of 19 MiB. Keeping the first buffer through
/// the second decode would hold about 6 MiB more than the bound read here. Runs first, so the
/// allocator's earlier peak (the 16 MiB of zeros, the noise and the deflate buffer) is below
/// that bound, and allows 1 MiB for anything another thread allocates meanwhile.
fn inflate_holds_one_output_buffer_at_a_time() {
    let noise_len = 3 * MIB;
    let zeros_len = 16 * MIB;
    let mut input = Vec::new();
    for chunk in noise(noise_len, 17).chunks(65_535) {
        // BFINAL 0, BTYPE 00 (stored), then LEN and NLEN (RFC 1951 §3.2.4).
        let len = u16::try_from(chunk.len()).unwrap_or(0);
        input.extend([0]);
        input.extend(len.to_le_bytes());
        input.extend((!len).to_le_bytes());
        input.extend_from_slice(chunk);
    }
    let zeros = vec![0; zeros_len];
    let small = DecodeLimits {
        max_output_bytes: MIB,
        ..DecodeLimits::default()
    };
    let tail = MinizFlate.deflate(&zeros, FlateFormat::Raw, CompressionLevel::Default, &small);
    drop(zeros);
    input.extend(tail.unwrap_or_default());
    // An exact-length copy, the built buffer (its spare capacity) dropped.
    let exact = input.as_slice().to_vec();
    drop(input);
    let input = exact;
    let n = noise_len + zeros_len;
    let first = input.len().saturating_mul(2);
    assert!(first > 5 * MIB && first < n, "{first}");

    let before = ALLOC.used();
    let held = before.saturating_add(n);
    let bound = held.saturating_add(MIB);
    assert!(ALLOC.peak() < bound, "{} {bound}", ALLOC.peak());
    let out = MinizFlate.inflate(&input, FlateFormat::Raw, &DecodeLimits::default());
    let peak = ALLOC.peak();
    let out = out.map(|d| d.value).unwrap_or_default();
    assert_eq!((out.len(), out.capacity()), (n, n));
    assert!(out.iter().skip(noise_len).all(|&b| b == 0));
    assert!(
        peak >= held && peak < bound,
        "peak {peak}, live before the call plus the output {}",
        held
    );
}

#[test]
fn each_flate_charge_is_refused_one_byte_past_its_size() {
    assert_eq!(jpdf_mem::install(&GAUGE), Ok(()));
    inflate_holds_one_output_buffer_at_a_time();
    // The value `try_box` admits on its own, after the 320 KiB (miniz_oxide 0.8.9, 64-bit).
    let boxed = size_of::<CompressorOxide>();
    assert_eq!(boxed, 65_712);

    // Deflate, 10 001 bytes of text: read 1 admits the working bytes, read 2 boxes the
    // compressor with them held, read 3 creates the output buffer (`input.len() / 2 * 2` =
    // 10 000 bytes, the 320 KiB still held, the box's admission released). The output (a few
    // hundred bytes) fits, so pushing it reads nothing more.
    let input = text(10_001);
    let (plain, reads) = run(0, 0, || deflate(&input));
    assert_eq!(reads, 3);
    let plain = plain.unwrap_or_default();
    assert!(plain.len() < 10_000, "{}", plain.len());
    for (at, size) in [(1, HEAP), (2, HEAP + boxed), (3, HEAP + 10_000)] {
        let (result, reads) = run(at, S - size, || deflate(&input));
        assert_eq!(
            result.as_ref(),
            Ok(&plain),
            "deflate read {at} at {size} bytes left"
        );
        assert_eq!(reads, 3, "deflate read {at} at {size} bytes left");
        let (result, reads) = run(at, S - size + 1, || deflate(&input));
        assert_eq!(
            result,
            Err(MEMORY),
            "deflate read {at} at {} bytes left",
            size - 1
        );
        assert_eq!(reads, at, "deflate read {at} at {} bytes left", size - 1);
    }

    // Deflate's growth: 30 000 bytes of noise come out longer than the 30 000-byte first
    // buffer, so pushing the output grows it (read 4) by 30 000 bytes, to twice its size.
    let input = noise(30_000, 3);
    let (plain, reads) = run(0, 0, || deflate(&input));
    assert_eq!(reads, 4);
    let plain = plain.unwrap_or_default();
    assert!(
        plain.len() > 30_000 && plain.len() <= 60_000,
        "{}",
        plain.len()
    );
    assert_eq!(plain.capacity(), 60_000);
    let (result, reads) = run(4, S - HEAP - 30_000, || deflate(&input));
    assert_eq!(result.as_ref(), Ok(&plain));
    assert_eq!(reads, 4);
    let (result, reads) = run(4, S - HEAP - 30_000 + 1, || deflate(&input));
    assert_eq!(result, Err(MEMORY));
    assert_eq!(reads, 4);

    // An output exactly as long as the first buffer (found by a search over noise followed by
    // zeros): the push that fills it does not grow it.
    let mut input = noise(9_000, 7);
    input.extend(std::iter::repeat_n(0, 54));
    let (plain, reads) = run(0, 0, || deflate(&input));
    let plain = plain.unwrap_or_default();
    assert_eq!((plain.len(), plain.capacity(), reads), (9_054, 9_054, 3));

    // Inflate, 20 000 zeros from a 30-odd-byte stream: read 1 creates the 4096-byte first
    // buffer, which the stream overflows; it is dropped, the counting pass reads nothing, and
    // read 2 creates the one buffer of exactly 20 000 bytes. No buffer grows.
    let zeros = vec![0; 20_000];
    let input = deflate(&zeros).unwrap_or_default();
    assert!(input.len() < 100, "{}", input.len());
    let (result, reads) = run(0, 0, || inflate(&input, usize::MAX));
    assert_eq!(result.as_ref(), Ok(&zeros));
    assert_eq!(reads, 2);
    for (at, size) in [(1, 4096), (2, 20_000)] {
        let (result, reads) = run(at, S - size, || inflate(&input, usize::MAX));
        assert_eq!(
            result.as_ref(),
            Ok(&zeros),
            "inflate read {at} at {size} bytes left"
        );
        assert_eq!(reads, 2, "inflate read {at} at {size} bytes left");
        let (result, reads) = run(at, S - size + 1, || inflate(&input, usize::MAX));
        assert_eq!(
            result,
            Err(MEMORY),
            "inflate read {at} one byte short of {size}"
        );
        assert_eq!(reads, at, "inflate read {at} one byte short of {size}");
    }
    let (result, reads) = run(0, 0, || inflate(&input, 20_000));
    assert_eq!((result.as_ref(), reads), (Ok(&zeros), 2));
    // One byte below the output: the counting pass stops past the cap, so only the first
    // buffer was ever allocated (a bomb costs the first buffer, never the cap).
    let (result, reads) = run(0, 0, || inflate(&input, 19_999));
    assert_eq!((result, reads), (Err(OUTPUT), 1));
    // An output that fills the 4096-byte first buffer exactly: the probe finds the stream's
    // end, so no counting pass and no second buffer (one read); one byte more needs both.
    for (n, expected) in [(4096, 1), (4097, 2)] {
        let zeros = vec![0; n];
        let input = deflate(&zeros).unwrap_or_default();
        let (result, reads) = run(0, 0, || inflate(&input, usize::MAX));
        assert_eq!((result.as_ref(), reads), (Ok(&zeros), expected), "{n}");
    }

    // A first buffer of twice the input: 3000 bytes of noise in a 3000-odd-byte stream, one
    // decode, one gauge read.
    let plain = noise(3000, 5);
    let input = deflate(&plain).unwrap_or_default();
    let first = input.len().saturating_mul(2);
    assert!(first > 4096, "{first}");
    let (result, reads) = run(1, S - first, || inflate(&input, usize::MAX));
    assert_eq!((result.as_ref(), reads), (Ok(&plain), 1));
    let (result, reads) = run(1, S - first + 1, || inflate(&input, usize::MAX));
    assert_eq!((result, reads), (Err(MEMORY), 1));
}
