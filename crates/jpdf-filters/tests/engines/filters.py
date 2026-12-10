"""Engine table for ASCIIHexDecode with no `>` (#985, ADR 0025 points 2 and 4; P14).

For every input below, a stream object `<< /Length N <entries> >>` (`/Filter /ASCIIHexDecode` but
for `hex-parms`) whose data is
`41` repeated `lead` times and then the input's bytes is read by qpdf and mutool, decoded. Each
engine's reading is the decoded bytes (hex), or `x` when it gives none: qpdf leaves `/Filter` in
the stream dictionary when it can't decode the data (it re-processes the stream unfiltered), and
exits without JSON for some inputs (read alone, those are `x`); mutool throws, or warns and
gives no bytes (an empty reading is read again alone, and any warning makes it `x`). The `iso`
column is ISO 32000-2's strict reading (§7.4.2, specs/core/filters.md item 3 as it was before
#985), computed here by this script on its own. A reading of a `lead` row that starts with the
lead's bytes (`A` repeated) is written as `+` and the rest. mutool's readings are each read
again alone, and any warning makes one `x` (an engine that warns did not read the data as
written; qpdf, which then keeps the stream unfiltered, gives none). crates/jpdf-filters/tests/
engine_table.rs rebuilds every input and reads it through jpdf-syntax and jpdf-filters.

Families (the `family` column):
- `hex-sweep`: every one of the 256 byte values in five places: first (`b41>`), between the
  digits of a pair (`4b1>`), between pairs (`41b42>`), last with no `>` after a whole pair
  (`41b`) and after a lone digit (`4b`): 1,280 inputs.
- `hex-long`: the last two places again after leads of 254, 255 and 256 pairs, so the decoded
  length straddles 256 bytes, where mutool may return the bytes it decoded before an error:
  1,536 inputs.
- `hex-pairs`: every pair of the 22 digits (`0`-`9`, `a`-`f`, `A`-`F`) with no `>`: 484
  inputs.
- `hex-seq`: every sequence of 0 to 4 bytes over one byte of each class the sweep and the rule
  tell apart by role (the digits `4`, `a` and `F` for a decimal, a lower-case and an upper-case
  digit, whose values `hex-pairs` covers; SP; NUL; BS; VT; `g`; `>`: 7,381), alone and followed
  by eight spaces: 14,762 inputs.
- `hex-ws`: every sequence of 0 to 3 of those bytes with eight spaces (the unbounded white
  space) put in each gap, first and last included: 3,178 inputs.
- `hex-parms`: the stage with a parameter dictionary or null (`/DecodeParms` null, empty, with
  an unknown entry, with a default entry; in a `/Filter` array of one and of two stages), with
  data ending with and without `>`: 52 inputs.

Many inputs go into one file (one object each, a correct cross-reference table); a fixed sample
is also read one object per file, and the script stops if any reading differs, so batching
changes nothing.

Run from the repository root, with a scratch directory outside the git tree (the script works in
a new directory inside it and removes only that):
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
import tempfile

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


# --- inputs ----------------------------------------------------------------------------------

HEX = b"/Filter /ASCIIHexDecode"
LEADS = [254, 255, 256]
DIGITS = b"0123456789abcdefABCDEF"
REPS = [b"4", b"a", b"F", b" ", b"\x00", b"\x08", b"\x0b", b"g", b">"]
PLACES = [(b"", b"41>"), (b"4", b"1>"), (b"41", b"42>"), (b"41", b""), (b"4", b"")]
SPACES = b" " * 8
# (dictionary entries, data, ISO's reading): the parameter forms, each with data that ends with
# and without `>` (#985, PR #1322 R2.1). Two stages decode the data twice.
TWICE = (b"/Filter [/ASCIIHexDecode /ASCIIHexDecode] /DecodeParms ", [b"3431", b"34313e", b"3431>", b"34313e>"])
PARMS = ([(HEX + b" /DecodeParms " + v, [b"", b"41", b"41>", b"4", b"41 "])
          for v in [b"null", b"<< >>", b"<< /Foo 1 >>", b"<< /Predictor 1 >>"]]
         + [(b"/Filter [/ASCIIHexDecode] /DecodeParms " + v, [b"", b"41", b"41>", b"4"])
            for v in [b"[null]", b"[<< >>]", b"<< >>"]]
         + [(TWICE[0] + v, TWICE[1]) for v in [b"[null null]", b"[<< >> null]", b"[null << >>]"]])


def iso_entries(entries, data):
    """ISO's reading of `data` under `entries` (each a chain ISO allows): once per stage."""
    for _ in range(entries.count(b"/ASCIIHexDecode")):
        if data is None:
            return None
        data = iso_hex(data)
    return data


def inputs():
    """(family, dictionary entries, lead, data after the lead) for every input, in table
    order."""
    for before, after in PLACES:
        for b in range(256):
            yield "hex-sweep", HEX, 0, before + bytes([b]) + after
    for lead in LEADS:
        for before, after in PLACES[3:]:
            for b in range(256):
                yield "hex-long", HEX, lead, before + bytes([b]) + after
    for a in DIGITS:
        for b in DIGITS:
            yield "hex-pairs", HEX, 0, bytes([a, b])
    seqs = [b"".join(s) for n in range(5) for s in itertools.product(REPS, repeat=n)]
    assert len(seqs) == 7381
    for s in seqs:
        for tail in (b"", SPACES):
            yield "hex-seq", HEX, 0, s + tail
    for s in seqs[:820]:  # the sequences of 0 to 3 bytes
        for gap in range(len(s) + 1):
            yield "hex-ws", HEX, 0, s[:gap] + SPACES + s[gap:]
    for entries, datas in PARMS:
        for data in datas:
            yield "hex-parms", entries, 0, data


# --- the engines -----------------------------------------------------------------------------


def build(rows):
    """A file with a catalog (1), an empty page tree (2) and one stream per row from 3."""
    out = bytearray(b"%PDF-1.7\n")
    offsets = []
    objs = [b"<< /Type /Catalog /Pages 2 0 R >>\nendobj\n", b"<< /Type /Pages /Kids [] /Count 0 >>\nendobj\n"]
    for i, obj in enumerate(objs):
        offsets.append(len(out))
        out += b"%d 0 obj\n" % (i + 1) + obj
    for i, (_, entries, lead, data) in enumerate(rows):
        data = b"41" * lead + data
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
    """mutool's readings; every reading is read again alone, and a warning makes it `x` (mutool
    warns where it can't read the data as written, and may still return the bytes it decoded
    before, in 256-byte steps: PR #1322 S2.2; qpdf gives none there)."""
    got, _ = mutool_batch(rows, path, script)
    for i, reading in enumerate(got):
        if reading != "x":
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


def short(reading, lead):
    """`reading`, with the lead's decoded bytes written as `+` when it starts with them."""
    head = "41" * lead
    if lead and reading != "x" and reading.startswith(head):
        return "+" + reading[len(head):]
    return reading


def main():
    scratch = tempfile.mkdtemp(prefix="filters-", dir=sys.argv[1])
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
    print("family\tentries\tlead\tdata\tiso\tqpdf\tmutool")
    for (family, entries, lead, data), (q, m) in zip(rows, readings):
        iso = iso_entries(entries, b"41" * lead + data)
        iso = "x" if iso is None else iso.hex()
        print("%s\t%s\t%d\t%s\t%s\t%s\t%s" % (family, entries.decode(), lead, data.hex(), short(iso, lead),
                                          short(q, lead), short(m, lead)))
    shutil.rmtree(scratch)


if __name__ == "__main__":
    main()
