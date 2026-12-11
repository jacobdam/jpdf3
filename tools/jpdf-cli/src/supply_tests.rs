//! The CLI's supply loop over an in-memory file (specs/cli/jpdf-cli.md, Reading FILE and
//! Tests; #1260): which chunks it reads, its read-ahead, its bound on answers and its I/O
//! errors.

use std::io::{self, Cursor, Read, Seek, SeekFrom};
use std::path::Path;

use jpdf_engine::{CHUNK, Document, FileBytes, Limits, Opening, Step};
use jpdf_testgen::{HEADER, classic_pdf, page_tree};

use super::{Ahead, READ_AHEAD_FLOOR, SHRANK, answer, open, open_counting};

/// An in-memory file that records the start of every chunk read (each supply seeks once) and
/// the furthest byte any read reached, and can misbehave: `fail` is the error kind of the read
/// call at that 0-based position, `piece` the most bytes one read call returns (so a chunk
/// takes several calls and a failure can come after part of it), `seek_fail` the error kind of
/// every seek, and `eof_chunk` a chunk whose reads meet the end of the file at once.
struct Recorded {
    file: Cursor<Vec<u8>>,
    starts: Vec<u64>,
    end: u64,
    calls: usize,
    fail: Option<(usize, io::ErrorKind)>,
    piece: usize,
    seek_fail: Option<io::ErrorKind>,
    eof_chunk: Option<usize>,
}

impl Recorded {
    fn new(file: Vec<u8>) -> Self {
        Self {
            file: Cursor::new(file),
            starts: Vec::new(),
            end: 0,
            calls: 0,
            fail: None,
            piece: usize::MAX,
            seek_fail: None,
            eof_chunk: None,
        }
    }

    /// The chunk indices read, in order.
    fn chunks(&self) -> Vec<usize> {
        self.starts
            .iter()
            .map(|&s| usize::try_from(s).expect("small") / CHUNK)
            .collect()
    }

    fn len(&self) -> usize {
        self.file.get_ref().len()
    }
}

impl Read for Recorded {
    fn read(&mut self, buf: &mut [u8]) -> io::Result<usize> {
        let call = self.calls;
        self.calls = self.calls.saturating_add(1);
        if let Some((at, kind)) = self.fail
            && at == call
        {
            return Err(io::Error::from(kind));
        }
        let at = usize::try_from(self.file.position()).expect("small");
        if self.eof_chunk == Some(at / CHUNK) {
            return Ok(0);
        }
        let n = buf.len().min(self.piece);
        let got = self
            .file
            .read(buf.get_mut(..n).expect("within the buffer"))?;
        self.end = self.end.max(self.file.position());
        Ok(got)
    }
}

impl Seek for Recorded {
    fn seek(&mut self, pos: SeekFrom) -> io::Result<u64> {
        if let Some(kind) = self.seek_fail {
            return Err(io::Error::from(kind));
        }
        let at = self.file.seek(pos)?;
        self.starts.push(at);
        Ok(at)
    }
}

/// A literal string object of `n` bytes inside its parentheses.
fn string(n: usize) -> Vec<u8> {
    let mut s = b"(".to_vec();
    s.resize(n.saturating_add(1), b'x');
    s.extend_from_slice(b")");
    s
}

/// Catalog, page tree and page in chunk 0, then an unreferenced string of 40 chunks' bytes that
/// ends in chunk 40, then the table, its trailer and `startxref` there too (41 chunks in all).
fn far_apart() -> Vec<u8> {
    let mut objs = page_tree(1);
    objs.push(string(40 * CHUNK));
    let bodies: Vec<&[u8]> = objs.iter().map(Vec::as_slice).collect();
    classic_pdf(&bodies, b"")
}

/// What `open_vec` answers for `file`: the page count and the recovery, as text.
fn whole(file: &[u8]) -> (usize, String) {
    let doc = Document::open_vec(file.to_vec(), &Limits::default()).expect("opens whole");
    (doc.page_count(), format!("{:?}", doc.recovery()))
}

/// The supply loop's document for `source`, opened as `x.pdf` with the read-ahead floor
/// `floor`, and its answers.
fn opened(source: &mut Recorded, floor: usize) -> (Document, usize) {
    let len = source.len();
    match open_counting(Path::new("x.pdf"), source, len, &Limits::default(), floor) {
        Ok(got) => got,
        Err(f) => panic!("{}", f.message),
    }
}

/// The open reads the chunks the engine names and the read-ahead's, and no other. With a floor
/// of 1 chunk, of `far_apart`'s 41 chunks: the `startxref` window's two (39 and 40, the last
/// 64 KiB; named, nothing held, so no read-ahead), then chunk 0 (named) and chunk 1 (read
/// ahead: two were held, so the answer supplies two). Chunks 2 to 38, which only the
/// unreferenced string fills, are never read. With the real floor (the whole file), the first
/// answer reads it whole and the open takes one answer.
#[test]
fn unread_chunks_are_never_read() {
    let file = far_apart();
    let count = file.len().div_ceil(CHUNK);
    assert_eq!(count, 41);
    let mut source = Recorded::new(file.clone());
    let (doc, answers) = opened(&mut source, 1);
    assert_eq!(
        (doc.page_count(), format!("{:?}", doc.recovery())),
        whole(&file)
    );
    assert_eq!(source.chunks(), [39, 40, 0, 1]);
    assert_eq!(doc.read_log(), [39, 40, 0]);
    assert_eq!(answers, 2);

    let mut source = Recorded::new(file.clone());
    let (doc, answers) = opened(&mut source, READ_AHEAD_FLOOR);
    assert_eq!(doc.page_count(), 1);
    let mut want: Vec<usize> = vec![39, 40];
    want.extend(0..39);
    assert_eq!(source.chunks(), want, "named, then from chunk 0 on");
    assert_eq!(doc.read_log(), [39, 40]);
    assert_eq!(answers, 1);
}

/// The floor is the whole file: no chunk count reaches it, so the first answer of any open
/// supplies every chunk (the largest file, `max_file_size`, has 8192).
#[test]
fn the_read_ahead_floor_is_the_whole_file() {
    assert_eq!(READ_AHEAD_FLOOR, usize::MAX);
    assert_eq!(Limits::default().max_file_size.div_ceil(CHUNK), 8192);
}

/// A one-page file without `startxref`, padded by a comment after the header to `chunks`
/// chunks: the chain read fails and the rebuild scan reads every chunk (specs/core/rebuild.md).
fn scanned(chunks: usize) -> Vec<u8> {
    let mut file = HEADER.to_vec();
    file.extend_from_slice(b"%");
    file.resize(
        CHUNK
            .saturating_mul(chunks.saturating_sub(1))
            .saturating_add(1),
        b'x',
    );
    file.extend_from_slice(b"\n");
    for (num, body) in page_tree(1).iter().enumerate() {
        file.extend_from_slice(format!("{} 0 obj\n", num.saturating_add(1)).as_bytes());
        file.extend_from_slice(body);
        file.extend_from_slice(b"\nendobj\n");
    }
    file.extend_from_slice(b"trailer\n<< /Root 1 0 R >>\n");
    file
}

/// `1 + ceil(log2(ceil(chunks / floor)))`: the most answers an open of `chunks` chunks takes
/// with the floor `floor`.
fn bound(chunks: usize, floor: usize) -> usize {
    let doublings = chunks.div_ceil(floor).next_power_of_two().trailing_zeros();
    usize::try_from(doublings).expect("small").saturating_add(1)
}

/// An open that reads the whole file takes at most `1 + ceil(log2(ceil(chunks / floor)))` answers,
/// because each answer at least doubles the chunks held and the first brings them to the
/// floor, and reads each chunk once; it answers as the open of the whole file does. Floor 1
/// with 1, 2, 3, 40 and 64 chunks (40 takes 7 answers at most, log2 40 ≈ 5.3, where one chunk
/// per answer would take about 40), floor 8 with 40 and 64 (4 at most), and the real floor
/// with 64 (1: the file is under it).
#[test]
fn each_answer_at_least_doubles_the_chunks_held() {
    for (chunks, floor) in [(1, 1), (2, 1), (3, 1), (40, 1), (64, 1), (40, 8), (64, 8)]
        .into_iter()
        .chain([(64, READ_AHEAD_FLOOR)])
    {
        let file = scanned(chunks);
        assert_eq!(file.len().div_ceil(CHUNK), chunks);
        let mut source = Recorded::new(file.clone());
        let (doc, answers) = opened(&mut source, floor);
        assert_eq!(
            (doc.page_count(), format!("{:?}", doc.recovery())),
            whole(&file)
        );
        assert!(
            answers <= bound(chunks, floor),
            "{chunks} chunks, floor {floor}: {answers} answers"
        );
        let mut read = source.chunks();
        read.sort_unstable();
        assert_eq!(read, (0..chunks).collect::<Vec<_>>(), "{chunks} chunks");
    }
    assert_eq!(
        [bound(40, 1), bound(64, 1), bound(64, 8), bound(8192, 1024)],
        [7, 7, 4, 4]
    );
}

/// The store of a 6-chunk file holding chunks 0 and 1, and the `NeedData` of its run, which
/// names chunk 5: the `startxref` window of a file whose length is a multiple of `CHUNK` is its
/// last chunk.
fn held_0_and_1(file: &[u8]) -> (Opening, jpdf_engine::ChunkSet) {
    let store = FileBytes::new(file.len() as u64, &Limits::default()).expect("within the limit");
    let mut opening = Opening::new(store, &Limits::default()).expect("within the limit");
    for i in [0, 1] {
        let span = opening.chunk_span(i).expect("a chunk");
        opening.supply(i, &file[span]).expect("supplied");
    }
    let Ok(Step::NeedData { opening, chunks }) = opening.run() else {
        panic!("the last chunk is not held");
    };
    assert_eq!(chunks.as_slice(), [5]);
    (opening, chunks)
}

/// The read-ahead goes forward from the last chunk named and wraps to chunk 0, skipping held
/// chunks. Chunks 0 and 1 held, a `NeedData` naming the last chunk (5): with floor 1 it
/// supplies chunk 5 and then chunk 2, the first not held after the wrap, two in all
/// (`max(named, held)`); with floor 5 it supplies 5, 2 and 3, three in all (`floor - held`).
#[test]
fn the_read_ahead_wraps_and_skips_held_chunks() {
    let file = vec![b'x'; 6 * CHUNK];
    for (floor, held, read, is_held) in [
        (1, 4, vec![5, 2], [true, true, true, false, false, true]),
        (5, 5, vec![5, 2, 3], [true, true, true, true, false, true]),
    ] {
        let (mut opening, chunks) = held_0_and_1(&file);
        let mut source = Recorded::new(file.clone());
        let mut buf = [0u8; CHUNK];
        let got = answer(
            Path::new("x.pdf"),
            &mut source,
            &mut opening,
            chunks.as_slice(),
            Ahead { held: 2, floor },
            &mut buf,
        );
        assert_eq!(got.map_err(|f| f.message), Ok(held), "floor {floor}");
        assert_eq!(source.chunks(), read, "floor {floor}");
        assert!(
            (0..6).map(|i| opening.is_held(i)).eq(is_held),
            "floor {floor}"
        );
    }
}

/// The read-ahead starts after the last chunk named, not at chunk 0 (S1.5 of PR #1434): of six
/// chunks, 0 and 5 held, chunk 3 named, floor 1, the answer reads 3 and then 4.
#[test]
fn the_read_ahead_starts_after_an_interior_chunk() {
    let file = vec![b'x'; 6 * CHUNK];
    let store = FileBytes::new(file.len() as u64, &Limits::default()).expect("within the limit");
    let mut opening = Opening::new(store, &Limits::default()).expect("within the limit");
    for i in [0, 5] {
        let span = opening.chunk_span(i).expect("a chunk");
        opening.supply(i, &file[span]).expect("supplied");
    }
    let mut source = Recorded::new(file.clone());
    let mut buf = [0u8; CHUNK];
    let got = answer(
        Path::new("x.pdf"),
        &mut source,
        &mut opening,
        &[3],
        Ahead { held: 2, floor: 1 },
        &mut buf,
    );
    assert_eq!(got.map_err(|f| f.message), Ok(4));
    assert_eq!(source.chunks(), [3, 4]);
}

/// The one-page file read in pieces of 100 bytes, so each chunk takes several read calls.
fn in_pieces(file: &[u8]) -> Recorded {
    let mut source = Recorded::new(file.to_vec());
    source.piece = 100;
    source
}

/// What `open` answers for `source` (declared `len` bytes), as an exit code and a message.
fn failure(source: &mut Recorded, len: usize) -> (u8, String) {
    match open(Path::new("x.pdf"), source, len, &Limits::default()) {
        Err(f) => (f.code, f.message.into_owned()),
        Ok(doc) => panic!("opened {} pages", doc.page_count()),
    }
}

/// An interrupted read is retried (#971), first or after part of a chunk was read (read calls
/// of 100 bytes, so calls 1 and 2 come after progress): the open answers as without it. Any
/// other error kind, first or after progress, ends the open as `cannot read` with its text, at
/// that call.
#[test]
fn an_interrupted_read_is_retried_and_another_error_is_cannot_read() {
    let file = jpdf_testgen::minimal_pdf(1);
    assert!(file.len() > 300, "a chunk takes several calls");
    for at in [0, 1, 2] {
        let mut source = in_pieces(&file);
        source.fail = Some((at, io::ErrorKind::Interrupted));
        assert_eq!(
            opened(&mut source, READ_AHEAD_FLOOR).0.page_count(),
            1,
            "interrupted at {at}"
        );
        assert!(source.calls > at + 1, "the call after it ran: {at}");
    }
    let blocked = format!(
        "cannot read \"x.pdf\": {}",
        io::Error::from(io::ErrorKind::WouldBlock)
    );
    for at in [0, 1, 2] {
        let mut source = in_pieces(&file);
        source.fail = Some((at, io::ErrorKind::WouldBlock));
        assert_eq!(
            failure(&mut source, file.len()),
            (2, blocked.clone()),
            "at {at}"
        );
        assert_eq!(source.calls, at + 1, "no read after the error: {at}");
    }
}

/// A seek that fails is `cannot read` with its text, and nothing is read after it (S1.6 of
/// PR #1434).
#[test]
fn a_failed_seek_is_cannot_read() {
    let file = jpdf_testgen::minimal_pdf(1);
    let mut source = Recorded::new(file.clone());
    source.seek_fail = Some(io::ErrorKind::PermissionDenied);
    let want = format!(
        "cannot read \"x.pdf\": {}",
        io::Error::from(io::ErrorKind::PermissionDenied)
    );
    assert_eq!(failure(&mut source, file.len()), (2, want));
    assert_eq!(source.calls, 0);
}

/// A file shorter than its declared length (it shrank after `fstat`): a chunk read that meets
/// the end first is `cannot read "FILE": the file shrank while it was read`, exit 2, whichever
/// chunk it is: a named one (cut by 1 byte, a chunk, all but 1 byte) or one the read-ahead
/// adds (chunk 1 of `far_apart` at floor 1, read ahead after chunk 0, S1.6 of PR #1434).
#[test]
fn a_file_that_shrank_is_cannot_read() {
    let file = far_apart();
    let shrank = (2, format!("cannot read \"x.pdf\": {SHRANK}"));
    for cut in [1, CHUNK, file.len() - 1] {
        let mut source = Recorded::new(file.get(..file.len() - cut).expect("shorter").to_vec());
        assert_eq!(failure(&mut source, file.len()), shrank, "cut {cut}");
    }
    let mut source = Recorded::new(file.clone());
    source.eof_chunk = Some(1);
    let got = open_counting(
        Path::new("x.pdf"),
        &mut source,
        file.len(),
        &Limits::default(),
        1,
    );
    assert_eq!(
        got.map(|(d, _)| d.page_count())
            .map_err(|f| (f.code, f.message.into_owned())),
        Err(shrank)
    );
    assert_eq!(source.chunks(), [39, 40, 0, 1], "chunk 1 is the read-ahead");
}

/// No read passes the declared length (S1.4 of PR #1434): a file that grew after `fstat` is read
/// to exactly its declared length, the bytes after it never, and the same holds for a file of
/// exactly that length.
#[test]
fn no_read_passes_the_declared_length() {
    let file = jpdf_testgen::minimal_pdf(1);
    let mut grown = file.clone();
    grown.extend_from_slice(b"% appended after the size was read\n");
    for source in [file.clone(), grown] {
        let mut source = Recorded::new(source);
        let doc = open(
            Path::new("x.pdf"),
            &mut source,
            file.len(),
            &Limits::default(),
        );
        assert_eq!(doc.map(|d| d.page_count()).map_err(|f| f.message), Ok(1));
        assert_eq!(
            source.end,
            file.len() as u64,
            "read to the declared length only"
        );
    }
}
