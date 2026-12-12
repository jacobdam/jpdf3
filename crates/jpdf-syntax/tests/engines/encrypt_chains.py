"""Engine table for the newest trailer's /Encrypt decision over chains that
encrypt_trailers.py doesn't build (#869; S1.1, S2.1 and S3.2 of PR #1043): cross-reference
streams and tables in both orders, a long chain, and middle values.

Each file is a base revision (objects 1 catalog, 2 page tree, 3 page with /MediaBox [0 0 10 10],
9 a /Standard R2 encryption dictionary no password opens) and updates that each rewrite page 3
with the next width (11, 12, ...). A section is a table (`t`) or an unfiltered cross-reference
stream (`s`, object 10 + its index). The file is the one crates/jpdf-syntax/tests/encrypt_chains.rs
builds; the `fnv` column ties the two. Columns: the readings of qpdf, mutool and pdfinfo
(encrypt_trailers.py's classifiers: `u` unencrypted, `e` encrypted, `x` an error), then the
width of page 3's /MediaBox each engine shows (`-` when it shows none).

Run from the repository root, with a scratch directory outside the git tree:
    python3 -I crates/jpdf-syntax/tests/engines/encrypt_chains.py <scratch dir> \
        > crates/jpdf-syntax/tests/engines/encrypt_chains.tsv
"""

import os
import re
import subprocess
import sys

sys.path.insert(0, os.path.dirname(os.path.abspath(__file__)))
import encrypt_trailers as et  # noqa: E402

# name, then one (kind, trailer entries) per section, oldest first; /Size and /Prev are added.
CASES = [
    ("table-stream", [("t", "/Root 1 0 R /Encrypt 9 0 R"), ("s", "/Root 1 0 R")]),
    ("table-stream-noroot", [("t", "/Root 1 0 R /Encrypt 9 0 R"), ("s", "")]),
    ("stream-table", [("s", "/Root 1 0 R /Encrypt 9 0 R"), ("t", "/Root 1 0 R")]),
    ("stream-table-noroot", [("s", "/Root 1 0 R /Encrypt 9 0 R"), ("t", "")]),
    ("table-stream-table", [("t", "/Root 1 0 R"), ("s", "/Root 1 0 R /Encrypt 9 0 R"), ("t", "/Root 1 0 R")]),
    ("nine-tables", [("t", "/Root 1 0 R /Encrypt 9 0 R")] + [("t", "/Root 1 0 R")] * 8),
    ("middle-string", [("t", "/Root 1 0 R"), ("t", "/Root 1 0 R /Encrypt (x)"), ("t", "/Root 1 0 R")]),
    ("middle-int", [("t", "/Root 1 0 R"), ("t", "/Root 1 0 R /Encrypt 5"), ("t", "/Root 1 0 R")]),
    ("middle-dict", [("t", "/Root 1 0 R"), ("t", "/Root 1 0 R /Encrypt << >>"), ("t", "/Root 1 0 R")]),
    ("middle-ref-null", [("t", "/Root 1 0 R"), ("t", "/Root 1 0 R /Encrypt 9 0 R /Encrypt null"), ("t", "/Root 1 0 R")]),
    ("newest-value", [("t", "/Root 1 0 R"), ("s", "/Root 1 0 R /Encrypt 9 0 R")]),
]

DICT9 = b"<< /Filter /Standard /V 1 /R 2 /Length 40 /P -4 /O <" + b"11" * 32 + b"> /U <" + b"22" * 32 + b"> >>"


def obj(data, n, body):
    at = len(data)
    data += b"%d 0 obj\n%s\nendobj\n" % (n, body)
    return at


def page(width):
    return b"<< /Type /Page /Parent 2 0 R /MediaBox [0 0 %d 10] >>" % width


def rec(kind, off, gen):
    return bytes([kind]) + off.to_bytes(4, "big") + bytes([gen])


def build(sections):
    data = bytearray(b"%PDF-1.7\n")
    prev = None
    for i, (kind, entries) in enumerate(sections):
        if i == 0:
            offs = [obj(data, 1, b"<< /Type /Catalog /Pages 2 0 R >>"), obj(data, 2, b"<< /Type /Pages /Kids [3 0 R] /Count 1 >>"),
                    obj(data, 3, page(10)), obj(data, 9, DICT9)]
        else:
            offs = [obj(data, 3, page(10 + i))]
        tail = " /Prev %d" % prev if prev is not None else ""
        at = len(data)
        if kind == "t":
            if i == 0:
                data += b"xref\n0 4\n0000000000 65535 f\r\n"
                for o in offs[:3]:
                    data += b"%010d 00000 n\r\n" % o
                data += b"9 1\n%010d 00000 n\r\n" % offs[3]
            else:
                data += b"xref\n3 1\n%010d 00000 n\r\n" % offs[0]
            data += b"trailer\n<< /Size 20 %s%s >>\n" % (entries.encode(), tail.encode())
        else:
            n = 10 + i
            if i == 0:
                index = "0 4 9 2"
                recs = rec(0, 0, 255) + b"".join(rec(1, o, 0) for o in offs) + rec(1, at, 0)
            else:
                index = "3 1 %d 1" % n
                recs = rec(1, offs[0], 0) + rec(1, at, 0)
            head = "<< /Type /XRef /Size 20 /W [1 4 1] /Index [%s] /Length %d %s%s >>" % (index, len(recs), entries, tail)
            data += b"%d 0 obj\n%s\nstream\n" % (n, head.encode()) + recs + b"\nendstream\nendobj\n"
        data += b"startxref\n%d\n%%%%EOF\n" % at
        prev = at
    return bytes(data)


def stdout(cmd):
    # Stdout only: a diagnostic on stderr names the file's path, which could hold a /MediaBox
    # text (S4.2 of PR #1043, #1045), while et.run joins the two streams.
    return subprocess.run(cmd, capture_output=True, text=True, errors="replace").stdout


def widths(path):
    q = stdout(["qpdf", "--show-object=3", path])
    m = stdout([et.MUTOOL, "show", path, "3"])
    p = stdout(["pdfinfo", "-box", path])
    qw = re.search(r"/MediaBox \[ 0 0 (\d+) 10 \]", q)
    mw = re.search(r"/MediaBox \[ 0 0 (\d+) 10 \]", m)
    pw = re.search(r"^MediaBox:\s+0\.00\s+0\.00\s+(\d+)\.00\s+10\.00$", p, re.M)
    return [g.group(1) if g else "-" for g in (qw, mw, pw)]


def main():
    scratch = sys.argv[1]
    if et.MUTOOL is None:
        sys.exit("mutool not found on PATH")
    os.makedirs(scratch, exist_ok=True)
    print("# " + "; ".join(et.version(c) for c in (["qpdf", "--version"], [et.MUTOOL, "-v"], ["pdfinfo", "-v"])))
    et.controls(scratch)
    print("name\tfnv\tqpdf\tmutool\tpdfinfo\tqpdf_w\tmutool_w\tpdfinfo_w")
    for name, sections in CASES:
        data = build(sections)
        path = os.path.join(scratch, name + ".pdf")
        with open(path, "wb") as f:
            f.write(data)
        r = et.readings(path)
        print("\t".join([name, et.fnv1a64(data), r[0], r[1], r[2]] + widths(path)))


if __name__ == "__main__":
    main()
