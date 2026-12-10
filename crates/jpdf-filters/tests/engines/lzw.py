"""Engine table for LZWDecode's lenient readings (#997 part 1, ADR 0025 points 2 and 4; P14).

Every input is a list of LZW codes, packed high-order bit first at the width ISO 32000-2 §7.4.4.2
gives each code (`pack`: 9 to 12 bits, Table 8's /EarlyChange moving each change one code
earlier), then `tail`: extra bits after the last code, then zero bits up to a whole byte. A row
with a `lead` starts with that many codes 65 (`A`), which fill the table one entry per code
after the first. Each row is a stream object `<< /Length N /Filter /LZWDecode >>`, with
`/DecodeParms << /EarlyChange 0 >>` when `early` is 0, read by qpdf and mutool, decoded. Each
engine's reading is the decoded bytes (hex), or `x` when it gives none: qpdf leaves `/Filter` in
the stream dictionary when it can't decode the data, and exits without JSON for some inputs
(read alone, those are `x`); mutool throws, or warns (each mutool reading is read again alone,
and any warning makes it `x`: an engine that warns did not read the data as written). The `iso`
column is the strict reading of specs/core/filters.md item 3 (ISO 32000-2 §7.4.4.2 read as a
decoder: it does not require the data to begin with a clear code, which §7.4.4.2's encoder
description starts with), computed here by this script on its own. The `initial` column is 1
when the data's first code is a clear (256), else 0, so the rows that omit it can be counted
apart (PR #1338 S2.1). A reading of a `lead` row that starts with the lead's bytes is written
as `+` and the rest. crates/jpdf-filters/tests/lzw_table.rs rebuilds every input and reads it
through jpdf-syntax and jpdf-filters.

Families (the `family` column):
- `lzw-first`, `lzw-second`, `lzw-third`, `lzw-clear`, `lzw-initial`: every 9-bit value `c` as
  the first code (`c 257`), after one code (`65 c 257`), after two (`65 66 c 257`), right after a
  clear (`65 66 256 c 257`) and after an initial clear (`256 c 257`, the controls that begin as
  §7.4.4.2's encoder does): a code below the next free entry, equal to it (valid only after
  another code) and past it, the control codes included: 2,560 inputs.
- `lzw-edge`: after leads that leave the next free entry `n` at each width change (510 to 512,
  1022 to 1024, 2046 to 2048, 4094, 4095), the codes `n - 1`, `n`, `n + 1` and the widest value
  of the width (those that fit the width), then 257, with /EarlyChange 0 and 1: 70 inputs.
- `lzw-edge-b`: the same, with the lead one code shorter and a code 66 (`B`) after it, so entry
  `n - 1` is `AB`, `n` (the code after another) `BB` and `n - 2` `AA`: a decoder that reads one
  entry for another gives other bytes (PR #1338 S1.4): 70 inputs.
- `lzw-full`: after a lead that fills the table (4,096 entries), a code that would add an entry
  (65 or 4095 with and without 257 or a clear after it, `258 257`, `65 65 257`), and the
  controls (257 alone, a clear then codes, a clear alone, no code): 26 inputs (`FULL_TAILS`,
  /EarlyChange 0 and 1).
- `lzw-eod`: 0 to 8 valid codes (`EOD_CODES`) with no 257, every value of the bits left in the
  last byte: 256 inputs.
- `lzw-cut`: codes, then one byte of every value and the zero bits up to a byte boundary, fewer
  bits than the next code's width (a last code cut short), and no 257: no codes, 8 nine-bit
  codes, and leads ending at widths 10, 11 and 12 (`cut_lead`) with /EarlyChange 0 and 1: 2,048
  inputs.

Many inputs go into one file (one object each, a correct cross-reference table); a fixed sample
is also read one object per file, and the script stops if any reading differs, so batching
changes nothing.

Run from the repository root, with a scratch directory outside the git tree (the script works in
a new directory inside it and removes only that):
    python3 -I crates/jpdf-filters/tests/engines/lzw.py <scratch dir> \\
        > crates/jpdf-filters/tests/engines/lzw.tsv
"""

import base64
import json
import os
import random
import shutil
import subprocess
import sys
import tempfile

BATCH = 200
SAMPLE = 300
CLEAR, EOD, FIRST, TABLE = 256, 257, 258, 4096

MUTOOL_JS = """var doc = Document.openDocument(scriptArgs[0]);
var n = doc.countObjects();
for (var i = 3; i < n; i++) {
  var s = "x";
  try {
    var b = doc.newIndirect(i, 0).readStream();
    s = "";
    for (var j = 0; j < b.length; j++) {
      var h = b.readByte(j).toString(16);
      s += (h.length < 2 ? "0" : "") + h;
    }
  } catch (e) {
    s = "x";
  }
  print(i + "\\t" + s);
}
"""

# --- codes and bits --------------------------------------------------------------------------


def width(n, early):
    """§7.4.4.2, Table 8: the width of the next code with `n` entries defined."""
    n += early
    return 9 if n < 512 else 10 if n < 1024 else 11 if n < 2048 else 12


def code_bits(codes, early):
    """The codes as bits, each at the width a decoder reads it (a code after another adds an
    entry, up to 4,096; a clear resets)."""
    bits, n, prev = [], FIRST, None
    for c in codes:
        w = width(n, early)
        assert 0 <= c < 1 << w, (c, w)
        bits.append(format(c, "0%db" % w))
        if c == CLEAR:
            n, prev = FIRST, None
        elif c != EOD:
            if prev is not None and n < TABLE:
                n += 1
            prev = c
    return "".join(bits)


def pack(codes, early, tail=""):
    """The codes' bits, then the `tail` bits, then zero bits up to a whole byte."""
    s = code_bits(codes, early) + tail
    s += "0" * (-len(s) % 8)
    return bytes(int(s[i:i + 8], 2) for i in range(0, len(s), 8))


def iso_lzw(data, early):
    """Item 3's strict reading: a code below the next free entry, or equal to it after another
    code, is read; 257 ends; anything else (a code past the table, an entry added to a full
    table, no 257 before the data ends) refuses the data."""
    bits = "".join(format(b, "08b") for b in data)
    at, prev, out = 0, None, bytearray()
    table = [bytes([i]) for i in range(256)] + [b"", b""]
    while True:
        w = width(len(table), early)
        if at + w > len(bits):
            return None
        code = int(bits[at:at + w], 2)
        at += w
        if code == CLEAR:
            table, prev = table[:FIRST], None
            continue
        if code == EOD:
            return bytes(out)
        if code < len(table):
            s = table[code]
        elif code == len(table) and prev is not None:
            s = table[prev] + table[prev][:1]
        else:
            return None
        if prev is not None:
            if len(table) >= TABLE:
                return None
            table.append(table[prev] + s[:1])
        out += s
        prev = code


# --- inputs ----------------------------------------------------------------------------------

EDGES = [510, 511, 512, 1022, 1023, 1024, 2046, 2047, 2048, 4094, 4095]
FULL = TABLE - FIRST + 1  # the lead that fills the table: 3,839 codes
FULL_TAILS = [[EOD], [65, EOD], [4095, EOD], [65], [4095], [], [CLEAR, 65, EOD],
              [65, CLEAR, 66, EOD], [65, 65, EOD], [4095, CLEAR, 65, EOD], [CLEAR], [CLEAR, 258, EOD],
              [258, EOD]]
EOD_CODES = [65, 66, 258, 67, 260, 68, 69, 70]
# Leads of codes 65 ending at widths 10, 11 and 12 (`cut_lead`), for /EarlyChange 0 and 1:
# the first such lead from 600, 1200 and 2400 codes.
CUT_FROM = [600, 1200, 2400]


def cut_lead(start, early):
    """The first lead from `start` after which one byte and the zero bits up to a byte boundary
    are fewer bits than the next code's width (a lead of even-width codes can't always end on a
    byte boundary: its bit count keeps the parity the 9-bit codes gave it)."""
    lead = start
    while 8 + -len(code_bits([65] * lead, early)) % 8 >= width(FIRST + lead - 1, early):
        lead += 1
    return lead


def inputs():
    """(family, early, lead, codes after the lead, tail bits) for every input, in table
    order."""
    for family, before in [("lzw-first", []), ("lzw-second", [65]), ("lzw-third", [65, 66]),
                           ("lzw-clear", [65, 66, CLEAR]), ("lzw-initial", [CLEAR])]:
        for c in range(512):
            yield family, 1, 0, before + [c, EOD], ""
    for early in (0, 1):
        for n in EDGES:
            lead = n - FIRST + 1
            top = (1 << width(n, early)) - 1
            for c in sorted({n - 1, n, n + 1, top}):
                if c <= top:
                    yield "lzw-edge", early, lead, [c, EOD], ""
    for early in (0, 1):
        for n in EDGES:
            lead = n - FIRST
            top = (1 << width(n, early)) - 1
            for c in sorted({n - 1, n, n + 1, top}):
                if c <= top:
                    yield "lzw-edge-b", early, lead, [66, c, EOD], ""
    for early in (0, 1):
        for codes in FULL_TAILS:
            yield "lzw-full", early, FULL, codes, ""
    for k in range(9):
        free = -9 * k % 8
        for v in range(1 << free):
            yield "lzw-eod", 1, 0, EOD_CODES[:k], format(v, "0%db" % free) if free else ""
    for k in (0, 8):
        for b in range(256):
            yield "lzw-cut", 1, 0, EOD_CODES[:k], format(b, "08b")
    for early in (0, 1):
        for start in CUT_FROM:
            lead = cut_lead(start, early)
            for b in range(256):
                yield "lzw-cut", early, lead, [], format(b, "08b")


def data(early, lead, codes, tail):
    return pack([65] * lead + codes, early, tail)


def entries(early):
    return b"/Filter /LZWDecode" + (b"" if early else b" /DecodeParms << /EarlyChange 0 >>")


# --- the engines -----------------------------------------------------------------------------


def build(rows):
    """A file with a catalog (1), an empty page tree (2) and one stream per row from 3."""
    out = bytearray(b"%PDF-1.7\n")
    offsets = []
    objs = [b"<< /Type /Catalog /Pages 2 0 R >>\nendobj\n", b"<< /Type /Pages /Kids [] /Count 0 >>\nendobj\n"]
    for i, obj in enumerate(objs):
        offsets.append(len(out))
        out += b"%d 0 obj\n" % (i + 1) + obj
    for i, (_, early, lead, codes, tail) in enumerate(rows):
        d = data(early, lead, codes, tail)
        offsets.append(len(out))
        out += b"%d 0 obj\n<< /Length %d %s >>\nstream\n" % (i + 3, len(d), entries(early))
        out += d + b"\nendstream\nendobj\n"
    xref = len(out)
    n = len(offsets) + 1
    out += b"xref\n0 %d\n0000000000 65535 f \n" % n
    for o in offsets:
        out += b"%010d 00000 n \n" % o
    out += b"trailer\n<< /Size %d /Root 1 0 R >>\nstartxref\n%d\n%%%%EOF\n" % (n, xref)
    return bytes(out)


def qpdf_batch(rows, path):
    with open(path, "wb") as f:
        f.write(build(rows))
    run = subprocess.run(["qpdf", "--json=2", "--json-key=qpdf", "--json-stream-data=inline",
                          "--decode-level=all", path], capture_output=True)
    try:
        objects = json.loads(run.stdout)["qpdf"][1]
    except (ValueError, KeyError, IndexError):
        return None
    got = []
    for i in range(len(rows)):
        stream = objects.get("obj:%d 0 R" % (i + 3), {}).get("stream")
        if stream is None or "data" not in stream or "/Filter" in stream["dict"]:
            got.append("x")
        else:
            got.append(base64.b64decode(stream["data"]).hex())
    return got


def qpdf(rows, path):
    """qpdf's readings; a batch qpdf gives no JSON for is split until each input is read
    alone."""
    got = qpdf_batch(rows, path)
    if got is not None:
        return got
    if len(rows) == 1:
        return ["x"]
    half = len(rows) // 2
    return qpdf(rows[:half], path) + qpdf(rows[half:], path)


def mutool_batch(rows, path, script):
    with open(path, "wb") as f:
        f.write(build(rows))
    run = subprocess.run(["mutool", "run", script, path], capture_output=True)
    got = [None] * len(rows)
    for line in run.stdout.decode().splitlines():
        num, hexed = line.split("\t")
        got[int(num) - 3] = hexed
    return got, run.stderr.strip()


def mutool(rows, path, script):
    """mutool's readings; every reading, and every object the batch printed no line for, is read
    again alone, and a warning (or no line alone either) makes it `x` (PR #1338 S1.6)."""
    got, _ = mutool_batch(rows, path, script)
    for i, reading in enumerate(got):
        if reading != "x":
            alone, warned = mutool_batch([rows[i]], path, script)
            got[i] = "x" if warned or alone[0] is None else alone[0]
    return got


def read(rows, scratch, script, name):
    path = os.path.join(scratch, name)
    return list(zip(qpdf(rows, path), mutool(rows, path, script)))


def version(cmd):
    run = subprocess.run(cmd, capture_output=True, text=True)
    return (run.stdout + run.stderr).splitlines()[0].strip()


def short(reading, lead):
    """`reading`, with the lead's decoded bytes written as `+` when it starts with them."""
    head = "41" * lead
    if lead and reading != "x" and reading.startswith(head):
        return "+" + reading[len(head):]
    return reading


def main():
    scratch = tempfile.mkdtemp(prefix="lzw-", dir=sys.argv[1])
    script = os.path.join(scratch, "decoded.js")
    with open(script, "w") as f:
        f.write(MUTOOL_JS)
    rows = list(inputs())
    readings = []
    for at in range(0, len(rows), BATCH):
        readings += read(rows[at:at + BATCH], scratch, script, "batch.pdf")
    for i in random.Random(997).sample(range(len(rows)), SAMPLE):
        alone = read([rows[i]], scratch, script, "one.pdf")[0]
        if alone != readings[i]:
            sys.exit("row %d reads %s alone, %s batched" % (i, alone, readings[i]))
    print("# %s; %s; %d inputs; readings are the decoded bytes in hex, x for none"
          % (version(["qpdf", "--version"]), version(["mutool", "-v"]), len(rows)))
    print("family\tearly\tlead\tcodes\ttail\tinitial\tiso\tqpdf\tmutool")
    for (family, early, lead, codes, tail), (q, m) in zip(rows, readings):
        iso = iso_lzw(data(early, lead, codes, tail), early)
        iso = "x" if iso is None else iso.hex()
        initial = int(([65] * lead + codes)[:1] == [CLEAR])
        print("%s\t%d\t%d\t%s\t%s\t%d\t%s\t%s\t%s" % (family, early, lead, " ".join(map(str, codes)), tail,
                                                  initial, short(iso, lead), short(q, lead), short(m, lead)))
    shutil.rmtree(scratch)


if __name__ == "__main__":
    main()
