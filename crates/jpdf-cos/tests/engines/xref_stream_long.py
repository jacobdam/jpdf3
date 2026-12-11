"""Engine table for a cross-reference stream whose data is longer than its records (#1025,
P14, ADR 0025 point 2; specs/core/xref.md item 6).

Builds a one-page file whose cross-reference stream holds the records its `/Index` names
followed by `over` more bytes (a negative `over` cuts that many bytes off the records), for
each section the stream can be (the `startxref` one, an older one a `/Prev` names, a hybrid
file's `/XRefStm`), each `/Index` shape (absent, one subsection, two, and one under a larger `/Size`), each length from one
byte short to two records and one byte over and 100 bytes over, each fill of the extra part (zero bytes, 0xFF
bytes, and records that would list object 5 if an engine read them); and the 256 values of a
single extra byte. Each file is read by qpdf (`--show-xref`, `--show-npages`), mutool (`show
xref`, `pages`) and pdfinfo (`Pages:`), recording each engine's whole reading: the in-use
entries it lists, as the object bodies their offsets hold, its page count, and its warnings.

Object bodies (the labels of the `qpdf` and `mutool` columns): 1 the catalog (`c`), 2 the page
tree root (`t`), 3 the page (`a`, MediaBox 10; `b` in the update of a `prev` file, MediaBox
20), 5 a page no tree names (`o`, MediaBox 50; listed by no section, only by the `rec` fill's
extra records), 4 and 6 the cross-reference streams (`x`). crates/jpdf-cos/tests/
xref_stream_long.rs builds the same files; the `fnv` column (FNV-1a of the file) ties the two.

Run from the repository root, with a scratch directory outside the git tree:
    python3 -I crates/jpdf-cos/tests/engines/xref_stream_long.py <scratch dir> \
        > crates/jpdf-cos/tests/engines/xref_stream_long.tsv
"""

import os
import re
import shutil
import subprocess
import sys

SECTIONS = ["start", "prev", "hybrid"]
# The stream's /Size and /Index: /Index absent (so [0 Size]), one subsection, two, one under a
# /Size of 7, so that object 5, which the `rec` fill's extra records name, is below /Size (R1.2
# of PR #1371), a gap (the page no tree names is object 7, listed after the gap at 5 and 6), a
# subsection of count 0 last and first, and no subsection (S1.1, S1.2 of PR #1371). Each lists
# objects 0 to 4 (and 7 for `gap`), but `empty`, which lists none.
INDEXES = {
    "size": b" /Size 5",
    "one": b" /Size 5 /Index [0 5]",
    "two": b" /Size 5 /Index [0 2 2 3]",
    "big": b" /Size 7 /Index [0 5]",
    "gap": b" /Size 8 /Index [0 5 7 1]",
    "zero-last": b" /Size 5 /Index [0 5 5 0]",
    "zero-first": b" /Size 5 /Index [0 0 0 5]",
    "empty": b" /Size 5 /Index []",
}
# Bytes past the records: one short (the records cut), none, then 1 byte, less than a record
# (2, 3), one record (4), one record and one byte (5), two records (8), two and one (9, past
# ADR 0025 point 2's eight repeats) and 100.
OVERS = [-1, 0, 1, 2, 3, 4, 5, 8, 9, 100]
FILLS = ["zero", "ff", "rec"]

OBJECTS = [
    (1, b"<< /Type /Catalog /Pages 2 0 R >>"),
    (2, b"<< /Type /Pages /Kids [3 0 R] /Count 1 >>"),
    (3, b"<< /Type /Page /Parent 2 0 R /Resources << >> /MediaBox [0 0 10 10] >>"),
    (5, b"<< /Type /Page /Parent 2 0 R /Resources << >> /MediaBox [0 0 50 50] >>"),
]
LABELS = {1: "c", 2: "t", 3: "a", 5: "o"}


def fnv1a64(data):
    """FNV-1a, 64 bits: ties the test's file to this one by content (the `fnv` column)."""
    h = 0xCBF29CE484222325
    for b in data:
        h = ((h ^ b) * 0x100000001B3) & 0xFFFFFFFFFFFFFFFF
    return f"{h:016x}"


def record(kind, offset):
    """One entry of `/W [1 2 1]`: type, a two-byte offset, generation 0."""
    return bytes([kind, offset >> 8, offset & 0xFF, 0])


def extra(over, fill):
    """The bytes after the records for the fills `zero` and `ff` and a sweep value (0 to 255);
    `build` makes the `rec` fill, which needs the offset of the page no tree names."""
    value = {"zero": 0, "ff": 0xFF}.get(fill, fill)
    return bytes([value]) * over


def stream_obj(num, dict_rest, data):
    return (b"%d 0 obj\n<< /Type /XRef /W [1 2 1]%s /Length %d >>\nstream\n" % (num, dict_rest, len(data))
            + data + b"\nendstream\nendobj\n")


def build(section, index, over, fill):
    """The file of one row, and a map from each object body's offset to its label."""
    data = bytearray(b"%PDF-1.7\n")
    offs, labels = {}, {}
    for num, body in OBJECTS:
        offs[num] = len(data)
        labels[len(data)] = LABELS[num]
        # Under `gap`, the page no tree names is object 7.
        data += b"%d 0 obj\n%s\nendobj\n" % (7 if num == 5 and index == "gap" else num, body)
    offs[4] = len(data)
    labels[len(data)] = "x"
    recs = record(0, 0) + b"".join(record(1, offs[n]) for n in (1, 2, 3, 4))
    if index == "gap":
        recs += record(1, offs[5])
    if index == "empty":
        recs = b""
    if over < 0:
        body = recs[:over]
    elif fill == "rec":
        body = recs + (record(1, offs[5]) * 25)[:over]
    else:
        body = recs + extra(over, fill)
    rest = INDEXES[index] + b" /Root 1 0 R"
    data += stream_obj(4, rest, body)
    if section == "start":
        data += b"startxref\n%d\n%%%%EOF\n" % offs[4]
    elif section == "prev":
        data += b"startxref\n%d\n%%%%EOF\n" % offs[4]
        page = len(data)
        labels[page] = "b"
        data += b"3 0 obj\n%s\nendobj\n" % OBJECTS[2][1].replace(b"10 10", b"20 20")
        at = len(data)
        labels[at] = "x"
        update = record(1, page) + record(1, at)
        size = 8 if index == "gap" else 7
        data += stream_obj(6, b" /Size %d /Root 1 0 R /Index [3 1 6 1] /Prev %d" % (size, offs[4]),
                           update)
        data += b"startxref\n%d\n%%%%EOF\n" % at
    else:
        # A hybrid file: the table lists 0 to 2 and the stream object 4; page 3 is listed by
        # the stream alone, so an engine that drops the stream finds no page.
        at = len(data)
        data += b"xref\n0 3\n0000000000 65535 f\r\n"
        for n in (1, 2):
            data += b"%010d 00000 n\r\n" % offs[n]
        data += b"4 1\n%010d 00000 n\r\n" % offs[4]
        size = INDEXES[index].split()[1]
        data += b"trailer\n<< /Size %s /Root 1 0 R /XRefStm %d >>\n" % (size, offs[4])
        data += b"startxref\n%d\n%%%%EOF\n" % at
    return bytes(data), labels


def run(cmd, cwd=None):
    p = subprocess.run(cmd, capture_output=True, text=True, errors="replace", cwd=cwd)
    return p.returncode, p.stdout, p.stderr


def warnings(text, name):
    """The engine's diagnostic lines, the file name taken out, joined by ` | `; `-` for none."""
    lines = [line.replace(name, "F") for line in text.splitlines()
             if line.strip() and line != "qpdf: operation succeeded with warnings"]
    return " | ".join(lines) if lines else "-"


def view(entries):
    return " ".join(f"{n}{label}" for n, label in sorted(entries)) or "-"


def qpdf(path, labels):
    name = os.path.basename(path)
    rc, out, err = run(["qpdf", "--show-xref", name], cwd=os.path.dirname(path))
    if rc not in (0, 3):
        return "x", "x", warnings(err, name)
    entries = []
    for line in out.splitlines():
        m = re.fullmatch(r"(\d+)/0: uncompressed; offset = (\d+)", line)
        if not m:
            sys.exit(f"qpdf: unexpected line {line!r} for {path}")
        entries.append((int(m[1]), labels.get(int(m[2]), "?" + m[2])))
    rc, out, err2 = run(["qpdf", "--show-npages", name], cwd=os.path.dirname(path))
    pages = out.strip() if rc in (0, 3) else "x"
    return view(entries), pages, warnings(err, name)


MUTOOL = shutil.which("mutool")


def mutool(path, labels):
    name = os.path.basename(path)
    cwd = os.path.dirname(path)
    rc, out, err = run([MUTOOL, "show", name, "xref"], cwd=cwd)
    if rc != 0:
        return "x", "x", warnings(err, name)
    entries = []
    for line in out.splitlines():
        m = re.fullmatch(r"(\d+): (\d{10}) (\d{5}) ([nfo-]) ?", line)
        if m is None:
            if line in ("xref",) or re.fullmatch(r"\d+ \d+", line):
                continue
            sys.exit(f"mutool: unexpected line {line!r} for {path}")
        if m[4] == "n":
            entries.append((int(m[1]), labels.get(int(m[2]), "?" + m[2])))
        elif m[4] == "o":
            entries.append((int(m[1]), "z"))
    rc, out, err2 = run([MUTOOL, "pages", name], cwd=cwd)
    # A page mutool fails on is a `<page>` element whose next line is "Failed to gather
    # information for page N" (S1.7 of PR #1371): it shows no page.
    lines = out.splitlines()
    shown = sum(1 for line, nxt in zip(lines, lines[1:] + [""])
                if line.startswith("<page pagenum=") and not nxt.startswith("Failed to gather"))
    pages = str(shown) if rc == 0 else "x"
    return view(entries), pages, warnings(err + err2, name)


def pdfinfo(path):
    name = os.path.basename(path)
    rc, out, err = run(["pdfinfo", name], cwd=os.path.dirname(path))
    pages = next((line.split()[1] for line in out.splitlines() if line.startswith("Pages:")), "x")
    return (pages if rc == 0 else "x"), warnings(err, name)


def rows():
    for section in SECTIONS:
        for index in INDEXES:
            for over in OVERS:
                # No records to cut one byte from under `empty`.
                if over < 0 and index == "empty":
                    continue
                for fill in (["-"] if over <= 0 else FILLS):
                    yield "grid", section, index, over, fill
    for value in range(256):
        yield "sweep", "start", "size", 1, value


def version(cmd):
    _, out, err = run(cmd)
    return (out + err).splitlines()[0].strip()


def main():
    scratch = os.path.abspath(sys.argv[1])
    if MUTOOL is None:
        sys.exit("mutool not found on PATH")
    os.makedirs(scratch, exist_ok=True)
    print("# " + "; ".join(version(c) for c in (["qpdf", "--version"], [MUTOOL, "-v"],
                                                  ["pdfinfo", "-v"])))
    print("family\tsection\tindex\tover\tfill\tfnv\tqpdf\tqpdf_pages\tqpdf_warn\tmutool"
          "\tmutool_pages\tmutool_warn\tpdfinfo_pages\tpdfinfo_warn")
    for i, (family, section, index, over, fill) in enumerate(rows()):
        fill_bytes = fill if family == "sweep" else ("zero" if fill == "-" else fill)
        data, labels = build(section, index, over, fill_bytes)
        path = os.path.join(scratch, f"r{i}.pdf")
        with open(path, "wb") as f:
            f.write(data)
        cells = [*qpdf(path, labels), *mutool(path, labels), *pdfinfo(path)]
        fill_cell = f"{fill:02x}" if family == "sweep" else fill
        print("\t".join([family, section, index, str(over), fill_cell, fnv1a64(data), *cells]))


if __name__ == "__main__":
    main()
