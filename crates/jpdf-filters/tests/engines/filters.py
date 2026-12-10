"""Engine table for the lenient readings of ASCIIHexDecode, RunLengthDecode, the abbreviated
filter names and the `/DecodeParms` shapes (#985, ADR 0025 points 2 and 4; P14).

For every input below, a stream object `<< /Length N <entries> >>` with the input's data is
read by qpdf and mutool, decoded. Each engine's reading is the decoded bytes (hex), or `x` when
it gives none: qpdf leaves `/Filter` in the stream dictionary when it can't decode the data (it
re-processes the stream unfiltered), and exits without JSON for some inputs (read alone, those
are `x`); mutool throws, or warns and gives no bytes (an empty reading is read again alone, and
any warning makes it `x`). The `iso` column is ISO 32000-2's strict reading, computed here by
this script on its own (specs/core/filters.md items 1 and 3, the reading jpdf had before #985):
§7.4.2, §7.4.5, §7.3.8.2 (Table 5) and Table 6's full names, or `x` when the input breaks them.
crates/jpdf-filters/tests/engine_table.rs reads every row through jpdf-syntax and jpdf-filters
with the same object bytes.

Families (the `family` column):
- `hex-sweep`: every one of the 256 byte values in five places of an ASCIIHexDecode input:
  first (`b41>`), between the digits of a pair (`4b1>`), between pairs (`41b42>`), last with no
  `>` after a whole pair (`41b`) and after a lone digit (`4b`): 1,280 inputs.
- `hex-seq`: every sequence of 0 to 4 bytes over one byte of each class the sweep and the rule
  tell apart (`4`, SP, NUL, BS, VT, `g`, `>`; 2,801), alone and followed by eight spaces (the
  unbounded white space at the end): 5,602 inputs.
- `rl`: RunLengthDecode: every length byte 0 to 255 followed by k bytes `a` for k in 0 to 3,
  and for the lengths 128 to 255 and the literal lengths in `LITERALS` also for k the run's
  own length minus one, the length and one more; each then followed by the end or by 128,
  alone and after a whole literal run (`\\x00a`).
- `name`: `/Filter` spelled as each Table 6 full name of the five filters that decode here and
  its Table 92 abbreviation, in other cases and as near names, alone and in arrays, each with
  data that its filter decodes to known bytes. CCITTFaxDecode and DCTDecode (`CCF`, `DCT`) are
  image filters, which the pipeline doesn't run (it stops before them), so they are not here.
- `parms`: `/DecodeParms` values (absent, null, a PNG predictor dictionary P, an empty
  dictionary, arrays of 0 to 3 entries of null, P, an empty dictionary and one value of each
  other type, and one value of each other type: an integer, a real, a string, a boolean, a name) after `/Filter /FlateDecode`, `[/FlateDecode]` and `[/FlateDecode /FlateDecode]`, with
  data whose reading shows which parameters each stage used. FlateDecode, because qpdf refuses
  to decode an ASCIIHexDecode stream that has any parameter dictionary.

Many inputs go into one file (one object each, a correct cross-reference table); a fixed sample
is also read one object per file, and the script stops if any reading differs, so batching
changes nothing.

Run from the repository root, with a scratch directory outside the git tree:
    python3 -I crates/jpdf-filters/tests/engines/filters.py <scratch dir> \\
        > crates/jpdf-filters/tests/engines/filters.tsv
"""

import base64
import itertools
import json
import os
import random
import shutil
import subprocess
import sys
import zlib

BATCH = 500
SAMPLE = 300
WHITE = b"\x00\t\n\x0c\r "  # ISO 32000-2 Table 1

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

# --- ISO 32000-2's strict readings -----------------------------------------------------------


def iso_hex(data):
    """§7.4.2: digit pairs, Table 1 white space ignored, `>` ends; an odd last digit is followed
    by 0."""
    out, high = bytearray(), None
    for b in data:
        c = bytes([b])
        if c == b">":
            if high is not None:
                out.append(high << 4)
            return bytes(out)
        if b in WHITE:
            continue
        if c not in b"0123456789abcdefABCDEF":
            return None
        if high is None:
            high = int(c, 16)
        else:
            out.append(high << 4 | int(c, 16))
            high = None
    return None


def iso_rl(data):
    """§7.4.5: L 0 to 127 copies L + 1 bytes, 129 to 255 repeats the next byte 257 - L times,
    128 ends."""
    out, at = bytearray(), 0
    while at < len(data):
        n = data[at]
        if n == 128:
            return bytes(out)
        if n < 128:
            run = data[at + 1:at + 2 + n]
            if len(run) != n + 1:
                return None
            out += run
            at += 2 + n
        else:
            if at + 1 >= len(data):
                return None
            out += bytes([data[at + 1]]) * (257 - n)
            at += 2
    return None


def png(data, columns):
    """§7.4.4.4: PNG rows of `columns` 8-bit samples, one colour, each after its algorithm
    byte."""
    size = columns + 1
    if len(data) % size:
        return None
    out, prev = bytearray(), bytes(columns)
    for r in range(0, len(data), size):
        alg, row = data[r], bytearray(data[r + 1:r + size])
        if alg > 4:
            return None
        for i in range(columns):
            a = row[i - 1] if i else 0
            b, c = prev[i], (prev[i - 1] if i else 0)
            if alg == 1:
                row[i] = (row[i] + a) % 256
            elif alg == 2:
                row[i] = (row[i] + b) % 256
            elif alg == 3:
                row[i] = (row[i] + (a + b) // 2) % 256
            elif alg == 4:
                p = a + b - c
                pa, pb, pc = abs(p - a), abs(p - b), abs(p - c)
                row[i] = (row[i] + (a if pa <= pb and pa <= pc else b if pb <= pc else c)) % 256
        out += row
        prev = bytes(row)
    return bytes(out)


# --- inputs ----------------------------------------------------------------------------------

HEX = b"/Filter /ASCIIHexDecode"
RL = b"/Filter /RunLengthDecode"

# (filter, its Table 92 abbreviation, data, the bytes it decodes to)
LZW_DATA = bytes.fromhex("800b6050220c0c8501")  # ISO 32000-2 §7.4.4.2's example
NAMED = [
    (b"ASCIIHexDecode", b"AHx", b"414243>", b"ABC"),
    (b"ASCII85Decode", b"A85", b"87cUR~>", b"Hell"),
    (b"LZWDecode", b"LZW", LZW_DATA, b"-----A---B"),
    (b"FlateDecode", b"Fl", zlib.compress(b"hello"), b"hello"),
    (b"RunLengthDecode", b"RL", b"\x02abc\x80", b"abc"),
]


def spellings(full, abbr):
    """The full name, the abbreviation, and the near names of both."""
    near = {abbr, abbr.lower(), abbr.upper(), abbr[:1] + abbr[1:].lower(), abbr + b"Decode",
            full, full[:-len(b"Decode")], full.lower(), full.upper()}
    return sorted(near)


def name_inputs():
    full_names = {f for f, _, _, _ in NAMED}
    for full, abbr, data, plain in NAMED:
        for n in spellings(full, abbr):
            ok = n in full_names
            yield b"/Filter /" + n, data, plain if ok else None
            yield b"/Filter [/" + n + b"]", data, plain if ok else None
    hexed = b"3431343234333e>"  # ASCIIHexDecode twice gives ABC
    for a, b in itertools.product([b"AHx", b"ASCIIHexDecode", b"ahx"], repeat=2):
        ok = a == b == b"ASCIIHexDecode"
        yield b"/Filter [/" + a + b" /" + b + b"]", hexed, b"ABC" if ok else None
    # An abbreviation's parameters: the PNG rows (see `parms`) read with the predictor or not.
    yield b"/Filter /Fl /DecodeParms " + P, zlib.compress(ROWS), None
    yield b"/Filter [/Fl] /DecodeParms [" + P + b"]", zlib.compress(ROWS), None


def hex_inputs():
    for before, after in [(b"", b"41>"), (b"4", b"1>"), (b"41", b"42>"), (b"41", b""), (b"4", b"")]:
        for b in range(256):
            yield "hex-sweep", HEX, before + bytes([b]) + after
    reps = [b"4", b" ", b"\x00", b"\x08", b"\x0b", b"g", b">"]
    seqs = [b"".join(s) for n in range(5) for s in itertools.product(reps, repeat=n)]
    assert len(seqs) == 2801
    for s in seqs:
        for tail in (b"", b" " * 8):
            yield "hex-seq", HEX, s + tail


# Literal lengths whose run also ends one byte short, exactly and one byte long: the shortest
# ones, one in the middle and the longest (every length is in the sweep with 0 to 3 bytes).
LITERALS = {0, 1, 2, 3, 4, 63, 126, 127}


def rl_inputs():
    for n in range(256):
        need = n + 1 if n < 128 else 0 if n == 128 else 1
        ends = {max(need - 1, 0), need, need + 1} if n >= 128 or n in LITERALS else set()
        for k in sorted({0, 1, 2, 3} | ends):
            for end in (b"", b"\x80"):
                for before in (b"", b"\x00a"):
                    yield "rl", RL, before + bytes([n]) + b"a" * k + end


# PNG rows for `/Predictor 12 /Columns 2`: None (A B), then Up (+1 +1): A B B C.
ROWS = bytes([0, 0x41, 0x42, 2, 1, 1])
P = b"<< /Predictor 12 /Columns 2 >>"
EMPTY = b"<< >>"
# Each `/DecodeParms` value: absent (None), null, a dictionary, an array (a list of its elements,
# each null, a dictionary or another value), or another type (a string of its text).
# The other types: an integer, a real, a string, a boolean, a name (and arrays in arrays). A
# reference is not here: jpdf-filters reads it as `Unsupported` (it has no resolver yet).
OTHERS = ["5", "5.0", "(P)", "true", "/P"]
PARMS = ([None, "null", P, EMPTY, [], ["null"], [P], [EMPTY], ["null", "null"], [P, "null"],
          ["null", P], [P, P], [EMPTY, "null"], ["null", EMPTY], ["null", "null", "null"], ["[]"],
          ["[]", "null"], ["null", "[]"]]
         + OTHERS + [[o] for o in OTHERS] + [[o, "null"] for o in OTHERS]
         + [["null", o] for o in OTHERS])


def text(value):
    if isinstance(value, list):
        return b"[" + b" ".join(text(v) for v in value) + b"]"
    return value if isinstance(value, bytes) else value.encode()


def iso_parms(n, array, parms):
    """Each of `n` stages' parameters (None: the defaults) by Table 5 as specs/core/filters.md
    item 1 reads it, or None for a refused shape."""
    if parms is None or parms == "null":
        return [None] * n
    if isinstance(parms, bytes):
        return [parms] if n == 1 else None
    if isinstance(parms, list) and array and len(parms) == n:
        if all(p == "null" or isinstance(p, bytes) for p in parms):
            return [None if p == "null" else p for p in parms]
    return None


def iso_flate(data, stages):
    """FlateDecode for each stage, with its PNG predictor if its parameters name one."""
    for parms in stages:
        try:
            data = zlib.decompress(data)
        except zlib.error:
            return None
        if parms == P:
            data = png(data, 2)
            if data is None:
                return None
    return data


def parms_inputs():
    once, twice = zlib.compress(ROWS), zlib.compress(zlib.compress(ROWS))
    for filt, n, array, data in [(b"/FlateDecode", 1, False, once), (b"[/FlateDecode]", 1, True, once),
                                 (b"[/FlateDecode /FlateDecode]", 2, True, twice)]:
        for parms in PARMS:
            entries = b"/Filter " + filt + (b"" if parms is None else b" /DecodeParms " + text(parms))
            stages = iso_parms(n, array, parms)
            yield "parms", entries, data, None if stages is None else iso_flate(data, stages)


def inputs():
    """(family, dictionary entries, data, ISO's reading or None) for every input, in table
    order."""
    for family, entries, data in hex_inputs():
        yield family, entries, data, iso_hex(data)
    for family, entries, data in rl_inputs():
        yield family, entries, data, iso_rl(data)
    for entries, data, plain in name_inputs():
        yield "name", entries, data, plain
    yield from parms_inputs()


# --- the engines -----------------------------------------------------------------------------


def build(rows):
    """A file with a catalog (1), an empty page tree (2) and one stream per row from 3."""
    out = bytearray(b"%PDF-1.7\n")
    offsets = []
    objs = [b"<< /Type /Catalog /Pages 2 0 R >>\nendobj\n", b"<< /Type /Pages /Kids [] /Count 0 >>\nendobj\n"]
    for i, obj in enumerate(objs):
        offsets.append(len(out))
        out += b"%d 0 obj\n" % (i + 1) + obj
    for i, (_, entries, data, _) in enumerate(rows):
        offsets.append(len(out))
        out += b"%d 0 obj\n<< /Length %d %s >>\nstream\n" % (i + 3, len(data), entries)
        out += data + b"\nendstream\nendobj\n"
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
    got = ["x"] * len(rows)
    for line in run.stdout.decode().splitlines():
        num, hexed = line.split("\t")
        got[int(num) - 3] = hexed
    return got, run.stderr.strip()


def mutool(rows, path, script):
    got, _ = mutool_batch(rows, path, script)
    for i, reading in enumerate(got):
        if reading == "":
            _, warned = mutool_batch([rows[i]], path, script)
            if warned:
                got[i] = "x"
    return got


def read(rows, scratch, script, name):
    path = os.path.join(scratch, name)
    return list(zip(qpdf(rows, path), mutool(rows, path, script)))


def version(cmd):
    run = subprocess.run(cmd, capture_output=True, text=True)
    return (run.stdout + run.stderr).splitlines()[0].strip()


def main():
    scratch = sys.argv[1]
    os.makedirs(scratch, exist_ok=True)
    script = os.path.join(scratch, "decoded.js")
    with open(script, "w") as f:
        f.write(MUTOOL_JS)
    rows = list(inputs())
    readings = []
    for at in range(0, len(rows), BATCH):
        readings += read(rows[at:at + BATCH], scratch, script, "batch.pdf")
    for i in random.Random(985).sample(range(len(rows)), SAMPLE):
        alone = read([rows[i]], scratch, script, "one.pdf")[0]
        if alone != readings[i]:
            sys.exit("row %d reads %s alone, %s batched" % (i, alone, readings[i]))
    print("# %s; %s; %d inputs; readings are the decoded bytes in hex, x for none"
          % (version(["qpdf", "--version"]), version(["mutool", "-v"]), len(rows)))
    print("family\tentries\tdata\tiso\tqpdf\tmutool")
    for (family, entries, data, iso), (q, m) in zip(rows, readings):
        print("%s\t%s\t%s\t%s\t%s\t%s" % (family, entries.decode(), data.hex(),
                                          "x" if iso is None else iso.hex(), q, m))
    shutil.rmtree(scratch)


if __name__ == "__main__":
    main()
