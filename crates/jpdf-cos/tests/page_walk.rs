//! The page tree walk in resumable form (ADR 0045 point 6, task 12; specs/core/page-walk.md): a
//! walk run under an operation, on a store that holds only the chunks asked for so far, stops
//! with `NeedData`, is restored to its last commit point, and goes on from its continuation
//! after the supply, with the answer, recovery report and retained bytes of the walk with every
//! chunk held.

use std::collections::{BTreeSet, HashMap};

use jpdf_cos::{CosError, flat_page_tree};
use jpdf_syntax::{
    CHUNK, Cancel, Deferred, FileBytes, Limits, ObjRef, Operation, PageWalk, ReadFailure, Recovery,
    SyntaxError, Tolerance, Tolerances, XrefDocument,
};

/// A classic file whose objects are `objects`, numbered from 1, with catalog 1.
fn pdf(objects: &[Vec<u8>]) -> Vec<u8> {
    let mut out = b"%PDF-1.7\n".to_vec();
    let mut offsets = Vec::new();
    for (num, body) in (1usize..).zip(objects) {
        offsets.push(out.len());
        out.extend_from_slice(format!("{num} 0 obj\n").as_bytes());
        out.extend_from_slice(body);
        out.extend_from_slice(b"\nendobj\n");
    }
    let xref = out.len();
    let size = objects.len().saturating_add(1);
    out.extend_from_slice(format!("xref\n0 {size}\n0000000000 65535 f \n").as_bytes());
    for at in offsets {
        out.extend_from_slice(format!("{at:010} 00000 n \n").as_bytes());
    }
    out.extend_from_slice(
        format!("trailer\n<< /Size {size} /Root 1 0 R >>\nstartxref\n{xref}\n%%EOF\n").as_bytes(),
    );
    out
}

/// A literal string of `n` bytes inside its parentheses: an object that fills chunks.
fn string(n: usize) -> Vec<u8> {
    let mut s = b"(".to_vec();
    s.resize(n.saturating_add(1), b'x');
    s.push(b')');
    s
}

const PAGE: &[u8] = b"<< /Type /Page /Parent 2 0 R >>";

/// Object `num`, generation 0.
fn r(num: u32) -> ObjRef {
    ObjRef { num, generation: 0 }
}

/// Catalog 1 and root 2 in chunk 0, then for each of `pages` a chunk-long string and the page,
/// so page `i` (object `4 + 2i`) is the first object in chunk `i + 1`, then `tail` objects
/// (numbered on from there), then a two-chunk string, so the chain read's last 64 KiB holds no
/// page. `kids` lists the root's kids by page index; `root_extra` goes in the root's dictionary.
fn spread(pages: &[&[u8]], kids: &[usize], root_extra: &str, tail: &[&[u8]]) -> Vec<u8> {
    let refs: Vec<String> = kids
        .iter()
        .map(|i| format!("{} 0 R", i.saturating_mul(2).saturating_add(4)))
        .collect();
    let mut objects = vec![
        b"<< /Type /Catalog /Pages 2 0 R >>".to_vec(),
        format!("<< /Type /Pages /Kids [{}] {root_extra} >>", refs.join(" ")).into_bytes(),
    ];
    for page in pages {
        objects.push(string(CHUNK));
        objects.push(page.to_vec());
    }
    for body in tail {
        objects.push(string(CHUNK));
        objects.push(body.to_vec());
    }
    objects.push(string(CHUNK.saturating_mul(2)));
    pdf(&objects)
}

/// Three typed pages, one per chunk.
fn three() -> Vec<u8> {
    spread(&[PAGE; 3], &[0, 1, 2], "/Count 3", &[])
}

/// What a walk answers, compared across runs.
type Walked = Result<(usize, Tolerances), CosError>;

/// A walk's answer and the document's counts after it.
#[derive(Debug, PartialEq)]
struct Outcome {
    walked: Walked,
    recovery: Recovery,
    retained: u64,
}

/// The walk of `file` with every chunk held, no operation begun.
fn whole(file: &[u8]) -> Result<Outcome, String> {
    let limits = Limits::default();
    let doc = XrefDocument::parse(file, &limits, Box::new(jpdf_syntax::NoDecoder))
        .map_err(|e| e.to_string())?;
    let walked = flat_page_tree(&doc, &limits);
    Ok(Outcome {
        walked,
        recovery: doc.recovery(),
        retained: doc.retained_bytes(),
    })
}

/// The byte range of chunk `index` of `file`.
fn chunk(file: &[u8], index: usize) -> Result<&[u8], String> {
    let start = index.checked_mul(CHUNK).ok_or("chunk start")?;
    let end = start.saturating_add(CHUNK).min(file.len());
    file.get(start..end).ok_or_else(|| format!("chunk {index}"))
}

/// The reader of `file` read from an empty store, supplied only what each `NeedData` names; the
/// chunks it holds.
fn open_starved(file: &[u8]) -> Result<(XrefDocument, BTreeSet<usize>), String> {
    let limits = Limits::default();
    let len = u64::try_from(file.len()).map_err(|e| e.to_string())?;
    let mut bytes = FileBytes::new(len, &limits).map_err(|e| e.to_string())?;
    let mut held = BTreeSet::new();
    for _ in 0..64 {
        match XrefDocument::parse_keeping(
            bytes,
            &limits,
            Cancel::never(),
            Box::new(jpdf_syntax::NoDecoder),
        ) {
            Ok(doc) => return Ok((doc, held)),
            Err(ReadFailure {
                error: SyntaxError::NeedData(chunks),
                bytes: back,
            }) => {
                bytes = back;
                for &i in chunks.as_slice() {
                    bytes
                        .supply(i, chunk(file, i)?)
                        .map_err(|e| e.to_string())?;
                    held.insert(i);
                }
            }
            Err(f) => return Err(f.error.to_string()),
        }
    }
    Err("the chain read never ended".to_owned())
}

/// A starved walk: its outcome, and for each run that ended in `NeedData`, the kids finished in
/// the continuation after the restore (`None`: no continuation yet).
struct Starved {
    outcome: Outcome,
    stops: Vec<Option<usize>>,
}

/// The kids the walk of `doc` has finished, if a walk is in progress.
fn finished(doc: &XrefDocument) -> Option<usize> {
    doc.page_walk(|w| w.map(|w| w.next))
}

/// The walk of `file` under one operation, from a store holding only the chain read's chunks,
/// supplied only what each `NeedData` names, restored and rerun after each.
///
/// Two stops restored to one commit point (the same kids finished) must hold the same admitted
/// bytes: a commit inside a kid would keep the kid's admissions in the second. (Not the retained
/// bytes: the cache, which a restore leaves as it is, holds the kid's reads after both; ADR 0046
/// point 9 (c).) After an answer, a
/// restore must change nothing: the answer is the walk's last commit point.
fn starved(file: &[u8]) -> Result<Starved, String> {
    let limits = Limits::default();
    let (mut doc, mut held) = open_starved(file)?;
    doc.begin(Operation::new(1)).map_err(|e| e.to_string())?;
    let mut stops = Vec::new();
    let mut last: Option<(Option<usize>, u64)> = None;
    for _ in 0..64 {
        match flat_page_tree(&doc, &limits) {
            Err(CosError::Syntax(SyntaxError::NeedData(chunks))) => {
                doc.restore().map_err(|e| e.to_string())?;
                let stop = (finished(&doc), doc.admitted_bytes());
                if let Some(before) = last.filter(|b| b.0.is_some() && b.0 == stop.0)
                    && before != stop
                {
                    return Err(format!(
                        "two stops at one commit point: {before:?}, {stop:?}"
                    ));
                }
                last = Some(stop);
                stops.push(stop.0);
                if chunks.as_slice().is_empty() {
                    return Err("a NeedData named no chunk".to_owned());
                }
                for &i in chunks.as_slice() {
                    if !held.insert(i) {
                        return Err(format!("a NeedData named chunk {i}, held"));
                    }
                    doc.supply(i, chunk(file, i)?).map_err(|e| e.to_string())?;
                }
            }
            walked => {
                if walked.is_ok() {
                    if finished(&doc).is_some() {
                        return Err("an answer left its continuation".to_owned());
                    }
                    let at = (doc.recovery(), doc.admitted_bytes(), finished(&doc));
                    doc.restore().map_err(|e| e.to_string())?;
                    let again = (doc.recovery(), doc.admitted_bytes(), finished(&doc));
                    if again != at {
                        return Err(format!(
                            "a restore after the answer: {at:?}, then {again:?}"
                        ));
                    }
                }
                doc.end();
                return Ok(Starved {
                    outcome: Outcome {
                        walked,
                        recovery: doc.recovery(),
                        retained: doc.retained_bytes(),
                    },
                    stops,
                });
            }
        }
    }
    Err("the walk never ended".to_owned())
}

/// The kids finished at each stop of the walk's loop and after it (stops with a continuation).
fn loop_stops(s: &Starved) -> Vec<usize> {
    s.stops.iter().flatten().copied().collect()
}

/// A case: its name, its file, the stops with a continuation, a tolerance the whole walk reports.
type Case<'a> = (&'a str, Vec<u8>, &'a [usize], Option<Tolerance>);

#[test]
fn a_starved_walk_answers_as_the_whole_walk() -> Result<(), String> {
    let untyped: &[u8] = b"<< /Parent 2 0 R >>";
    // (name, file, the stops with a continuation, a tolerance the whole walk reports).
    let late_type: &[u8] = b"<< /Type 10 0 R /Parent 2 0 R >>";
    let cases: [Case; 6] = [
        ("three pages", three(), &[0, 1, 2], None),
        // Kid 4's /Type is object 10, after the three pages: the walk stops twice in kid 4.
        (
            "a kid's indirect /Type in a later chunk",
            spread(
                &[late_type, PAGE, PAGE],
                &[0, 1, 2],
                "/Count 3",
                &[b"/Page"],
            ),
            &[0, 0, 1, 2],
            None,
        ),
        (
            "an untyped first page",
            spread(&[untyped, PAGE, PAGE], &[0, 1, 2], "/Count 3", &[]),
            &[0, 1, 2],
            Some(Tolerance::UntypedPage),
        ),
        (
            "a /Count that doesn't match",
            spread(&[PAGE; 3], &[0, 1, 2], "/Count 5", &[]),
            &[0, 1, 2],
            Some(Tolerance::PageCountMismatch),
        ),
        // The root's /Count is object 10, after the three pages: the report's read stops the
        // walk once its loop is done.
        (
            "an indirect /Count in a later chunk",
            spread(&[PAGE; 3], &[0, 1, 2], "/Count 10 0 R", &[b"3"]),
            &[0, 1, 2, 3],
            None,
        ),
        (
            "an indirect /Count that doesn't match",
            spread(&[PAGE; 3], &[0, 1, 2], "/Count 10 0 R", &[b"4"]),
            &[0, 1, 2, 3],
            Some(Tolerance::PageCountMismatch),
        ),
    ];
    for (name, file, stops, kind) in cases {
        let all = whole(&file)?;
        let want = kind.map_or(Tolerances::NONE, |k| Tolerances::NONE.with(k));
        assert_eq!(all.walked, Ok((3, want)), "{name}: the whole walk");
        let run = starved(&file)?;
        assert_eq!(run.outcome, all, "{name}");
        assert_eq!(loop_stops(&run), stops, "{name}: the stops");
    }
    Ok(())
}

#[test]
fn a_rerun_goes_on_from_the_continuation() -> Result<(), String> {
    // Kid 4 is not a dictionary: a walk from the start is malformed there. A continuation that
    // has finished kid 4 goes on at kid 6, reads nothing before it (it holds what a reader that
    // read only kid 6 holds), and answers.
    let file = spread(&[b"(not a node)", PAGE], &[0, 1], "/Count 2", &[]);
    let limits = Limits::default();
    let near = XrefDocument::parse(&file, &limits, Box::new(jpdf_syntax::NoDecoder))
        .map_err(|e| e.to_string())?;
    assert_eq!(
        flat_page_tree(&near, &limits),
        Err(CosError::Malformed("page tree kid is not a dictionary")),
        "near miss: no continuation"
    );
    let kid_only = XrefDocument::parse(&file, &limits, Box::new(jpdf_syntax::NoDecoder))
        .map_err(|e| e.to_string())?;
    kid_only.resolve(r(6)).map_err(|e| e.to_string())?;
    let mut doc = XrefDocument::parse(&file, &limits, Box::new(jpdf_syntax::NoDecoder))
        .map_err(|e| e.to_string())?;
    doc.begin(Operation::new(1)).map_err(|e| e.to_string())?;
    let (four, six) = (r(4), r(6));
    doc.commit_page_walk(|w| {
        *w = Some(PageWalk {
            root: r(1),
            pages: r(2),
            catalog_type: Deferred::Value(true),
            root_type: Deferred::Value(true),
            count: Deferred::Value(Some(2)),
            kids: vec![four, six],
            next: 1,
            seen: HashMap::from([(four, ())]),
            tolerances: Tolerances::NONE.with(Tolerance::UntypedPage),
        });
        Ok::<_, ()>(())
    })
    .map_err(|()| "commit")?;
    assert_eq!(
        flat_page_tree(&doc, &limits),
        Ok((2, Tolerances::NONE.with(Tolerance::UntypedPage)))
    );
    assert_eq!(
        doc.retained_bytes(),
        kid_only.retained_bytes(),
        "the rerun read only kid 6"
    );
    assert_eq!(finished(&doc), None, "an answer takes the continuation out");
    Ok(())
}

#[test]
fn a_rerun_skips_the_first_segment() -> Result<(), String> {
    // The catalog is not a dictionary: a walk from the start is malformed in its first segment.
    // A continuation at kid 0 reads nothing of the first segment again (not even a read whose
    // result it drops: it holds what a reader that read only the kid holds), and answers.
    let file = pdf(&[
        b"(not a catalog)".to_vec(),
        b"<< /Type /Pages /Kids [3 0 R] /Count 1 >>".to_vec(),
        b"<< /Type /Page /Parent 2 0 R >>".to_vec(),
    ]);
    let limits = Limits::default();
    let near = XrefDocument::parse(&file, &limits, Box::new(jpdf_syntax::NoDecoder))
        .map_err(|e| e.to_string())?;
    assert_eq!(
        flat_page_tree(&near, &limits),
        Err(CosError::Malformed("catalog is not a dictionary")),
        "near miss: no continuation"
    );
    let kid_only = XrefDocument::parse(&file, &limits, Box::new(jpdf_syntax::NoDecoder))
        .map_err(|e| e.to_string())?;
    kid_only.resolve(r(3)).map_err(|e| e.to_string())?;
    let mut doc = XrefDocument::parse(&file, &limits, Box::new(jpdf_syntax::NoDecoder))
        .map_err(|e| e.to_string())?;
    doc.begin(Operation::new(1)).map_err(|e| e.to_string())?;
    doc.commit_page_walk(|w| {
        *w = Some(PageWalk {
            root: r(1),
            pages: r(2),
            catalog_type: Deferred::Value(true),
            root_type: Deferred::Value(true),
            count: Deferred::Value(Some(1)),
            kids: vec![r(3)],
            next: 0,
            seen: HashMap::new(),
            tolerances: Tolerances::NONE,
        });
        Ok::<_, ()>(())
    })
    .map_err(|()| "commit")?;
    assert_eq!(flat_page_tree(&doc, &limits), Ok((1, Tolerances::NONE)));
    assert_eq!(
        doc.retained_bytes(),
        kid_only.retained_bytes(),
        "the rerun read only the kid"
    );
    Ok(())
}

#[test]
fn a_rerun_checks_the_page_limit_of_its_call() -> Result<(), String> {
    // Three kids: a walk stopped at kid 4 under the default limits, rerun with `max_pages` 3
    // answers and with 2 is `LimitExceeded("pages")`, as a walk from the start is.
    let file = three();
    for (max, want) in [
        (3, Ok((3, Tolerances::NONE))),
        (2, Err(CosError::LimitExceeded("pages"))),
    ] {
        let (mut doc, mut held) = open_starved(&file)?;
        doc.begin(Operation::new(1)).map_err(|e| e.to_string())?;
        loop {
            let stopped = flat_page_tree(&doc, &Limits::default());
            let Err(CosError::Syntax(SyntaxError::NeedData(chunks))) = stopped else {
                return Err(format!("{stopped:?}"));
            };
            doc.restore().map_err(|e| e.to_string())?;
            for &i in chunks.as_slice() {
                held.insert(i);
                doc.supply(i, chunk(&file, i)?).map_err(|e| e.to_string())?;
            }
            if finished(&doc).is_some() {
                break;
            }
        }
        // Every chunk, so the rerun answers.
        for i in 0..file.len().div_ceil(CHUNK) {
            if held.insert(i) {
                doc.supply(i, chunk(&file, i)?).map_err(|e| e.to_string())?;
            }
        }
        let limits = Limits {
            max_pages: max,
            ..Limits::default()
        };
        assert_eq!(
            flat_page_tree(&doc, &limits),
            want,
            "max_pages {max}: the rerun"
        );
        let whole = XrefDocument::parse(&file, &limits, Box::new(jpdf_syntax::NoDecoder))
            .map_err(|e| e.to_string())?;
        assert_eq!(
            flat_page_tree(&whole, &limits),
            want,
            "max_pages {max}: from the start"
        );
    }
    Ok(())
}

#[test]
fn a_kid_finished_before_a_stop_is_still_seen() -> Result<(), String> {
    // `/Kids [4 0 R 6 0 R 4 0 R]`, 4 in chunk 1 and 6 in chunk 2 (ADR 0045, Verification).
    let file = spread(&[PAGE; 2], &[0, 1, 0], "/Count 3", &[]);
    let all = whole(&file)?;
    assert_eq!(
        all.walked,
        Err(CosError::Malformed("page tree node appears twice"))
    );
    let run = starved(&file)?;
    assert_eq!(run.outcome, all);
    assert_eq!(loop_stops(&run), [0, 1], "a run stopped at node 6");
    Ok(())
}

#[test]
fn the_continuation_stays_only_for_a_rerun() -> Result<(), String> {
    let limits = Limits::default();
    let file = three();
    // A `NeedData` leaves it; the restore keeps the last commit point's.
    let (mut doc, _) = open_starved(&file)?;
    doc.begin(Operation::new(1)).map_err(|e| e.to_string())?;
    // The first stop is in the walk's first segment (the catalog's chunk), before its first
    // commit point: no continuation yet. Supplied, the rerun stops at kid 4 with one.
    for want in [None, Some(0)] {
        let stopped = flat_page_tree(&doc, &limits);
        let Err(CosError::Syntax(SyntaxError::NeedData(chunks))) = stopped else {
            return Err(format!("{stopped:?}"));
        };
        doc.restore().map_err(|e| e.to_string())?;
        assert_eq!(finished(&doc), want, "a stop keeps the last commit point's");
        if want.is_none() {
            for &i in chunks.as_slice() {
                doc.supply(i, chunk(&file, i)?).map_err(|e| e.to_string())?;
            }
        }
    }
    // Ending the operation takes it out; so does a cancel, and a begin of another operation.
    doc.end();
    assert_eq!(finished(&doc), None, "end");
    for (name, other) in [("cancel", None), ("begin", Some(Operation::new(2)))] {
        doc.begin(Operation::new(1)).map_err(|e| e.to_string())?;
        let stopped = flat_page_tree(&doc, &limits);
        assert!(
            matches!(stopped, Err(CosError::Syntax(SyntaxError::NeedData(_)))),
            "{name}: {stopped:?}"
        );
        assert!(finished(&doc).is_some(), "{name}: before");
        match other {
            None => doc.cancel().map_err(|e| e.to_string())?,
            Some(op) => doc.begin(op).map_err(|e| e.to_string())?,
        }
        assert_eq!(finished(&doc), None, "{name}");
        doc.end();
    }
    // An error other than `NeedData` in the loop takes it out (one at the start comes before
    // the first commit point, so there is none to take out).
    let bad = spread(&[PAGE, b"42"], &[0, 1], "/Count 2", &[]);
    let doc = XrefDocument::parse(&bad, &limits, Box::new(jpdf_syntax::NoDecoder))
        .map_err(|e| e.to_string())?;
    let walked = flat_page_tree(&doc, &limits);
    assert!(matches!(walked, Err(CosError::Malformed(_))), "{walked:?}");
    assert_eq!(finished(&doc), None, "a final error");
    // A walk that answers takes it out too, with no operation as under one.
    let doc = XrefDocument::parse(&file, &limits, Box::new(jpdf_syntax::NoDecoder))
        .map_err(|e| e.to_string())?;
    assert_eq!(flat_page_tree(&doc, &limits), Ok((3, Tolerances::NONE)));
    assert_eq!(finished(&doc), None, "an answer");
    Ok(())
}
