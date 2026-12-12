//! Tokenizer and object parser. ISO 32000-2 §7.2 (lexical conventions), §7.3 (objects).

use crate::Limits;
use crate::error::SyntaxError;
use crate::file_bytes::FileSlice;
use crate::input::Input;
use crate::mem;
use crate::object::{Dict, ObjRef, Object};
use crate::recovery::Tolerance;

/// ISO 32000-2 §7.2.3, Table 1: white-space characters.
pub(crate) fn is_whitespace(b: u8) -> bool {
    matches!(b, 0x00 | 0x09 | 0x0A | 0x0C | 0x0D | 0x20)
}

/// ISO 32000-2 §7.2.3, Table 2: delimiter characters.
fn is_delimiter(b: u8) -> bool {
    matches!(
        b,
        b'(' | b')' | b'<' | b'>' | b'[' | b']' | b'{' | b'}' | b'/' | b'%'
    )
}

pub(crate) fn is_regular(b: u8) -> bool {
    !is_whitespace(b) && !is_delimiter(b)
}

/// What [`Lexer::skip_stream_eol`] found after the `stream` keyword (specs/core/streams.md
/// item 4).
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub(crate) enum StreamEol {
    /// CR LF or LF right after the keyword (§7.3.8.1).
    Marker,
    /// Another start the reader accepts where the reference engines agree (ADR 0025 point 5).
    Tolerated,
    /// No start the reader accepts.
    Missing,
}

/// Value of an ASCII octal digit; callers match `b'0'..=b'7'` first.
fn octal_value(b: u8) -> u16 {
    char::from(b)
        .to_digit(8)
        .and_then(|d| u16::try_from(d).ok())
        .unwrap_or_default()
}

fn hex_value(b: u8) -> Option<u8> {
    match b {
        b'0'..=b'9' | b'a'..=b'f' | b'A'..=b'F' => char::from(b)
            .to_digit(16)
            .and_then(|d| u8::try_from(d).ok()),
        _ => None,
    }
}

#[derive(Debug, Clone, PartialEq)]
pub(crate) enum Token {
    Integer(i64),
    Real(f64),
    Name(Vec<u8>),
    String(Vec<u8>),
    ArrayStart,
    ArrayEnd,
    DictStart,
    DictEnd,
    /// Any other run of regular characters (`obj`, `R`, `true`, `xref`, …).
    Keyword(Word),
}

/// The longest keyword a [`Word`] keeps the bytes of. Every keyword a reader compares
/// (`startxref`, `endstream`, …) is shorter.
const WORD_BYTES: usize = 16;

/// A keyword token: its length and, for a keyword of at most [`WORD_BYTES`] bytes, its bytes.
/// It owns nothing and borrows nothing, so a token never ties the lexer to a chunk of the file
/// (ADR 0045 task 4), and a long keyword costs no copy.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub(crate) struct Word {
    len: usize,
    head: [u8; WORD_BYTES],
}

impl Word {
    fn new(word: &[u8]) -> Self {
        let mut head = [0; WORD_BYTES];
        if let Some(to) = head.get_mut(..word.len()) {
            to.copy_from_slice(word);
        }
        Self {
            len: word.len(),
            head,
        }
    }

    /// Whether the keyword is exactly `kw`.
    pub(crate) fn is(&self, kw: &[u8]) -> bool {
        self.bytes() == Some(kw)
    }

    /// The keyword's bytes, or `None` for one longer than [`WORD_BYTES`].
    pub(crate) fn bytes(&self) -> Option<&[u8]> {
        self.head.get(..self.len)
    }
}

/// Where a scan's keyword search resumes after a value failed to parse (ADR 0040): a byte
/// offset into the parser's input and the rule that chose it. Only this module builds one, one
/// constructor per rule, at a point the lexer, the parser or the stream body rule saw, so a scan
/// has no way to resume at a point it computed itself.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub(crate) struct Resume {
    rule: ResumeRule,
    at: usize,
}

/// The rules of ADR 0040's invariant that the lexer and the parser apply.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub(crate) enum ResumeRule {
    /// Rule 1: the grammar rejected a keyword token; the point is its first byte.
    Keyword,
    /// Rule 2: the grammar rejected another token that lexed, or a number lexed in full is out
    /// of range; the point is the byte after the token's last byte.
    AfterToken,
    /// Rule 3: a token failed to lex; the point is the first byte it could not accept.
    Unaccepted,
    /// Rule 4: a reference whose parts read but don't fit; the point is the byte after its `R`.
    AfterReference,
    /// Rule 5: the input ends inside a value; the point is the end of the input.
    EndOfInput,
    /// Rule 6: a stream body failed (ISO 32000-2 §7.3.8); the point is the first byte after
    /// `stream` that the body rule did not accept (`stream::read_body_within`).
    StreamBody,
}

impl Resume {
    fn keyword(start: usize) -> Self {
        Self {
            rule: ResumeRule::Keyword,
            at: start,
        }
    }

    fn after_token(end: usize) -> Self {
        Self {
            rule: ResumeRule::AfterToken,
            at: end,
        }
    }

    fn unaccepted(at: usize) -> Self {
        Self {
            rule: ResumeRule::Unaccepted,
            at,
        }
    }

    fn after_reference(end: usize) -> Self {
        Self {
            rule: ResumeRule::AfterReference,
            at: end,
        }
    }

    fn end_of_input(len: usize) -> Self {
        Self {
            rule: ResumeRule::EndOfInput,
            at: len,
        }
    }

    /// Rule 6's point, built by the stream body rule only (`stream.rs`): this module doesn't
    /// read stream bodies.
    pub(crate) fn stream_body(at: usize) -> Self {
        Self {
            rule: ResumeRule::StreamBody,
            at,
        }
    }

    /// The byte offset where the search resumes (at most the input's length).
    pub(crate) fn at(self) -> usize {
        self.at
    }

    /// The rule that chose the point.
    #[cfg(test)]
    pub(crate) fn rule(self) -> ResumeRule {
        self.rule
    }
}

/// A failure of the lexer or the parser. `Malformed` is `SyntaxError::Malformed` with its
/// `Resume`: every malformed path of the lexer and the parser picks a rule to build one. Any
/// other error (a limit, the memory refusal) is `Stop`: nothing may go on after it. Callers
/// outside the scan convert it to `SyntaxError`, which drops the `Resume`. The type does not
/// stop a helper that returns `SyntaxError` from passing a `Malformed` through `?` as a `Stop`
/// (no helper does: they return limits only); a narrower error for them is #1126.
#[derive(Debug, Clone, PartialEq, Eq)]
pub(crate) enum ParseError {
    Malformed {
        what: &'static str,
        offset: usize,
        resume: Resume,
    },
    Stop(SyntaxError),
}

impl ParseError {
    /// Where a scan resumes, for a malformed value; `None` for a `Stop`.
    #[cfg(test)]
    pub(crate) fn resume(&self) -> Option<Resume> {
        match self {
            Self::Malformed { resume, .. } => Some(*resume),
            Self::Stop(_) => None,
        }
    }
}

fn fail(what: &'static str, offset: usize, resume: Resume) -> ParseError {
    ParseError::Malformed {
        what,
        offset,
        resume,
    }
}

impl From<SyntaxError> for ParseError {
    fn from(e: SyntaxError) -> Self {
        Self::Stop(e)
    }
}

impl From<ParseError> for SyntaxError {
    fn from(e: ParseError) -> Self {
        match e {
            ParseError::Malformed { what, offset, .. } => Self::Malformed { what, offset },
            ParseError::Stop(e) => e,
        }
    }
}

pub(crate) use crate::doc_state::LexBudget;

/// What [`Lexer::find_first_of_before`] answers.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub(crate) enum Search {
    /// A needle starts at this offset; the second value is its index.
    Found(usize, usize),
    /// No needle starts before the stop, which the position moved to.
    Stopped,
    /// No needle starts before the end of the input, all within the budget; the position is
    /// unchanged. (When the budget runs out first, the answer is the check's `Err`.)
    End,
}

pub(crate) struct Lexer<'a, 'b> {
    input: Input<'a>,
    /// The bytes of `input` from `run_start` that one borrow gave (a held chunk, or the whole
    /// slice): reads within them need no lookup in the chunk store.
    run: &'a [u8],
    run_start: usize,
    pos: usize,
    budget: &'b LexBudget,
    /// Decoded string and name bytes still allowed in the current parse (memory bound).
    string_room: usize,
    /// The last two whitespace-and-comment runs skipped, as `(from, to)`, newest first. The
    /// reference look-ahead rewinds over up to two such runs (before the generation and before
    /// `R`), so a later skip from the same position jumps to `to` instead of scanning the run
    /// again (#113: a long comment after `1 1` was scanned 3 times).
    skipped: [Option<(usize, usize)>; 2],
}

impl<'a, 'b> Lexer<'a, 'b> {
    pub(crate) fn new(
        input: Input<'a>,
        pos: usize,
        budget: &'b LexBudget,
        string_room: usize,
    ) -> Self {
        Self {
            input,
            run: &[],
            run_start: 0,
            pos,
            budget,
            string_room,
            skipped: [None, None],
        }
    }

    fn check(&self) -> Result<(), SyntaxError> {
        self.budget.check()
    }

    /// The job's lexing budget, which also keeps the kinds its parses noted (its tally).
    pub(crate) const fn budget(&self) -> &'b LexBudget {
        self.budget
    }

    /// Fails if the job's lexing budget is spent. `next_token` and `reference_tail`
    /// already check it before they return (#556), so this is for a caller that wants the check
    /// again before it answers.
    pub(crate) fn check_budget(&self) -> Result<(), SyntaxError> {
        self.check()
    }

    /// Fails once a string or name being decoded exceeds the remaining room for this parse.
    fn check_string(&self, out: &[u8]) -> Result<(), SyntaxError> {
        if out.len() > self.string_room {
            return Err(SyntaxError::LimitExceeded("string bytes in one object"));
        }
        self.check()
    }

    /// Charges a finished string or name to the room for this parse. The checks inside the
    /// decoding loops (`check_string`) bound memory: they stop a long token mid-scan, at most one
    /// byte past the room, and must stay. They run before each push, so they miss the last byte
    /// (a name's final byte, an odd hex string's implied 0); this final check makes the limit
    /// exact for every token: a total of exactly `max_string_bytes_per_parse` passes, one byte
    /// more fails (#113).
    fn take_string(&mut self, out: Vec<u8>) -> Result<Vec<u8>, SyntaxError> {
        if out.len() > self.string_room {
            return Err(SyntaxError::LimitExceeded("string bytes in one object"));
        }
        self.string_room = self.string_room.saturating_sub(out.len());
        Ok(out)
    }

    pub(crate) fn pos(&self) -> usize {
        self.pos
    }

    /// The input this lexer reads.
    pub(crate) fn input(&self) -> Input<'a> {
        self.input
    }

    fn peek(&mut self) -> Result<Option<u8>, SyntaxError> {
        self.byte_at(self.pos)
    }

    /// The byte at `at`: from the run held, or else from the input, whose run around `at`
    /// replaces it. `Ok(None)` past the end; `NeedData` when its chunk isn't held.
    fn byte_at(&mut self, at: usize) -> Result<Option<u8>, SyntaxError> {
        if let Some(b) = at.checked_sub(self.run_start).and_then(|i| self.run.get(i)) {
            return Ok(Some(*b));
        }
        let Some((start, run)) = self.input.held(at)? else {
            return Ok(None);
        };
        self.run_start = start;
        self.run = run;
        Ok(at.checked_sub(start).and_then(|i| run.get(i)).copied())
    }

    /// The bytes from `start` to the position: borrowed from the run held when it covers them,
    /// else read from the input (a charged copy across chunks).
    fn taken(&self, start: usize) -> Result<FileSlice<'a>, SyntaxError> {
        let within = start
            .checked_sub(self.run_start)
            .zip(self.pos.checked_sub(self.run_start))
            .and_then(|(from, to)| self.run.get(from..to));
        if let Some(run) = within {
            return Ok(FileSlice::Borrowed(run));
        }
        Ok(self
            .input
            .read(start..self.pos)?
            .unwrap_or(FileSlice::Borrowed(&[])))
    }

    /// Advances one byte. Callers only call this after `peek` returned `Some`, so `pos` stays
    /// `<= input.len()`, which can never overflow.
    fn bump(&mut self) {
        self.pos = self.pos.saturating_add(1);
        self.budget.charge_one();
    }

    /// ISO 32000-2 §7.2.4: comments run from `%` to the end of the line.
    fn skip_whitespace_and_comments(&mut self) -> Result<(), SyntaxError> {
        let from = self.pos;
        if let Some((_, end)) = self
            .skipped
            .iter()
            .flatten()
            .find(|(start, _)| *start == from)
        {
            // Already scanned (and charged) from here; the input doesn't change.
            self.pos = *end;
            return Ok(());
        }
        self.skip_run()?;
        let [newest, _] = self.skipped;
        self.skipped = [Some((from, self.pos)), newest];
        Ok(())
    }

    fn skip_run(&mut self) -> Result<(), SyntaxError> {
        while let Some(b) = self.peek()? {
            self.check()?;
            if is_whitespace(b) {
                self.bump();
            } else if b == b'%' {
                while let Some(c) = self.peek()? {
                    if c == b'\r' || c == b'\n' {
                        break;
                    }
                    self.bump();
                    self.check()?;
                }
            } else {
                break;
            }
        }
        Ok(())
    }

    /// Steps over a run of regular characters and returns it.
    fn regular_run(&mut self) -> Result<FileSlice<'a>, SyntaxError> {
        let start = self.pos;
        while self.peek()?.is_some_and(is_regular) {
            self.bump();
            self.check()?;
        }
        self.taken(start)
    }

    /// Steps over a run of regular characters if it is at most `max` bytes long. A longer run
    /// steps over `max` bytes and returns `None` if byte `max + 1` is also regular (the caller
    /// rewinds).
    fn short_regular_run(&mut self, max: usize) -> Result<Option<FileSlice<'a>>, SyntaxError> {
        let start = self.pos;
        let mut len: usize = 0;
        while self.peek()?.is_some_and(is_regular) {
            if len == max {
                return Ok(None);
            }
            len = len.saturating_add(1);
            self.bump();
            self.check()?;
        }
        self.taken(start).map(Some)
    }

    /// Moves to `pos` without charging the bytes in between: stream data is skipped, not lexed
    /// (specs/core/streams.md). Callers pass a position inside the data or its end.
    pub(crate) fn seek(&mut self, pos: usize) {
        self.pos = pos.min(self.input.len());
    }

    /// If the next token (after white space and comments) is exactly the keyword `kw`, steps
    /// over it and returns true. Otherwise returns false and moves back to where it started;
    /// the bytes looked at stay charged. At most `kw.len() + 1` bytes of a token are read, so a
    /// long token is not scanned (#113).
    pub(crate) fn eat_keyword(&mut self, kw: &[u8]) -> Result<bool, SyntaxError> {
        let save = self.pos;
        self.skip_whitespace_and_comments()?;
        if self.short_regular_run(kw.len())?.as_deref() == Some(kw) {
            self.check()?;
            return Ok(true);
        }
        self.pos = save;
        self.check()?;
        Ok(false)
    }

    /// ISO 32000-2 §7.3.8.1: after `stream`, an end-of-line marker (CRLF or LF) before the data.
    /// Read leniently exactly where the reference engines agree (ADR 0025 point 5;
    /// specs/core/streams.md item 4): the data starts after `SP*` followed by one of CR LF, LF,
    /// CR, a single HT or FF whose next byte is not in W, or, after at least one SP, a single VT
    /// whose next byte is not in W (W: HT, LF, VT, FF, CR, SP). Returns [`StreamEol::Marker`]
    /// for CR LF or LF with no space before it, the start §7.3.8.1 gives,
    /// [`StreamEol::Tolerated`] for any other start it steps over (a tolerance,
    /// `Tolerance::StreamDataStart`), and [`StreamEol::Missing`], having stepped over the spaces
    /// only, for anything else (the engines split there: the caller refuses it).
    pub(crate) fn skip_stream_eol(&mut self) -> Result<StreamEol, SyntaxError> {
        let mut spaces = false;
        while self.peek()? == Some(b' ') {
            self.bump();
            self.check()?;
            spaces = true;
        }
        let next_outside_w = !matches!(
            self.byte_at(self.pos.saturating_add(1))?,
            Some(b'\t' | b'\n' | 0x0B | 0x0C | b'\r' | b' ')
        );
        let lenient = |strict: bool| {
            if strict && !spaces {
                StreamEol::Marker
            } else {
                StreamEol::Tolerated
            }
        };
        let found = match self.peek()? {
            Some(b'\r') => {
                self.bump();
                let crlf = self.peek()? == Some(b'\n');
                if crlf {
                    self.bump();
                }
                lenient(crlf)
            }
            Some(b'\n') => {
                self.bump();
                lenient(true)
            }
            Some(b'\t' | 0x0C) if next_outside_w => {
                self.bump();
                lenient(false)
            }
            Some(0x0B) if spaces && next_outside_w => {
                self.bump();
                lenient(false)
            }
            _ => StreamEol::Missing,
        };
        self.check()?;
        Ok(found)
    }

    /// Whether the byte at the position is a regular character (§7.2.3), so that a keyword just
    /// read runs on into it (`endstreamendobj`). Looked at, not charged (as
    /// [`Self::skip_stream_eol`]'s look at the byte after a tab): it only feeds the recovery
    /// report. False at the end of the input.
    pub(crate) fn at_regular(&mut self) -> Result<bool, SyntaxError> {
        Ok(self.peek()?.is_some_and(is_regular))
    }

    /// Steps over white space and comments (§7.2.3, §7.2.4), each byte charged, and returns where
    /// the next token starts: what a `/Prev 0` at a header reaches (`xref::read_chain`, #1141).
    pub(crate) fn token_start(&mut self) -> Result<usize, SyntaxError> {
        self.skip_whitespace_and_comments()?;
        self.check()?;
        Ok(self.pos)
    }

    /// Steps over white space (Table 1), not comments: between stream data and `endstream`.
    pub(crate) fn skip_whitespace(&mut self) -> Result<(), SyntaxError> {
        while self.peek()?.is_some_and(is_whitespace) {
            self.bump();
            self.check()?;
        }
        self.check()
    }

    /// Steps over at most `max` bytes of white space (Table 1), each charged: the rebuild's
    /// check at a direct `/Length`'s end (`stream::read_body_within`).
    pub(crate) fn skip_whitespace_at_most(&mut self, max: usize) -> Result<(), SyntaxError> {
        let mut n: usize = 0;
        while n < max && self.peek()?.is_some_and(is_whitespace) {
            self.bump();
            n = n.saturating_add(1);
            self.check()?;
        }
        self.check()
    }

    /// The bytes that may still be charged before the budget check fails: the rebuild's
    /// look-back reads no more than this before it charges (specs/core/rebuild.md item 2).
    pub(crate) fn budget_left(&self) -> usize {
        self.budget.remaining()
    }

    /// Charges `n` bytes the caller read from the data without lexing them (the rebuild's
    /// look-back before `obj`, a stream length check's compare), then checks the budget.
    pub(crate) fn charge_read(&mut self, n: usize) -> Result<(), SyntaxError> {
        self.budget.charge(n);
        self.check()
    }

    /// If the input continues with the bytes `lit` (whatever follows them: `endstreamendobj`
    /// starts with `endstream`), steps over them and returns true; otherwise charges nothing and
    /// returns false. Only the bytes of `lit` are looked at.
    pub(crate) fn eat_literal(&mut self, lit: &[u8]) -> Result<bool, SyntaxError> {
        let there = match self.pos.checked_add(lit.len()) {
            Some(end) => self.input.read(self.pos..end)?,
            None => None,
        };
        if there.as_deref() != Some(lit) {
            return Ok(false);
        }
        self.budget.charge(lit.len());
        self.pos = self.pos.saturating_add(lit.len());
        self.check()?;
        Ok(true)
    }

    /// Searches forward for the bytes `needle`. Found: charges every byte up to the needle's
    /// end, moves there and returns where the needle starts. The search never reads past what
    /// the lexing budget has left: a needle that doesn't end within it fails with the budget's
    /// `LimitExceeded`, so a remaining budget of exactly the bytes up to the needle's end
    /// passes. Not found before the end of input (within the budget): charges the bytes
    /// searched and returns `None`, the position unchanged.
    pub(crate) fn find(&mut self, needle: &[u8]) -> Result<Option<usize>, SyntaxError> {
        if needle.is_empty() {
            return Ok(Some(self.pos));
        }
        Ok(self.find_first_of(&[needle])?.map(|(at, _)| at))
    }

    /// Searches forward, as [`Lexer::find`] does, for the first place where one of `needles`
    /// starts, and returns it with the needle's index (the first that matches there). Charged
    /// and bounded like `find`: every byte up to the needle's end, and a needle must end within
    /// what the lexing budget has left. Not found: the bytes searched are charged, the position
    /// is unchanged and the answer is `None`. Each position is compared with each needle, so
    /// the work is linear in the bytes searched (at most the needles' total length per byte).
    pub(crate) fn find_first_of(
        &mut self,
        needles: &[&[u8]],
    ) -> Result<Option<(usize, usize)>, SyntaxError> {
        Ok(match self.find_first_of_before(needles, usize::MAX)? {
            Search::Found(at, which) => Some((at, which)),
            Search::Stopped | Search::End => None,
        })
    }

    /// [`Lexer::find_first_of`] that tries no start at or past `stop`: when no needle starts
    /// before it and `stop` is before the end of what [`Lexer::find_first_of`] would search, the
    /// bytes from the position to `stop` are charged and checked, the position moves to `stop`
    /// and the answer is [`Search::Stopped`]. A needle that starts before `stop` may end after
    /// it. A search split at any stops charges, in all, what one search charges, and finds what
    /// it finds (the rebuild scan's batches, ADR 0052 Requirements on future callers point 1).
    pub(crate) fn find_first_of_before(
        &mut self,
        needles: &[&[u8]],
        stop: usize,
    ) -> Result<Search, SyntaxError> {
        let rest = self.input.len().saturating_sub(self.pos);
        let window = rest.min(self.budget.remaining());
        // `pos ≤ input.len()`, so the window's end is at most the input's length.
        let end = self.pos.saturating_add(window);
        let last = end.min(stop);
        let mut found = None;
        let mut at = self.pos;
        while found.is_none() && at < last {
            found = self.needle_at(at, end, needles)?.map(|which| (at, which));
            at = at.saturating_add(1);
        }
        if let Some((start, which)) = found {
            let len = needles.get(which).map_or(0, |n| n.len());
            let scanned = start.saturating_sub(self.pos).saturating_add(len);
            self.budget.charge(scanned);
            self.pos = self.pos.saturating_add(scanned);
            self.check()?;
            return Ok(Search::Found(start, which));
        }
        if stop < end {
            // Every start before `stop` was tried, all within the budget's window.
            self.budget.charge(stop.saturating_sub(self.pos));
            self.pos = stop.max(self.pos);
            self.check()?;
            return Ok(Search::Stopped);
        }
        if window < rest {
            // The budget ran out before the end of input: one byte past it is spent, so the
            // check fails.
            self.budget.charge(window.saturating_add(1));
        } else {
            self.budget.charge(window);
        }
        self.check()?;
        Ok(Search::End)
    }

    /// The index of the first of `needles` (non-empty) that starts at `at` and ends by `end`.
    /// Reads the bytes it compares only: the first byte, then a needle's rest only where its
    /// first byte matches.
    fn needle_at(
        &mut self,
        at: usize,
        end: usize,
        needles: &[&[u8]],
    ) -> Result<Option<usize>, SyntaxError> {
        let Some(first) = self.byte_at(at)? else {
            return Ok(None);
        };
        for (which, needle) in needles.iter().enumerate() {
            if needle.first() != Some(&first)
                || at.checked_add(needle.len()).is_none_or(|e| e > end)
            {
                continue;
            }
            let mut same = true;
            for (i, b) in needle.iter().enumerate().skip(1) {
                if self.byte_at(at.saturating_add(i))? != Some(*b) {
                    same = false;
                    break;
                }
            }
            if same {
                return Ok(Some(which));
            }
        }
        Ok(None)
    }

    /// The furthest position this lexer has lexed to: its position, or the end of a white-space
    /// and comment run a look-ahead skipped and rewound over (`skipped`), whichever is later. A
    /// look-ahead also rewinds over at most one short token after such a run, which this
    /// doesn't count.
    pub(crate) fn reach(&self) -> usize {
        self.skipped
            .iter()
            .flatten()
            .map(|(_, end)| *end)
            .fold(self.pos, usize::max)
    }

    /// After an integer: if `gen R` follows (ISO 32000-2 §7.3.10), consumes it and returns the
    /// generation token value. Allocation-free: never decodes strings during look-ahead.
    ///
    /// The look-ahead is bounded (#113): a generation token longer than
    /// `MAX_GENERATION_TOKEN` bytes, or a third token other than exactly `R`, is not a reference,
    /// and the scan stops there. So a long token after an integer is stepped over and classified
    /// once, as itself, rather than up to three times by the look-ahead of the integers before it.
    pub(crate) fn reference_tail(&mut self) -> Result<Option<i64>, SyntaxError> {
        let save = self.pos;
        self.skip_whitespace_and_comments()?;
        let at = self.pos;
        let generation = match self.short_regular_run(MAX_GENERATION_TOKEN)? {
            Some(word) => match classify_regular(&word, at) {
                Ok(Token::Integer(g)) => Some(g),
                _ => None,
            },
            None => None,
        };
        if let Some(g) = generation {
            self.skip_whitespace_and_comments()?;
            if self.short_regular_run(1)?.as_deref() == Some(b"R") {
                // `short_regular_run` checked the budget after the `R`, the last byte charged.
                return Ok(Some(g));
            }
        }
        self.pos = save;
        // The bytes stepped over and rewound were charged; their last one may be unchecked
        // (a whitespace run's last byte), so check before the integer is answered (#556).
        self.check()?;
        Ok(None)
    }

    /// Returns the next token, or `None` at end of input.
    pub(crate) fn next_token(&mut self) -> Result<Option<Token>, ParseError> {
        Ok(self.next_located()?.map(|(tok, _)| tok))
    }

    /// `next_token`, with the offset of the token's first byte (after white space and comments).
    fn next_located(&mut self) -> Result<Option<(Token, usize)>, ParseError> {
        self.skip_whitespace_and_comments()?;
        self.check()?;
        let start = self.pos;
        let Some(b) = self.peek()? else {
            return Ok(None);
        };
        let tok = match self.token(b, start) {
            Ok(tok) => tok,
            // A token that fails to lex may have charged a byte after its last check (`>x`,
            // `<z`): a spent budget is the answer then, not the malformed error (#556 R1.2).
            Err(e @ ParseError::Malformed { .. }) => {
                self.check()?;
                return Err(e);
            }
            Err(e) => return Err(e),
        };
        // Several tokens charge their last byte after their last check (`[`, `]`, `<<`, `>>`, a
        // name's final byte or `#xx`, a string's closing `)` or `>`), so check once more before
        // the token is returned: no token is answered with the budget spent (#556).
        self.check()?;
        Ok(Some((tok, start)))
    }

    /// Lexes the token that starts with `b` at `start` (the caller has skipped whitespace).
    fn token(&mut self, b: u8, start: usize) -> Result<Token, ParseError> {
        Ok(match b {
            b'[' => {
                self.bump();
                Token::ArrayStart
            }
            b']' => {
                self.bump();
                Token::ArrayEnd
            }
            b'<' => {
                self.bump();
                if self.peek()? == Some(b'<') {
                    self.bump();
                    Token::DictStart
                } else {
                    let s = self.hex_string()?;
                    Token::String(self.take_string(s)?)
                }
            }
            b'>' => {
                self.bump();
                if self.peek()? == Some(b'>') {
                    self.bump();
                    Token::DictEnd
                } else {
                    // Rule 3: the byte after `>` is the first the token could not accept.
                    return Err(fail("unexpected '>'", start, Resume::unaccepted(self.pos)));
                }
            }
            b'(' => {
                self.bump();
                let s = self.literal_string(start)?;
                Token::String(self.take_string(s)?)
            }
            b'/' => {
                self.bump();
                let n = self.name()?;
                Token::Name(self.take_string(n)?)
            }
            b')' | b'{' | b'}' => {
                // Rule 3: no token starts with this byte.
                return Err(fail(
                    "unexpected delimiter",
                    start,
                    Resume::unaccepted(start),
                ));
            }
            _ => {
                let word = self.regular_run()?;
                classify_regular(&word, start)?
            }
        })
    }

    /// ISO 32000-2 §7.3.5: `#xx` escapes in names.
    fn name(&mut self) -> Result<Vec<u8>, SyntaxError> {
        let mut out = Vec::new();
        while let Some(b) = self.peek()?.filter(|b| is_regular(*b)) {
            self.check_string(&out)?;
            self.bump();
            if b == b'#' {
                let hi = self.peek()?.and_then(hex_value);
                let lo = self
                    .byte_at(self.pos.saturating_add(1))?
                    .and_then(hex_value);
                if let (Some(hi), Some(lo)) = (hi, lo) {
                    self.bump();
                    self.bump();
                    // §7.3.5: a name holds no 0 byte; `#00` is read as one (a tolerance,
                    // specs/core/recovery.md).
                    if hi == 0 && lo == 0 {
                        self.budget.note(Tolerance::NameEscape);
                    }
                    mem::push(&mut out, hi << 4 | lo)?;
                    continue;
                }
                // §7.3.5: `#` introduces two hexadecimal digits; a stray one is kept as itself
                // (a tolerance, specs/core/recovery.md).
                self.budget.note(Tolerance::NameEscape);
            }
            mem::push(&mut out, b)?;
        }
        Ok(out)
    }

    /// ISO 32000-2 §7.3.4.3: hexadecimal strings. The opening `<` is consumed.
    fn hex_string(&mut self) -> Result<Vec<u8>, ParseError> {
        let start = self.pos;
        let mut out = Vec::new();
        let mut high: Option<u8> = None;
        loop {
            let at = self.pos;
            let Some(b) = self.peek()? else {
                return Err(fail(
                    "unterminated hexadecimal string",
                    start,
                    Resume::end_of_input(self.input.len()),
                ));
            };
            self.check_string(&out)?;
            self.bump();
            if b == b'>' {
                break;
            }
            if is_whitespace(b) {
                continue;
            }
            let Some(v) = hex_value(b) else {
                // Rule 3: the first byte that is neither a hex digit, white space nor `>`.
                return Err(fail(
                    "invalid hexadecimal string",
                    start,
                    Resume::unaccepted(at),
                ));
            };
            match high.take() {
                Some(h) => mem::push(&mut out, h << 4 | v)?,
                None => high = Some(v),
            }
        }
        // An odd final digit is followed by an implied 0.
        if let Some(h) = high {
            mem::push(&mut out, h << 4)?;
        }
        Ok(out)
    }

    /// ISO 32000-2 §7.3.4.2: literal strings. The opening `(` is consumed.
    fn literal_string(&mut self, start: usize) -> Result<Vec<u8>, ParseError> {
        let mut out = Vec::new();
        let mut depth: usize = 1;
        loop {
            let Some(b) = self.peek()? else {
                return Err(fail(
                    "unterminated literal string",
                    start,
                    Resume::end_of_input(self.input.len()),
                ));
            };
            self.check_string(&out)?;
            if !matches!(b, b'(' | b')' | b'\\' | b'\r') {
                self.plain_span(&mut out, b)?;
                continue;
            }
            self.bump();
            match b {
                b'(' => {
                    depth = depth.saturating_add(1);
                    mem::push(&mut out, b)?;
                }
                b')' => {
                    depth = depth.saturating_sub(1);
                    if depth == 0 {
                        break;
                    }
                    mem::push(&mut out, b)?;
                }
                b'\\' => self.escape(&mut out)?,
                // CR, the one byte left (plain bytes took the span above): an end-of-line marker
                // inside a string reads as a single LF.
                _ => {
                    if self.peek()? == Some(b'\n') {
                        self.bump();
                    }
                    mem::push(&mut out, b'\n')?;
                }
            }
        }
        Ok(out)
    }

    /// Takes the plain bytes of a literal string from the position (none of `(`, `)`, `\` and
    /// CR, each of which stands for itself) a span at a time (#1456: byte by byte, the budget's
    /// bookkeeping took nearly all of the time of a 16 MiB string). The caller has peeked a
    /// plain byte and run `check_string` on `out`.
    ///
    /// A span only fills the room `out` already has, so it allocates nothing: it is copied,
    /// stepped over and charged, with no failure point between. A plain byte that finds `out`
    /// full is taken as the byte loop takes it, charged and then pushed, so `out` grows only
    /// there, by the push's doubling, with that byte already charged when a growth is refused:
    /// every growth and its refusal are the byte loop's (S1.1 of PR #1458).
    ///
    /// The span ends where the byte loop's next check would first fail: with `out` holding `L`
    /// bytes and `U` bytes lexed, the check before span byte `j` sees `L + j` and `U + j`, so
    /// the span is at most `string_room + 1 - L` and `remaining + 1` bytes long, and the check
    /// after it fails at the same count as the byte loop's would, with the same error. It also
    /// ends at the run held and at [`PLAIN_SPAN`], so the cancel signal and the memory checkpoint
    /// still run at least once per `PLAIN_SPAN` bytes.
    fn plain_span(&mut self, out: &mut Vec<u8>, peeked: u8) -> Result<(), SyntaxError> {
        let max = self
            .string_room
            .saturating_add(1)
            .saturating_sub(out.len())
            .min(self.budget.remaining().saturating_add(1))
            .min(out.capacity().saturating_sub(out.len()))
            .min(PLAIN_SPAN);
        let from = self.pos.saturating_sub(self.run_start);
        let held = self.run.get(from..).unwrap_or_default();
        let held = held.get(..max).unwrap_or(held);
        let n = held
            .iter()
            .position(|b| matches!(b, b'(' | b')' | b'\\' | b'\r'))
            .unwrap_or(held.len());
        let span = held.get(..n).unwrap_or(held);
        if span.is_empty() {
            // `out` is full (or, not reached, since `peek` leaves the run holding the
            // position, the run is empty): the peeked byte as the byte loop takes it.
            self.bump();
            return mem::push(out, peeked);
        }
        mem::extend_from_slice(out, span)?;
        self.pos = self.pos.saturating_add(span.len());
        self.budget.charge(span.len());
        Ok(())
    }

    /// ISO 32000-2 §7.3.4.2, Table 3: escape sequences in literal strings.
    fn escape(&mut self, out: &mut Vec<u8>) -> Result<(), SyntaxError> {
        let Some(c) = self.peek()? else {
            return Ok(());
        };
        self.bump();
        match c {
            b'n' => mem::push(out, b'\n'),
            b'r' => mem::push(out, b'\r'),
            b't' => mem::push(out, b'\t'),
            b'b' => mem::push(out, 0x08),
            b'f' => mem::push(out, 0x0C),
            b'0'..=b'7' => {
                let mut v = octal_value(c);
                for _ in 0..2 {
                    match self.peek()? {
                        Some(d @ b'0'..=b'7') => {
                            self.bump();
                            // At most three octal digits: v ≤ 0o777, so this never saturates.
                            v = v.saturating_mul(8).saturating_add(octal_value(d));
                        }
                        _ => break,
                    }
                }
                // High-order overflow is ignored.
                mem::push(out, u8::try_from(v % 256).unwrap_or_default())
            }
            b'\r' => {
                // Backslash + EOL: line continuation.
                if self.peek()? == Some(b'\n') {
                    self.bump();
                }
                Ok(())
            }
            b'\n' => Ok(()),
            // `\(`, `\)`, `\\` and unknown escapes: the backslash is ignored.
            other => mem::push(out, other),
        }
    }
}

/// Longest span of plain literal-string bytes copied at once ([`Lexer::plain_span`], #1456):
/// the bytes lexed between two runs of the cancel signal and the memory checkpoint inside one
/// string.
const PLAIN_SPAN: usize = 64 * 1024;

/// Longest token read as a generation number in `num gen R` (#113). A generation is a
/// non-negative integer that fits `u16` (ISO 32000-2 §7.3.10, §7.5.4: at most 65 535), so 5 digits;
/// the bound leaves room for a sign and leading zeros as written by lenient producers.
const MAX_GENERATION_TOKEN: usize = 64;

/// ISO 32000-2 §7.3.3: numbers; anything else is a keyword.
/// A number out of range is rule 2 of ADR 0040: the search resumes after the whole run.
fn classify_regular(word: &[u8], offset: usize) -> Result<Token, ParseError> {
    let after = || Resume::after_token(offset.saturating_add(word.len()));
    let (negative, body) = match word.split_first() {
        Some((b'-', rest)) => (true, rest),
        Some((b'+', rest)) => (false, rest),
        _ => (false, word),
    };
    let dots = body.iter().filter(|b| **b == b'.').count();
    let digits = body.iter().filter(|b| b.is_ascii_digit()).count();
    let numeric = digits > 0 && dots <= 1 && digits.saturating_add(dots) == body.len();
    if !numeric {
        return Ok(Token::Keyword(Word::new(word)));
    }
    if dots == 0 {
        // Accumulate with the token's sign so that `i64::MIN` is representable.
        let mut v: i64 = 0;
        for d in body {
            let digit = i64::from(char::from(*d).to_digit(10).unwrap_or_default());
            v = v
                .checked_mul(10)
                .and_then(|v| {
                    if negative {
                        v.checked_sub(digit)
                    } else {
                        v.checked_add(digit)
                    }
                })
                .ok_or_else(|| fail("integer out of range", offset, after()))?;
        }
        return Ok(Token::Integer(v));
    }
    // Reals: the token is parsed in place, without a copy (a copy of a huge digit run was an
    // uncharged allocation the size of the token). It is `[+-]? digits? . digits?` with at least
    // one digit, which `f64::from_str` accepts as is ("5.", ".5", "+.5", "-3.").
    let v: f64 = std::str::from_utf8(word)
        .ok()
        .and_then(|text| text.parse().ok())
        .ok_or_else(|| fail("invalid real number", offset, after()))?;
    if !v.is_finite() {
        return Err(fail("real number out of range", offset, after()));
    }
    Ok(Token::Real(v))
}

/// Builds objects from tokens with bounded depth and a bounded number of produced objects.
pub(crate) struct Parser<'a, 'b> {
    pub(crate) lexer: Lexer<'a, 'b>,
    limits: &'b Limits,
    produced: usize,
}

impl<'a, 'b> Parser<'a, 'b> {
    pub(crate) fn new(
        input: impl Into<Input<'a>>,
        pos: usize,
        limits: &'b Limits,
        budget: &'b LexBudget,
    ) -> Self {
        Self {
            lexer: Lexer::new(input.into(), pos, budget, limits.max_string_bytes_per_parse),
            limits,
            produced: 0,
        }
    }

    /// Parses one object. A malformed one reports where a scan resumes (ADR 0040).
    pub(crate) fn parse_object(&mut self) -> Result<Object, ParseError> {
        let (tok, at, start) = self.next_in_container("unexpected end of file")?;
        self.object_from(tok, at, start, 0)
    }

    /// Rule 5 of ADR 0040: the input ended inside a value.
    fn ended(&self, what: &'static str, at: usize) -> ParseError {
        fail(what, at, Resume::end_of_input(self.lexer.input.len()))
    }

    /// Rule 2 of ADR 0040: the grammar rejected the token just lexed, which isn't a keyword;
    /// the lexer stands right after it.
    fn rejected(&self, what: &'static str, at: usize) -> ParseError {
        fail(what, at, Resume::after_token(self.lexer.pos()))
    }

    fn count(&mut self) -> Result<(), SyntaxError> {
        self.produced = self.produced.saturating_add(1);
        if self.produced > self.limits.max_objects_per_parse {
            return Err(SyntaxError::LimitExceeded("objects in one parse"));
        }
        self.lexer.budget.charge_object()
    }

    /// The next token, the offset before the white space that precedes it (`Malformed`'s
    /// offset) and its first byte. No token: `what`, at the end of the input.
    fn next_in_container(
        &mut self,
        what: &'static str,
    ) -> Result<(Token, usize, usize), ParseError> {
        let at = self.lexer.pos();
        let (tok, start) = self
            .lexer
            .next_located()?
            .ok_or_else(|| self.ended(what, at))?;
        Ok((tok, at, start))
    }

    /// The object that starts with `tok`, lexed at `start` (after the white space from `at`).
    fn object_from(
        &mut self,
        tok: Token,
        at: usize,
        start: usize,
        depth: usize,
    ) -> Result<Object, ParseError> {
        self.count()?;
        Ok(match tok {
            Token::Integer(i) => self.maybe_reference(i, at)?,
            Token::Real(r) => Object::Real(r),
            Token::Name(n) => Object::Name(n),
            Token::String(s) => Object::String(s),
            Token::ArrayStart => {
                let depth = self.deeper(depth)?;
                let mut items = Vec::new();
                loop {
                    let (tok, at, start) = self.next_in_container("unterminated array")?;
                    if tok == Token::ArrayEnd {
                        break;
                    }
                    let item = self.object_from(tok, at, start, depth)?;
                    mem::push(&mut items, item)?;
                }
                Object::Array(items)
            }
            Token::DictStart => {
                let depth = self.deeper(depth)?;
                let mut entries = Vec::new();
                loop {
                    let (tok, at, start) = self.next_in_container("unterminated dictionary")?;
                    let key = match tok {
                        Token::DictEnd => break,
                        Token::Name(k) => k,
                        Token::Keyword(_) => {
                            return Err(fail(
                                "dictionary key is not a name",
                                at,
                                Resume::keyword(start),
                            ));
                        }
                        _ => return Err(self.rejected("dictionary key is not a name", at)),
                    };
                    let (tok, at, start) = self.next_in_container("unterminated dictionary")?;
                    if tok == Token::DictEnd {
                        return Err(self.rejected("dictionary key without value", at));
                    }
                    let value = self.object_from(tok, at, start, depth)?;
                    mem::push(&mut entries, (key, value))?;
                }
                Object::Dict(Dict(entries))
            }
            Token::Keyword(w) if w.is(b"true") => Object::Bool(true),
            Token::Keyword(w) if w.is(b"false") => Object::Bool(false),
            Token::Keyword(w) if w.is(b"null") => Object::Null,
            Token::Keyword(_) => {
                return Err(fail("unexpected keyword", at, Resume::keyword(start)));
            }
            Token::ArrayEnd | Token::DictEnd => {
                return Err(self.rejected("unexpected container end", at));
            }
        })
    }

    fn deeper(&self, depth: usize) -> Result<usize, SyntaxError> {
        let next = depth.saturating_add(1);
        if next > self.limits.max_nesting_depth {
            return Err(SyntaxError::LimitExceeded("nesting depth"));
        }
        Ok(next)
    }

    /// ISO 32000-2 §7.3.10: `num gen R`.
    /// A reference whose parts don't fit is rule 4 of ADR 0040: the lexer stands after its `R`.
    fn maybe_reference(&mut self, num: i64, at: usize) -> Result<Object, ParseError> {
        let Some(generation) = self.lexer.reference_tail()? else {
            return Ok(Object::Integer(num));
        };
        match (u32::try_from(num), u16::try_from(generation)) {
            (Ok(num), Ok(generation)) => Ok(Object::Ref(ObjRef { num, generation })),
            _ => Err(fail(
                "invalid object reference",
                at,
                Resume::after_reference(self.lexer.pos()),
            )),
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::error::malformed;

    fn parse(src: &[u8]) -> Result<Object, SyntaxError> {
        let limits = Limits::default();
        let budget = LexBudget::new(src.len(), &limits);
        Parser::new(src, 0, &limits, &budget)
            .parse_object()
            .map_err(SyntaxError::from)
    }

    #[test]
    fn scalars() {
        assert_eq!(parse(b"  42 "), Ok(Object::Integer(42)));
        assert_eq!(parse(b"-17"), Ok(Object::Integer(-17)));
        assert_eq!(parse(b"+.5"), Ok(Object::Real(0.5)));
        assert_eq!(parse(b"-3."), Ok(Object::Real(-3.0)));
        assert_eq!(parse(b"true"), Ok(Object::Bool(true)));
        assert_eq!(parse(b"null"), Ok(Object::Null));
        assert_eq!(parse(b"/A#20B"), Ok(Object::Name(b"A B".to_vec())));
        assert_eq!(parse(b"/A#2"), Ok(Object::Name(b"A#2".to_vec())));
    }

    #[test]
    fn strings() {
        assert_eq!(
            parse(b"(a(b)c\\)\\101\\\r\nd\re)"),
            Ok(Object::String(b"a(b)c)Ad\ne".to_vec()))
        );
        assert_eq!(parse(b"(\\777)"), Ok(Object::String(vec![0xFF])));
        assert_eq!(
            parse(b"<48 65 6C6C6F7>"),
            Ok(Object::String(b"Hellop".to_vec()))
        );
        assert!(parse(b"(abc").is_err());
        assert!(parse(b"<4G>").is_err());
    }

    #[test]
    fn containers_and_references() {
        let o = parse(b"<< /Kids [1 0 R 2 0 R 3] /N 5 /M 0 >>");
        let Ok(Object::Dict(d)) = o else {
            panic!("expected dict, got {o:?}");
        };
        assert_eq!(
            d.get(b"Kids"),
            Some(&Object::Array(vec![
                Object::Ref(ObjRef {
                    num: 1,
                    generation: 0
                }),
                Object::Ref(ObjRef {
                    num: 2,
                    generation: 0
                }),
                Object::Integer(3),
            ]))
        );
        assert_eq!(d.get(b"N"), Some(&Object::Integer(5)));
        assert_eq!(d.get(b"M"), Some(&Object::Integer(0)));
        // `5 0 >>` is an integer pair, not a reference, and `0` is not a valid key.
        assert!(parse(b"<< /N 5 0 >>").is_err());
    }

    #[test]
    fn hostile_numbers_and_structure() {
        assert!(matches!(
            parse(b"99999999999999999999"),
            Err(SyntaxError::Malformed { .. })
        ));
        assert!(parse(b"-1 0 R").is_err());
        assert!(parse(b"1 70000 R").is_err());
        assert!(parse(b"<< 1 2 >>").is_err());
        assert!(parse(b"<< /A >>").is_err());
        assert!(parse(b"]").is_err());
        assert!(parse(b"obj").is_err());
        assert!(parse(b"").is_err());
        let deep = vec![b'['; 100_000];
        assert_eq!(
            parse(&deep),
            Err(SyntaxError::LimitExceeded("nesting depth"))
        );
    }

    /// Issue #77: integers span exactly `i64::MIN..=i64::MAX`; one past either end is malformed.
    #[test]
    fn integer_range_boundaries() {
        assert_eq!(parse(b"9223372036854775807"), Ok(Object::Integer(i64::MAX)));
        assert_eq!(
            parse(b"+9223372036854775807"),
            Ok(Object::Integer(i64::MAX))
        );
        assert_eq!(
            parse(b"-9223372036854775808"),
            Ok(Object::Integer(i64::MIN))
        );
        assert_eq!(parse(b"-0"), Ok(Object::Integer(0)));
        assert_eq!(parse(b"007"), Ok(Object::Integer(7)));
        for past in [&b"9223372036854775808"[..], b"-9223372036854775809"] {
            assert!(
                matches!(parse(past), Err(SyntaxError::Malformed { .. })),
                "{past:?}"
            );
        }
    }

    /// Issue #77: reals are parsed in place (no copy of the token). Every accepted shape still
    /// parses to the same value, and a very long real is read correctly.
    #[test]
    fn reals_parse_in_place() {
        let cases: &[(&[u8], f64)] = &[
            (b"5.", 5.0),
            (b".5", 0.5),
            (b"-.5", -0.5),
            (b"+.5", 0.5),
            (b"-3.", -3.0),
            (b"+3.25", 3.25),
            (b"0.0", 0.0),
            (b"-0.", -0.0),
            (b"123.456", 123.456),
        ];
        for (src, want) in cases {
            assert_eq!(parse(src), Ok(Object::Real(*want)), "{src:?}");
        }
        assert_eq!(
            parse(b"-0.").map(|o| matches!(o, Object::Real(r) if r.is_sign_negative())),
            Ok(true)
        );
        // 1 MB of digits: 1.000…0001 rounds to 1.0, 0.000…1 underflows to 0.0.
        let mut long = b"1.".to_vec();
        long.extend(std::iter::repeat_n(b'0', 1_000_000));
        long.push(b'1');
        assert_eq!(parse(&long), Ok(Object::Real(1.0)));
        let mut tiny = b"-.".to_vec();
        tiny.extend(std::iter::repeat_n(b'0', 1_000_000));
        tiny.push(b'7');
        assert_eq!(parse(&tiny), Ok(Object::Real(-0.0)));
        // A huge integer part overflows f64: out of range, not infinity.
        let mut huge = vec![b'9'; 400];
        huge.push(b'.');
        assert!(matches!(parse(&huge), Err(SyntaxError::Malformed { .. })));
        // Not numbers: keywords, so a lone object is malformed.
        for src in [&b"."[..], b"-.", b"1.2.3", b"+-1", b"1e5", b"inf", b"NaN"] {
            assert!(parse(src).is_err(), "{src:?}");
        }
    }

    /// Octal escapes take at most three digits; high-order overflow is ignored (§7.3.4.2).
    #[test]
    fn octal_escape_bounds() {
        assert_eq!(parse(b"(\\0)"), Ok(Object::String(vec![0])));
        assert_eq!(parse(b"(\\7)"), Ok(Object::String(vec![7])));
        assert_eq!(parse(b"(\\377)"), Ok(Object::String(vec![0xFF])));
        assert_eq!(parse(b"(\\400)"), Ok(Object::String(vec![0])));
        assert_eq!(parse(b"(\\1234)"), Ok(Object::String(b"S4".to_vec())));
        assert_eq!(parse(b"(\\18)"), Ok(Object::String(vec![1, b'8'])));
        assert_eq!(
            parse(b"<0a1B fF>"),
            Ok(Object::String(vec![0x0A, 0x1B, 0xFF]))
        );
    }

    #[test]
    fn object_budget() {
        let limits = Limits {
            max_objects_per_parse: 3,
            ..Limits::default()
        };
        let budget = LexBudget::new(7, &limits);
        let r = Parser::new(b"[1 2 3]", 0, &limits, &budget)
            .parse_object()
            .map_err(SyntaxError::from);
        assert_eq!(r, Err(SyntaxError::LimitExceeded("objects in one parse")));
    }

    #[test]
    fn objects_per_document_are_bounded_across_parses() {
        let limits = Limits {
            max_objects_per_job: 5,
            ..Limits::default()
        };
        let budget = LexBudget::new(16, &limits);
        assert!(
            Parser::new(b"[1 2]", 0, &limits, &budget)
                .parse_object()
                .map_err(SyntaxError::from)
                .is_ok()
        );
        let r = Parser::new(b"[1 2]", 0, &limits, &budget)
            .parse_object()
            .map_err(SyntaxError::from);
        assert_eq!(r, Err(SyntaxError::LimitExceeded("objects per job")));
    }

    #[test]
    fn string_bytes_per_parse_are_bounded() {
        let limits = Limits {
            max_string_bytes_per_parse: 8,
            ..Limits::default()
        };
        let src = b"[(abcd) <61626364> (e)]";
        let budget = LexBudget::new(src.len(), &limits);
        let r = Parser::new(src, 0, &limits, &budget)
            .parse_object()
            .map_err(SyntaxError::from);
        assert_eq!(
            r,
            Err(SyntaxError::LimitExceeded("string bytes in one object"))
        );
        let budget = LexBudget::new(src.len(), &limits);
        let r = Parser::new(b"[(abcd) <61626364>]", 0, &limits, &budget)
            .parse_object()
            .map_err(SyntaxError::from);
        assert!(r.is_ok());
        let budget = LexBudget::new(src.len(), &limits);
        let r = Parser::new(b"[/abcdef (abc)]", 0, &limits, &budget)
            .parse_object()
            .map_err(SyntaxError::from);
        assert_eq!(
            r,
            Err(SyntaxError::LimitExceeded("string bytes in one object"))
        );
    }

    fn parse_with_room(src: &[u8], room: usize) -> Result<Object, SyntaxError> {
        let limits = Limits {
            max_string_bytes_per_parse: room,
            ..Limits::default()
        };
        let budget = LexBudget::new(src.len(), &limits);
        Parser::new(src, 0, &limits, &budget)
            .parse_object()
            .map_err(SyntaxError::from)
    }

    const STRING_LIMIT: Result<Object, SyntaxError> =
        Err(SyntaxError::LimitExceeded("string bytes in one object"));

    /// Issue #113: every token kind decodes exactly up to the room. At the limit the object
    /// parses with the right bytes; one decoded byte more is the limit error.
    #[test]
    fn string_room_is_exact_for_every_token_kind() {
        let name = |b: &[u8]| Ok(Object::Name(b.to_vec()));
        let string = |b: &[u8]| Ok(Object::String(b.to_vec()));
        // (at the limit, its result, one decoded byte past the limit)
        type Case<'a> = (&'a [u8], Result<Object, SyntaxError>, &'a [u8]);
        let cases: &[Case<'_>] = &[
            // Names, including `#xx` escapes (one decoded byte per escape).
            (b"/abcd", name(b"abcd"), b"/abcde"),
            (b"/a#62c#64", name(b"abcd"), b"/a#62c#64e"),
            (b"/abc#64", name(b"abcd"), b"/abc#64#65"),
            // Hex strings, even and odd (the odd one's last byte is the implied 0).
            (b"<61626364>", string(b"abcd"), b"<6162636465>"),
            (b"<6162636>", string(b"abc`"), b"<616263646>"),
            (b"<61 62 63 6 >", string(b"abc`"), b"<61 62 63 64 6 >"),
            // Literal strings, with an escape last and an end-of-line pair last.
            (b"(abcd)", string(b"abcd"), b"(abcde)"),
            (b"(abc\\\\)", string(b"abc\\"), b"(abcd\\\\)"),
            (b"(abc\r\n)", string(b"abc\n"), b"(abcd\r\n)"),
        ];
        for (at, want, past) in cases {
            assert_eq!(&parse_with_room(at, 4), want, "{}", at.escape_ascii());
            assert_eq!(
                parse_with_room(past, 4),
                STRING_LIMIT,
                "{}",
                past.escape_ascii()
            );
        }
        // An empty token fits a zero room; a 1-byte one does not.
        assert_eq!(parse_with_room(b"/", 0), name(b""));
        assert_eq!(parse_with_room(b"<>", 0), string(b""));
        assert_eq!(parse_with_room(b"()", 0), string(b""));
        for past in [&b"/a"[..], b"<4>", b"<41>", b"(a)"] {
            assert_eq!(parse_with_room(past, 0), STRING_LIMIT, "{past:?}");
        }
    }

    /// Issue #113 review: the in-loop checks stop a long token mid-scan (the memory bound), so
    /// an over-long string, name or hex string fails with the limit error after a few bytes,
    /// never reaching the unterminated end or decoding the whole token.
    #[test]
    fn string_room_stops_the_scan_early() {
        let tail = 100_000;
        let cases: [Vec<u8>; 3] = [
            [&b"(abcde"[..], &vec![b'x'; tail]].concat(),
            [&b"/abcde"[..], &vec![b'x'; tail]].concat(),
            [&b"<6162636465"[..], &b"61".repeat(tail)].concat(),
        ];
        for src in cases {
            let limits = Limits {
                max_string_bytes_per_parse: 4,
                ..Limits::default()
            };
            let budget = LexBudget::new(src.len(), &limits);
            let r = Parser::new(&src, 0, &limits, &budget)
                .parse_object()
                .map_err(SyntaxError::from);
            assert_eq!(r, STRING_LIMIT, "{:?}", src.get(..6));
            let used = budget.used();
            assert!(used <= 16, "{:?}: lexed {used} bytes", src.get(..6));
        }
    }

    /// Issue #113: the room is shared by every token of one object, so once it is used up, each
    /// further 1-byte name or odd hex string is refused (they used to add a byte each).
    #[test]
    fn string_room_is_shared_and_exact_across_tokens() {
        for (unit, decoded) in [(&b"/a "[..], &b"a"[..]), (b"<4> ", b"@"), (b"(a) ", b"a")] {
            let src = |n: usize| {
                let mut s = b"[".to_vec();
                for _ in 0..n {
                    s.extend_from_slice(unit);
                }
                s.push(b']');
                s
            };
            let r = parse_with_room(&src(18), 18);
            let Ok(Object::Array(items)) = r else {
                panic!("{unit:?}: expected an array, got {r:?}");
            };
            assert_eq!(items.len(), 18, "{unit:?}");
            assert!(
                items.iter().all(|o| match o {
                    Object::Name(b) | Object::String(b) => b == decoded,
                    _ => false,
                }),
                "{unit:?}"
            );
            assert_eq!(parse_with_room(&src(19), 18), STRING_LIMIT, "{unit:?}");
            assert_eq!(parse_with_room(&src(1000), 18), STRING_LIMIT, "{unit:?}");
        }
    }

    /// Issue #113: the reference look-ahead steps over a long token after an integer only up to
    /// its bound, so the token is lexed once (as itself), not three times.
    #[test]
    fn reference_look_ahead_is_bounded() {
        // An integer, a real and a keyword, each 100 001 bytes long.
        for (lead, fill) in [(b'0', b'0'), (b'.', b'1'), (b'x', b'x')] {
            let mut src = b"[1 1 ".to_vec();
            src.push(lead);
            src.extend(std::iter::repeat_n(fill, 100_000));
            src.push(b']');
            let long = char::from(lead);
            let limits = Limits::default();
            let budget = LexBudget::new(src.len(), &limits);
            let r = Parser::new(&src, 0, &limits, &budget)
                .parse_object()
                .map_err(SyntaxError::from);
            assert_eq!(r.is_ok(), lead != b'x', "{long:?}: {r:?}");
            let used = budget.used();
            // One pass over the input, plus the second `1`'s look-ahead into the long token (it
            // steps over `MAX` bytes and peeks at one more; the first `1`'s look-ahead reads the
            // second `1` as the generation and stops after 1 byte of the `R` candidate) and
            // 1-byte re-reads.
            // Measured: `MAX + 2` (`MAX + 1` for the keyword).
            let slack = MAX_GENERATION_TOKEN.saturating_add(4);
            assert!(
                used <= src.len().saturating_add(slack),
                "{long:?}: lexed {used} bytes of {}",
                src.len()
            );
        }
    }

    /// Issue #113 review: the look-ahead rewinds over whitespace and comments too, so a long run
    /// of either after an integer was scanned up to 3 times. Each run is now scanned once, also
    /// when one look-ahead crosses two long runs, and references across them still resolve.
    #[test]
    fn whitespace_and_comments_are_scanned_once() {
        let ws = vec![b' '; 100_000];
        let mut comment = b"%".to_vec();
        comment.extend(vec![b'c'; 100_000]);
        comment.push(b'\n');
        let cases: [(Vec<u8>, Object); 2] = [
            (
                [&b"[1"[..], &ws, b"1", &comment, b"1", &ws, b"]"].concat(),
                Object::Array(vec![Object::Integer(1); 3]),
            ),
            (
                [&b"[7"[..], &ws, b"3", &comment, b"R]"].concat(),
                Object::Array(vec![Object::Ref(ObjRef {
                    num: 7,
                    generation: 3,
                })]),
            ),
        ];
        for (src, want) in cases {
            let limits = Limits::default();
            let budget = LexBudget::new(src.len(), &limits);
            let r = Parser::new(&src, 0, &limits, &budget)
                .parse_object()
                .map_err(SyntaxError::from);
            assert_eq!(r, Ok(want));
            let used = budget.used();
            // Only the 1-byte tokens between the runs are re-read.
            assert!(
                used <= src.len().saturating_add(8),
                "lexed {used} bytes of {}",
                src.len()
            );
        }
    }

    /// Issue #113: a generation token of up to `MAX_GENERATION_TOKEN` bytes still makes a
    /// reference; one byte longer does not (in an array, so `R` is then an unexpected keyword; the
    /// other positions are in `boundary_tests::long_generation_token_in_every_position`, #556).
    #[test]
    fn generation_token_length_boundary() {
        let src = |gen_len: usize| {
            let mut s = b"[7 ".to_vec();
            s.extend(std::iter::repeat_n(b'0', gen_len.saturating_sub(1)));
            s.extend(b"3 R]");
            s
        };
        let r7_3 = Object::Ref(ObjRef {
            num: 7,
            generation: 3,
        });
        assert_eq!(MAX_GENERATION_TOKEN, 64);
        assert_eq!(parse(&src(1)), Ok(Object::Array(vec![r7_3.clone()])));
        assert_eq!(parse(&src(64)), Ok(Object::Array(vec![r7_3])));
        // `7`, a 65-byte integer, then a stray `R` (the parser reports the offset where it
        // started reading the token, before the space: 3 + 65).
        assert_eq!(parse(&src(65)), Err(malformed("unexpected keyword", 68)));
        // A signed generation still reads as before, and `R` must stand alone.
        assert_eq!(
            parse(b"[7 +3 R]"),
            Ok(Object::Array(vec![Object::Ref(ObjRef {
                num: 7,
                generation: 3
            })]))
        );
        assert_eq!(parse(b"[7 3 Rx]"), Err(malformed("unexpected keyword", 4)));
        assert_eq!(
            parse(b"[7 3]"),
            Ok(Object::Array(vec![Object::Integer(7), Object::Integer(3)]))
        );
        assert_eq!(
            parse(b"[7 3 /R]"),
            Ok(Object::Array(vec![
                Object::Integer(7),
                Object::Integer(3),
                Object::Name(b"R".to_vec())
            ]))
        );
    }

    #[test]
    fn lexing_fails_mid_scan_once_the_budget_is_spent() {
        let limits = Limits {
            lex_budget_factor: 0,
            lex_budget_slack: 10,
            ..Limits::default()
        };
        let mut src = b"(".to_vec();
        src.extend(vec![b'x'; 1000]);
        src.push(b')');
        let budget = LexBudget::new(src.len(), &limits);
        let r = Parser::new(&src, 0, &limits, &budget)
            .parse_object()
            .map_err(SyntaxError::from);
        assert_eq!(r, Err(SyntaxError::LimitExceeded("bytes lexed per job")));
        // Charged per byte: the scan stopped right after the budget, not at the end.
        assert!(budget.used() <= 12);
    }

    #[test]
    fn reference_look_ahead_does_not_decode_strings() {
        let limits = Limits {
            max_string_bytes_per_parse: 4,
            ..Limits::default()
        };
        // `1 (abcd)`: the look-ahead after `1` must not count the string twice.
        let src = b"[1 (abcd)]";
        let budget = LexBudget::new(src.len(), &limits);
        let r = Parser::new(src, 0, &limits, &budget)
            .parse_object()
            .map_err(SyntaxError::from);
        assert_eq!(
            r,
            Ok(Object::Array(vec![
                Object::Integer(1),
                Object::String(b"abcd".to_vec())
            ]))
        );
    }
}
