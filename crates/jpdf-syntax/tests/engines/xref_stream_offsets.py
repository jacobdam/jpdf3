"""Engine table for two cross-reference stream readings (#1027, ADR 0025 points 2 and 4).

1. A `startxref`, `/Prev` or `/XRefStm` offset at bytes before a stream section's `5 0 obj`
   header (`prefix` rows): every one of the 256 byte values as one byte there, then every
   sequence of 0 to 3 bytes over the classes that sweep finds (`CLASSES`).
2. A cross-reference stream whose `/Length` is an indirect reference (`length` rows), at each
   of the three offset kinds: the shapes of `LENGTHS`, with direct ones to compare.

Each file has, in this order, a catalog (1), a page tree (2), the page (3, `/MediaBox [0 0 11
11]`), object 4 (the length object of part 2), a second definition of object 3 that no section
lists (`/MediaBox [0 0 99 99]`) and the cross-reference stream (5), whose records list
objects 4, 5, 0, 1, 2 and 3 in that order (`/Index [4 2 0 4]`), so the page's record is the
last 6 bytes of the data. An engine that reads the stream section reads the page as 11 wide; a
repair (a scan for `N G obj`, the last definition kept) reads it as 99. Each engine's cell is
the page width it reads (`11`, `99`), `x` when it fails, with `w` after it when it printed any
warning. The file is the one crates/jpdf-syntax/tests/xref_stream_offsets.rs builds; the `fnv`
column (FNV-1a of the file) ties the two.

- `startxref`: the stream is the file's only section.
- `prev`: the stream is an older section, which a newer table (object 6 only, `/Root 1 0 R`)
  names by `/Prev`.
- `xrefstm`: a hybrid file: the table lists objects 0 to 2 and its trailer names the stream by
  `/XRefStm`; the stream has no `/Root`.

Run from the repository root, with a scratch directory:
    python3 -I crates/jpdf-syntax/tests/engines/xref_stream_offsets.py target/scratch/xso \
        > crates/jpdf-syntax/tests/engines/xref_stream_offsets.tsv
"""

import itertools
import os
import re
import shutil
import subprocess
import sys
import tempfile

KINDS = ["startxref", "prev", "xrefstm"]

# One byte of each class the 256-value sweep finds (point 2: the values qpdf and mutool read
# alike at all three kinds): the six Table 1 white-space bytes (each its own, as a comment
# ends at CR or LF); VT, `+` and `1` to `9` (qpdf reads the section, mutool repairs; VT, `1`
# and `+` stand for them, `+` apart since it reads otherwise after a digit, S1.5 of PR #1498:
# `0+5` is no integer); `0` (all read it: `05` is the integer 5); `%` (a comment, split from
# the rest); every other byte (`a`), where both repair, with `-` apart as the other sign.
CLASSES = [0x00, 0x09, 0x0A, 0x0C, 0x0D, 0x20, 0x0B, 0x31, 0x2B, 0x2D, 0x30, 0x25, 0x61]
LEAD = 8  # the sequences again after eight spaces: the rule's skip is unbounded

DATA_LEN = 36  # six records of /W [1 4 1]

# Part 2: the `/Length` value (`None`: no `/Length` key) and object 4's body (`free`: the
# right length in the file, a free record in the stream).
LENGTHS = [
    ("direct", "%d" % DATA_LEN, "0"),
    # Direct lengths that don't span the data, to compare the indirect ones with.
    ("absent", None, "0"),
    ("direct-short", "%d" % (DATA_LEN - 1), "0"),
    ("direct-name", "/L", "0"),
    ("ref", "4 0 R", "%d" % DATA_LEN),
    ("ref-short", "4 0 R", "%d" % (DATA_LEN - 1)),
    ("ref-over", "4 0 R", "%d" % (DATA_LEN + 1)),
    ("ref-past-end", "4 0 R", "100000"),
    ("ref-zero", "4 0 R", "0"),
    ("ref-negative", "4 0 R", "-1"),
    ("ref-real", "4 0 R", "%d.0" % DATA_LEN),
    ("ref-name", "4 0 R", "/L"),
    ("ref-null", "4 0 R", "null"),
    ("ref-ref", "4 0 R", "6 0 R"),
    ("ref-free", "4 0 R", "free"),
    ("ref-missing", "9 0 R", "%d" % DATA_LEN),
    ("ref-gen", "4 1 R", "%d" % DATA_LEN),
    ("ref-self", "5 0 R", "%d" % DATA_LEN),
]


def fnv1a64(data):
    h = 0xCBF29CE484222325
    for b in data:
        h = ((h ^ b) * 0x100000001B3) & 0xFFFFFFFFFFFFFFFF
    return f"{h:016x}"


def rec(kind, a, b):
    return bytes([kind]) + a.to_bytes(4, "big") + bytes([b])


def build(kind, prefix, length, four):
    """The file for one row: offset kind, the bytes before `5 0 obj`, the `/Length` value and
    object 4's body (`free`: present in the file, a free record in the stream)."""
    out = bytearray(b"%PDF-1.7\n")
    offs = {}
    for n, body in [
        (1, b"<< /Type /Catalog /Pages 2 0 R >>"),
        (2, b"<< /Type /Pages /Kids [3 0 R] /Count 1 >>"),
        (3, b"<< /Type /Page /Parent 2 0 R /MediaBox [0 0 11 11] >>"),
        (4, four.replace("free", "%d" % DATA_LEN).encode()),
    ]:
        offs[n] = len(out)
        out += b"%d 0 obj\n%s\nendobj\n" % (n, body)
    out += b"3 0 obj\n<< /Type /Page /Parent 2 0 R /MediaBox [0 0 99 99] >>\nendobj\n"
    at = len(out) + len(prefix)
    four_rec = rec(0, 0, 0) if four == "free" else rec(1, offs[4], 0)
    data = four_rec + rec(1, at, 0) + rec(0, 0, 255)
    data += rec(1, offs[1], 0) + rec(1, offs[2], 0) + rec(1, offs[3], 0)
    assert len(data) == DATA_LEN
    root = b"" if kind == "xrefstm" else b" /Root 1 0 R"
    out += prefix
    length = b"" if length is None else b" /Length " + length.encode()
    out += b"5 0 obj\n<< /Type /XRef /Size 6 /W [1 4 1] /Index [4 2 0 4]%s%s >>\nstream\n" % (
        root, length)
    out += data + b"\nendstream\nendobj\n"
    stream_at = at - len(prefix)
    if kind == "startxref":
        out += b"startxref\n%d\n%%%%EOF\n" % stream_at
    elif kind == "prev":
        out += b"startxref\n%d\n%%%%EOF\n" % stream_at
        six = len(out)
        out += b"6 0 obj\n(six)\nendobj\n"
        table = len(out)
        out += b"xref\n6 1\n%010d 00000 n \n" % six
        out += b"trailer\n<< /Size 7 /Root 1 0 R /Prev %d >>\n" % stream_at
        out += b"startxref\n%d\n%%%%EOF\n" % table
    else:
        table = len(out)
        out += b"xref\n0 3\n0000000000 65535 f \n"
        out += b"%010d 00000 n \n%010d 00000 n \n" % (offs[1], offs[2])
        out += b"trailer\n<< /Size 6 /Root 1 0 R /XRefStm %d >>\n" % stream_at
        out += b"startxref\n%d\n%%%%EOF\n" % table
    return bytes(out)


def rows():
    """(part, kind, prefix, length name) for every row, in table order."""
    for kind in KINDS:
        for b in range(256):
            yield ("prefix", kind, bytes([b]), "direct")
    seqs = [bytes(s) for n in range(4) for s in itertools.product(CLASSES, repeat=n)]
    assert len(seqs) == 2380
    for kind in KINDS:
        for lead in (b"", b" " * LEAD):
            for s in seqs:
                yield ("prefix", kind, lead + s, "direct")
    for kind in KINDS:
        for name, _, _ in LENGTHS:
            yield ("length", kind, b"", name)


def run(cmd, cwd=None):
    p = subprocess.run(cmd, capture_output=True, cwd=cwd)
    return p.returncode, p.stdout.decode("latin-1"), p.stderr.decode("latin-1")


def width(text):
    m = re.search(r"/MediaBox\s*\[\s*0\s+0\s+(\d+)\s+(\d+)\s*\]", text)
    return m.group(1) if m else None


def qpdf(path):
    rc, out, err = run(["qpdf", "--show-object=3", path])
    w = width(out) if rc in (0, 3) else None
    return (w or "x") + ("w" if err.strip() else "")


def mutool(path):
    rc, out, err = run(["mutool", "show", path, "3"])
    w = width(out) if rc == 0 else None
    return (w or "x") + ("w" if err.strip() else "")


def pdfinfo(path):
    rc, out, err = run(["pdfinfo", path])
    m = re.search(r"^Page size:\s+(\d+) x (\d+) pts", out, re.M)
    w = m.group(1) if rc == 0 and m else None
    return (w or "x") + ("w" if err.strip() else "")


def version(cmd):
    _, out, err = run(cmd)
    return (out + err).splitlines()[0].strip()


def main():
    scratch = sys.argv[1]
    os.makedirs(scratch, exist_ok=True)
    # A directory of its own inside `scratch`, removed at the end (S1.9 of PR #1498).
    scratch = tempfile.mkdtemp(prefix="xso-", dir=scratch)
    path = os.path.join(scratch, "probe.pdf")
    lengths = {name: (value, four) for name, value, four in LENGTHS}
    table = list(rows())
    print("# %s; %s; %s; %d rows" % (version(["qpdf", "--version"]), version(["mutool", "-v"]),
                                     version(["pdfinfo", "-v"]), len(table)))
    print("part\tkind\tprefix\tlength\tfnv\tqpdf\tmutool\tpdfinfo")
    for part, kind, prefix, name in table:
        data = build(kind, prefix, *lengths[name])
        with open(path, "wb") as f:
            f.write(data)
        print("%s\t%s\t%s\t%s\t%s\t%s\t%s\t%s" % (part, kind, prefix.hex(), name, fnv1a64(data),
                                                  qpdf(path), mutool(path), pdfinfo(path)))
    shutil.rmtree(scratch)


if __name__ == "__main__":
    main()
