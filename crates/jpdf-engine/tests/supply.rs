//! The engine's supply loop: an open that stops for missing chunks, the host's supplies, the
//! reruns and the read log (ADR 0045 points 3, 9 and 11, task 9). Spec:
//! specs/core/supply-loop.md.

use std::sync::Arc;
use std::sync::atomic::AtomicBool;
use std::sync::atomic::Ordering::SeqCst;

use jpdf_engine::{
    CHUNK, Cancel, CancelSignal, Document, EngineError, FileBytes, Limits, Opening, RebuildCause,
    Recovery, Step, SupplyError, Tolerances,
};
use jpdf_testgen::{classic_pdf, minimal_pdf};

/// A literal string of `n` bytes inside its parentheses: an object that fills chunks.
fn string(n: usize) -> Vec<u8> {
    let mut s = b"(".to_vec();
    s.resize(n.saturating_add(1), b'x');
    s.push(b')');
    s
}

/// Catalog 1, page tree 2, a chunk-long string 3, page 4 in chunk 1, a two-chunk string 5: the
/// chain read reads the last 64 KiB (chunks 2 and 3), the walk reads chunk 0 and then chunk 1.
fn spread() -> Vec<u8> {
    spread_with(b"<< /Type /Page /Parent 2 0 R /MediaBox [0 0 612 792] >>")
}

/// [`spread`] with object 4's body replaced.
fn spread_with(page: &[u8]) -> Vec<u8> {
    let objects = [
        b"<< /Type /Catalog /Pages 2 0 R >>".to_vec(),
        b"<< /Type /Pages /Kids [4 0 R] /Count 1 >>".to_vec(),
        string(CHUNK),
        page.to_vec(),
        string(CHUNK.saturating_mul(2)),
    ];
    let bodies: Vec<&[u8]> = objects.iter().map(Vec::as_slice).collect();
    classic_pdf(&bodies, b"")
}

/// Where `needle` first starts in `file`.
fn find(file: &[u8], needle: &[u8]) -> Option<usize> {
    file.windows(needle.len()).position(|w| w == needle)
}

/// [`spread`] without its `startxref` keyword, so the chain read is `Malformed` and the rebuild
/// scan reads the whole file.
fn no_startxref() -> Option<Vec<u8>> {
    let mut file = spread();
    let at = find(&file, b"startxref")?;
    file.splice(at..at.saturating_add(9), *b"startxrex");
    Some(file)
}

/// [`spread`] whose table gives object 4 the catalog's offset, so the walk misses and the
/// used-entry rebuild scans the file (specs/core/rebuild.md item 1).
fn misplaced_page() -> Option<Vec<u8>> {
    let mut file = spread();
    let catalog = find(&file, b"1 0 obj")?;
    let table = find(&file, b"xref\n")?;
    // Entry 4 is the table's fifth 20-byte line after `xref\n0 6\n`.
    let line = table.saturating_add(9).saturating_add(4 * 20);
    let entry = format!("{catalog:010} 00000 n");
    assert_eq!(
        file.get(line.saturating_add(11)..line.saturating_add(18)),
        Some(&b"00000 n"[..])
    );
    file.splice(line..line.saturating_add(18), entry.into_bytes());
    Some(file)
}

/// What the open answers, compared across runs.
type Answer = Result<(usize, Recovery), EngineError>;

/// The open of `file` with every chunk held.
fn whole(file: &[u8]) -> Answer {
    Document::open_slice(file, &Limits::default()).map(|d| (d.page_count(), d.recovery()))
}

/// What a starved open did: its answer, the chunks each `NeedData` named, and the read log.
struct Starved {
    answer: Answer,
    asks: Vec<Vec<usize>>,
    log: Vec<usize>,
}

/// Opens `file` from an empty store, answering each `NeedData` with exactly the chunks it
/// names, read from `file`. Checks ADR 0045 point 9 on the way: each `NeedData` names at least
/// one chunk, and only chunks not supplied yet, so the runs are at most the chunk count plus 1.
fn starved(file: &[u8]) -> Result<Starved, String> {
    let len = u64::try_from(file.len()).map_err(|e| e.to_string())?;
    let store = FileBytes::new(len, &Limits::default()).map_err(|e| e.to_string())?;
    let count = store.chunk_count();
    let mut opening = Opening::new(store, &Limits::default()).map_err(|e| e.to_string())?;
    let mut held = vec![false; count];
    let mut asks = Vec::new();
    for _ in 0..=count {
        match opening.run() {
            Ok(Step::Opened(doc)) => {
                return Ok(Starved {
                    answer: Ok((doc.page_count(), doc.recovery())),
                    asks,
                    log: doc.read_log().to_vec(),
                });
            }
            Err(e) => {
                return Ok(Starved {
                    answer: Err(e),
                    asks,
                    log: Vec::new(),
                });
            }
            Ok(Step::NeedData {
                opening: mut next,
                chunks,
            }) => {
                assert!(!chunks.as_slice().is_empty(), "a NeedData names a chunk");
                for &i in chunks.as_slice() {
                    assert_eq!(held.get(i), Some(&false), "chunk {i} named while held");
                    let span = next.chunk_span(i).ok_or("a chunk past the file")?;
                    let bytes = file.get(span).ok_or("a span past the file")?;
                    next.supply(i, bytes).map_err(|e| e.to_string())?;
                    if let Some(h) = held.get_mut(i) {
                        *h = true;
                    }
                }
                asks.push(chunks.as_slice().to_vec());
                opening = next;
            }
        }
    }
    Err("more runs than chunks plus one".to_owned())
}

/// The chunks of `asks`, each once, in the order first named.
fn first_asked(asks: &[Vec<usize>]) -> Vec<usize> {
    let mut order: Vec<usize> = Vec::new();
    for &i in asks.iter().flatten() {
        if !order.contains(&i) {
            order.push(i);
        }
    }
    order
}

/// A fixture's name, bytes, answer and the chunks each `NeedData` names.
type Case = (&'static str, Vec<u8>, Answer, Vec<Vec<usize>>);

/// Every path of the open that reads the file stops for a missing chunk and, once supplied,
/// answers what the open with every chunk held answers (ADR 0045 point 7): the chain read and
/// the walk (`spread`), the chain read's rebuild (`no-startxref`, its scan reading every chunk
/// and asking for the chunks forward from its read in one batch),
/// the used-entry rebuild and its second walk (`misplaced-page`), an error (`bad-kid`) and a
/// one-chunk file. The asks are pinned, so each path is shown to stop where the fixture puts its
/// bytes, and the read log is the chunks in the order first asked.
#[test]
fn a_starved_open_answers_as_the_whole_open() {
    let spread = spread();
    assert_eq!(spread.len().div_ceil(CHUNK), 4);
    assert_eq!(find(&spread, b"4 0 obj").map(|at| at / CHUNK), Some(1));
    let bad_kid = spread_with(b"[ /Not /A /Page ]");
    let cases: [Case; 5] = [
        (
            "spread",
            spread.clone(),
            Ok((1, Recovery::default())),
            vec![vec![2, 3], vec![0], vec![1]],
        ),
        (
            "no-startxref",
            no_startxref().expect("the keyword"),
            Ok((
                1,
                Recovery::new(Some(RebuildCause::NoStartxref), Tolerances::NONE),
            )),
            // The scan's ask names the chunks forward from its read (ADR 0045 point 8's batch,
            // specs/core/rebuild.md item 7): 0 and 1 at once.
            vec![vec![2, 3], vec![0, 1]],
        ),
        (
            "misplaced-page",
            misplaced_page().expect("the table"),
            Ok((
                1,
                Recovery::new(Some(RebuildCause::UsedEntry), Tolerances::NONE),
            )),
            vec![vec![2, 3], vec![0], vec![1]],
        ),
        (
            "bad-kid",
            bad_kid.clone(),
            whole(&bad_kid),
            vec![vec![2, 3], vec![0], vec![1]],
        ),
        (
            "one-chunk",
            minimal_pdf(2),
            Ok((2, Recovery::default())),
            vec![vec![0]],
        ),
    ];
    for (name, file, answer, asks) in cases {
        assert_eq!(whole(&file), answer, "{name}: the whole open");
        let run = starved(&file).expect("the loop ends");
        assert_eq!(run.answer, answer, "{name}: the starved open");
        assert_eq!(run.asks, asks, "{name}: the asks");
        if run.answer.is_ok() {
            assert_eq!(run.log, first_asked(&run.asks), "{name}: the read log");
        }
    }
    assert!(whole(&bad_kid).is_err(), "bad-kid is an error");
}

/// A run that needs two chunks and gets one names the other alone, and the read log keeps each
/// chunk once, in the order first asked.
#[test]
fn a_part_supplied_names_the_rest() {
    let file = spread();
    let len = u64::try_from(file.len()).expect("small");
    let store = FileBytes::new(len, &Limits::default()).expect("within the limit");
    let opening = Opening::new(store, &Limits::default()).expect("within the limit");
    let Ok(Step::NeedData {
        opening: mut next,
        chunks,
    }) = opening.run()
    else {
        panic!("the empty store needs the window");
    };
    assert_eq!(chunks.as_slice(), [2, 3]);
    assert_eq!(next.read_log(), [2, 3]);
    let span = next.chunk_span(3).expect("a chunk");
    next.supply(3, file.get(span).expect("within"))
        .expect("new");
    let Ok(Step::NeedData {
        opening: next,
        chunks,
    }) = next.run()
    else {
        panic!("chunk 2 is still missing");
    };
    assert_eq!(chunks.as_slice(), [2]);
    assert_eq!(next.read_log(), [2, 3], "chunk 2 logged once");
    // A rerun with nothing supplied asks the same and logs nothing new.
    let Ok(Step::NeedData {
        opening: next,
        chunks,
    }) = next.run()
    else {
        panic!("chunk 2 is still missing");
    };
    assert_eq!(chunks.as_slice(), [2]);
    assert_eq!(next.read_log(), [2, 3]);
}

/// `Document::open` of a store missing a chunk the open reads is `NeedData` naming it, and a
/// store with every chunk opens as `open_slice` does; `open_slice` and `open_vec` log nothing.
#[test]
fn document_open_passes_need_data_on() {
    let file = spread();
    let open = |missing: Option<usize>| {
        let len = u64::try_from(file.len()).expect("small");
        let mut store = FileBytes::new(len, &Limits::default()).expect("within the limit");
        for (i, chunk) in file.chunks(CHUNK).enumerate() {
            if Some(i) != missing {
                store.supply(i, chunk).expect("a new chunk");
            }
        }
        Document::open(store, &Limits::default()).map(|d| (d.page_count(), d.recovery()))
    };
    assert_eq!(open(None), whole(&file));
    for missing in 0..4 {
        let got = open(Some(missing));
        let Err(EngineError::NeedData(chunks)) = got else {
            panic!("chunk {missing}: {got:?}");
        };
        assert_eq!(chunks.as_slice(), [missing]);
    }
    let vec = Document::open_vec(file.clone(), &Limits::default()).expect("opens");
    let slice = Document::open_slice(&file, &Limits::default()).expect("opens");
    assert!(vec.read_log().is_empty() && slice.read_log().is_empty());
}

/// The opening's supply is the store's: each refusal in its order, the store unchanged after it
/// (a held chunk's supply is `NoProgress`, and the next run doesn't ask for it); `chunk_count`
/// and `is_held` are the store's.
#[test]
fn supply_refusals_pass_through() {
    let file = minimal_pdf(1);
    let len = u64::try_from(file.len()).expect("small");
    let store = FileBytes::new(len, &Limits::default()).expect("within the limit");
    let mut opening = Opening::new(store, &Limits::default()).expect("within the limit");
    assert_eq!(opening.chunk_span(0), Some(0..file.len()));
    assert_eq!(opening.chunk_span(1), None);
    assert_eq!(opening.chunk_count(), 1);
    assert!(!opening.is_held(0));
    assert_eq!(
        opening.supply(1, &file),
        Err(SupplyError::ChunkIndex { index: 1, count: 1 })
    );
    let short = file.get(1..).expect("non-empty");
    assert_eq!(
        opening.supply(0, short),
        Err(SupplyError::ChunkLength {
            expected: file.len(),
            got: short.len()
        })
    );
    assert!(!opening.is_held(0), "a refused supply holds nothing");
    assert_eq!(opening.supply(0, &file), Ok(()));
    assert!(opening.is_held(0));
    assert!(!opening.is_held(1), "past the chunk count");
    assert_eq!(opening.supply(0, &file), Err(SupplyError::NoProgress));
    let Ok(Step::Opened(doc)) = opening.run() else {
        panic!("the whole file is held");
    };
    assert_eq!(doc.page_count(), 1);
    assert!(doc.read_log().is_empty());
}

/// The opening clamps its limits and checks the declared length against the clamped
/// `max_file_size`: at the length it is made, one byte below it is refused.
#[test]
fn the_declared_length_is_checked_at_the_limit() {
    let file = minimal_pdf(1);
    let at = |max_file_size| {
        let limits = Limits {
            max_file_size,
            ..Limits::default()
        };
        let len = u64::try_from(file.len()).expect("small");
        let store = FileBytes::new(len, &Limits::default()).expect("within the default");
        Opening::new(store, &limits).map(|_| ())
    };
    assert_eq!(at(file.len()), Ok(()));
    assert_eq!(
        at(file.len().saturating_sub(1)),
        Err(EngineError::LimitExceeded("file size"))
    );
    let loose = Limits {
        max_file_size: usize::MAX,
        ..Limits::default()
    };
    let over = u64::try_from(Limits::default().max_file_size)
        .expect("fits")
        .saturating_add(1);
    // A store declared past the default can't be built with the default limits, so build it
    // with loose ones: the opening's clamp refuses it.
    let store = FileBytes::new(over, &loose).expect("loose limits");
    assert_eq!(
        Opening::new(store, &loose).map(|_| ()),
        Err(EngineError::LimitExceeded("file size"))
    );
}

/// A signal that is always set.
struct Set;

impl CancelSignal for Set {
    fn is_set(&self) -> bool {
        true
    }
}

/// A set signal ends the run with `Cancelled`, and the store goes with the open.
#[test]
fn a_cancelled_opening_is_cancelled() {
    let file = spread();
    let len = u64::try_from(file.len()).expect("small");
    let cancel = || Cancel::new(Arc::new(Set) as Arc<dyn CancelSignal>);
    let mut store = FileBytes::new(len, &Limits::default()).expect("within the limit");
    for (i, chunk) in file.chunks(CHUNK).enumerate() {
        store.supply(i, chunk).expect("a new chunk");
    }
    let opening = Opening::with_cancel(store, &Limits::default(), cancel()).expect("made");
    assert_eq!(opening.run().map(|_| ()), Err(EngineError::Cancelled));
}

/// A signal set by the test between two runs.
struct Switch(AtomicBool);

impl CancelSignal for Switch {
    fn is_set(&self) -> bool {
        self.0.load(SeqCst)
    }
}

/// A signal set after a run ended in `NeedData` ends the rerun with `Cancelled`, though the
/// chunks it named were supplied; unset, the same rerun goes on to the next `NeedData`.
#[test]
fn a_signal_set_between_runs_cancels_the_rerun() {
    let file = spread();
    for set in [false, true] {
        let len = u64::try_from(file.len()).expect("small");
        let store = FileBytes::new(len, &Limits::default()).expect("within the limit");
        let switch = Arc::new(Switch(AtomicBool::new(false)));
        let cancel = Cancel::new(Arc::clone(&switch) as Arc<dyn CancelSignal>);
        let opening = Opening::with_cancel(store, &Limits::default(), cancel).expect("made");
        let Ok(Step::NeedData {
            opening: mut next,
            chunks,
        }) = opening.run()
        else {
            panic!("the empty store needs the window");
        };
        for &i in chunks.as_slice() {
            let span = next.chunk_span(i).expect("a chunk");
            next.supply(i, file.get(span).expect("within"))
                .expect("new");
        }
        switch.0.store(set, SeqCst);
        let got = next.run();
        if set {
            assert_eq!(got.map(|_| ()), Err(EngineError::Cancelled));
        } else {
            let Ok(Step::NeedData { chunks, .. }) = got else {
                panic!("the walk needs chunk 0");
            };
            assert_eq!(chunks.as_slice(), [0]);
        }
    }
}

/// The message of `NeedData` names how many chunks and the first, or the one.
#[test]
fn need_data_display_text() {
    let file = spread();
    let len = u64::try_from(file.len()).expect("small");
    let store = FileBytes::new(len, &Limits::default()).expect("within the limit");
    let err = Document::open(store, &Limits::default()).expect_err("an empty store");
    assert_eq!(
        err.to_string(),
        "needs 2 more chunks of the file, from chunk 2"
    );
    let mut store = FileBytes::new(len, &Limits::default()).expect("within the limit");
    for (i, chunk) in file.chunks(CHUNK).enumerate() {
        if i != 1 {
            store.supply(i, chunk).expect("a new chunk");
        }
    }
    let err = Document::open(store, &Limits::default()).expect_err("chunk 1 missing");
    assert_eq!(err.to_string(), "needs 1 more chunk of the file, chunk 1");
}
