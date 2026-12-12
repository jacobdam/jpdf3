//! The rebuild: one forward scan of the file for `N G obj` headers and `trailer` dictionaries,
//! which replaces the whole cross-reference view when the file's own can't be read (ADR 0021
//! points 2 to 4). After a value fails, the search resumes where the parser says (ADR 0040).
//! Spec: specs/core/rebuild.md.

use crate::Limits;
use crate::doc_state::DocState;
use crate::error::{SyntaxError, malformed};
use crate::file_bytes::CHUNK;
use crate::input::Input;
use crate::lexer::{
    LexBudget, ParseError, Parser, Resume, Search, Token, is_regular, is_whitespace,
};
use crate::mem;
use crate::object::{Dict, ObjRef, Object};
use crate::recovery::{Tolerance, Tolerances};
use crate::stream;
use crate::xref::{Entry, newest_per_number, root_is_ref};

/// The look-back before `obj` steps over a run of white space of at most this many bytes,
/// between the generation and `obj` and between the number and the generation
/// (specs/core/rebuild.md item 2): it stops at the first byte that is neither, at the latest at
/// the previous keyword the search found, so no byte is looked back over twice (S1.7). A longer
/// run heads nothing. One batch (ADR 0052 Requirements on future callers point 1): the bytes
/// the forward search passed between values are never read again in one step past two
/// batches, so an `obj` after a long run of white space adds at most about 2 MiB to its
/// segment (PR #1471 S1.1, S2.1).
const MAX_SPACE: usize = BATCH_BYTES;
/// The longest run of digits the look-back reads for the number and for the generation: an
/// object number fits in 10 digits (`u32`), a generation in 5, leading zeros allowed up to 10.
const MAX_DIGITS: usize = 10;
/// The white space a stream's direct `/Length` may leave before `endstream` for the scan to
/// trust it (specs/core/rebuild.md item 4): enough for `CR LF` twice, and short, so checking
/// every stream's length end stays linear in the file (S2.1).
const MAX_GAP: usize = 4;

const OBJ: &[u8] = b"obj";
const TRAILER: &[u8] = b"trailer";
/// A comment outside any object: the rest of its line is not searched (S1.4).
const COMMENT: &[u8] = b"%";
/// The end of a comment's line (ISO 32000-2 §7.2.4).
const LINE_END: [&[u8]; 2] = [b"\n", b"\r"];

/// The window of a `NeedData` of the scan: it names the chunks not held among this many from
/// the first its read needs on, besides every chunk the read named (ADR 0045 point 8's batch;
/// ADR 0052 task 2 adds the cap term).
pub(crate) const REBUILD_BATCH: usize = 16;
/// The scan's batch in bytes: while it passes bytes between values (a comment's line, white
/// space, junk), it makes a commit point at every multiple of this offset it reaches (ADR 0052
/// Requirements on future callers point 1). The offsets are fixed, so a starved run makes the
/// same commit points as the run with every chunk held (ADR 0045 point 7).
pub(crate) const BATCH_BYTES: usize = REBUILD_BATCH * CHUNK;

/// The view the scan built: one in-use entry per number (the last definition in file order)
/// and a trailer holding `/Root` alone.
pub(crate) struct Rebuilt {
    pub(crate) entries: Vec<Entry>,
    pub(crate) trailer: Dict,
    /// [`Tolerance::EncryptNullOverOlder`] when the newest trailer's null left an older
    /// `/Encrypt` unread, as the chain read notes it.
    pub(crate) tolerances: Tolerances,
}

/// A definition whose value is a dictionary that could be the document's root.
#[derive(Debug, Clone, Copy)]
struct Mark {
    num: u32,
    generation: u16,
    offset: u32,
    /// `/Type` is the name `Catalog`.
    catalog: bool,
    /// It has a `/Pages` entry.
    pages: bool,
    /// It has a `/Type` entry.
    typed: bool,
}

/// The `/Root` references of the newest `cap` trailers found, in a ring: a push past `cap`
/// overwrites the oldest (ADR 0021 point 4). Every trailer dictionary takes a slot, `None`
/// when it names no root, so a newer trailer without `/Root` still drops the oldest (S1.6).
#[derive(Debug)]
struct Roots {
    refs: Vec<Option<ObjRef>>,
    /// The slot the next push overwrites once the ring is full: the oldest.
    next: usize,
    cap: usize,
}

impl Roots {
    fn new(cap: usize) -> Self {
        Self {
            refs: Vec::new(),
            next: 0,
            cap,
        }
    }

    fn push(&mut self, r: Option<ObjRef>) -> Result<(), SyntaxError> {
        if self.refs.len() < self.cap {
            return mem::push(&mut self.refs, r);
        }
        if let Some(slot) = self.refs.get_mut(self.next) {
            *slot = r;
            let after = self.next.saturating_add(1);
            self.next = if after >= self.cap { 0 } else { after };
        }
        Ok(())
    }

    /// The kept references, newest first.
    fn newest_first(&self) -> impl Iterator<Item = ObjRef> + '_ {
        let (newer, older) = self.refs.split_at(self.next.min(self.refs.len()));
        newer
            .iter()
            .rev()
            .chain(older.iter().rev())
            .filter_map(|r| *r)
    }
}

/// What the `/Encrypt` keys of the trailers found say, in file order (ADR 0022 point 5 over the
/// scan's view, ADR 0021 point 3; S1.5). A trailer here is a `trailer` dictionary or a
/// cross-reference stream's dictionary. Each entry is the one `Dict::get` reads (P22: a
/// repeated key's last entry, none when that is null; #976), as in the chain read.
#[derive(Debug, Default, Clone)]
struct Encryption {
    /// The newest trailer's `/Root`, as `Dict::get` reads it, is a reference.
    newest_root_is_ref: bool,
    /// The newest trailer with an `/Encrypt` key reads no value there (its last entry is null).
    newest_key_is_null: bool,
    /// Some trailer has an `/Encrypt` value.
    any_value: bool,
}

impl Encryption {
    /// Records the trailer dictionary `d`, newer than every one recorded before.
    fn record(&mut self, d: &Dict) {
        self.newest_root_is_ref = root_is_ref(d);
        if !d.0.iter().any(|(k, _)| k == b"Encrypt") {
            return;
        }
        // `get` reads a null value as no entry (§7.3.7).
        let null = d.get(b"Encrypt").is_none();
        self.newest_key_is_null = null;
        self.any_value |= !null;
    }

    /// A null in the newest trailer with the key decides when the newest trailer's `/Root` is
    /// a reference, and older values are not read (the tolerance it returns notes that);
    /// otherwise a null is no entry and any value refuses the document (a rebuilt document is
    /// never decrypted). The scan's reads note no `RepeatedKey` (specs/core/recovery.md).
    fn check(&self) -> Result<Tolerances, SyntaxError> {
        if self.newest_root_is_ref && self.newest_key_is_null {
            return Ok(if self.any_value {
                Tolerances::of(&[Tolerance::EncryptNullOverOlder])
            } else {
                Tolerances::NONE
            });
        }
        if self.any_value {
            return Err(SyntaxError::Unsupported("encrypted documents"));
        }
        Ok(Tolerances::NONE)
    }
}

/// What the scan read at one `N G obj` header's value.
enum Value {
    Dict(Dict),
    /// A stream object or any other value.
    Other,
}

/// The scan's position rules (specs/core/rebuild.md item 3).
#[derive(Debug, Clone)]
struct Cursor {
    /// Where the next keyword search starts: after a parse, the furthest point it reached,
    /// look-aheads included (`Lexer::reach`), so nothing it lexed is searched again.
    search: usize,
    /// A header starts at or after it: the end of the last object that parsed, or the end of
    /// the last failed header's `obj`.
    floor: usize,
    /// Set once a stream's data had no `endstream` after it: from there on no stream can end,
    /// so a later stream is refused without searching again.
    no_endstream_from: Option<usize>,
    /// The trailers' `/Encrypt` keys so far.
    encryption: Encryption,
}

impl Cursor {
    /// After a value or trailer that parsed and ended at `end`, its parse's look-aheads having
    /// reached `reach` (white space and comments after the value, a short token they rewound
    /// over). The search resumes at `reach`, so an `obj` in a comment the look-ahead stepped
    /// over is not searched again (R1.2); a header may still start after `end`.
    fn parsed(&mut self, end: usize, reach: usize) {
        let reach = reach.max(end);
        self.search = self.search.max(reach);
        self.floor = self.floor.max(end);
    }

    /// After a value or trailer that failed (`Malformed`); the keyword that started it ended at
    /// `keyword_end`. The search moves to the point the parser or the stream body
    /// rule reported (ADR 0040), and to no other: never before `keyword_end`, never past the
    /// end of the file (`len`). So an `obj` or a `trailer` that was the rejected token is found
    /// and read as the next header or trailer (rule 1), and no byte of a token that lexed in
    /// full is searched again (rules 2 to 5).
    fn failed(&mut self, keyword_end: usize, resume: Resume, len: usize) {
        let at = resume.at().min(len);
        self.search = self.search.max(at).max(keyword_end);
        self.floor = self.floor.max(keyword_end);
    }
}

/// The scan's continuation (ADR 0045 point 6): every value it holds from one commit point to
/// the next. It lives in `DocState` ([`DocState::scan_state`]) and is written only at a commit
/// point, right before [`DocState::commit`], so a run that ends in `NeedData` leaves it as the
/// last commit point did and a rerun goes on from there.
#[derive(Debug)]
pub(crate) struct ScanState {
    /// The definitions found, in file order.
    entries: Vec<Entry>,
    /// The definitions that could be the root.
    marks: Vec<Mark>,
    roots: Roots,
    cur: Cursor,
    /// The search is inside a comment's line: from `cur.search` it looks for the line's end,
    /// and moves `floor` there when it finds it (specs/core/rebuild.md item 2).
    in_comment: bool,
}

impl ScanState {
    fn new(limits: &Limits) -> Self {
        Self {
            entries: Vec::new(),
            marks: Vec::new(),
            roots: Roots::new(limits.max_xref_sections),
            cur: Cursor {
                search: 0,
                floor: 0,
                no_endstream_from: None,
                encryption: Encryption::default(),
            },
            in_comment: false,
        }
    }

    /// Puts a new continuation, at the file's first byte, in `state`: part of the decision to
    /// rebuild (ADR 0045 point 6), made before the scan's first read, so a run that ends in
    /// `NeedData` before its first commit point finds it as the decision left it.
    pub(crate) fn start(state: &DocState, limits: &Limits) {
        *state.scan_state() = Some(Self::new(limits));
    }

    /// Where the search goes on, and whether it is inside a comment's line (tests).
    #[cfg(test)]
    pub(crate) fn position(&self) -> (usize, bool) {
        (self.cur.search, self.in_comment)
    }

    /// The floor: no byte before the one ahead of it is read again (tests; specs/core/rebuild.md
    /// items 2 and 3: the look-back stops at it, the byte before a header or `trailer` is at
    /// most one before it).
    #[cfg(test)]
    pub(crate) fn floor(&self) -> usize {
        self.cur.floor
    }

    /// A commit point (ADR 0045 point 6): the cursor and the comment flag become `cur` and
    /// `in_comment`, then `state` commits, so the continuation and every counter agree.
    fn commit(&mut self, state: &DocState, cur: Cursor, in_comment: bool) {
        self.cur = cur;
        self.in_comment = in_comment;
        state.commit();
    }
}

/// The first offset after `at` where the scan's batch ends: the next multiple of
/// [`BATCH_BYTES`].
fn batch_end(at: usize) -> usize {
    at.checked_div(BATCH_BYTES)
        .unwrap_or_default()
        .saturating_add(1)
        .saturating_mul(BATCH_BYTES)
}

/// Scans `data` from its first byte (ADR 0021 point 4; specs/core/rebuild.md), or from the
/// continuation `state` holds (ADR 0045 point 6; [`ScanState::start`] puts the first one there,
/// at the decision to rebuild). A state with no continuation has no scan in progress: the
/// answer is `None`, as for a file with no root, and nothing is read. Every byte it searches or
/// lexes is charged to `state`'s budget, which the chain read has already drawn from; every
/// definition it records counts against `max_xref_entries`, every object it builds against
/// `max_objects_per_job`.
/// `None`: no `/Root` was found, so the file can't be repaired. A limit or unsupported error
/// is final; a `Malformed` object or trailer is stepped over.
///
/// It makes a commit point after each step: a value, a trailer, an `obj` that heads nothing,
/// a comment's start and end, and each batch end it reaches while it searches. A `NeedData`
/// leaves the continuation at the last one and names the chunks not held among the
/// [`REBUILD_BATCH`] from its read's first on, besides those the read named
/// ([`Input::forward`]). Once it answers anything else the
/// continuation is gone.
pub(crate) fn scan(
    data: Input<'_>,
    limits: &Limits,
    state: &DocState,
) -> Result<Option<Rebuilt>, SyntaxError> {
    let searched = {
        let mut slot = state.scan_state();
        let Some(st) = slot.as_mut() else {
            return Ok(None);
        };
        search(data, limits, state, st)
    };
    if let Err(e) = searched {
        let e = match e {
            SyntaxError::NeedData(need) => match data.forward(&need, REBUILD_BATCH) {
                Ok(batch) => return Err(SyntaxError::NeedData(batch)),
                // A refused batch (`LimitExceeded("memory")`) is final, as any other error.
                Err(refused) => refused,
            },
            e => e,
        };
        *state.scan_state() = None;
        return Err(e);
    }
    let Some(ScanState {
        mut entries,
        marks,
        roots,
        cur,
        ..
    }) = state.scan_state().take()
    else {
        return Ok(None);
    };
    let budget = state.budget();
    let tolerances = cur.encryption.check()?;
    // Every `Ok` comes after a check of every byte charged (ADR 0021 point 4): the last search
    // checked, and so does this.
    Parser::new(data, 0, limits, budget).lexer.check_budget()?;
    // Pushed in file order: reversed, the stable sort keeps the last definition first.
    entries.reverse();
    newest_per_number(&mut entries)?;
    let Some(root) = choose_root(&entries, &marks, &roots)? else {
        return Ok(None);
    };
    let mut key = mem::with_capacity(4)?;
    mem::extend_from_slice(&mut key, b"Root")?;
    let mut trailer = mem::with_capacity(1)?;
    mem::push(&mut trailer, (key, Object::Ref(root)))?;
    Ok(Some(Rebuilt {
        entries,
        trailer: Dict(trailer),
        tolerances,
    }))
}

/// The scan's steps from the continuation `st` to the end of the file, each followed by a
/// commit point ([`scan`]). Between commit points it writes nothing of `st`: each step works on
/// a copy of the cursor, and adds to `st` only right before its commit point.
fn search(
    data: Input<'_>,
    limits: &Limits,
    state: &DocState,
    st: &mut ScanState,
) -> Result<(), SyntaxError> {
    let budget = state.budget();
    loop {
        let mut cur = st.cur.clone();
        let stop = batch_end(cur.search);
        let mut finder = Parser::new(data, cur.search, limits, budget);
        if st.in_comment {
            // ISO 32000-2 §7.2.4: a comment runs to the end of its line. Its `obj` and
            // `trailer` are not keywords, and no header starts inside it (S1.4).
            let found = match finder.lexer.find_first_of_before(&LINE_END, stop)? {
                Search::End => return Ok(()),
                Search::Stopped => false,
                Search::Found(..) => true,
            };
            cur.search = finder.lexer.pos();
            if found {
                cur.floor = cur.floor.max(cur.search);
            }
            st.commit(state, cur, !found);
            continue;
        }
        let (at, which) = match finder
            .lexer
            .find_first_of_before(&[OBJ, TRAILER, COMMENT], stop)?
        {
            Search::End => return Ok(()),
            Search::Stopped => {
                cur.search = finder.lexer.pos();
                st.commit(state, cur, false);
                continue;
            }
            Search::Found(at, which) => (at, which),
        };
        let keyword_end = finder.lexer.pos();
        cur.search = keyword_end;
        if which == 2 {
            st.commit(state, cur, true);
            continue;
        }
        if which == 0 {
            let found = definition(data, limits, budget, at, &mut cur)?;
            if let Some((num, generation, start, value)) = found {
                if st.entries.len() >= limits.max_xref_entries {
                    return Err(SyntaxError::LimitExceeded("cross-reference entries"));
                }
                let offset =
                    u32::try_from(start).map_err(|_| malformed("offset too large", start))?;
                let mark = match &value {
                    Value::Dict(d) => mark(d, num, generation, offset),
                    Value::Other => None,
                };
                mem::push(&mut st.entries, Entry::in_use(num, offset, generation))?;
                if let Some(mark) = mark {
                    mem::push(&mut st.marks, mark)?;
                }
            }
        } else if let Some(root) = trailer(data, limits, budget, at, keyword_end, &mut cur)? {
            st.roots.push(root)?;
        }
        st.commit(state, cur, false);
    }
}

/// The header and value of the object whose `obj` keyword starts at `at`: `None` when the bytes
/// before `obj` are not `N G` at or after the floor. A value that fails to parse (`Malformed`)
/// is still a definition, read as [`Value::Other`], and the cursor moves past what was lexed:
/// the last header of a number wins even when its object is broken, as qpdf 12.4.2, mutool
/// 1.28.6 and pdfinfo 26.11.0 read it (they fail on such a file, and so does a resolve of it).
fn definition(
    data: Input<'_>,
    limits: &Limits,
    budget: &LexBudget,
    at: usize,
    cur: &mut Cursor,
) -> Result<Option<(u32, u16, usize, Value)>, SyntaxError> {
    let keyword_end = at.saturating_add(OBJ.len());
    let mut charge = Parser::new(data, at, limits, budget);
    let (start, looked) = header_start(data, at, cur.floor, charge.lexer.budget_left())?;
    charge.lexer.charge_read(looked)?;
    let Some(start) = start else {
        return Ok(None);
    };
    let mut p = Parser::new(data, start, limits, budget);
    let header = (|| -> Result<_, ParseError> {
        Ok((
            p.lexer.next_token()?,
            p.lexer.next_token()?,
            p.lexer.next_token()?,
        ))
    })();
    let (num, generation) = match header {
        Ok((Some(Token::Integer(n)), Some(Token::Integer(g)), Some(Token::Keyword(k))))
            if k.is(b"obj") && p.lexer.pos() == keyword_end =>
        {
            match (u32::try_from(n), u16::try_from(g)) {
                (Ok(n), Ok(g)) => (n, g),
                _ => return Ok(None),
            }
        }
        Ok(_) | Err(ParseError::Malformed { .. }) => return Ok(None),
        Err(ParseError::Stop(e)) => return Err(e),
    };
    match value(&mut p, cur) {
        Ok(v) => {
            cur.parsed(p.lexer.pos(), p.lexer.reach());
            Ok(Some((num, generation, start, v)))
        }
        Err(ParseError::Malformed { resume, .. }) => {
            cur.failed(keyword_end, resume, data.len());
            Ok(Some((num, generation, start, Value::Other)))
        }
        Err(ParseError::Stop(e)) => Err(e),
    }
}

/// Where the header `N G` before the `obj` at `at` starts: back over white space, digits,
/// white space and digits, each run at least one byte (white space at most `MAX_SPACE`, digits at
/// most `MAX_DIGITS`), preceded by the start of the file or a byte that is neither regular nor `/`,
/// and never before `floor`.
/// Also returns how many bytes it looked at, which the caller charges. It looks at no more than
/// `room` + 1 bytes, `room` being what the lexing budget has left: once it has, the caller's
/// charge fails, so no byte is read past the budget (S2.2).
fn header_start(
    data: Input<'_>,
    at: usize,
    floor: usize,
    room: usize,
) -> Result<(Option<usize>, usize), SyntaxError> {
    let mut back = LookBack {
        data,
        most: room.saturating_add(1),
        looked: 0,
    };
    let mut i = at;
    let found = back.run(&mut i, floor, MAX_SPACE, is_whitespace)?
        && back.run(&mut i, floor, MAX_DIGITS, |b| b.is_ascii_digit())?
        && back.run(&mut i, floor, MAX_SPACE, is_whitespace)?
        && back.run(&mut i, floor, MAX_DIGITS, |b| b.is_ascii_digit())?
        // The byte before the number is read and counted too (S1.1); at the file's start
        // there is none. A `/` before the number makes it part of a name (S1.4).
        && (i == 0 || back.read(i)?.is_some_and(|b| !is_regular(b) && b != b'/'));
    Ok((found.then_some(i), back.looked))
}

/// [`header_start`]'s reads, counted.
struct LookBack<'d> {
    data: Input<'d>,
    /// The most bytes it reads: what the budget has left, plus one.
    most: usize,
    looked: usize,
}

impl LookBack<'_> {
    /// The byte before `i`, counted; `None` once `most` bytes were read (the budget ran out) or
    /// before the file's start.
    fn read(&mut self, i: usize) -> Result<Option<u8>, SyntaxError> {
        if self.looked >= self.most {
            return Ok(None);
        }
        let Some(b) = i
            .checked_sub(1)
            .map(|at| self.data.byte(at))
            .transpose()?
            .flatten()
        else {
            return Ok(None);
        };
        self.looked = self.looked.saturating_add(1);
        Ok(Some(b))
    }

    /// Steps back from `i` over at most `max` bytes for which `class` holds, never before
    /// `floor`: whether there was at least one, and the budget didn't run out.
    fn run(
        &mut self,
        i: &mut usize,
        floor: usize,
        max: usize,
        class: fn(u8) -> bool,
    ) -> Result<bool, SyntaxError> {
        let mut n: usize = 0;
        while n < max && *i > floor {
            let Some(b) = self.read(*i)? else {
                return Ok(false);
            };
            if !class(b) {
                break;
            }
            *i = i.saturating_sub(1);
            n = n.saturating_add(1);
        }
        Ok(n > 0)
    }
}

/// The value after a header, and a stream's body by #571's rule (specs/core/rebuild.md item 4):
/// a direct `/Length` is trusted when `endstream` follows the data it spans after at most
/// `MAX_GAP` bytes of white space; otherwise the data runs to the first `endstream`. A failed
/// body reports rule 6 of ADR 0040's point (`stream::read_body_within`, `stream::refused`).
fn value(p: &mut Parser<'_, '_>, cur: &mut Cursor) -> Result<Value, ParseError> {
    let Object::Dict(dict) = p.parse_object()? else {
        return Ok(Value::Other);
    };
    if !p.lexer.eat_keyword(b"stream")? {
        return Ok(Value::Dict(dict));
    }
    // ISO 32000-2 §7.5.8.2: a cross-reference stream's dictionary is a trailer, whose
    // `/Encrypt` counts as a `trailer` dictionary's does (ADR 0021 point 3). Recorded before
    // the body is read, so a stream cut before its `endstream` counts too (R1.1).
    if dict.get(b"Type").and_then(Object::as_name) == Some(&b"XRef"[..]) {
        cur.encryption.record(&dict);
    }
    let at = p.lexer.pos();
    if cur.no_endstream_from.is_some_and(|from| at >= from) {
        return Err(stream::refused(&p.lexer));
    }
    // A direct length only: an indirect one can't be resolved before the table is built. Its
    // check reads at most `MAX_GAP` + 9 bytes, so it can't look over a long run once per
    // stream (S1.3), and stream data holding `endstream` and a forged trailer is skipped
    // when the length spans it (S2.1).
    let length = || {
        Ok(match dict.get(b"Length") {
            Some(Object::Integer(n)) => stream::Length::Value(*n),
            _ => stream::Length::Unusable,
        })
    };
    match stream::read_body_within(&mut p.lexer, length, Some(MAX_GAP)) {
        Ok(_) => Ok(Value::Other),
        Err(e @ ParseError::Malformed { what, .. }) => {
            if what == stream::NO_ENDSTREAM {
                cur.no_endstream_from = Some(at);
            }
            Err(e)
        }
        Err(e) => Err(e),
    }
}

/// The `trailer` dictionary whose keyword starts at `at`: `Some` with its `/Root` reference,
/// if any, when it parsed as a dictionary. Its `/Encrypt` keys are recorded in the cursor
/// (ADR 0021 point 3: until #568's design says which `/Encrypt` a rebuilt document uses).
fn trailer(
    data: Input<'_>,
    limits: &Limits,
    budget: &LexBudget,
    at: usize,
    keyword_end: usize,
    cur: &mut Cursor,
) -> Result<Option<Option<ObjRef>>, SyntaxError> {
    let before = match at.checked_sub(1) {
        Some(b) => data.byte(b)?,
        None => None,
    };
    // The byte before the keyword is read, so it is charged (S1.1).
    Parser::new(data, at, limits, budget)
        .lexer
        .charge_read(usize::from(before.is_some()))?;
    // After `/` it is a name (S1.4).
    if before.is_some_and(|b| is_regular(b) || b == b'/') {
        return Ok(None);
    }
    let mut p = Parser::new(data, at, limits, budget);
    match p.lexer.next_token() {
        Ok(Some(Token::Keyword(k))) if k.is(b"trailer") => {}
        Ok(_) | Err(ParseError::Malformed { .. }) => return Ok(None),
        Err(ParseError::Stop(e)) => return Err(e),
    }
    match p.parse_object() {
        Ok(object) => {
            cur.parsed(p.lexer.pos(), p.lexer.reach());
            let Object::Dict(d) = object else {
                return Ok(None);
            };
            cur.encryption.record(&d);
            Ok(Some(match d.get(b"Root") {
                Some(Object::Ref(r)) => Some(*r),
                _ => None,
            }))
        }
        Err(ParseError::Malformed { resume, .. }) => {
            cur.failed(keyword_end, resume, data.len());
            Ok(None)
        }
        Err(ParseError::Stop(e)) => Err(e),
    }
}

/// The root-candidate kind of the dictionary `d`, defined as `num` `generation` at `offset`.
fn mark(d: &Dict, num: u32, generation: u16, offset: u32) -> Option<Mark> {
    let ty = d.get(b"Type");
    let m = Mark {
        num,
        generation,
        offset,
        catalog: ty.and_then(Object::as_name) == Some(&b"Catalog"[..]),
        pages: d.get(b"Pages").is_some(),
        typed: ty.is_some(),
    };
    (m.catalog || m.pages).then_some(m)
}

/// ADR 0021 point 4: the newest trailer's `/Root` that resolves in the rebuilt table to a
/// dictionary with `/Type /Catalog` or a `/Pages` entry; else the last such definition in file
/// order with `/Type /Catalog`; else the last with a `/Pages` entry and no `/Type`. Only a
/// definition the table kept (the last of its number) counts. `entries` is sorted by number,
/// one per number. The ring's roots (at most `max_xref_sections`) are each looked up by binary
/// search; the fallbacks take one sort of the kept offsets and one merge (S2.4).
fn choose_root(
    entries: &[Entry],
    marks: &[Mark],
    roots: &Roots,
) -> Result<Option<ObjRef>, SyntaxError> {
    // `marks` is in file order, so its offsets increase.
    let mark_at = |offset: u32| {
        marks
            .binary_search_by_key(&offset, |m| m.offset)
            .ok()
            .and_then(|i| marks.get(i))
    };
    let from_trailer = roots.newest_first().find(|r| {
        entries
            .binary_search_by_key(&r.num, Entry::num)
            .ok()
            .and_then(|i| entries.get(i))
            .filter(|e| e.generation() == r.generation)
            .and_then(|e| mark_at(e.offset()))
            .is_some()
    });
    if from_trailer.is_some() {
        return Ok(from_trailer);
    }
    let mut kept = mem::with_capacity(entries.len())?;
    for e in entries {
        mem::push(&mut kept, e.offset())?;
    }
    kept.sort_unstable();
    let (catalog, untyped, _) = fallbacks(&kept, marks);
    Ok(catalog.or(untyped).map(|m| ObjRef {
        num: m.num,
        generation: m.generation,
    }))
}

/// The last mark with `/Type /Catalog` and the last with `/Pages` and no `/Type`, among the
/// marks whose offset is in `kept` (the definitions the table kept), by one merge: `kept` is
/// sorted, and `marks` is in file order, so its offsets increase. Also returns the merge's
/// steps, at most `kept.len() + marks.len()` (tests).
fn fallbacks(kept: &[u32], marks: &[Mark]) -> (Option<Mark>, Option<Mark>, usize) {
    let (mut catalog, mut untyped) = (None, None);
    let mut rest = kept.iter().peekable();
    let mut steps: usize = 0;
    for m in marks {
        while rest.next_if(|k| **k < m.offset).is_some() {
            steps = steps.saturating_add(1);
        }
        steps = steps.saturating_add(1);
        if rest.peek().is_some_and(|k| **k == m.offset) {
            if m.catalog {
                catalog = Some(*m);
            } else if m.pages && !m.typed {
                untyped = Some(*m);
            }
        }
    }
    (catalog, untyped, steps)
}

#[cfg(test)]
mod tests {
    use super::{MAX_SPACE, Mark, fallbacks, header_start, scan};
    use std::collections::BTreeMap;

    use crate::doc_state::DocState;
    use crate::lexer::LexBudget;
    use crate::object::{ObjRef, Object};
    use crate::{Limits, SyntaxError};

    /// The scan passes the budget left to the look-back (R3.1): a header padded with a 100 000
    /// byte run, at a budget the forward search spends exactly at `obj`, ends at the budget's
    /// error with one byte charged past it, not the run; with room for the run, the look-back
    /// charges all of it (the header is found, the file has no root).
    #[test]
    fn the_scan_stops_the_look_back_at_the_budget() {
        let mut data = b"9 0".to_vec();
        data.extend(vec![b' '; 100_000]);
        data.extend(b"obj");
        let run = |slack| {
            let limits = Limits {
                lex_budget_factor: 0,
                lex_budget_slack: slack,
                ..Limits::default()
            };
            let state = DocState::new(LexBudget::new(data.len(), &limits), BTreeMap::new(), None);
            super::ScanState::start(&state, &limits);
            (
                scan((&data).into(), &limits, &state).map(|r| r.is_some()),
                state.budget().used(),
            )
        };
        // 0, 1 and 10 bytes left after `obj`: the look-back reads one byte more (S4.2).
        for left in [0, 1, 10] {
            assert_eq!(
                run(data.len() + left),
                (
                    Err(SyntaxError::LimitExceeded("bytes lexed per job")),
                    data.len() + left + 1
                ),
                "{left}"
            );
        }
        let (found, used) = run(usize::MAX / 2);
        assert_eq!(found, Ok(false));
        assert!(used >= data.len() + 100_006, "{used}");
    }

    /// The look-back reads at most what the budget has left, plus one byte, which makes the
    /// caller's charge fail (S2.2): a header padded with a long white-space run, at a budget
    /// the forward search left at 0, 1 or 10 bytes, is read 1, 2 or 11 bytes back and not
    /// found; with room for the whole look-back, it is found.
    #[test]
    fn the_look_back_stops_at_the_budget() {
        let mut data = b"1 0".to_vec();
        data.extend(vec![b' '; 100_000]);
        data.extend(b"obj");
        let at = data.len() - 3;
        for room in [0, 1, 10] {
            assert_eq!(
                header_start((&data).into(), at, 0, room),
                Ok((None, room + 1)),
                "{room}"
            );
        }
        // 100 000 spaces, the generation, a space and the number, 100 003 bytes, and the byte
        // each of the first three runs stops at is read again by the next: 100 006 reads, and
        // the file's start ends the number.
        let whole = (Some(0), 100_006);
        assert_eq!(header_start((&data).into(), at, 0, usize::MAX), Ok(whole));
        assert_eq!(header_start((&data).into(), at, 0, 100_006), Ok(whole));
        assert_eq!(header_start((&data).into(), at, 0, 100_005), Ok(whole));
        assert_eq!(
            header_start((&data).into(), at, 0, 100_004),
            Ok((None, 100_005))
        );
    }

    /// `MAX_SPACE` (specs/core/rebuild.md item 2): a run of white space of exactly one batch
    /// between the generation and `obj`, or between the number and the generation, still heads
    /// a definition; one byte more heads nothing, and the look-back reads one byte past the
    /// bound, never the rest of the run (64 MiB of spaces before a bare `obj`: 1 MiB + 1 read).
    #[test]
    fn the_look_back_steps_over_one_batch_of_white_space() {
        let start = |number: &str, gap: usize, between: usize| {
            let data = format!(" {number}{}0{}obj", " ".repeat(between), " ".repeat(gap));
            header_start(data.as_bytes().into(), data.len() - 3, 0, usize::MAX)
        };
        assert_eq!(start("7", MAX_SPACE, 1).map(|h| h.0), Ok(Some(1)));
        assert_eq!(start("7", MAX_SPACE + 1, 1).map(|h| h.0), Ok(None));
        assert_eq!(start("7", 1, MAX_SPACE).map(|h| h.0), Ok(Some(1)));
        assert_eq!(start("7", 1, MAX_SPACE + 1).map(|h| h.0), Ok(None));
        let mut data = b"z".to_vec();
        data.resize(64 * MAX_SPACE, b' ');
        data.extend(b"obj");
        let found = header_start(data.as_slice().into(), data.len() - 3, 0, usize::MAX);
        assert_eq!(found, Ok((None, MAX_SPACE + 1)));
    }

    /// `MAX_DIGITS` (specs/core/rebuild.md item 2): a number or generation of 10 digits is
    /// read, 11 are not (the byte before the 10 it reads is a digit, so regular).
    #[test]
    fn the_look_back_reads_ten_digits() {
        let start = |header: &str| {
            let data = format!(" {header} obj");
            header_start(data.as_bytes().into(), data.len() - 3, 0, usize::MAX).map(|h| h.0)
        };
        assert_eq!(start("4294967295 0"), Ok(Some(1)));
        assert_eq!(start("14294967295 0"), Ok(None));
        assert_eq!(start("1 0000065535"), Ok(Some(1)));
        assert_eq!(start("1 00000065535"), Ok(None));
    }

    /// `MAX_GAP` (specs/core/rebuild.md item 4): a direct `/Length` followed by 4 bytes of
    /// white space and `endstream` is trusted, so the forged `endstream` and trailer in its data
    /// are skipped and the catalog fallback gives 1; with 5 the data runs to the forged
    /// `endstream`, and the trailer after it names 5.
    #[test]
    fn the_length_check_steps_over_four_bytes() {
        let root = |gap: usize| {
            let forged = format!("x\nendstream\ntrailer << /Root 5 0 R >>{}", " ".repeat(gap));
            let data = format!(
                "5 0 obj << /Type /Catalog >> endobj\n1 0 obj << /Type /Catalog >> endobj\n\
                 7 0 obj << /Length {} >> stream\n{forged}endstream endobj\n",
                forged.len() - gap
            );
            let limits = Limits::default();
            let state = DocState::new(LexBudget::new(data.len(), &limits), BTreeMap::new(), None);
            super::ScanState::start(&state, &limits);
            scan(data.as_bytes().into(), &limits, &state)
                .map(|r| r.and_then(|r| r.trailer.get(b"Root").and_then(Object::as_ref)))
        };
        let num = |n| {
            Ok(Some(ObjRef {
                num: n,
                generation: 0,
            }))
        };
        assert_eq!(root(4), num(1));
        assert_eq!(root(5), num(5));
    }

    fn mark(offset: u32, catalog: bool, typed: bool) -> Mark {
        Mark {
            num: offset,
            generation: 0,
            offset,
            catalog,
            pages: true,
            typed,
        }
    }

    /// The fallbacks take one merge (S2.4): many dead marks (definitions a later one of their
    /// number replaced) cost one step each, and the last live catalog and untyped `/Pages`
    /// dictionary are found, a dead later one passed over.
    #[test]
    fn the_fallbacks_take_one_merge() {
        let n: u32 = 5000;
        let mut marks: Vec<Mark> = (0..n).map(|o| mark(o * 2, false, true)).collect();
        marks.push(mark(n * 2, true, true));
        marks.push(mark(n * 2 + 2, false, false));
        marks.push(mark(n * 2 + 4, true, true));
        marks.push(mark(n * 2 + 6, false, false));
        let kept = [1, 3, n * 2, n * 2 + 2, n * 2 + 5];
        let (catalog, untyped, steps) = fallbacks(&kept, &marks);
        assert_eq!(catalog.map(|m| m.offset), Some(n * 2));
        assert_eq!(untyped.map(|m| m.offset), Some(n * 2 + 2));
        assert!(steps <= kept.len() + marks.len(), "{steps}");
        assert_eq!(fallbacks(&[], &marks).0.map(|m| m.offset), None);
    }
}
