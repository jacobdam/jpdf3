"""Engine table for the start of a stream's data (#796, ADR 0025 points 2, 4 and 5).

For every input below, a stream object `<< /Length 23 >>`, the keyword `stream`, the input's
bytes, then 23 bytes of data (`DATA`, whose first byte is the row's terminator) and
`\\nendstream`, is read by qpdf and mutool as raw (undecoded) data. Each engine's reading is the
offset, from the byte after `stream`, where its data starts in the file, or `x` when it gives
no data (an error, or nothing). Inputs:

- `sweep`: every one of the 256 byte values after each of the 57 prefixes of 0 to 2 bytes over
  SEVEN (the six white-space bytes of ISO 32000-2 Table 1 and VT), followed by `DATA` with a
  regular terminator (14,592 inputs).
- `seq`: every sequence of 0 to 4 bytes over SEVEN (2,801), followed by `DATA` with each
  terminator: a regular byte `a`, a delimiter `(` and `%`; and each again after eight leading
  spaces, the pattern's unbounded part `SP*` (16,806 inputs).

Many inputs go into one file (one object each, a correct cross-reference table); a fixed sample
is also read one object per file, and the script stops if any reading differs, so batching
changes nothing. crates/jpdf-syntax/tests/stream_start.rs reads every row through jpdf-syntax
with the same object bytes.

Run from the repository root, with a scratch directory outside the git tree:
    python3 -I crates/jpdf-syntax/tests/engines/stream_start.py <scratch dir> \\
        > crates/jpdf-syntax/tests/engines/stream_start.tsv
"""

import base64
import itertools
import json
import os
import random
import shutil
import subprocess
import sys

# HT, LF, VT, FF, CR, SP and NUL: the six Table 1 bytes and VT (ADR 0025 point 2's classes).
SEVEN = [0x00, 0x09, 0x0A, 0x0B, 0x0C, 0x0D, 0x20]
TERMINATORS = ["a", "(", "%"]
LEAD = 8
DATA_TAIL = b"bcdefghijklmnopqrstuvw"  # 22 bytes after the terminator: 23 in all
BATCH = 1000
SAMPLE = 300

MUTOOL_JS = """var doc = Document.openDocument(scriptArgs[0]);
var n = doc.countObjects();
for (var i = 3; i < n; i++) {
  var s = "x";
  try {
    var b = doc.newIndirect(i, 0).readRawStream();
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


def inputs():
    """(kind, lead, seq, terminator) for every input, in table order."""
    prefixes = [p for n in range(3) for p in itertools.product(SEVEN, repeat=n)]
    assert len(prefixes) == 57
    for p in prefixes:
        for b in range(256):
            yield ("sweep", 0, bytes(p) + bytes([b]), "a")
    seqs = [s for n in range(5) for s in itertools.product(SEVEN, repeat=n)]
    assert len(seqs) == 2801
    for s in seqs:
        for t in TERMINATORS:
            for lead in (0, LEAD):
                yield ("seq", lead, bytes(s), t)


def body(lead, seq, term):
    """The object's bytes after `N 0 obj\\n`, and where its `stream` keyword ends in them."""
    head = b"<< /Length 23 >>\nstream"
    rest = b" " * lead + seq + term.encode() + DATA_TAIL + b"\nendstream\nendobj\n"
    return head + rest, len(head)


def build(rows):
    """A file with a catalog (1), an empty page tree (2) and one stream per row from 3; returns
    the file and, per row, the offset in it where `stream` ends."""
    out = bytearray(b"%PDF-1.7\n")
    offsets = []
    ends = []
    objs = [b"<< /Type /Catalog /Pages 2 0 R >>\nendobj\n", b"<< /Type /Pages /Kids [] /Count 0 >>\nendobj\n"]
    for i, obj in enumerate(objs):
        offsets.append(len(out))
        out += b"%d 0 obj\n" % (i + 1) + obj
    for i, (_, lead, seq, term) in enumerate(rows):
        offsets.append(len(out))
        out += b"%d 0 obj\n" % (i + 3)
        b, end = body(lead, seq, term)
        ends.append(len(out) + end)
        out += b
    xref = len(out)
    n = len(offsets) + 1
    out += b"xref\n0 %d\n0000000000 65535 f \n" % n
    for o in offsets:
        out += b"%010d 00000 n \n" % o
    out += b"trailer\n<< /Size %d /Root 1 0 R >>\nstartxref\n%d\n%%%%EOF\n" % (n, xref)
    return bytes(out), ends


def start(data, end, got):
    """Where `got` starts in `data`, from `end` (the byte after `stream`), or `x`."""
    if not got:
        return "x"
    k = data.find(got, end)
    assert k >= 0, "an engine returned bytes that are not in the file"
    return str(k - end)


def qpdf(path, count):
    run = subprocess.run(
        ["qpdf", "--json=2", "--json-key=qpdf", "--json-stream-data=inline",
         "--decode-level=none", path],
        capture_output=True,
    )
    got = [b""] * count
    if not run.stdout:
        return got
    objects = json.loads(run.stdout)["qpdf"][1]
    for i in range(count):
        stream = objects.get("obj:%d 0 R" % (i + 3), {}).get("stream")
        if stream is not None and "data" in stream:
            got[i] = base64.b64decode(stream["data"])
    return got


def mutool(path, script, count):
    run = subprocess.run(["mutool", "run", script, path], capture_output=True)
    got = [b""] * count
    for line in run.stdout.decode().splitlines():
        num, hexed = line.split("\t")
        if hexed != "x":
            got[int(num) - 3] = bytes.fromhex(hexed)
    return got


def read(rows, scratch, script, name):
    """Both engines' readings of `rows`, read from one file."""
    data, ends = build(rows)
    path = os.path.join(scratch, name)
    with open(path, "wb") as f:
        f.write(data)
    q = qpdf(path, len(rows))
    m = mutool(path, script, len(rows))
    return [(start(data, e, a), start(data, e, b)) for e, a, b in zip(ends, q, m)]


def version(cmd):
    run = subprocess.run(cmd, capture_output=True, text=True)
    return (run.stdout + run.stderr).splitlines()[0].strip()


def main():
    scratch = sys.argv[1]
    os.makedirs(scratch, exist_ok=True)
    script = os.path.join(scratch, "raw.js")
    with open(script, "w") as f:
        f.write(MUTOOL_JS)
    rows = list(inputs())
    readings = []
    for at in range(0, len(rows), BATCH):
        readings += read(rows[at:at + BATCH], scratch, script, "batch.pdf")
    # The sample, one object per file: batching must not change a reading.
    for i in random.Random(796).sample(range(len(rows)), SAMPLE):
        alone = read([rows[i]], scratch, script, "one.pdf")[0]
        if alone != readings[i]:
            sys.exit("row %d reads %s alone, %s batched" % (i, alone, readings[i]))
    print("# %s; %s; %d inputs; DATA is the terminator then %s; offsets from the byte after `stream`"
          % (version(["qpdf", "--version"]), version(["mutool", "-v"]), len(rows), DATA_TAIL.decode()))
    print("kind\tlead\tseq\tterm\tqpdf\tmutool")
    for (kind, lead, seq, term), (q, m) in zip(rows, readings):
        print("%s\t%d\t%s\t%s\t%s\t%s" % (kind, lead, seq.hex(), term, q, m))
    shutil.rmtree(scratch)


if __name__ == "__main__":
    main()
