//! Tests of the bounded zip reader: archives are built here byte by byte, so every field
//! can be set to its boundary values.

use super::*;

fn n16(x: usize) -> u16 {
    u16::try_from(x).unwrap()
}

fn n32(x: usize) -> u32 {
    u32::try_from(x).unwrap()
}

fn add(a: usize, b: usize) -> usize {
    a.checked_add(b).unwrap()
}

fn sub(a: usize, b: usize) -> usize {
    a.checked_sub(b).unwrap()
}

fn p16(b: &mut Vec<u8>, v: u16) {
    b.extend_from_slice(&v.to_le_bytes());
}

fn p32(b: &mut Vec<u8>, v: u32) {
    b.extend_from_slice(&v.to_le_bytes());
}

fn put16(b: &mut [u8], at: usize, v: u16) {
    b[at..add(at, 2)].copy_from_slice(&v.to_le_bytes());
}

fn put32(b: &mut [u8], at: usize, v: u32) {
    b[at..add(at, 4)].copy_from_slice(&v.to_le_bytes());
}

/// One member as written: the same values go in the local header and the central
/// directory unless a test patches one side.
#[derive(Clone)]
struct M {
    name: Vec<u8>,
    method: u16,
    flags: u16,
    crc: u32,
    data: Vec<u8>,
    size: u32,
    local_extra: usize,
    cd_extra: usize,
    comment: Vec<u8>,
}

fn m(name: &str, data: &[u8]) -> M {
    M {
        name: name.as_bytes().to_vec(),
        method: 0,
        flags: 0,
        crc: 0x1234_5678,
        data: data.to_vec(),
        size: n32(data.len()),
        local_extra: 0,
        cd_extra: 0,
        comment: Vec::new(),
    }
}

/// A built archive and where its parts start.
struct Built {
    bytes: Vec<u8>,
    headers: Vec<usize>,
    cd_offset: usize,
    record: usize,
}

impl Built {
    fn len(&self) -> u64 {
        wide(self.bytes.len()).unwrap()
    }

    fn tail(&self) -> &[u8] {
        let n = usize::try_from(self.len().min(TAIL_LEN)).unwrap();
        &self.bytes[sub(self.bytes.len(), n)..]
    }

    fn eocd(&self) -> Result<Eocd, String> {
        find_eocd(self.tail(), self.len())
    }

    fn cd(&self) -> &[u8] {
        &self.bytes[self.cd_offset..self.record]
    }

    /// Patches a field of the end-of-central-directory record.
    fn rec16(&mut self, off: usize, v: u16) {
        put16(&mut self.bytes, add(self.record, off), v);
    }

    fn rec32(&mut self, off: usize, v: u32) {
        put32(&mut self.bytes, add(self.record, off), v);
    }
}

/// Writes `prefix` filler bytes, the members (local header, data), the central directory
/// and the end-of-central-directory record with `comment`.
fn build(prefix: usize, members: &[M], comment: &[u8]) -> Built {
    let mut b = vec![0u8; prefix];
    let mut headers = Vec::new();
    for x in members {
        headers.push(b.len());
        b.extend_from_slice(b"PK\x03\x04");
        p16(&mut b, 20);
        p16(&mut b, x.flags);
        p16(&mut b, x.method);
        p32(&mut b, 0); // time, date
        p32(&mut b, x.crc);
        p32(&mut b, n32(x.data.len()));
        p32(&mut b, x.size);
        p16(&mut b, n16(x.name.len()));
        p16(&mut b, n16(x.local_extra));
        b.extend_from_slice(&x.name);
        b.extend(std::iter::repeat_n(0xEE, x.local_extra));
        b.extend_from_slice(&x.data);
    }
    let cd_offset = b.len();
    for (x, h) in members.iter().zip(&headers) {
        b.extend_from_slice(b"PK\x01\x02");
        p16(&mut b, 0x031e); // made by
        p16(&mut b, 20);
        p16(&mut b, x.flags);
        p16(&mut b, x.method);
        p32(&mut b, 0);
        p32(&mut b, x.crc);
        p32(&mut b, n32(x.data.len()));
        p32(&mut b, x.size);
        p16(&mut b, n16(x.name.len()));
        p16(&mut b, n16(x.cd_extra));
        p16(&mut b, n16(x.comment.len()));
        p16(&mut b, 0); // start disk
        p16(&mut b, 0); // internal attributes
        p32(&mut b, 0); // external attributes
        p32(&mut b, n32(*h));
        b.extend_from_slice(&x.name);
        b.extend(std::iter::repeat_n(0xDD, x.cd_extra));
        b.extend_from_slice(&x.comment);
    }
    let record = b.len();
    b.extend_from_slice(b"PK\x05\x06");
    p32(&mut b, 0); // disk numbers
    p16(&mut b, n16(members.len()));
    p16(&mut b, n16(members.len()));
    p32(&mut b, n32(sub(record, cd_offset)));
    p32(&mut b, n32(cd_offset));
    p16(&mut b, n16(comment.len()));
    b.extend_from_slice(comment);
    Built {
        bytes: b,
        headers,
        cd_offset,
        record,
    }
}

fn two() -> Vec<M> {
    let mut d = m("dir/b.PDF", b"xyzzy-deflated");
    d.method = 8;
    d.size = 100;
    d.flags = 1 << 1 | 1 << 11; // compression option and UTF-8 names: allowed
    d.local_extra = 9;
    d.cd_extra = 4;
    vec![m("000001.pdf", b"%PDF-1.4 stored"), d]
}

fn err<T: std::fmt::Debug>(r: Result<T, String>, want: &str) {
    match r {
        Ok(v) => panic!("expected an error with {want:?}, got {v:?}"),
        Err(e) => assert!(e.contains(want), "{e:?} lacks {want:?}"),
    }
}

#[test]
fn reads_a_small_archive_end_to_end() {
    let z = build(5, &two(), b"");
    let e = z.eocd().unwrap();
    assert_eq!(
        e,
        Eocd {
            entries: 2,
            cd_offset: wide(z.cd_offset).unwrap(),
            cd_size: wide(sub(z.record, z.cd_offset)).unwrap(),
        }
    );
    let cd = cd_in_tail(z.tail(), z.len(), &e).unwrap();
    assert_eq!(cd, z.cd());
    let dir = parse_central_directory(cd, &e).unwrap();
    assert_eq!(dir.skipped, Skips::default());
    assert_eq!(dir.members.len(), 2);
    assert_eq!(dir.members[1].name, "dir/b.PDF");
    assert_eq!(dir.members[1].method, Method::Deflate);
    assert_eq!(dir.members[1].size, 100);
    assert_eq!(dir.members[1].crc32, 0x1234_5678);
    let mut got = Vec::new();
    for (entry, h) in dir.members.iter().zip(&z.headers) {
        assert_eq!(entry.header_offset, wide(*h).unwrap());
        let len = usize::try_from(local_header_len(entry)).unwrap();
        let header = &z.bytes[*h..add(*h, len)];
        let mm = member(header, entry, &e).unwrap();
        let from = usize::try_from(mm.data).unwrap();
        got.push(z.bytes[from..add(from, usize::try_from(mm.csize).unwrap())].to_vec());
        assert_eq!(mm.name, entry.name);
        assert_eq!(mm.method, entry.method);
    }
    // `data` skips the local header's own extra field (9 bytes), not the central one's (4).
    assert_eq!(
        got,
        [b"%PDF-1.4 stored".to_vec(), b"xyzzy-deflated".to_vec()]
    );
}

#[test]
fn tail_must_be_exactly_the_archive_end() {
    let z = build(0, &two(), b"");
    let t = z.tail();
    err(find_eocd(&t[1..], z.len()), "expected");
    let mut longer = vec![0u8];
    longer.extend_from_slice(t);
    err(find_eocd(&longer, z.len()), "expected");
    // A tail of a longer archive must be TAIL_LEN bytes, not the record alone.
    err(find_eocd(t, z.len().checked_add(1).unwrap()), "expected");
}

#[test]
fn large_archive_reads_only_the_tail() {
    // A prefix larger than the tail: the central directory may be inside it or not.
    let z = build(70_000, &two(), b"");
    assert!(z.len() > TAIL_LEN);
    let e = z.eocd().unwrap();
    assert_eq!(cd_in_tail(z.tail(), z.len(), &e), Some(z.cd()));
    // A comment pushes the central directory out of the tail.
    let z = build(70_000, &two(), &[b'c'; 65_535]);
    let e = z.eocd().unwrap();
    assert_eq!(z.tail().len(), 65_577);
    assert_eq!(cd_in_tail(z.tail(), z.len(), &e), None);
    let dir = parse_central_directory(z.cd(), &e).unwrap();
    assert_eq!(dir.members.len(), 2);
}

#[test]
fn record_must_end_exactly_at_the_archive_end() {
    let z = build(0, &two(), b"hi");
    let mut b = z.bytes.clone();
    b.push(0); // one byte after the comment: the stated length no longer reaches the end
    err(find_eocd(&b, wide(b.len()).unwrap()), "no end-of-central");
    let mut b = z.bytes.clone();
    b.pop();
    err(find_eocd(&b, wide(b.len()).unwrap()), "no end-of-central");
    err(find_eocd(b"", 0), "no end-of-central");
    err(find_eocd(&[0x50, 0x4b, 5, 6], 4), "no end-of-central");
}

#[test]
fn a_second_candidate_in_the_comment_is_an_error() {
    // The comment holds a fake record whose own (empty) comment also ends at the end.
    let mut fake = Vec::new();
    fake.extend_from_slice(b"PK\x05\x06");
    fake.extend_from_slice(&[0; 16]);
    p16(&mut fake, 0);
    let z = build(0, &two(), &fake);
    err(z.eocd(), "more than one");
    // Near miss: the fake's comment length is one too long, so only the real one ends there.
    let mut near = fake.clone();
    put16(&mut near, 20, 2);
    near.push(b'x');
    let z = build(0, &two(), &near);
    assert_eq!(z.eocd().unwrap().entries, 2);
    // A bare signature in the comment is no candidate either.
    let z = build(0, &two(), b"PK\x05\x06 not a record");
    assert_eq!(z.eocd().unwrap().entries, 2);
}

#[test]
fn zip64_locator_right_before_the_record_is_an_error() {
    // The last central-directory entry's comment ends at the record: put the locator's
    // signature in its last 20 bytes, then one byte earlier (a near miss).
    let mut ms = two();
    let mut c = Vec::new();
    c.extend_from_slice(b"PK\x06\x07");
    c.extend_from_slice(&[0; 16]);
    ms[1].comment = c.clone();
    err(build(0, &ms, b"").eocd(), "zip64");
    c.push(0);
    ms[1].comment = c;
    assert!(build(0, &ms, b"").eocd().is_ok());
}

#[test]
fn record_fields_are_checked() {
    type Patch = fn(&mut Built);
    let cases: [(Patch, &str); 10] = [
        (|z| z.rec16(4, 1), "multi-disk"),
        (|z| z.rec16(6, 1), "multi-disk"),
        (|z| z.rec16(8, 1), "entry counts differ"),
        (|z| z.rec16(10, 1), "entry counts differ"), // more on this disk than in total (S6.2)
        (
            |z| {
                z.rec16(8, u16::MAX);
                z.rec16(10, u16::MAX);
            },
            "zip64 sentinel",
        ),
        (|z| z.rec32(12, u32::MAX), "zip64 sentinel"),
        (|z| z.rec32(16, u32::MAX), "zip64 sentinel"),
        (
            |z| {
                let s = u32_at(&z.bytes, add(z.record, 12)).unwrap();
                z.rec32(12, s.checked_add(1).unwrap());
            },
            "does not end at the record",
        ),
        (
            |z| {
                let o = u32_at(&z.bytes, add(z.record, 16)).unwrap();
                z.rec32(16, o.checked_sub(1).unwrap());
            },
            "does not end at the record",
        ),
        (
            |z| {
                let s = u32_at(&z.bytes, add(z.record, 12)).unwrap();
                z.rec32(12, s.checked_sub(1).unwrap());
            },
            "does not end at the record",
        ),
    ];
    for (patch, want) in cases {
        let mut z = build(3, &two(), b"");
        patch(&mut z);
        err(z.eocd(), want);
    }
    // 0xFFFE entries is no sentinel: the count passes and the directory parse decides.
    let mut z = build(3, &two(), b"");
    z.rec16(8, 0xFFFE);
    z.rec16(10, 0xFFFE);
    assert_eq!(z.eocd().unwrap().entries, 0xFFFE);
}

#[test]
fn central_directory_size_cap() {
    // Comments grow the directory to exactly MAX_CD_BYTES, then one byte over.
    let cap = usize::try_from(MAX_CD_BYTES).unwrap();
    let mut ms = Vec::new();
    let mut size = 0usize;
    while size < cap {
        let mut x = m(&format!("{:06}.pdf", ms.len()), b"x");
        let fixed = add(CD_ENTRY_LEN, x.name.len());
        let room = sub(cap, size);
        x.comment = vec![b'c'; sub(room.min(add(fixed, 65_535)), fixed)];
        size = add(size, add(fixed, x.comment.len()));
        ms.push(x);
    }
    let z = build(0, &ms, b"");
    assert_eq!(sub(z.record, z.cd_offset), cap);
    let e = z.eocd().unwrap();
    assert_eq!(e.cd_size, MAX_CD_BYTES);
    assert_eq!(
        parse_central_directory(z.cd(), &e).unwrap().members.len(),
        ms.len()
    );
    let last = ms.last_mut().unwrap();
    last.comment.push(b'c');
    err(build(0, &ms, b"").eocd(), "over 2097152");
}

#[test]
fn directory_shape_errors() {
    let z = build(0, &two(), b"");
    let e = z.eocd().unwrap();
    // A slice of the wrong length.
    err(parse_central_directory(&z.cd()[1..], &e), "expected");
    // More entries announced than present (the same bytes, a larger count).
    let more = Eocd { entries: 3, ..e };
    let mut cd = z.cd().to_vec();
    cd.extend_from_slice(&[0; 4]);
    let more = Eocd {
        cd_size: wide(cd.len()).unwrap(),
        ..more
    };
    err(parse_central_directory(&cd, &more), "bad signature");
    // Fewer entries announced: the second entry's bytes are left over.
    let fewer = Eocd { entries: 1, ..e };
    err(parse_central_directory(z.cd(), &fewer), "after the last");
    // An entry cut inside its fixed part, its name, or its comment.
    // The second entry: fixed part 0..46, name 46..55, extra 55..59, comment 59..69.
    for cut in [10usize, 50, 60] {
        let mut ms = two();
        ms[1].comment = vec![b'c'; 10];
        let z = build(0, &ms, b"");
        let cd = z.cd();
        let first = add(CD_ENTRY_LEN, ms[0].name.len());
        assert_eq!(sub(cd.len(), first), 69);
        let trimmed = &cd[..add(first, cut)];
        let e = Eocd {
            cd_size: wide(trimmed.len()).unwrap(),
            ..z.eocd().unwrap()
        };
        err(parse_central_directory(trimmed, &e), "truncated");
    }
    // A bad signature on the first entry.
    let mut cd = z.cd().to_vec();
    cd[0] = b'Q';
    err(parse_central_directory(&cd, &e), "entry 0: bad signature");
}

/// Builds two(), patches the second central-directory entry at `off` (16-bit or 32-bit
/// value), and parses the directory.
fn patched_entry(off: usize, v: Val) -> Result<Directory, String> {
    let z = build(0, &two(), b"");
    let e = z.eocd().unwrap();
    let mut cd = z.cd().to_vec();
    let second = add(CD_ENTRY_LEN, two()[0].name.len());
    match v {
        Val::U16(x) => put16(&mut cd, add(second, off), x),
        Val::U32(x) => put32(&mut cd, add(second, off), x),
    }
    parse_central_directory(&cd, &e)
}

enum Val {
    U16(u16),
    U32(u32),
}

#[test]
fn entry_fields_are_checked() {
    for off in [20, 24, 42] {
        err(
            patched_entry(off, Val::U32(u32::MAX)),
            "entry 1: zip64 sentinel",
        );
    }
    err(
        patched_entry(34, Val::U16(1)),
        "entry 1: starts on another disk",
    );
    // A stored member whose two sizes differ.
    err(
        patched_entry(10, Val::U16(0)),
        "entry 1: stored member with two sizes",
    );
}

#[test]
fn members_must_end_before_the_central_directory() {
    // The last member ends exactly at the directory: accepted. Its offset one further is not.
    let z = build(0, &two(), b"");
    let h = n32(z.headers[1]);
    // header + 30 + name + csize: the local extra field (9 bytes) is unknown here, so moving
    // the offset by up to 9 still passes the directory check, and `member` catches it.
    let slack = n32(9);
    assert!(patched_entry(42, Val::U32(h.checked_add(slack).unwrap())).is_ok());
    err(
        patched_entry(
            42,
            Val::U32(h.checked_add(slack).unwrap().checked_add(1).unwrap()),
        ),
        "runs past the central directory",
    );
    // A compressed size one byte longer than room.
    let csize = n32(two()[1].data.len());
    let room = csize.checked_add(slack).unwrap();
    assert!(patched_entry(20, Val::U32(room)).is_ok());
    err(
        patched_entry(20, Val::U32(room.checked_add(1).unwrap())),
        "runs past the central directory",
    );
}

#[test]
fn skipped_entries_are_counted_by_first_reason() {
    let mut ms = Vec::new();
    let mut add_m = |name: &[u8], method: u16, flags: u16| {
        let mut x = m("x", b"abc");
        x.name = name.to_vec();
        x.method = method;
        x.flags = flags;
        ms.push(x);
    };
    add_m(b"dir/", 0, 0); // directory
    add_m(b"caf\x82/", 0, 0); // directory: a legacy-encoded name (S1.4)
    add_m(b"p5.pdf", 8, 1 << 5); // flags: patched data (S1.3)
    add_m(b"p4.pdf", 8, 1 << 4); // flags: bit 4
    add_m(b"p15.pdf", 8, 1 << 15); // flags: bit 15
    add_m(b"p12.pdf", 0, 1 << 12 | 1 << 11); // flags: bit 12 next to an allowed one
    add_m(b"dir2/", 0, 1); // directory first, though encrypted
    add_m(b"e1.pdf", 0, 1); // encrypted, bit 0
    add_m(b"e6.pdf", 0, 1 << 6); // bit 6
    add_m(b"e13.pdf", 0, 1 << 13); // bit 13
    add_m(b"enc-dd.pdf", 0, 1 | 1 << 3); // encrypted first, though a data descriptor
    add_m(b"dd.pdf", 8, 1 << 3); // data descriptor
    add_m(b"m12.pdf", 12, 0); // bzip2
    add_m(b"m9.pdf", 9, 0); // deflate64
    add_m(b"m1.pdf", 1, 0); // shrink
    add_m(b"a;b.pdf", 0, 0); // name: ;
    add_m(b"a#b.pdf", 0, 0); // name: #
    add_m(b"/abs.pdf", 0, 0); // name: leading /
    add_m(b"a/../b.pdf", 0, 0); // name: .. segment
    add_m(b"caf\xc3\xa9.pdf", 0, 0); // name: UTF-8, not ASCII
    add_m(b"bad\xff.pdf", 0, 0); // name: not UTF-8
    add_m(b"", 0, 0); // name: empty
    add_m(&[b'n'; 256], 0, 0); // name: 256 bytes
    add_m(&[b'n'; 255], 0, 0); // kept: 255 bytes
    add_m(b"a..b/c.pdf", 8, 1 << 1 | 1 << 2 | 1 << 11); // kept: allowed flags, ".." inside
    add_m(b"pm.pdf", 9, 1 << 5); // flags before method (R2.1)
    add_m(b"m;9.pdf", 9, 0); // method before name
    // ZipCrypto stored: 12 header bytes make csize = size + 12; skipped, not an error (R1.1).
    let mut x = m("zc.pdf", &[0u8; 15]);
    x.flags = 1;
    x.size = 3;
    ms.push(x);
    // A data-descriptor stored entry whose directory sizes differ: skipped too.
    let mut x = m("dd0.pdf", b"abcd");
    x.flags = 1 << 3;
    x.size = 0;
    ms.push(x);
    // Empty files (R1.2): stored (csize 0) and deflated (csize 2); size 1 is kept.
    let mut x = m("e0.pdf", b"");
    x.size = 0;
    ms.push(x);
    let mut x = m("e8.pdf", &[3, 0]);
    x.method = 8;
    x.size = 0;
    ms.push(x);
    ms.push(m("one.pdf", b"1"));
    // Precedence of the empty skip (R2.1): name before empty.
    let mut x = m("a;b.pdf", b"");
    x.size = 0;
    ms.push(x); // name, though empty
    let z = build(0, &ms, b"");
    let e = z.eocd().unwrap();
    let dir = parse_central_directory(z.cd(), &e).unwrap();
    assert_eq!(
        dir.skipped,
        Skips {
            directory: 3,
            encrypted: 5,
            data_descriptor: 2,
            flags: 5,
            method: 4,
            name: 9,
            empty: 2,
        }
    );
    let kept: Vec<_> = dir.members.iter().map(|x| x.name.len()).collect();
    assert_eq!(kept, [255, 10, 7]);
}

#[test]
fn local_header_must_match_the_directory() {
    // Each patch is applied to the second member's local header (offset in the header).
    let cases: [(usize, u32, bool, &str); 8] = [
        (0, u32::from_le_bytes(*b"PK\x03\x05"), true, "bad signature"),
        (6, 0, false, "flags or method differ"),
        (8, 0, false, "flags or method differ"),
        (14, 0, true, "CRC-32 or sizes differ"),
        (18, 15, true, "CRC-32 or sizes differ"),
        (22, 101, true, "CRC-32 or sizes differ"),
        (26, 8, false, "name differs"),
        (30, u32::from_le_bytes(*b"DIR/"), true, "name differs"),
    ];
    for (off, v, wide32, want) in cases {
        let z = build(0, &two(), b"");
        let e = z.eocd().unwrap();
        let dir = parse_central_directory(z.cd(), &e).unwrap();
        let entry = &dir.members[1];
        let h = z.headers[1];
        let mut header =
            z.bytes[h..add(h, usize::try_from(local_header_len(entry)).unwrap())].to_vec();
        if wide32 {
            put32(&mut header, off, v);
        } else {
            put16(&mut header, off, n16(usize::try_from(v).unwrap()));
        }
        err(member(&header, entry, &e), want);
    }
}

#[test]
fn local_header_truncation_and_extent() {
    let z = build(0, &two(), b"");
    let e = z.eocd().unwrap();
    let dir = parse_central_directory(z.cd(), &e).unwrap();
    let entry = &dir.members[1];
    let h = z.headers[1];
    let full = &z.bytes[h..];
    // Cut inside the fixed part, then inside the name.
    err(member(&full[..29], entry, &e), "truncated");
    err(member(&full[..add(30, 3)], entry, &e), "name differs");
    // The fixed part and the name are enough: the extra field is skipped, not read.
    let need = add(30, entry.name.len());
    let mm = member(&full[..need], entry, &e).unwrap();
    assert_eq!(mm.data, wide(add(add(h, need), 9)).unwrap());
    // A local extra field one byte longer than room pushes the data past the directory.
    let mut header = full[..need].to_vec();
    put16(&mut header, 28, 10);
    err(
        member(&header, entry, &e),
        "runs past the central directory",
    );
    let mut header = full[..need].to_vec();
    put16(&mut header, 28, u16::MAX);
    err(
        member(&header, entry, &e),
        "runs past the central directory",
    );
    // The read length is the fixed part and the name: 30 + 9, not the extra field.
    assert_eq!(local_header_len(entry), wide(need).unwrap());
    assert_eq!(local_header_len(entry), 39);
}

#[test]
fn empty_compressed_stream_is_an_error() {
    // A usable deflated entry (size 5) whose compressed stream is empty.
    let mut ms = two();
    ms[0].data.clear();
    ms[0].method = 8;
    ms[0].size = 5;
    let z = build(0, &ms, b"");
    let e = z.eocd().unwrap();
    let dir = parse_central_directory(z.cd(), &e).unwrap();
    let h = z.headers[0];
    err(
        member(&z.bytes[h..], &dir.members[0], &e),
        "empty compressed stream",
    );
}

/// A zip written by Python's `zipfile` (3.14, 2026-12-06): `a/one.pdf` stored (16 bytes),
/// `b.pdf` deflated (15 of 50 bytes), `dir/`. An independent writer, so a reader with wrong
/// signatures or field offsets fails here even if the builder above shares the mistake.
const PYTHON_ZIP: [&str; 7] = [
    "504b03041400000000000000210021a3af9b100000001000000009000000612f6f6e652e706466255044462d312e3020",
    "73746f7265640a504b0304140000000800000021005035634d0f0000003200000005000000622e706466530d7071d335",
    "d43350a82012700100504b030414000000000000002100000000000000000000000000040000006469722f504b010214",
    "031400000000000000210021a3af9b1000000010000000090000000000000000000000800100000000612f6f6e652e70",
    "6466504b01021403140000000800000021005035634d0f00000032000000050000000000000000000000800137000000",
    "622e706466504b0102140314000000000000002100000000000000000000000000040000000000000000000000800169",
    "0000006469722f504b050600000000030003009c0000008b0000000000",
];

#[test]
fn reads_an_archive_from_another_writer() {
    let hex: String = PYTHON_ZIP.concat();
    let bytes: Vec<u8> = (0..hex.len())
        .step_by(2)
        .map(|i| u8::from_str_radix(&hex[i..add(i, 2)], 16).unwrap())
        .collect();
    assert_eq!(bytes.len(), 317);
    let e = find_eocd(&bytes, 317).unwrap();
    assert_eq!(
        e,
        Eocd {
            entries: 3,
            cd_offset: 139,
            cd_size: 156
        }
    );
    let dir = parse_central_directory(cd_in_tail(&bytes, 317, &e).unwrap(), &e).unwrap();
    assert_eq!(
        dir.skipped,
        Skips {
            directory: 1,
            ..Skips::default()
        }
    );
    let got: Vec<_> = dir
        .members
        .iter()
        .map(|x| {
            let h = usize::try_from(x.header_offset).unwrap();
            let len = usize::try_from(local_header_len(x)).unwrap();
            let mm = member(&bytes[h..add(h, len)], x, &e).unwrap();
            (
                x.name.as_str(),
                x.crc32,
                x.size,
                mm.data,
                mm.csize,
                mm.method,
            )
        })
        .collect();
    assert_eq!(
        got,
        [
            ("a/one.pdf", 0x9baf_a321, 16, 39, 16, Method::Stored),
            ("b.pdf", 0x4d63_3550, 50, 90, 15, Method::Deflate),
        ]
    );
    assert_eq!(&bytes[39..55], b"%PDF-1.0 stored\n");
}

/// An archive longer than the tail, with an end-record comment of `comment` bytes.
fn long(comment: usize) -> Built {
    build(70_000, &two(), &vec![b'c'; comment])
}

#[test]
fn long_archive_tail_boundaries() {
    let z = long(0);
    let n = z.bytes.len();
    for (take, ok) in [(65_576usize, false), (65_577, true), (65_578, false)] {
        let r = find_eocd(&z.bytes[sub(n, take)..], z.len());
        assert_eq!(r.is_ok(), ok, "{take}: {r:?}");
    }
    // The longest comment puts the record 20 bytes into the tail, so a locator there starts
    // at the tail's first byte (S1.6).
    let mut ms = two();
    let mut c = b"PK\x06\x07".to_vec();
    c.extend_from_slice(&[0; 16]);
    ms[1].comment = c;
    let z = build(70_000, &ms, &[b'c'; 65_535]);
    assert_eq!(&z.tail()[..4], b"PK\x06\x07");
    err(z.eocd(), "zip64");
}

#[test]
fn directory_at_the_first_tail_byte_is_in_the_tail() {
    // cd_size of two() and an end comment that puts the directory exactly at the tail's
    // start (65 577 - 22 - cd_size), then one byte earlier (S1.7).
    let cd_size = sub(
        build(0, &two(), b"").record,
        build(0, &two(), b"").cd_offset,
    );
    let c = sub(sub(65_577, 22), cd_size);
    let z = build(10, &two(), &vec![b'c'; c]);
    assert_eq!(sub(z.bytes.len(), z.cd_offset), 65_577);
    let e = z.eocd().unwrap();
    assert_eq!(cd_in_tail(z.tail(), z.len(), &e), Some(z.cd()));
    let z = build(10, &two(), &vec![b'c'; add(c, 1)]);
    let e = z.eocd().unwrap();
    assert_eq!(cd_in_tail(z.tail(), z.len(), &e), None);
}

#[test]
fn skipped_entries_must_end_before_the_central_directory() {
    // A directory entry (skipped) last: its local header and name end exactly at the
    // directory. Moving its offset one byte forward is an error, not a skip (S1.8).
    let mut ms = two();
    ms.push(m("dir/", b""));
    let z = build(0, &ms, b"");
    let e = z.eocd().unwrap();
    let dir = parse_central_directory(z.cd(), &e).unwrap();
    assert_eq!(dir.skipped.directory, 1);
    let mut cd = z.cd().to_vec();
    let third = add(
        add(CD_ENTRY_LEN, ms[0].name.len()),
        add(add(CD_ENTRY_LEN, ms[1].name.len()), ms[1].cd_extra),
    );
    put32(&mut cd, add(third, 42), n32(add(z.headers[2], 1)));
    err(
        parse_central_directory(&cd, &e),
        "entry 2: member runs past",
    );
}

#[test]
fn longest_local_extra_field_that_fits() {
    // A 65 535-byte local extra field whose data ends exactly at the directory, then the same
    // header with one byte less room (S1.9).
    let mut ms = two();
    ms[1].local_extra = 65_535;
    let z = build(0, &ms, b"");
    let e = z.eocd().unwrap();
    let dir = parse_central_directory(z.cd(), &e).unwrap();
    let entry = &dir.members[1];
    let h = z.headers[1];
    let header = &z.bytes[h..add(h, usize::try_from(local_header_len(entry)).unwrap())];
    let mm = member(header, entry, &e).unwrap();
    assert_eq!(mm.data.checked_add(mm.csize), Some(e.cd_offset));
    let tight = Eocd {
        cd_offset: e.cd_offset.checked_sub(1).unwrap(),
        ..e
    };
    err(
        member(header, entry, &tight),
        "runs past the central directory",
    );
}

#[test]
fn caller_made_record_is_checked_against_the_cap() {
    // parse_central_directory checks the size cap itself, not only find_eocd (S1.1).
    let cd = vec![
        0u8;
        usize::try_from(MAX_CD_BYTES)
            .unwrap()
            .checked_add(1)
            .unwrap()
    ];
    let e = Eocd {
        entries: 1,
        cd_offset: 0,
        cd_size: MAX_CD_BYTES.checked_add(1).unwrap(),
    };
    err(parse_central_directory(&cd, &e), "over 2097152");
}

#[test]
fn each_flag_bit_alone() {
    // Every general-purpose bit on a stored and a deflated member, one at a time (S2.2,
    // S3.4): the counter it lands in, or kept for bits 1, 2 and 11.
    for (method, bit) in [0u16, 8]
        .into_iter()
        .flat_map(|m| (0..16u16).map(move |b| (m, b)))
    {
        let mut x = m("f.pdf", b"ab");
        x.method = method;
        x.flags = 1 << bit;
        let z = build(0, &[x], b"");
        let e = z.eocd().unwrap();
        let dir = parse_central_directory(z.cd(), &e).unwrap();
        let mut want = Skips::default();
        match bit {
            1 | 2 | 11 => {}
            0 | 6 | 13 => want.encrypted = 1,
            3 => want.data_descriptor = 1,
            _ => want.flags = 1,
        }
        assert_eq!(dir.skipped, want, "method {method} bit {bit}");
        let kept = usize::from(want == Skips::default());
        assert_eq!(dir.members.len(), kept, "method {method} bit {bit}");
        // A kept member keeps its flags: its local header still matches (S4.3).
        for entry in &dir.members {
            let h = &z.bytes[..usize::try_from(local_header_len(entry)).unwrap()];
            let mm = member(h, entry, &e).unwrap();
            assert_eq!((mm.data, mm.csize), (35, 2), "method {method} bit {bit}");
        }
    }
}

#[test]
fn skipped_stored_entries_with_two_sizes() {
    // A stored entry whose sizes differ, skipped for its name (S2.3), for a flag and for
    // being a directory: counted, and the usable sibling kept.
    let mut ms = vec![m("ok.pdf", b"fine")];
    let mut x = m("bad;name.pdf", b"xy");
    x.size = 1;
    ms.push(x);
    let mut x = m("f5.pdf", b"xy");
    x.size = 1;
    x.flags = 1 << 5;
    ms.push(x);
    let mut x = m("d/", b"xy");
    x.size = 1;
    ms.push(x);
    // Skipped as empty (R3.1): the skip next to where a misplaced size check would sit.
    let mut x = m("z.pdf", b"xy");
    x.size = 0;
    ms.push(x);
    let z = build(0, &ms, b"");
    let dir = parse_central_directory(z.cd(), &z.eocd().unwrap()).unwrap();
    assert_eq!(
        dir.skipped,
        Skips {
            name: 1,
            flags: 1,
            directory: 1,
            empty: 1,
            ..Skips::default()
        }
    );
    assert_eq!(dir.members.len(), 1);
    assert_eq!(dir.members[0].name, "ok.pdf");
}

#[test]
fn skipped_compressed_directory_extent() {
    // A deflated directory entry (2 compressed bytes) last, ending exactly at the directory;
    // its declared csize one larger runs past it (S2.5).
    let mut ms = two();
    let mut d = m("dir/", &[3, 0]);
    d.method = 8;
    d.size = 0;
    ms.push(d);
    let z = build(0, &ms, b"");
    let e = z.eocd().unwrap();
    assert_eq!(
        parse_central_directory(z.cd(), &e)
            .unwrap()
            .skipped
            .directory,
        1
    );
    let mut cd = z.cd().to_vec();
    let third = add(
        add(CD_ENTRY_LEN, ms[0].name.len()),
        add(add(CD_ENTRY_LEN, ms[1].name.len()), ms[1].cd_extra),
    );
    put32(&mut cd, add(third, 20), 3);
    err(
        parse_central_directory(&cd, &e),
        "entry 2: member runs past",
    );
}

#[test]
fn data_descriptor_with_a_forbidden_flag() {
    // Bits 3 and 5 on a deflated member: the data descriptor is the sole skip (S3.3).
    let mut x = m("dd-and-patched.pdf", b"ab");
    x.method = 8;
    x.flags = 1 << 3 | 1 << 5;
    let z = build(0, &[x], b"");
    let e = z.eocd().unwrap();
    let dir = parse_central_directory(z.cd(), &e).unwrap();
    assert_eq!(
        dir.skipped,
        Skips {
            data_descriptor: 1,
            ..Skips::default()
        }
    );
    // Its 2 compressed bytes end exactly at the directory; a declared csize of 3 runs past
    // it, before any skip (S4.4).
    let mut cd = z.cd().to_vec();
    put32(&mut cd, 20, 3);
    err(
        parse_central_directory(&cd, &e),
        "entry 0: member runs past",
    );
}

#[test]
fn encrypted_entry_extent() {
    // A ZipCrypto stored entry last (size 3, csize 15) ends exactly at the directory; its
    // declared csize one larger runs past it (S3.6).
    let mut ms = two();
    let mut x = m("zc.pdf", &[0u8; 15]);
    x.flags = 1;
    x.size = 3;
    ms.push(x);
    let z = build(0, &ms, b"");
    let e = z.eocd().unwrap();
    assert_eq!(
        parse_central_directory(z.cd(), &e)
            .unwrap()
            .skipped
            .encrypted,
        1
    );
    let mut cd = z.cd().to_vec();
    let third = add(
        add(CD_ENTRY_LEN, ms[0].name.len()),
        add(add(CD_ENTRY_LEN, ms[1].name.len()), ms[1].cd_extra),
    );
    put32(&mut cd, add(third, 20), 16);
    err(
        parse_central_directory(&cd, &e),
        "entry 2: member runs past",
    );
}

#[test]
fn directory_ending_past_4_gib() {
    // A classic record whose offset and size each fit 32 bits but whose sum is past 4 GiB:
    // the end is computed in 64 bits (S6.3). Synthetic tail of a 0xFFFF_FFFE + 51 + 22 byte
    // archive, the record at its end.
    let (cd_offset, cd_size) = (0xFFFF_FFFEu32, 51u32);
    let record = u64::from(cd_offset)
        .checked_add(u64::from(cd_size))
        .unwrap();
    let archive_len = record.checked_add(22).unwrap();
    let mut tail = vec![0u8; sub(65_577, 22)];
    tail.extend_from_slice(b"PK\x05\x06");
    p32(&mut tail, 0);
    p16(&mut tail, 1);
    p16(&mut tail, 1);
    p32(&mut tail, cd_size);
    p32(&mut tail, cd_offset);
    p16(&mut tail, 0);
    // The directory's 51 bytes sit right before the record, inside the tail (S7.4).
    let dir_at = sub(sub(65_577, 22), 51);
    for (i, b) in tail[dir_at..sub(65_577, 22)].iter_mut().enumerate() {
        *b = u8::try_from(add(i, 1)).unwrap();
    }
    let e = find_eocd(&tail, archive_len).unwrap();
    assert_eq!((e.cd_offset, e.cd_size), (0xFFFF_FFFE, 51));
    assert_eq!(
        cd_in_tail(&tail, archive_len, &e),
        Some(&tail[dir_at..sub(65_577, 22)])
    );
    for size in [50u32, 52] {
        let mut t = tail.clone();
        put32(&mut t, sub(65_577, 10), size);
        err(find_eocd(&t, archive_len), "does not end at the record");
    }
}

#[test]
fn most_minimal_entries_under_the_cap() {
    // 45 590 entries of 46 bytes (2 097 140 bytes) parse; one more is over 2 MiB (S6.4).
    let ms = vec![m("", b""); 45_590];
    let z = build(0, &ms, b"");
    let e = z.eocd().unwrap();
    assert_eq!((e.entries, e.cd_size), (45_590, 2_097_140));
    let dir = parse_central_directory(z.cd(), &e).unwrap();
    assert_eq!(
        dir.skipped,
        Skips {
            name: 45_590,
            ..Skips::default()
        }
    );
    let ms = vec![m("", b""); 45_591];
    err(build(0, &ms, b"").eocd(), "over 2097152");
}

#[test]
fn extra_field_cut_with_no_comment() {
    // The second entry of two() ends in its extra field (2 or 4 bytes), no comment: one byte
    // less is a truncation (S6.5, S7.6).
    for extra in [2, 4] {
        let mut ms = two();
        ms[1].cd_extra = extra;
        extra_field_cut(&ms);
    }
}

fn extra_field_cut(ms: &[M]) {
    let z = build(0, ms, b"");
    let e = z.eocd().unwrap();
    assert_eq!(
        parse_central_directory(z.cd(), &e).unwrap().members.len(),
        2
    );
    let cd = z.cd();
    let trimmed = &cd[..sub(cd.len(), 1)];
    let short = Eocd {
        cd_size: wide(trimmed.len()).unwrap(),
        ..e
    };
    err(
        parse_central_directory(trimmed, &short),
        "entry 1: truncated",
    );
}

#[test]
fn longest_kept_name_through_the_local_header() {
    // A 255-byte name: the read is 30 + 255 = 285 bytes, and the member follows it (S6.6).
    let name = "n".repeat(255);
    let z = build(0, &[m(&name, b"abc")], b"");
    let e = z.eocd().unwrap();
    let dir = parse_central_directory(z.cd(), &e).unwrap();
    let entry = &dir.members[0];
    assert_eq!(local_header_len(entry), 285);
    let mm = member(&z.bytes[..285], entry, &e).unwrap();
    assert_eq!((mm.data, mm.csize), (285, 3));
    err(member(&z.bytes[..284], entry, &e), "name differs");
    // The full header with only the name's last byte changed (S7.7).
    let mut header = z.bytes[..285].to_vec();
    header[284] = b'm';
    err(member(&header, entry, &e), "name differs");
}

#[test]
fn every_skip_reason_checks_the_extent() {
    // An entry skipped for a flag, its method, its name or being empty, last, ending exactly
    // at the directory; its declared csize one larger runs past it (S6.7).
    let mut flag = m("f.pdf", &[3, 0]);
    flag.method = 8;
    flag.flags = 1 << 5;
    let mut method = m("m.pdf", &[3, 0]);
    method.method = 9;
    let mut empty = m("e.pdf", &[3, 0]);
    empty.method = 8;
    empty.size = 0;
    let one = |f: fn(&mut Skips)| {
        let mut s = Skips::default();
        f(&mut s);
        s
    };
    let cases = [
        (flag, one(|s| s.flags = 1)),
        (method, one(|s| s.method = 1)),
        (m("a;b.pdf", &[3, 0]), one(|s| s.name = 1)),
        (empty, one(|s| s.empty = 1)),
    ];
    for (x, want) in cases {
        let mut ms = two();
        ms.push(x);
        let z = build(0, &ms, b"");
        let e = z.eocd().unwrap();
        let dir = parse_central_directory(z.cd(), &e).unwrap();
        assert_eq!(dir.members.len(), 2);
        assert_eq!(dir.skipped, want);
        let mut cd = z.cd().to_vec();
        let third = add(
            add(CD_ENTRY_LEN, ms[0].name.len()),
            add(add(CD_ENTRY_LEN, ms[1].name.len()), ms[1].cd_extra),
        );
        put32(&mut cd, add(third, 20), 3);
        err(
            parse_central_directory(&cd, &e),
            "entry 2: member runs past",
        );
    }
}

#[test]
fn empty_archive() {
    // A 22-byte archive: only the record, every field 0 (S7.3).
    let z = build(0, &[], b"");
    assert_eq!(z.bytes.len(), 22);
    let e = z.eocd().unwrap();
    assert_eq!((e.entries, e.cd_offset, e.cd_size), (0, 0, 0));
    assert_eq!(
        parse_central_directory(z.cd(), &e).unwrap(),
        Directory::default()
    );
}

#[test]
fn most_kept_entries_under_the_cap() {
    // 41 120 kept entries (5-digit names, 1-byte stored files, 51 directory bytes each) fill
    // the directory to 2 097 120 bytes; every one is a member (S7.5).
    let mut ms = Vec::new();
    let mut size = 0usize;
    while add(size, add(CD_ENTRY_LEN, 5)) <= 2_097_140 {
        let x = m(&format!("{:05}", ms.len()), b"1");
        size = add(size, add(CD_ENTRY_LEN, x.name.len()));
        ms.push(x);
    }
    let z = build(0, &ms, b"");
    let e = z.eocd().unwrap();
    assert_eq!((ms.len(), e.cd_size), (41_120, 2_097_120));
    let dir = parse_central_directory(z.cd(), &e).unwrap();
    assert_eq!(dir.skipped, Skips::default());
    assert_eq!(dir.members.len(), ms.len());
}

#[test]
fn stored_empty_entry_extent() {
    // A stored empty file last: its header and name end exactly at the directory and it is an
    // empty skip; its offset one byte later runs past it (S7.8).
    let mut ms = two();
    let mut x = m("empty.pdf", b"");
    x.size = 0;
    ms.push(x);
    let z = build(0, &ms, b"");
    let e = z.eocd().unwrap();
    assert_eq!(
        parse_central_directory(z.cd(), &e).unwrap().skipped.empty,
        1
    );
    let mut cd = z.cd().to_vec();
    let third = add(
        add(CD_ENTRY_LEN, ms[0].name.len()),
        add(add(CD_ENTRY_LEN, ms[1].name.len()), ms[1].cd_extra),
    );
    put32(&mut cd, add(third, 42), n32(add(z.headers[2], 1)));
    err(
        parse_central_directory(&cd, &e),
        "entry 2: member runs past",
    );
}
