# Stream filters: the decode pipeline

Area: syntax
ISO 32000-2 clauses: §7.3.8.2 (`/Filter`, `/DecodeParms`, `/F`; Table 5), §7.4.1 (standard
filters, Table 6), §7.4.2 (ASCIIHexDecode), §7.4.3 (ASCII85Decode), §7.4.4.2 (LZWDecode),
§7.4.4.3 and Table 8 (LZWDecode and FlateDecode parameters), §7.4.4.4 (predictors), §7.4.5
(RunLengthDecode), §8.9.7 (the inline-image abbreviations, Table 92)
Journeys: none directly (no UI); every journey that shows page content needs it (content
streams, fonts and images are filtered)
Status: implemented (parts 1 to 3 of 3: issues #572, #573 and #574; fuzz parts #986, #996, #1005);
ASCIIHexDecode's missing `>` is #985 (part 1 of 3); ASCII85Decode's lenient readings are #1323,
RunLengthDecode's, the abbreviated names' and `/DecodeParms`' #1324; LZWDecode's were measured
in #997 (part 1 of 3: none admitted), the predictors' are #1336 and Table 8's entries' #1337;
FlateDecode's were measured in #1006 (part 1 of 2: none admitted), and the refusal of a wrong
Adler-32 is #1356 (part 2 of 2)

## Behavior
Issue #572 (PLAN.md §8, M1 "all filters"). Before it, `crates/jpdf-filters` was an empty crate
root. A stream's raw bytes come from `XrefDocument::stream_data` (specs/core/streams.md); this
crate decodes them. Nothing on the open path or in `jpdf-cli` calls it yet.

1. **The chain** (`jpdf_filters::chain(&Dict) -> Result<Chain, FilterError>`). Reads the stream
   dictionary through `Dict::get`, which reads a null as no entry (§7.3.7). So a repeated key
   reads as the dictionary rebuilt from `Dict::get`'s answer (P22): its last entry, so
   `/F /x /F null` has no `/F`, as `/F null` has none, and `/F null /F /x` has `/F /x` (#976;
   before it, the first entry, which read the two the other way):
   - `/F` present (the data is in an external file, §7.3.8.2): `Unsupported`. jpdf never opens
     another file (CONSTITUTION 7).
   - `/Filter` absent or null: no filter. A name: one filter. An array: its names in order, the
     first decoding first; an empty array is no filter. More than `MAX_FILTERS` (16) names:
     `LimitExceeded("filters per stream")`. A reference, as the value or as an array element:
     `Unsupported("indirect /Filter")`. Any other value or element (a string, a number, null
     inside the array): `Malformed`. A name that is not one of Table 6's ten full names
     (case-sensitive): `Malformed("unknown filter name")`. Table 92's abbreviations (`AHx`,
     `Fl`, ...) are valid only in inline images, so a stream that uses one names an unknown
     filter. `Crypt` anywhere but first (§7.4.10): `Malformed`, as soon as it is read.
   - `/DecodeParms` is read only when the chain has a filter. Absent or null: every filter has
     its defaults. A dictionary: the only filter's parameters; with two or more filters,
     `Malformed`. An array, only when `/Filter` is an array: one entry per filter, each a
     dictionary or null; another length is `Malformed`, and so is an array after a `/Filter`
     name (Table 5: a single filter takes its dictionary itself). A reference, as the value or
     as an element: `Unsupported("indirect /DecodeParms")`. Any other value or element:
     `Malformed`.
   - The chain is a fixed array of `MAX_FILTERS` stages (filter and parameter dictionary,
     borrowed from the dictionary): reading it allocates nothing.
2. **The pipeline** (`jpdf_filters::decode(&Chain, raw, &Limits, &DecodeBudget, &dyn
   Inflate) -> Result<Decoded, FilterError>`). Runs the stages in order:
   - ASCIIHexDecode, ASCII85Decode, RunLengthDecode, LZWDecode and FlateDecode are decoded
     (item 3), FlateDecode by the `Inflate` the caller passes in. LZWDecode's and FlateDecode's
     parameters are read (item 4) before the stage runs, and the predictor, if any, runs as a
     step of the same stage (item 4).
   - The first image filter (CCITTFaxDecode, JBIG2Decode, DCTDecode, JPXDecode) stops the
     pipeline. `Decoded::rest` holds it and every stage after it, with their parameters, and
     `Decoded::data` holds the bytes decoded so far: M2 decodes them with the image's own
     dictionary (#447 to #450).
   - Crypt is `Unsupported` until the security handler's crypt filters (#581).
   - With no stage run (an empty chain, or an image filter first), `data` borrows the raw bytes
     and nothing is charged.
   - Each decoding stage but FlateDecode (item 3) runs its decoder twice over its input with
     the same code: a counting pass that keeps no output and stops as soon as the count would
     pass the stage's cap, then a filling pass into a buffer allocated at exactly the counted
     length. In between, the count is charged to the document's budget, then the buffer is
     allocated through `jpdf-mem`. The previous stage's buffer is dropped once the new one is
     written.
3. **The decoders.** Each follows its clause exactly; what follows its end-of-data marker is not
   read. Every deviation is `Malformed` with the offset in the stage's input, except
   (Consensus behavior) ASCIIHexDecode's missing `>` below, the one admitted tolerance, and two
   FlateDecode readings with no kind: a wrong Adler-32, which the engines don't agree on and
   #1356 will refuse, and a distance past the window the zlib header declares, which both
   engines read alike (#1358).
   - **ASCIIHexDecode** (§7.4.2): pairs of hexadecimal digits (`0`–`9`, `a`–`f`, `A`–`F`), white
     space (Table 1: NUL, HT, LF, FF, CR, SP) ignored anywhere, `>` ends the data. An odd final
     digit is followed by an implied `0` (`4>` gives 0x40). `Malformed`: any other byte (VT,
     0x0B, included). No `>`: the input is read to its end, noting `FilterEodMissing` in
     `Decoded::tolerances`, when it ends after a whole number of pairs, holds no NUL (qpdf
     refuses a NUL anywhere, mutool skips it), and no stage of the chain has a parameter
     dictionary (qpdf decodes no chain whose ASCIIHexDecode stage has one, even `<< >>`; a
     null `/DecodeParms` or entry is none); otherwise `Malformed("ASCIIHexDecode: no > at the
     end")` at the input's length. An empty input is an empty output, noted.
   - **ASCII85Decode** (§7.4.3): five characters `!` (0) to `u` (84) give four bytes, base 85
     with the first character most significant; `z` in place of a whole group gives four zero
     bytes; white space ignored; `~>` ends the data. A final partial group of n characters (2 to
     4) is padded with `u` and gives its first n − 1 bytes. `Malformed`: any other byte, `z`
     inside a group, a group or padded final group above
     2³² − 1, a final group of one character, `~` not followed at once by `>`, or no `~>`. A
     leading `<~` is refused by these rules: `<` is a base-85 digit, so `<~5l~>` is "~ not
     followed by >" at offset 1.
   - **RunLengthDecode** (§7.4.5): a length byte L; for L in 0–127 the next L + 1 bytes are
     copied; for L in 129–255 the next byte is repeated 257 − L times; L = 128 ends the data.
   `Malformed`: a run cut short by the end of the input, or no 128.
   - **LZWDecode** (§7.4.4.2): codes packed high-order bit first. 256 clears the table, 257
     ends the data (what follows is not read), 0 to 255 are single bytes, and entries from 258
     on are added as the data is read: each code read after another (since the start or a
     clear) adds the previous code's string followed by the first byte of this code's string.
     A code below the next free entry outputs its string; the code equal to it (the "KwKwK"
     case) outputs the previous code's string plus that string's first byte. Codes are 9 bits
     wide, 10 from the code after entry 511 is created, 11 after 1023 and 12 after 2047, never
     more; `/EarlyChange 1` (the default) makes each change one code earlier. The decoder
     creates an entry one code after the encoder does, so it reads 10-bit codes once it holds
     511 entries with `/EarlyChange 1` and 512 with 0 (`lzw::width`). `Malformed` (offset: the
     byte holding the code's first bit, or the input's length for a missing 257): a code past
     the table (above the next free entry, or equal to it with no code before it since the
     start or a clear), a code that would add an entry to a full table (entry 4095 is the
     last) instead of a 256, or no 257 before the input ends, a last code cut short included.
   - **FlateDecode** (§7.4.4): the input is a zlib stream (RFC 1950 framing, §7.4.4.1), decoded
     by the caller's `jpdf_traits::Inflate` with `FlateFormat::Zlib` and the stage's cap as
     `DecodeLimits::max_output_bytes` (P2, P3: this crate never names a backend; the engine and
     jpdf-cli will pass `jpdf_backends::MinizFlate`). The stage calls it once, with no counting
     pass of its own: the backend allocates its output through `jpdf-mem`, never past the cap
     (`Inflate`'s contract; the miniz adapter counts the output itself when it passes its first
     buffer, specs/core/backend-flate.md). Then the output's length is charged to the budget (item 5): the
     budget counts bytes produced, and the miniz adapter's first buffer is 4 KiB whatever the
     output, so charging the capacity would charge 4 KiB for a 5-byte stream. A buffer whose
     capacity passes the cap is refused with the cap's limit (Limits), charged its length within
     the cap (Limits, Per document). The backend's results:
     - `DecodeStatus::Complete`: the output.
     - `DecodeStatus::Truncated` (bytes decoded, then the input ended before the final block or
       the Adler-32 trailer) and `BackendError::Truncated` (nothing decodable: an empty stream,
       a zlib header alone): `Malformed("FlateDecode: data ends before the end of the stream")`
       at the input's length, whatever was decoded (Consensus behavior).
     - `BackendError::Malformed`: `Malformed("FlateDecode: invalid data")` at offset 0 (the
       backend reports no offset). A bad zlib header and a raw deflate stream with no header are
       this error.
     - `BackendError::LimitExceeded("memory")`: `LimitExceeded("memory")`; any other
       `LimitExceeded`: the limit that set the cap, as for the other decoders (Limits).
     - `BackendError::Unsupported(what)`: `Unsupported(what)`.
     - `BackendError::InvalidArgument`: `Malformed("FlateDecode: the backend refused its
       arguments")` at offset 0 (a backend bug: the stage passes only the input, the format and
       the limits).
     - A wrong Adler-32 keeps every byte: the miniz adapter doesn't compare it
       (specs/core/backend-flate.md), and `Inflate` lets a backend ignore it but never change
       the bytes for it. The engines don't agree on it (The Flate engine table), so it is a
       tolerance P14 doesn't admit, accepted until #1356 refuses it (Consensus behavior).
     - Bytes after the Adler-32 trailer are not read: the stream ends there (RFC 1950), and the
       miniz adapter stops at it. The Flate engine table measures them (`flate-after`): both
       engines read every such input as this stage does.
4. **Parameters and predictors** (LZWDecode and FlateDecode read the same entries;
   `/EarlyChange` is checked for both and used by LZWDecode only):
   - **Table 8's entries** are read from the stage's `/DecodeParms` dictionary (none: every
     default), each through `Dict::get` with a null answer read as no entry: `/Predictor` 1, 2
     or 10 to 15 (default 1), `/Colors` 1 or more (default 1), `/BitsPerComponent` 1, 2, 4, 8
     or 16 (default 8), `/Columns` 1 or more (default 1), `/EarlyChange` 0 or 1 (default 1).
     Every entry is checked, also when `/Predictor` 1 leaves the layout entries unused. A value
     out of range is `Malformed` naming the entry, another type than an integer `Malformed`
     ("/DecodeParms entry is not an integer"), a reference `Unsupported("indirect /DecodeParms
     entry")`. Other keys are not read. The entries are read before the stage's data, so a bad
     entry is reported whatever the data.
   - **The row layout** (§7.4.4.4): a row is `/Columns` sample groups of `/Colors` samples of
     `/BitsPerComponent` bits, rounded up to a whole byte, computed in `u64` with checked
     multiplication. A PNG input row has one more byte, its algorithm byte, first. A row whose
     size passes `u64` or `usize` is longer than any input. The output length is a whole
     number of rows times the row size, so no row-sized buffer exists: the only allocation is
     the output, after its count is checked against the cap.
   - **The predictor step** runs on LZWDecode's or FlateDecode's output with the same sequence
     as a counted stage (count up to the cap, charge, allocate exactly, fill), its cap taken
     after the decoder's charge. `Malformed` (offsets in the decoder's output): a PNG row whose
     algorithm byte is
     above 4 (its offset), or a last row cut short, a row longer than the whole output
     included (the offset of its first byte). An empty input gives an empty output, whatever
     the row size.
   - **PNG** (`/Predictor` 10 to 15; the value only says PNG, each row's first byte picks its
     algorithm): 0 None, 1 Sub, 2 Up, 3 Average, 4 Paeth, as the PNG specification defines
     them, with a left distance of one sample group's bytes rounded up, at least 1, and a zero
     row above the first. Arithmetic is modulo 256; Paeth's ties go to the left byte, then the
     byte above.
   - **TIFF** (`/Predictor` 2): in each row, each sample from the `/Colors`-th on adds the
     sample `/Colors` before it, modulo 2^`/BitsPerComponent` (16-bit samples are big-endian).
     The bits after a row's last sample are set to zero: qpdf 12.4.2 and mutool 1.28.6 both
     output them so (2026-12-07, checked by hand; the probe is not committed, and #1336's
     committed script will cover it), and ISO 32000-2 gives them no value.
5. **`DecodeBudget`** holds what is left of `Limits::max_decoded_bytes_per_job` (ADR 0046
   point 2). Since ADR 0049 task 1 (#1024) it is jpdf-syntax's type (crates/jpdf-syntax/src/
   doc_state.rs, re-exported here as `jpdf_filters::DecodeBudget`): a document holds its one
   counter in its state, beside the lexing budget's counters, and hands it to every decode
   through the decoder seam (specs/core/xref.md item 3), so `decode` takes it by shared
   reference and charges it in place (a `Cell`). `DecodeBudget::new(&limits)` stays public for
   this crate's own tests and fuzz target; product code takes the document's (P34). Neither
   `Copy` nor `Clone`, so a charge can't be lost on a copy. It is per document until #1242
   puts it in the job's tally (specs/core/cancel.md item 7). In this spec, "the document
   budget" and the Per document item name this counter. It also holds the job's cancel signal
   (`DecodeBudget::with_cancel`): every stage checks it before it reads its cap, and a set
   signal is `Cancelled` with nothing charged for that stage (specs/core/cancel.md item 6).

### Consensus behavior (CONSTITUTION 17)
Real files break these encodings (a missing EOD marker, a leading `<~`, a RunLength stream cut
short, a `/DecodeParms` array of the wrong length, an abbreviated filter name). Each lenient
reading is a tolerance (P11), which P14 (ADR 0025) admits only as an exact pattern measured
against qpdf and mutool over its whole neighborhood, with a committed script and table. #985
measured ASCIIHexDecode's missing `>` (The engine table, below) and admits exactly the inputs
the engines agree on there. Every other such input is `Malformed`: ASCII85Decode's are #1323,
and RunLengthDecode's, the abbreviated names' and `/DecodeParms`' #1324 (PR #1322's first round
showed their neighborhoods cross the filter and the output length). Refusing is safe meanwhile,
since nothing on the open path decodes yet. #997 measured LZWDecode (The LZW engine table,
below): of the refusals it measures, the engines agree on none, so a missing 257 (a last code
cut short included), a code past the table and a code that would add an entry to a full table
(4,096 entries) instead of a 256 stay `Malformed`; a 257 still ends a full table. Issue
#573's text asked for a code past the table to be read as the consensus engines do; both refuse
it. A PNG algorithm byte above 4 and a last row cut short (#1336), and an out-of-range or
mistyped Table 8 entry (#1337), are `Malformed` until measured. Every accepted input in
the tests that qpdf and mutool were run on (tests_lzw.rs names them) is read as both engines read
it. Issue #572's text asked for `<~` to
be read leniently; it is refused here for that reason (ADR 0025; the same choice as PR #947's
lesson, ops/lessons/engine.md). #1006 measured FlateDecode (The Flate engine table, below):
where ISO 32000-2 refuses an input, the engines agree on none but a distance past the window the
zlib header declares, so a stream the backend reports as cut short stays `Malformed` even with
bytes decoded before the cut, and so do a bad zlib header, raw deflate and invalid data. Issue
#574's text asked for a truncated stream to keep the bytes decoded so far; mutool warns on every
one, so it is refused. Of the inputs the table measures, the reader decodes one kind that the
engines split on: a wrong Adler-32 (§7.4.4.1, RFC 1950) decodes to the bytes, because the miniz
adapter doesn't compare it and the stage can't see it (item 3). The table shows qpdf reading it and mutool warning, so P14 doesn't admit it;
it is listed in specs/core/recovery.md's tolerances with no kind, and #1356 will refuse it,
which needs `jpdf_traits::Inflate` to report the mismatch. A distance past the window the zlib
header declares (CINFO, RFC 1950 §2.2) is read by both engines and the reader alike
(`flate-window`), with no kind; whether it needs one is #1358. Nothing on the open path decodes
streams yet.

#### The engine table (#985)
`crates/jpdf-filters/tests/engines/filters.py` builds each input as an ASCIIHexDecode stream in
a file, reads it with qpdf 12.4.2 (`--json=2 --decode-level=all`, decoded when `/Filter` is gone
from its dictionary) and mutool 1.28.6 (`readStream`; a reading with a warning is no reading:
mutool may return the bytes it decoded before an error, in 256-byte steps, where qpdf, which
keeps the stream unfiltered, gives none),
and computes ISO 32000-2's strict reading (item 3 as it was before #985) on its own. Its output
`filters.tsv` (2026-12-11, 21,284 inputs) is read by `crates/jpdf-filters/tests/engine_table.rs`,
which first checks that the table holds exactly the script's inputs, in order, then decodes each
through jpdf-syntax and jpdf-filters: an input ISO reads gives that reading and no kind; one ISO
refuses that both engines decode to the same bytes gives those bytes and `FilterEodMissing`;
every other one is `Malformed`. The neighborhood (ADR 0025 point 2):

| Family | Inputs | ISO reads | Agreed where ISO refuses |
|---|---|---|---|
| `hex-sweep` | the 256 values in 5 places: first, inside a pair, between pairs, last after a pair, last after a lone digit | 89 | 27 |
| `hex-long` | the last two places after 254, 255 and 256 pairs, so the decoded length straddles 256 bytes | 6 | 81 |
| `hex-pairs` | every pair of the 22 digits, no `>` | 0 | 484 |
| `hex-seq` | every sequence of 0 to 4 bytes over `4`, `a`, `F`, SP, NUL, BS, VT, `g` and `>` (digits by role; `hex-pairs` covers their values), alone and before 8 spaces | 3,300 | 352 |
| `hex-ws` | every sequence of 0 to 3 of those bytes with 8 spaces in each gap, first and last included | 648 | 145 |
| `hex-parms` | `/DecodeParms` null, `<< >>`, `<< /Foo 1 >>`, `<< /Predictor 1 >>` after the name; `[null]`, `[<< >>]` and `<< >>` after `[/ASCIIHexDecode]`; `[null null]`, `[<< >> null]`, `[null << >>]` after two stages; data with and without `>` | 10 | 8 |

The pattern admitted: no `>`, a whole number of pairs, no NUL, white space being HT, LF, FF,
CR and SP, and no parameter dictionary in the chain (item 3); it matches every row, the two
`hex-parms` rows with a dictionary on the other stage included (qpdf refuses those). Where the engines split, the input is refused,
unless ISO reads it (a strict reading is not a tolerance): every strict input that splits holds
a NUL (which qpdf refuses though it is Table 1 white space) or a parameter dictionary (which
qpdf doesn't decode with). Not covered (refused when they hold no `>`, unmeasured): a chain
in which any other filter has a parameter dictionary (qpdf decodes some of these, such as
FlateDecode with `<< /Predictor 1 >>`, and refuses others), and inputs longer
than the sequences other than the `hex-long` leads and the 8-space runs (ADR 0025
Verification).

#### The LZW engine table (#997)
`crates/jpdf-filters/tests/engines/lzw.py` builds each input as a list of LZW codes packed at
the widths a decoder reads them (item 3), then tail bits and zero bits up to a byte, in an
LZWDecode stream (`/DecodeParms << /EarlyChange 0 >>` for the rows with 0), reads it with the
same engines and rule as `filters.py` (a mutool reading with a warning is no reading), and
computes item 3's strict reading on its own (the `iso` column). That reading is ISO 32000-2
§7.4.4.2 read as a decoder: it doesn't require the data to begin with a clear code (256), which
§7.4.4.2's encoder description starts with, so the table also records whether each input begins
with one (the `initial` column). Its output `lzw.tsv` (2026-12-10, 5,030 inputs) is read by
`crates/jpdf-filters/tests/lzw_table.rs`, which rebuilds the inputs, packing the codes on its
own, then decodes each: an input item 3 reads gives that reading and no kind, and both engines'
cells must equal it; every other one is `Malformed`, and the counts pin at 0 the inputs item 3
refuses that both engines decode alike.

| Family | Inputs | Item 3 reads | Agreed where item 3 refuses |
|---|---|---|---|
| `lzw-first` | each 9-bit value as the first code, then 257 | 258 | 0 |
| `lzw-second` | each 9-bit value after one code, then 257 | 259 | 0 |
| `lzw-third` | each 9-bit value after two codes, then 257 | 260 | 0 |
| `lzw-clear` | each 9-bit value right after a clear, then 257 | 258 | 0 |
| `lzw-initial` | each 9-bit value after an initial clear, then 257 (the controls that begin as §7.4.4.2's encoder does) | 258 | 0 |
| `lzw-edge` | with the next free entry `n` at each width change (510 to 512, 1022 to 1024, 2046 to 2048, 4094, 4095): `n - 1`, `n`, `n + 1` and the width's top value, then 257; `/EarlyChange` 0 and 1 | 44 | 0 |
| `lzw-edge-b` | the same with the lead one code shorter and a 66 after it, so entries `n - 2`, `n - 1` and `n` read `AA`, `AB` and `BB` (a decoder that reads one for another gives other bytes) | 44 | 0 |
| `lzw-full` | after a lead that fills the table: a code that adds an entry, 65 or 4095 with and without 257 or a clear after it, 258 then 257, two 65s then 257; 257 alone; a clear then codes; a clear alone; no code | 4 | 0 |
| `lzw-eod` | 0 to 8 valid codes and no 257, every value of the bits left in the last byte | 0 | 0 |
| `lzw-cut` | a last code cut short (one byte of every value, fewer bits than the width) and no 257: after no codes, 8 nine-bit codes, and leads ending at widths 10, 11 and 12, `/EarlyChange` 0 and 1 | 0 | 0 |

**A missing initial clear.** Only the 512 `lzw-initial` rows and the `lzw-first` row `256 257`
begin with a 256. Of the 1,385 inputs item 3 reads, 1,126 begin without one (`OMITTED` in the
test), and both engines read every one of them alike, with no warning; each `lzw-initial` row
reads as the `lzw-first` row with the same code, in all three cells (the test compares them). So if a stream with no leading 256 deviates from
ISO 32000-2, it is a deviation both engines agree on, which P14 would admit as a tolerance.
Item 3 reads it already, as before #997, with no kind; whether it needs one (P11) is #1339, and
the "agreed where item 3 refuses" zeros don't cover it.

**Where item 3 refuses** (the refusals measured here: a code past the table, a code into a full
table, no 257), the engines split in three ways and agree nowhere: with no 257 and no code that
adds an entry to a full table (`lzw-eod`, `lzw-cut`, and the `lzw-full` rows with no code or a
clear alone after the lead), qpdf decodes the whole codes and drops a code cut short, while
mutool warns ("premature end in lzw decode"), which makes its reading none. Read by hand,
mutool's bytes there are qpdf's when the codes end on a byte boundary (the empty stream, and 8
nine-bit codes), and it adds a byte `ff` when bits are left after the last whole code; so on
byte-aligned data the two give the same bytes and only the warning keeps it from being agreed
(#985's rule above, which the table applies: `lzw.py` writes a warned reading as `x`). A code
into a full table mutool reads with a warning ("tolerating a single out of range code", read by
hand) and qpdf refuses ("table full"); a code past the table both refuse. Data after a 257 is
not read (item 3): the table measures only a second 257 (each row ending `257 257` is read by
both engines and this decoder as the bytes before the first 257); other bytes after it are
unmeasured, and read the same way. Not covered (refused, unmeasured): codes past the table at next free entries
other than those of the families above.

#### The Flate engine table (#1006)
`crates/jpdf-filters/tests/engines/flate.py` builds each input as a FlateDecode stream, reads it
with the same engines and rule as `filters.py` (a mutool reading with a warning is no reading),
and computes §7.4.4's strict reading on its own with Python's zlib 1.2.12 (the `iso` column: a
zlib header with the check bits right, CM 8, CINFO 7 or less and no preset dictionary, the
deflate data to its final block, and an Adler-32 that matches; bytes after the trailer not
read; zlib doesn't check a distance against the header's window, so the script writes `x` for
the two `flate-window` inputs whose distance is past it, which it knows by construction). The
base streams are zlib's: `text` (a sentence 8 times, 360 bytes, fixed Huffman codes),
`dyn` (400 bytes, dynamic codes), `stored` (300 bytes, stored blocks) and `multi` (`text` in a
fixed block, an empty stored block and a fixed block). Its output `flate.tsv` (2026-12-11, 1,617
inputs) is read by `crates/jpdf-filters/tests/flate_table.rs`, which takes the four base streams
from the table (so it can't tell whether they are the bytes zlib wrote; their `iso`, `qpdf` and
`mutool` cells must be the whole payload) and rebuilds every other input from them, the gzip
members and the hand-built blocks with its own encoders, then decodes each through the miniz
adapter: an input `iso` reads gives that reading and no kind, and both engines' cells must
equal it; a `flate-window` input past its window gives the bytes both engines read, with no
kind (#1358); every other one is `Malformed`, but for a wrong Adler-32, which gives the payload
with no kind (item 3, until #1356); and the counts pin the inputs `iso` refuses that both
engines decode alike (the two past the window, 0 elsewhere).

| Family | Inputs | `iso` reads | Agreed where `iso` refuses |
|---|---|---|---|
| `flate-base` | the four base streams | 4 | 0 |
| `flate-cut` | each base stream cut at every length below its own: inside a block, after the last block with no trailer, inside the trailer, empty, a header alone | 0 | 0 |
| `flate-flg` | `text` with each value of its header's second byte (the check bits, FDICT, FLEVEL) | 4 | 0 |
| `flate-cmf` | `text` with each value of its first byte (CM, CINFO), the second byte the lowest with FDICT clear and the check bits right | 8 | 0 |
| `flate-dict` | FDICT set with a DICTID (the Adler-32 of no bytes, of `text`) | 0 | 0 |
| `flate-raw` | each base stream's deflate data with no header, with and without its trailer, and in a gzip member (RFC 1952, its CRC-32 and length right) | 0 | 0 |
| `flate-adler` | `text` and `stored` with each trailer bit flipped, a zero trailer, the Adler-32 of no bytes | 0 | 0 |
| `flate-after` | `text` then each byte value, `text` again, CR LF, 300 zero bytes | 259 | 0 |
| `flate-invalid` | no block or a non-final stored block of 1, 255, 256 or 300 bytes, then a final block with type 3, a stored length not matching its complement, a fixed code 286, a distance code 30, a distance one past the start or exactly at it, a dynamic header whose code-length code is over-subscribed, or a complete dynamic block whose 97 zero code lengths before `a` start with a 16 (a repeat with no previous length), or, its neighbors, are one 18 (a run of zeros) or an explicit 0, a 16 that repeats it, then an 18; or a complete dynamic block whose 16 repeats a length 3 (`abcd`) | 20 | 0 |
| `flate-window` | the `flate-invalid` rows with a distance exactly at the start, under a header with CINFO 0 (a 256-byte window): the 256- and 300-byte prefixes copy from 257 and 301 bytes back | 3 | 2 |
| `flate-form` | `text` complete, cut at half, with no trailer, half a trailer, a wrong Adler-32, a byte after it, as raw deflate, and empty, under `/DecodeParms` null, `<< >>`, `<< /Predictor 1 >>`, `[/FlateDecode]` alone and with `[null]`, and after ASCIIHexDecode | 12 | 0 |

**Where `iso` refuses**, the engines agree nowhere but on the two `flate-window` inputs past the
window, which both read, as the reader does (#1358): a stream cut short (with no trailer, inside
it, or empty) qpdf decodes to the bytes before the cut (with a warning on stderr, but none for
the empty stream, which it reads as no bytes), while mutool warns ("premature end of data in
flate filter"); a bad header (check bits, a CM other than 8, a CINFO above 7, FDICT set), raw
deflate, gzip, and invalid data after valid blocks both refuse (qpdf keeps the stream
unfiltered; mutool's reading is none). A wrong Adler-32 qpdf reads with
no warning and mutool reads with one ("ignoring zlib error: incorrect data check"), so it is not
agreed either: the 74 such rows (`flate-adler`, and the form rows with one) are the ones this
reader decodes where `iso` refuses besides those two, and #1356 will refuse them. The miniz
adapter reads every input `iso` reads alike, CINFO 0 to 6 and each FLEVEL included. Not covered
(unmeasured): other block shapes, and cuts of the hand-built inputs (ADR 0025 Verification).

## Persistence
Read-only: nothing is written. The writer (M6) encodes with its own filters.

## Undo
None (read-only).

## Errors
`FilterError` (typed, hand-written `Display`, no `Box<dyn Error>`):
- `Malformed { what, offset }`: the dictionary (offset 0) or a stage's input (the offset in that
  stage's input; for a predictor, in the decoder's output; for FlateDecode, item 3's) breaks
  §7.3.8.2 or §7.4. `what` names the filter and the rule.
- `LimitExceeded(which)`: `"filters per stream"`, `"decoded bytes per stream"`,
  `"decoded bytes per job"` or `"memory"`.
- `Unsupported(what)`: `/F`, an indirect `/Filter` or `/DecodeParms`, an indirect entry of a
  `/DecodeParms` dictionary that is read (item 4), Crypt, and the `Inflate` backend's own
  `Unsupported` (item 3).
- `Cancelled`: the job's cancel signal was set at a stage's checkpoint (item 5).
No message holds stream bytes. The engine maps these to its own errors when it calls the
pipeline (not yet).

## Limits
- **Per stream, per stage:** a stage's output is at most `Limits::decode_limits(remaining)
  .max_output_bytes`, the smaller of `max_decoded_bytes_per_stream` and what the document
  budget has left. The counting pass stops at that cap before the buffer exists (so a bomb is
  read only up to the byte that passes it), and the error names the limit that set the cap: the
  per-stream one when it is the smaller or equal, else the document's. Tests:
  `each_decoder_at_the_output_caps_and_one_past` (each decoder at n and n − 1 for both limits,
  and the tie), `a_later_stage_has_the_per_stream_cap_too` (the second stage of a chain at n,
  whole output compared, and n − 1), `the_count_stops_at_the_cap_before_reading_further`,
  `the_lzw_count_stops_at_the_cap` (LZWDecode's cap before a bad code, and the code before the
  cap). The predictor step's cap is taken after LZWDecode's charge:
  `the_predictor_step_is_charged_and_capped` (8 LZWDecode bytes then 6 predicted bytes: a
  document budget of 14 decodes with nothing left, 13 fails at the predictor, 7 at LZWDecode;
  per-stream caps of 8 and 7; no predictor charges 8 only). FlateDecode has no counting pass:
  the cap goes down to the backend as `max_output_bytes`, and the backend's `LimitExceeded`, or
  an output buffer whose capacity passes the cap, is the cap's error, the failed stage's work
  charged (Per document):
  `the_stage_passes_its_input_and_cap_down_and_charges_the_output` (the cap after an earlier
  stage's charge), `the_output_is_charged_by_its_length_its_buffer_held_within_the_cap` (a
  buffer of 40 at caps of 40 and 39, both limits and the tie),
  `each_backend_error_maps_to_one_filter_error`, and through the miniz adapter
  `the_output_caps_hold_at_the_exact_length_and_refuse_one_below` (3000 bytes at 3000 and 2999
  for both limits) and `a_bomb_stops_at_the_cap` (64 MiB of zeros under a 1 MiB cap). Its
  predictor's cap is taken after its charge (`the_predictor_runs_on_the_inflated_bytes`: 8 then
  6 bytes at a document budget of 14 and 13). The predictor's output is never
  longer than its input, so it can exceed only the document budget's cap, and its refusal
  always names the document limit.
- **Per document:** every stage's output is charged to `DecodeBudget` before its buffer is
  allocated (FlateDecode's after the backend returns it, within the cap it was given), so
  `max_decoded_bytes_per_job` bounds the bytes all of the job's stages produce, across
  calls and stages. It charges output only: input a stage reads without output (white space) costs
  nothing, so the input read across calls is bounded only by how often the caller decodes (each
  call reads at most `MAX_FILTERS` stage inputs twice, Time). A stage that fails after its count
  keeps its charge (a refused allocation) and the stages before it keep theirs; a stage over its
  cap is refused before any allocation. Tests:
  `the_document_budget_spans_stages_and_calls`, `a_malformed_stage_keeps_the_charges_before_it`,
  `a_refused_allocation_is_the_memory_limit_after_the_charge` (over the cap with a gauge that
  refuses every allocation and counts its reads: the cap's error, no gauge read, its cap of 1
  charged; under the cap, the memory error after a read), and
  `crates/jpdf-filters/tests/global_meter.rs` (the process's meter: a soft cap of 2 bytes decodes
  a 2-byte output, 1 byte is `LimitExceeded("memory")` after the charge), and
  `a_refused_predictor_allocation_is_the_memory_limit` (a gauge refusing only its second read, the
  predictor's buffer: the memory error after exactly 2 reads; without the predictor, 1).
  FlateDecode: `a_failed_flate_stage_keeps_the_charges_before_it`.
  **A failed stage is charged its own work** (#1009), so a document of many streams that each
  fail near the cap spends its budget as one of streams that decode: each failure is charged at
  least the output its stage produced before failing, never more than its cap. Every way a
  stage fails, in code order:
  - **A counting pass** (ASCIIHexDecode, ASCII85Decode, RunLengthDecode, LZWDecode, a
    predictor step) that stops at its cap: charged the cap, which its pass read its input up to,
    whatever count it held before the step that would pass it (a repeat run of 128 bytes over a
    cap of 100 is charged 100, with a count of 0).
  - A counting pass that fails otherwise (`Malformed`): charged the count it reached.
  - Its allocation refused (`LimitExceeded("memory")`): charged its count, taken before the
    allocation, as before. Its filling pass runs the same checks over the same input as the
    counting pass that passed, so it fails only on a bug, after that charge.
  - **A FlateDecode stage** whose backend returns a stream cut short (`DecodeStatus::Truncated`):
    charged the bytes decoded, within the cap.
  - Its buffer past the cap: charged the buffer's length, within the cap.
  - `BackendError::Truncated`: nothing was decodable (`Inflate`'s contract; the miniz adapter
    returns it only with no byte written), so nothing is charged.
  - Any other backend error: the backend reports no length with it, so the stage is charged
    the most a zlib stream of the input's length can decode to, 1032 bytes per input byte,
    within the cap (`flate::failed_work`). 1032 is deflate's largest ratio (RFC 1951): in a
    dynamic block a one-bit literal/length code for length 258 (code 285, no extra bits,
    §3.2.5) and a one-bit code for the only distance code (distance 1, no extra bits; one
    distance code is one bit, §3.2.7), so each 2 bits give at most 258 bytes. It overcharges a
    stream that fails early (a bad zlib header in a 1 KiB stream is charged about 1 MiB), which
    only a document of about 4000 such streams notices at the defaults (4 GiB). At worst, a
    stream of at least 130 056 bytes (128 MiB / 1032, rounded up) that fails at once is charged
    the whole per-stream cap, so 32 of them spend the default budget and every later decode of
    the document fails. Either way it shows as a `LimitExceeded("decoded bytes per job")`
    on later decodes, never a wrong output. Its zero-filled buffer space past the output is not
    charged, as for a stage that decodes.
  - A parameter error (item 4) or `Unsupported` stage before its decoder runs: no work, nothing
    charged.

  The error is chosen before the charge, so the charge never changes which limit it names: a
  per-stream cap of 100 with 150 left names the per-stream limit, though 50 are left after.
  Tests: `a_failed_counting_pass_is_charged_its_work` (the repeat run at both limits, the tie
  and the order row; one `Malformed` row per counted decoder, two for ASCIIHexDecode and
  RunLengthDecode, with its count pinned), `a_failed_predictor_step_is_charged_its_count` (8
  inflated bytes, then one PNG row of 3 before a bad algorithm byte),
  `a_failed_flate_stage_is_charged_its_work` (one input byte under caps of 2000, 1032 and 1031;
  the order row for a backend limit and for a buffer past the cap; a buffer and a cut stream
  longer than the cap), `each_backend_error_maps_to_one_filter_error` (each variant charged
  3 × 1032, `Truncated` 0), and through the miniz adapter
  `the_output_caps_hold_at_the_exact_length_and_refuse_one_below` and `a_bomb_stops_at_the_cap`
  (each refusal charged its cap) and `tests/global_meter.rs` (a refused buffer charged its cap
  of 2).
- **Chain length:** `MAX_FILTERS` (16) stages; 16 passes, 17 is `LimitExceeded`
  (`chain_length_at_the_bound_and_one_past`). Not a `Limits` field: it bounds a fixed array,
  and each stage's output is already charged to the document budget.
- **Memory (P8, ADR 0017):** the one runtime-sized allocation is each counted stage's output buffer,
  through `jpdf-mem` (`mem::zeroed`, `try_filled`, exact capacity), refused with
  `LimitExceeded("memory")`. It never grows (no reallocation, specs/core/memory-budget.md's
  requirement on jpdf-filters) and its capacity equals its length (checked in
  `stages_run_in_order_and_each_output_is_charged`). The predictor step's output is allocated the
  same way. At most two such buffers are alive at once (a stage's input and its output; for
  LZWDecode or FlateDecode with a predictor, the decoder's input is dropped before the predictor's
  output is allocated, so its input and output, then its output and the predictor's), each within
  the per-stream cap (128 MiB at the defaults), so 256 MiB together. **FlateDecode's** buffer is
  the backend's. The miniz adapter allocates it through `jpdf-mem` and never grows it (#1008,
  specs/core/backend-flate.md): a first buffer of `min(cap, max(4 KiB, 2 × input))`, and for a
  longer output, after dropping it, a counting pass that allocates nothing and one buffer of the
  counted length. So it holds one buffer at a time, within the cap (checked here too), and the
  stage's two-buffer bound above holds for it; its capacity is its length or the first buffer,
  and its `LimitExceeded("memory")` passes through. Its state, tables and 32 KiB counting
  window are on the stack. On top of the process cap (P8), the image path will keep every allocated
  input and intermediate buffer within the shared 128 MiB allowance, while an input borrowed
  from the file is not charged, as `ImageInputBudget` says (Requirements on future callers). The
  decoder loops allocate nothing (the filling pass writes into the buffer), so they need no
  `checkpoint()`. LZWDecode's code table and string buffer are fixed arrays on the stack (4096
  entries of 5 bytes, and 4096 bytes: 24 KiB), and the predictors keep no row buffer (the row above
  is read from the output). The raw bytes are borrowed from the file.
- **Time:** each pass is linear in its input and output (a repeat run is counted, not looped byte by
  byte, in the counting pass; an LZW code's string is rebuilt by walking its entries, one step per
  output byte, and the counting pass stops at the first string that passes its cap, at most 3839
  bytes of work past it; a predictor step reads each input byte once, a TIFF sample twice;
  FlateDecode is one backend call, in which the miniz adapter decodes a stream past its first
  buffer up to three times, each linear: specs/core/backend-flate.md, Performance). The
  first stage reads the raw bytes (at most the file); each later stage reads the output of the stage
  before it, which can be many times the file but is at most the per-stream cap. So one call reads
  at most the file plus `MAX_FILTERS` − 1 per-stream caps, twice (a FlateDecode input up to
  three times); the document budget bounds the
  output across calls, not the input read (Per document).
- **Arithmetic:** the crate denies `clippy::arithmetic_side_effects`; counts use
  `checked_add`, offsets `saturating_add` within the input's length, an ASCII85 group is
  computed in `u64` (at most 85⁵ − 1 < 2³³), the LZW bit reader holds at most 19 bits in a
  `u32`, and a predictor row's size is `checked_mul` in `u64` (item 4).

### Requirements on future callers
- **The image path (M2)** runs each image input's stages with `Limits::image_input_budget()`
  (specs/core/memory-budget.md: all inputs of one image decode share one allowance). It adds a
  cap parameter to `decode` (or a stage-at-a-time call) that lowers each stage's cap to
  `ImageInputBudget::cap`, and charges each output with `ImageInputBudget::charge_output`; the
  exact-capacity output here already meets "grow in chunks, never reserve speculatively".
- **The `Inflate` a caller passes** (the engine and jpdf-cli, when they decode streams) is
  `jpdf_backends::MinizFlate`, or another adapter that passes `jpdf_traits::conformance::flate`
  and allocates through `jpdf-mem` (or inside an `admit` reservation of its cap, P8), never
  reallocating its output past the cap (specs/core/memory-budget.md's requirement on
  jpdf-filters, which the miniz adapter meets since #1008): this crate checks the returned
  buffer's capacity against the cap, not how the backend got there.
- **Crypt and decryption** (#581): decrypted output is charged as a stage's output (P12).
- **A caller with a resolver** (jpdf-cos) that wants indirect `/Filter` or `/DecodeParms` values
  resolves them into a direct dictionary first; this crate never resolves.
- **A lenient reading** of any item 3 or item 4 rule comes with its P14 table (Consensus
  behavior; #1006, #1323, #1324, #1336, #1337). A change to #985's pattern reruns `filters.py`
  and updates the table and its test in the same PR (ADR 0025 Requirements on future callers 2);
  a lenient LZWDecode reading reruns `lzw.py` and needs rows the engines agree on.
- **The kind** (`Decoded::tolerances`) goes into the document's report once a caller decodes on
  the open's path (specs/core/recovery.md); nothing does yet.

## Security
- Hostile bytes reach only the four decoders, the predictors, the chain and parameter readers,
  and the `Inflate` backend the caller passes (its own suite, specs/core/backend-flate.md); all
  are safe Rust with no panicking index (`get`, `get_mut`, iterators, chunks of a
  checked nonzero size), no `unwrap` or `expect`.
- **The tolerance** (#985) reads no byte the strict decoder doesn't: a missing `>` ends the
  data where the input ends, so the counting pass, the charge and the exact allocation are
  unchanged (`a_missing_hex_eod_meets_the_caps`), and the decoder keeps one more flag (a NUL
  seen).
- **Arithmetic:** `Count::add` uses `checked_add` and compares with the cap; `Fill::next`
  uses `checked_add` and `get_mut` (a fill past the counted length is an error, not a panic);
  RunLength offsets use `saturating_add` and are read through `get`; the ASCII85 group cannot
  overflow `u64`. The predictor row size is the one product of three factors
  (`/Colors` × `/BitsPerComponent` × `/Columns`), each `checked_mul`; past `u64` or `usize` the
  row is longer than any input (`png_row_errors`'s `Columns` 2⁶² and `i64::MAX` rows).
- **What broken implementation still passes?**
  - A decoder that ignores its end-of-data marker and reads on: caught by the "what follows is
    not read" rows (`41>zz`, `5l~>garbage`, `\x01ab\xfec\x80rest`).
  - Counting and filling that disagree (a sink writing more or fewer bytes than it counted):
    both passes run the same parsing code and only the sinks' `put` and `repeat` differ;
    every accepted row and the stage-2 at-cap row compare the whole output.
  - A cap checked after allocating, or on the wrong side by one: each decoder has an at-cap
    and a one-below row for both limits; the early-stop test fails if the count reads past the
    cap (it would report the later `Malformed`).
  - A document budget not charged, charged once per call instead of per stage, or not kept
    across calls: `the_document_budget_spans_stages_and_calls` (a first call's charge, then
    stage 2 of a later call refused after stage 1's charge, a later call refused at 0, the
    remaining value pinned with literals).
  - A failed stage charged nothing, the count in place of the cap at an over-cap stop, a
    constant, the cap in place of Flate's bound, or a charge taken before the error is chosen:
    the Per document tests (#1009); cargo mutants on the change caught all 15 viable mutants.
  - A wrong limit name in the error: the tie row pins the per-stream name, the document rows
    the document's.
  - Filters run in reverse order: `stages_run_in_order_and_each_output_is_charged` runs both
    orders and gets different, pinned outputs.
  - The image stop returning only the image filter, or dropping or shifting parameters: the
    test checks `rest` after an ASCIIHexDecode stage against literal stages (DCTDecode with
    `<< /Q 1 >>`, then FlateDecode with `<< /R 1 >>`), and against the whole chain for each of
    the four image filters first.
  - LZW widths off by one code, or `/EarlyChange` ignored: `code_widths_at_each_change` pins
    each change and the code before it for both values, and
    `round_trips_through_every_width_and_a_full_table` decodes 40 000 bytes through every
    width and two table clears for each value, the encoder's output pinned by size and FNV-1a
    and decoded by qpdf too; read with the other `/EarlyChange`, neither gives the data back.
  - The KwKwK code mishandled, or allowed right after a clear: `the_next_free_code`.
  - A full table that silently stops adding entries, or refuses a table that just filled: the
    encoder without clears, at every prefix around the fill point, is refused exactly when it
    writes a code past a full table (`a_full_table_needs_a_clear` asserts both kinds occur).
  - A PNG algorithm with the wrong neighbor, a wrong left distance, or Paeth's ties in another
    order: `png_algorithms`, `png_left_distance`, `paeth_picks` (each answer and both ties).
  - A TIFF predictor that crosses rows, mishandles the 16-bit carry or sub-byte samples, or
    keeps padding bits: `tiff_predictor` (each depth, the carry both ways, padding).
  - A predictor step not charged, or capped before LZWDecode's charge:
    `the_predictor_step_is_charged_and_capped`.
  - FlateDecode given the wrong cap (the per-stream limit after an earlier stage's charge),
    the wrong framing or the wrong input: the fake `Inflate` records each call
    (`the_stage_passes_its_input_and_cap_down_and_charges_the_output`).
  - FlateDecode's output not charged, charged by capacity, or a buffer past the cap kept:
    `the_output_is_charged_by_its_length_its_buffer_held_within_the_cap`.
  - A truncated Flate stream accepted, or a backend error mapped to the wrong variant or limit
    name: `a_truncated_stream_is_refused_whatever_was_decoded` and
    `each_backend_error_maps_to_one_filter_error` (each variant, and both limit names);
    `damaged_streams` through the miniz adapter.
  - FlateDecode's parameters read after the backend ran, or its predictor skipped:
    `parameters_are_read_before_the_backend_runs` (no call on a bad entry),
    `the_predictor_runs_on_the_inflated_bytes`, `a_png_predictor_after_flate`.
  - A memory refusal swallowed: `a_refused_allocation_is_the_memory_limit_after_the_charge`
    installs a gauge that refuses every charge and expects `LimitExceeded("memory")`; a
    production build that charged another meter than the process's fails
    `tests/global_meter.rs`.
- **Near misses:** each refusal row has an accepted neighbor that differs in the place the rule
  reads (`4>` vs `4g>`, `5sb~>` vs `5~>`, `z~>` vs `5z~>`, `5l~>` vs `5l~ >`, `s8W-!` vs
  `s8W-"`, `\x80` vs empty, `\x00a\x80` vs `\x00a`, a dictionary `/DecodeParms` with one filter
  vs two, an array of the right length vs one short and one long, an array after a one-name
  `/Filter` array vs after a name, `/F null` vs `/F /x`, `/F null /F /x` vs `/F /x`, `Crypt`
  first vs second; for part 2: codes 258 then 257 vs 65, 258, 257; 65, 259 vs 65, 258; 65, 66,
  260 vs 65, 66, 258; a clear then 258 vs 65 then 258; the ISO example cut by one byte vs whole;
  algorithm byte 5 vs 4; rows of 7 vs 8 bytes; and each Table 8 value at its range's edges:
  `/Predictor` 0, 1, 2, 3, 9, 10, 15, 16; `/Colors` and `/Columns` 0 vs 1;
  `/BitsPerComponent` 0, 1, 2, 3, 4, 8, 16, 32; `/EarlyChange` −1, 0, 1, 2; for part 3: a
  whole zlib stream vs one without its trailer, cut in half, a header alone and empty; a wrong
  Adler-32 (kept) vs a wrong header check (refused); a buffer of capacity 40 at a cap of 40 vs
  39; `/EarlyChange` 0 and 1 vs 2 for FlateDecode).
- **What these tests can't see:** the process's real allocations (covered by `jpdf-mem`'s
  admission and, once the pipeline is on the jpdf-cli path, the limits harness, P8); inputs the
  tables don't list are the `filters` fuzz target's (LZWDecode and the predictors since #996,
  FlateDecode since #1005).

## Accessibility
None (no UI).

## Platforms
Same on every platform; the crate has no platform code (the document budget is `u64`, as
`Limits` has it, and a count is converted with `u64::try_from`).

## Performance
Two linear passes per stage plus one zero-fill of the output; no reallocation. The predictor
step is a second such stage over LZWDecode's or FlateDecode's output. FlateDecode is one pass
through the backend, whose buffer may be reallocated as it grows. Not measured
yet: the decoders are not on any hot path until content streams are decoded (M3).

## Tests
- `crates/jpdf-filters/src/tests.rs`: the chain (`filter_entry_shapes`, `decode_parms_shapes`,
  `chain_length_at_the_bound_and_one_past`,
  `every_standard_filter_is_read_by_its_full_name_only`); each decoder's accepted and refused
  inputs (`ascii_hex`, `ascii85` with vectors from CPython's `base64.a85encode`, `run_length`);
  the pipeline and its limits (the tests named in Limits,
  `the_first_image_filter_stops_the_pipeline`, `filters_not_decoded_yet_are_unsupported`,
  `an_empty_chain_borrows_the_raw_bytes_and_charges_nothing`, `errors_display`).
- `crates/jpdf-filters/src/tests_lzw.rs`: LZWDecode (`the_iso_example_decodes`, §7.4.4.2's
  example; `code_widths_at_each_change`; `round_trips_through_every_width_and_a_full_table`;
  `the_next_free_code`; `no_eod_is_malformed`; `a_full_table_needs_a_clear`;
  `early_change_values`), Table 8 (`decode_parms_entries`), the predictors (`png_algorithms`,
  `paeth_picks`, `png_left_distance`, `png_row_errors`, `tiff_predictor`) and their limits (the
  tests named in Limits). The test LZW encoder writes each code at the width the decoder reads
  it with; its outputs and the predictor rows were checked against qpdf 12.4.2 and mutool
  1.28.6 on 2026-12-07 (the tests' comments say which), by hand: the probe is not committed;
  #997's LZW engine table covers LZWDecode's refusals, and #1336 will cover the predictors'.
- `crates/jpdf-filters/src/tests_flate.rs`: FlateDecode through a fake `Inflate` that records
  each call (the tests named in Limits and Security, and
  `an_image_filter_after_flate_is_left_in_rest`).
- `crates/jpdf-filters/tests/flate.rs`: FlateDecode through the miniz adapter (round trips of
  streams its `Deflate` wrote, after ASCIIHexDecode too; the caps; a bomb; `damaged_streams`;
  `a_png_predictor_after_flate`).
- `crates/jpdf-filters/tests/engine_table.rs` (`rows_read_as_iso_or_where_both_engines_agree`):
  every row of #985's engine table, the inputs and the counts per family pinned. In
  `src/tests.rs`, `a_missing_hex_eod_is_read_where_the_engines_agree` (the kind, and its keeping
  across the image filter's early return) and `a_missing_hex_eod_meets_the_caps`.
- `crates/jpdf-filters/tests/lzw_table.rs` (`rows_read_as_iso_and_no_reading_past_it_is_agreed`):
  every row of #997's LZW engine table, the inputs and the counts per family pinned; it shares
  the file and read helpers with `engine_table.rs` (`tests/support/mod.rs`).
- `crates/jpdf-filters/tests/flate_table.rs` (`rows_read_as_iso_and_no_reading_past_it_is_agreed`):
  every row of #1006's Flate engine table, the inputs (but the base streams, taken from the
  table) and the counts per family pinned.
- `crates/jpdf-filters/src/mem.rs`: every `MemError` is `LimitExceeded("memory")`.
- `crates/jpdf-filters/tests/global_meter.rs`: the public API under the process's gauge.
- Fuzz: the `filters` target (`fuzz/fuzz_targets/filters.rs`, #986, part 2 of #572), with a
  structure template that encodes the fuzz bytes with each filter and checks they decode back at their exact output cap
  and fail one below (specs/tooling/fuzz.md); #996 (part 2 of #573) added LZWDecode (both
  `/EarlyChange` values, the raw bytes and `jpdf_testgen::lzw_encode`'s streams, which clear
  when the table is full) and the predictors (every `/Predictor`, `/Colors` 1 to 4, each
  `/BitsPerComponent`, `/Columns` 1 to 64, from `jpdf_testgen::PredictorCase`'s PNG and TIFF
  encoders; the encoders' outputs are pinned by fingerprints qpdf 12.4.2 decoded back), and
  #1005 (part 2 of #574) added FlateDecode through `jpdf_backends::MinizFlate` (the raw bytes,
  `jpdf_testgen::deflate_from_fuzz_ops` streams in a zlib wrapper, alone, with the predictor
  and under a document budget smaller than the per-stream cap; and `MinizFlate`'s deflate of
  the template's bytes, alone, chained, after the predictor, at a document budget of exactly
  its output and one below, and without its Adler-32).
