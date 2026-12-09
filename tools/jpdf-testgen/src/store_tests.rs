use super::*;

/// A small chunk and limit, so the expected numbers are easy to read.
const C: usize = 10;
const MAX: usize = 1000;

fn case(data: &[u8]) -> StoreCase {
    store_from_fuzz_bytes(data, C, MAX)
}

fn declared(header: &[u8]) -> u64 {
    case(header).declared
}

/// The ops of a case whose header declares 3 chunks and 5 bytes (35 bytes, count 4).
fn ops(ops: &[[u8; STORE_OP_LEN]]) -> Vec<StoreOp> {
    let mut data = vec![0, 3, 0, 5, 0, 0, 0, 0, 0];
    data.extend(ops.iter().flatten());
    let case = case(&data);
    assert_eq!(case.declared, 35);
    case.ops
}

fn index_of(op: &StoreOp) -> usize {
    match op {
        StoreOp::Supply { index, .. } => *index,
        StoreOp::Read { .. } => usize::MAX,
    }
}

#[test]
fn each_length_mode_gives_its_declared_length() {
    // Mode 0: chunks mod 8, then a remainder mod the chunk; the mode byte is read mod 4.
    assert_eq!(declared(&[0, 3, 0, 5]), 35);
    assert_eq!(declared(&[4, 11, 0, 9]), 39);
    assert_eq!(declared(&[0, 7, 0, 10]), 70);
    assert_eq!(declared(&[0, 0, 0x01, 0x03]), 259 % 10);
    // Mode 1: the limit minus 2, plus v0 mod 5.
    let near: Vec<u64> = (0..6).map(|v| declared(&[1, v])).collect();
    assert_eq!(near, [998, 999, 1000, 1001, 1002, 998]);
    // Mode 2: v0 chunks plus v1 as an i8, saturating at 0.
    assert_eq!(declared(&[2, 2, 0xff]), 19);
    assert_eq!(declared(&[2, 2, 1]), 21);
    assert_eq!(declared(&[2, 0, 0x80]), 0);
    // Mode 3: eight bytes big-endian.
    assert_eq!(declared(&[3, 0, 0, 0, 0, 0, 0, 1, 2]), 258);
    assert_eq!(
        declared(&[3, 0xff, 0xff, 0xff, 0xff, 0xff, 0xff, 0xff, 0xff]),
        u64::MAX
    );
}

#[test]
fn short_inputs_read_as_zero_padded() {
    assert_eq!(
        case(&[]),
        StoreCase {
            declared: 0,
            ops: vec![]
        }
    );
    // Ends inside the header: the bytes present are kept.
    assert_eq!(declared(&[3, 0, 0, 0, 0, 0, 0, 0]), 0);
    assert_eq!(declared(&[3, 1]), 1 << 56);
    // A partial last op is padded: [0] is an exact supply of chunk 0.
    let mut data = vec![0, 3, 0, 5, 0, 0, 0, 0, 0];
    data.push(0);
    assert_eq!(
        case(&data).ops,
        [StoreOp::Supply {
            index: 0,
            len: C,
            flipped: false
        }]
    );
}

#[test]
fn ops_stop_at_the_cap() {
    let mut data = vec![0; STORE_HEADER_LEN];
    data.extend(std::iter::repeat_n(1, STORE_OP_LEN * (MAX_STORE_OPS + 1)));
    assert_eq!(case(&data).ops.len(), MAX_STORE_OPS);
    data.truncate(STORE_HEADER_LEN + STORE_OP_LEN * MAX_STORE_OPS);
    assert_eq!(case(&data).ops.len(), MAX_STORE_OPS);
    data.pop();
    assert_eq!(case(&data).ops.len(), MAX_STORE_OPS);
}

#[test]
fn each_index_mode_gives_its_index() {
    let got: Vec<usize> = ops(&[
        supply(0, 7, 0, 0, false),
        supply(4, 255, 0, 0, false),
        supply(1, 0, 0, 0, false),
        supply(1, 0xff, 0, 0, false),
        supply(1, 0x80, 0, 0, false),
        supply(1, 0x7f, 0, 0, false),
        supply(2, 0, 0, 0, false),
        supply(2, 3, 0, 0, false),
        supply(3, 16, 0, 0, false),
        supply(3, 64 + 1, 0, 0, false),
        supply(3, 63, 0, 0, false),
    ])
    .iter()
    .map(index_of)
    .collect();
    let top = 1usize.checked_shl(63).unwrap_or(0);
    assert_eq!(
        got,
        [
            7,
            255,
            4,
            3,
            0,
            4 + 127,
            usize::MAX,
            usize::MAX - 3,
            1 << 16,
            2,
            top
        ]
    );
}

#[test]
fn each_length_mode_gives_its_supply_length() {
    let lens: Vec<(usize, bool)> = ops(&[
        supply(0, 0, 0, 9, false),
        supply(0, 3, 0, 0, true),
        supply(1, 0, 0, 0, false),
        supply(0, 3, 1, 0, false),
        supply(0, 3, 1, 9, false),
        supply(0, 3, 2, 0, false),
        supply(0, 1, 2, 255, false),
        supply(0, 1, 3, 255, false),
        supply(0, 1, 4 + 3, 0, false),
    ])
    .iter()
    .map(|op| match op {
        StoreOp::Supply { len, flipped, .. } => (*len, *flipped),
        StoreOp::Read { .. } => (usize::MAX, false),
    })
    .collect();
    assert_eq!(
        lens,
        [
            // A full chunk; the last one (5 bytes) flipped; past the count, a whole chunk.
            (10, false),
            (5, true),
            (10, false),
            // The last one's length minus 1, minus 10 (saturating), plus 1.
            (4, false),
            (0, false),
            (6, false),
            // A full chunk plus 256; then d itself, twice (c read mod 4).
            (266, false),
            (255, false),
            (0, false),
        ]
    );
}

#[test]
fn each_position_mode_gives_its_offset() {
    let got: Vec<(usize, usize)> = ops(&[
        read(AT_CHUNK, 2, AT_CHUNK - 1, 2),
        read(AT_CHUNK - 32, 0, AT_CHUNK + 31, 0),
        read(FROM_END, 0, FROM_END, 1),
        read(FROM_END + 1, 0, FROM_END, 9),
        read(ABSOLUTE, 7, ABSOLUTE - 1, 0),
        read(FROM_TOP, 0, FROM_TOP - 1, 2),
        read(FROM_TOP + 1, 0, AT_CHUNK, 255),
    ])
    .iter()
    .map(|op| match op {
        StoreOp::Read { start, end } => (*start, *end),
        StoreOp::Supply { .. } => (usize::MAX, usize::MAX),
    })
    .collect();
    assert_eq!(
        got,
        [
            (20, 19),
            (0, 31),
            (35, 25),
            (36, 0),
            (7, 0),
            (usize::MAX, usize::MAX - 3),
            (usize::MAX, 2550),
        ]
    );
}

#[test]
fn a_zero_chunk_reads_as_one() {
    let case = store_from_fuzz_bytes(&[0, 3, 0, 5, 0, 0, 0, 0, 0, 0, 0, 0, 0, 0], 0, MAX);
    assert_eq!(case.declared, 3);
    assert_eq!(
        case.ops,
        [StoreOp::Supply {
            index: 0,
            len: 1,
            flipped: false
        }]
    );
}

#[test]
fn store_byte_differs_between_neighbours_and_chunks() {
    let bytes: Vec<u8> = (0..4096).map(store_byte).collect();
    assert!(bytes.windows(2).filter(|w| w[0] == w[1]).count() < 64);
    assert_ne!(store_byte(0x1_0000), store_byte(0));
    assert_eq!(store_byte(12345), store_byte(12345));
}

#[test]
fn the_seeds_decode_to_their_cases() {
    // With the real chunk and the default limit (512 MiB).
    let chunk = 64 * 1024;
    let max = 512 * 1024 * 1024;
    let cases: Vec<(&str, StoreCase)> = store_seeds()
        .into_iter()
        .map(|(name, bytes)| (name, store_from_fuzz_bytes(&bytes, chunk, max)))
        .collect();
    let shape: Vec<(&str, u64, usize)> = cases
        .iter()
        .map(|(n, c)| (*n, c.declared, c.ops.len()))
        .collect();
    assert_eq!(
        shape,
        [
            ("three-chunks-and-rest.bin", 3 * 65536 + 100, 7),
            ("missing-middle.bin", 4 * 65536, 7),
            ("refusals.bin", 2 * 65536 + 7, 9),
            ("one-past-the-limit.bin", (1 << 29) + 1, 0),
            ("at-the-limit.bin", 1 << 29, 4),
            ("largest-u64.bin", u64::MAX, 0),
            ("empty-file.bin", 0, 3),
            ("one-short-of-two-chunks.bin", 2 * 65536 - 1, 4),
        ]
    );
    // The reads that the seeds are for.
    let at_limit = &cases[4].1.ops;
    assert_eq!(at_limit[0], StoreOp::Read { start: 0, end: max });
    assert_eq!(
        at_limit[1],
        StoreOp::Supply {
            index: max / chunk - 1,
            len: chunk,
            flipped: false
        }
    );
    let refusals: Vec<(usize, usize)> = cases[2]
        .1
        .ops
        .iter()
        .map(|op| match op {
            StoreOp::Supply { index, len, .. } => (*index, *len),
            StoreOp::Read { .. } => (0, 0),
        })
        .collect();
    assert_eq!(
        refusals,
        [
            (3, chunk),
            (usize::MAX, chunk),
            (1 << 16, chunk),
            (0, chunk - 1),
            (0, chunk + 1),
            (3, chunk + 1),
            (2, 7),
            (2, 255),
            (2, 7),
        ]
    );
    assert_eq!(
        cases[1].1.ops[3],
        StoreOp::Supply {
            index: 1,
            len: chunk,
            flipped: true
        }
    );
}
