"""Engine table for a hybrid file whose `/Prev` names the cross-reference stream its `/XRefStm`
already names (#1028, P14, ADR 0025 point 2; specs/core/xref.md, Hybrid files).

Each file is a hybrid file (ISO 32000-2 §7.5.8.4): a table at `startxref` listing objects 0 to
2 and 6 to 8, and a cross-reference stream at S listing objects 3 (the page) and 5 (itself), so an engine
that never reads the stream finds no page. The rows vary:

- `trailer`, the table's trailer: `stm` (`/XRefStm S`), `prev` (`/Prev S`), `both`
  (`/XRefStm S /Prev S`), each with `/Root 1 0 R`; and the same three with `-noroot`, with no
  `/Root` in the table's trailer.
- `dict`, what the stream's dictionary holds besides its own keys: `-` nothing; `prev`, a
  `/Prev` to an older table at P listing object 9 (a string no other section lists); `root`,
  `/Root 6 0 R`, a second catalog whose page tree holds two pages; `both`, the two.

Each file is read by qpdf (`--show-xref`, `--show-npages`), mutool (`show xref`, `pages`) and
pdfinfo (`Pages:`), recording each engine's whole reading: the in-use entries it lists, as the
object bodies their offsets hold, its page count (1 under catalog 1, 2 under catalog 6), and its
warnings.

Object bodies (the labels of the `qpdf` and `mutool` columns): 1 the catalog (`c`), 2 its page
tree (`t`), 3 the page (`a`), 6 the second catalog (`d`), 7 its page tree (`u`), 8 its second
page (`b`), 9 the string only P lists (`o`), 5 the stream (`x`). crates/jpdf-syntax/src/
xref_stream_tests.rs builds the same files; the `fnv` column (FNV-1a of the file) ties the two.

Run from the repository root, with a scratch directory outside the git tree:
    python3 -I crates/jpdf-syntax/tests/engines/prev_xrefstm.py <scratch dir> \
        > crates/jpdf-syntax/tests/engines/prev_xrefstm.tsv
"""

import os
import re
import shutil
import subprocess
import sys

TRAILERS = ["stm", "prev", "both", "stm-noroot", "prev-noroot", "both-noroot"]
DICTS = ["-", "prev", "root", "both"]

OBJECTS = [
    (1, b"<< /Type /Catalog /Pages 2 0 R >>", "c"),
    (2, b"<< /Type /Pages /Kids [3 0 R] /Count 1 >>", "t"),
    (3, b"<< /Type /Page /Parent 2 0 R /Resources << >> /MediaBox [0 0 10 10] >>", "a"),
    (6, b"<< /Type /Catalog /Pages 7 0 R >>", "d"),
    (7, b"<< /Type /Pages /Kids [3 0 R 8 0 R] /Count 2 >>", "u"),
    (8, b"<< /Type /Page /Parent 7 0 R /Resources << >> /MediaBox [0 0 20 20] >>", "b"),
    (9, b"(old)", "o"),
]


def fnv1a64(data):
    """FNV-1a, 64 bits: ties the test's file to this one by content (the `fnv` column)."""
    h = 0xCBF29CE484222325
    for b in data:
        h = ((h ^ b) * 0x100000001B3) & 0xFFFFFFFFFFFFFFFF
    return f"{h:016x}"


def record(kind, offset):
    """One entry of `/W [1 2 1]`: type, a two-byte offset, generation 0."""
    return bytes([kind, offset >> 8, offset & 0xFF, 0])


def build(trailer, dict_rest):
    """The file of one row, and a map from each object body's offset to its label."""
    data = bytearray(b"%PDF-1.7\n")
    offs, labels = {}, {}
    for num, body, label in OBJECTS:
        offs[num] = len(data)
        labels[len(data)] = label
        data += b"%d 0 obj\n%s\nendobj\n" % (num, body)
    # The older table at P: object 9 alone.
    p = len(data)
    data += b"xref\n0 1\n0000000000 65535 f\r\n9 1\n%010d 00000 n\r\n" % offs[9]
    data += b"trailer\n<< /Size 10 /Root 1 0 R >>\n"
    s = len(data)
    labels[s] = "x"
    extra = b""
    if dict_rest in ("prev", "both"):
        extra += b" /Prev %d" % p
    if dict_rest in ("root", "both"):
        extra += b" /Root 6 0 R"
    recs = record(1, offs[3]) + record(1, s)
    data += (b"5 0 obj\n<< /Type /XRef /W [1 2 1] /Size 10 /Index [3 1 5 1]%s /Length %d >>\n"
             b"stream\n" % (extra, len(recs)) + recs + b"\nendstream\nendobj\n")
    at = len(data)
    data += b"xref\n0 3\n0000000000 65535 f\r\n"
    for n in (1, 2):
        data += b"%010d 00000 n\r\n" % offs[n]
    data += b"6 3\n"
    for n in (6, 7, 8):
        data += b"%010d 00000 n\r\n" % offs[n]
    keys = b"/Size 10"
    if not trailer.endswith("-noroot"):
        keys += b" /Root 1 0 R"
    kind = trailer.removesuffix("-noroot")
    if kind in ("stm", "both"):
        keys += b" /XRefStm %d" % s
    if kind in ("prev", "both"):
        keys += b" /Prev %d" % s
    data += b"trailer\n<< %s >>\nstartxref\n%d\n%%%%EOF\n" % (keys, at)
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
    return view(entries), pages, warnings(err + err2, name)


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
    print("trailer\tdict\tfnv\tqpdf\tqpdf_pages\tqpdf_warn\tmutool\tmutool_pages\tmutool_warn"
          "\tpdfinfo_pages\tpdfinfo_warn")
    for i, (trailer, dict_rest) in enumerate((t, d) for t in TRAILERS for d in DICTS):
        data, labels = build(trailer, dict_rest)
        path = os.path.join(scratch, f"r{i}.pdf")
        with open(path, "wb") as f:
            f.write(data)
        cells = [*qpdf(path, labels), *mutool(path, labels), *pdfinfo(path)]
        print("\t".join([trailer, dict_rest, fnv1a64(data), *cells]))


if __name__ == "__main__":
    main()
