//! The rebuild: one forward scan of the file for `N G obj` headers and `trailer` dictionaries,
//! which replaces the whole cross-reference view when the file's own can't be read (ADR 0021
//! points 2 to 4). Spec: specs/core/rebuild.md.

use crate::Limits;
use crate::error::{SyntaxError, malformed};
use crate::lexer::{LexBudget, Parser, Token, is_regular, is_whitespace};
use crate::mem;
use crate::object::{Dict, ObjRef, Object};
use crate::recovery::{Tolerance, Tolerances};
use crate::stream;
use crate::xref::{Entry, newest_per_number};

/// The look-back before `obj` steps over any run of white space, between the generation and
/// `obj` and between the number and the generation (specs/core/rebuild.md item 2): it stops at
/// the first byte that is neither, at the latest at the previous keyword the search found, so
/// no byte is looked back over twice (S1.7).
const MAX_SPACE: usize = usize::MAX;
/// The longest run of digits the look-back reads for the number and for the generation: an
/// object number fits in 10 digits (`u32`), a generation in 5, leading zeros allowed up to 10.
const MAX_DIGITS: usize = 10;

const OBJ: &[u8] = b"obj";
const TRAILER: &[u8] = b"trailer";
/// A comment outside any object: the rest of its line is not searched (S1.4).
const COMMENT: &[u8] = b"%";

/// The view the scan built: one in-use entry per number (the last definition in file order)
/// and a trailer holding `/Root` alone.
pub(crate) struct Rebuilt {
    pub(crate) entries: Vec<Entry>,
    pub(crate) trailer: Dict,
    /// [`Tolerance::EncryptNullOverOlder`] when the newest trailer's lone null left an older
    /// `/Encrypt` unread, as the chain read notes it.
    pub(crate) tolerances: Tolerances,
}

/// A definition whose value is a dictionary that could be the document's root.
#[derive(Clone, Copy)]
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
/// cross-reference stream's dictionary.
#[derive(Default)]
struct Encryption {
    /// The newest trailer has exactly one `/Root` key and its value is a reference.
    newest_root_is_one_ref: bool,
    /// The newest trailer with an `/Encrypt` key holds one, whose value is `null`.
    newest_key_is_lone_null: bool,
    /// Some trailer has a non-null `/Encrypt` value or the key twice.
    any_value: bool,
}

impl Encryption {
    /// Records the trailer dictionary `d`, newer than every one recorded before.
    fn record(&mut self, d: &Dict) {
        let mut roots = d.0.iter().filter(|(k, _)| k == b"Root");
        self.newest_root_is_one_ref = matches!(
            (roots.next(), roots.next()),
            (Some((_, Object::Ref(_))), None)
        );
        let keys = d.0.iter().filter(|(k, _)| k == b"Encrypt").count();
        if keys == 0 {
            return;
        }
        // `get` reads a null value as no entry (§7.3.7).
        let lone_null = keys == 1 && d.get(b"Encrypt").is_none();
        self.newest_key_is_lone_null = lone_null;
        self.any_value |= !lone_null;
    }

    /// A lone `null` in the newest trailer with the key decides when the newest trailer has
    /// one `/Root` reference, and older values are not read (the tolerance it returns notes
    /// that); otherwise a null is no entry and any value refuses the document (a rebuilt
    /// document is never decrypted).
    fn check(&self) -> Result<Tolerances, SyntaxError> {
        if self.newest_root_is_one_ref && self.newest_key_is_lone_null {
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
struct Cursor {
    /// Bytes before it are not lexed again for a value: the furthest point the last object or
    /// trailer's parse reached, look-aheads included (`Lexer::reach`).
    lexed: usize,
    /// Where the next keyword search starts.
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
        self.lexed = self.lexed.max(reach);
        self.search = self.search.max(reach);
        self.floor = self.floor.max(end);
    }

    /// After a value or trailer that failed with the lexer at `pos`, its look-aheads having
    /// reached `reach`; the keyword that started it ended at `keyword_end`. The search resumes
    /// up to 3 bytes before `pos`, so an `obj` that was the failing token is found as the next
    /// header.
    fn failed(&mut self, keyword_end: usize, pos: usize, reach: usize) {
        self.lexed = self.lexed.max(reach).max(pos);
        let back = pos.saturating_sub(OBJ.len());
        self.search = self.search.max(back).max(keyword_end);
        self.floor = self.floor.max(keyword_end);
    }
}

/// Scans `data` from its first byte (ADR 0021 point 4; specs/core/rebuild.md). Every byte it
/// searches or lexes is charged to `budget`, which the chain read has already drawn from; every
/// definition it records counts against `max_xref_entries`, every object it builds against
/// `max_objects_per_document`. `None`: no `/Root` was found, so the file can't be repaired.
/// A limit or unsupported error is final; a `Malformed` object or trailer is stepped over.
pub(crate) fn scan(
    data: &[u8],
    limits: &Limits,
    budget: &LexBudget,
) -> Result<Option<Rebuilt>, SyntaxError> {
    let mut entries: Vec<Entry> = Vec::new();
    let mut marks: Vec<Mark> = Vec::new();
    let mut roots = Roots::new(limits.max_xref_sections);
    let mut cur = Cursor {
        lexed: 0,
        search: 0,
        floor: 0,
        no_endstream_from: None,
        encryption: Encryption::default(),
    };
    loop {
        let mut finder = Parser::new(data, cur.search, limits, budget);
        let Some((at, which)) = finder.lexer.find_first_of(&[OBJ, TRAILER, COMMENT])? else {
            break;
        };
        let keyword_end = finder.lexer.pos();
        cur.search = keyword_end;
        if which == 2 {
            // ISO 32000-2 §7.2.4: a comment runs to the end of its line. Its `obj` and
            // `trailer` are not keywords, and no header starts inside it (S1.4).
            if finder.lexer.find_first_of(&[b"\n", b"\r"])?.is_none() {
                break;
            }
            cur.search = finder.lexer.pos();
            cur.floor = cur.floor.max(cur.search);
            continue;
        }
        if which == 0 {
            let found = definition(data, limits, budget, at, &mut cur)?;
            if let Some((num, generation, start, value)) = found {
                if entries.len() >= limits.max_xref_entries {
                    return Err(SyntaxError::LimitExceeded("cross-reference entries"));
                }
                let offset =
                    u32::try_from(start).map_err(|_| malformed("offset too large", start))?;
                mem::push(&mut entries, Entry::in_use(num, offset, generation))?;
                if let Value::Dict(d) = &value
                    && let Some(mark) = mark(d, num, generation, offset)
                {
                    mem::push(&mut marks, mark)?;
                }
            }
        } else if let Some(root) = trailer(data, limits, budget, at, keyword_end, &mut cur)? {
            roots.push(root)?;
        }
    }
    let tolerances = cur.encryption.check()?;
    // Every `Ok` comes after a check of every byte charged (ADR 0021 point 4): the last search
    // checked, and so does this.
    Parser::new(data, 0, limits, budget).lexer.check_budget()?;
    // Pushed in file order: reversed, the stable sort keeps the last definition first.
    entries.reverse();
    newest_per_number(&mut entries)?;
    let Some(root) = choose_root(&entries, &marks, &roots) else {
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

/// The header and value of the object whose `obj` keyword starts at `at`: `None` when the bytes
/// before `obj` are not `N G` at or after the floor. A value that fails to parse (`Malformed`)
/// is still a definition, read as [`Value::Other`], and the cursor moves past what was lexed:
/// the last header of a number wins even when its object is broken, as qpdf 12.4.2, mutool
/// 1.28.6 and pdfinfo 26.11.0 read it (they fail on such a file, and so does a resolve of it).
fn definition(
    data: &[u8],
    limits: &Limits,
    budget: &LexBudget,
    at: usize,
    cur: &mut Cursor,
) -> Result<Option<(u32, u16, usize, Value)>, SyntaxError> {
    let keyword_end = at.saturating_add(OBJ.len());
    let (start, looked) = header_start(data, at, cur.floor);
    Parser::new(data, at, limits, budget)
        .lexer
        .charge_read(looked)?;
    let Some(start) = start else {
        return Ok(None);
    };
    let mut p = Parser::new(data, start, limits, budget);
    let header = (|| {
        Ok((
            p.lexer.next_token()?,
            p.lexer.next_token()?,
            p.lexer.next_token()?,
        ))
    })();
    let (num, generation) = match header {
        Ok((Some(Token::Integer(n)), Some(Token::Integer(g)), Some(Token::Keyword(b"obj"))))
            if p.lexer.pos() == keyword_end =>
        {
            match (u32::try_from(n), u16::try_from(g)) {
                (Ok(n), Ok(g)) => (n, g),
                _ => return Ok(None),
            }
        }
        Ok(_) | Err(SyntaxError::Malformed { .. }) => return Ok(None),
        Err(e) => return Err(e),
    };
    match value(&mut p, data, cur) {
        Ok(v) => {
            cur.parsed(p.lexer.pos(), p.lexer.reach());
            Ok(Some((num, generation, start, v)))
        }
        Err(SyntaxError::Malformed { .. }) => {
            cur.failed(keyword_end, p.lexer.pos(), p.lexer.reach());
            Ok(Some((num, generation, start, Value::Other)))
        }
        Err(e) => Err(e),
    }
}

/// Where the header `N G` before the `obj` at `at` starts: back over white space, digits,
/// white space and digits, each run at least one byte (white space of any length, digits at most
/// `MAX_DIGITS`), preceded by the start of the file or a byte that is neither regular nor `/`,
/// and never before `floor`.
/// Also returns how many bytes it looked at, which the caller charges.
fn header_start(data: &[u8], at: usize, floor: usize) -> (Option<usize>, usize) {
    let mut i = at;
    let mut looked: usize = 0;
    // Steps back over at most `max` bytes for which `class` holds; `None` when there are none.
    let mut run = |i: &mut usize, max: usize, class: fn(u8) -> bool| -> Option<()> {
        let mut n = 0;
        while n < max && *i > floor {
            let b = data.get(i.saturating_sub(1)).copied()?;
            looked = looked.saturating_add(1);
            if !class(b) {
                break;
            }
            *i = i.saturating_sub(1);
            n = n.saturating_add(1);
        }
        (n > 0).then_some(())
    };
    // The byte before the number, when it is read, is charged too (S1.1).
    let mut before_read = false;
    let found = (|| {
        run(&mut i, MAX_SPACE, is_whitespace)?;
        run(&mut i, MAX_DIGITS, |b| b.is_ascii_digit())?;
        run(&mut i, MAX_SPACE, is_whitespace)?;
        run(&mut i, MAX_DIGITS, |b| b.is_ascii_digit())?;
        let before = i.checked_sub(1).and_then(|b| data.get(b)).copied();
        before_read = before.is_some();
        // A `/` before the number makes it part of a name (S1.4).
        if before.is_some_and(|b| is_regular(b) || b == b'/') {
            return None;
        }
        Some(i)
    })();
    (found, looked.saturating_add(usize::from(before_read)))
}

/// The value after a header, and a stream's body, which runs to the first `endstream` after
/// it (#571's rule with an unusable `/Length`, specs/core/rebuild.md item 4).
fn value(p: &mut Parser<'_, '_>, data: &[u8], cur: &mut Cursor) -> Result<Value, SyntaxError> {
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
        return Err(malformed(stream::NO_ENDSTREAM, at));
    }
    // The scan doesn't trust `/Length`: probing a direct length at a later offset can look over
    // the same bytes once per stream (S1.3), so the data runs to the first `endstream`.
    let length = || Ok(stream::Length::Unusable);
    match stream::read_body(&mut p.lexer, data, length) {
        Ok(_) => {}
        Err(SyntaxError::Malformed { what, .. }) if what == stream::NO_ENDSTREAM => {
            cur.no_endstream_from = Some(at);
            return Err(malformed(what, at));
        }
        Err(e) => return Err(e),
    }
    Ok(Value::Other)
}

/// The `trailer` dictionary whose keyword starts at `at`: `Some` with its `/Root` reference,
/// if any, when it parsed as a dictionary. Its `/Encrypt` keys are recorded in the cursor
/// (ADR 0021 point 3: until #568's design says which `/Encrypt` a rebuilt document uses).
fn trailer(
    data: &[u8],
    limits: &Limits,
    budget: &LexBudget,
    at: usize,
    keyword_end: usize,
    cur: &mut Cursor,
) -> Result<Option<Option<ObjRef>>, SyntaxError> {
    if at < cur.lexed {
        return Ok(None);
    }
    let before = at.checked_sub(1).and_then(|b| data.get(b)).copied();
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
        Ok(Some(Token::Keyword(b"trailer"))) => {}
        Ok(_) | Err(SyntaxError::Malformed { .. }) => return Ok(None),
        Err(e) => return Err(e),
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
        Err(SyntaxError::Malformed { .. }) => {
            cur.failed(keyword_end, p.lexer.pos(), p.lexer.reach());
            Ok(None)
        }
        Err(e) => Err(e),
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
/// definition the table kept (the last of its number) counts.
fn choose_root(entries: &[Entry], marks: &[Mark], roots: &Roots) -> Option<ObjRef> {
    let kept = |num: u32| {
        entries
            .binary_search_by_key(&num, Entry::num)
            .ok()
            .and_then(|i| entries.get(i))
    };
    // `marks` is in file order, so its offsets increase.
    let mark_at = |offset: u32| {
        marks
            .binary_search_by_key(&offset, |m| m.offset)
            .ok()
            .and_then(|i| marks.get(i))
    };
    let live = |m: &&Mark| kept(m.num).is_some_and(|e| e.offset() == m.offset);
    let as_ref = |m: &Mark| ObjRef {
        num: m.num,
        generation: m.generation,
    };
    roots
        .newest_first()
        .find(|r| {
            kept(r.num)
                .filter(|e| e.generation() == r.generation)
                .and_then(|e| mark_at(e.offset()))
                .is_some()
        })
        .or_else(|| {
            marks
                .iter()
                .rev()
                .filter(live)
                .find(|m| m.catalog)
                .map(as_ref)
        })
        .or_else(|| {
            marks
                .iter()
                .rev()
                .filter(live)
                .find(|m| m.pages && !m.typed)
                .map(as_ref)
        })
}
