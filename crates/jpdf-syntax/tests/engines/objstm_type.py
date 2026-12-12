"""Engine table for an object stream whose `/Type` is not the name `ObjStm` (#1038, P14, ADR
0025 point 2; specs/core/xref.md, Object streams).

ISO 32000-2 §7.5.7 Table 16 requires `/Type /ObjStm` in an object stream's dictionary. Each file
is a cross-reference stream file (§7.5.8) whose catalog (1), page tree (2) and the
cross-reference stream (4) are direct objects, and whose object stream (5) holds the page (3) and
a string (6, `(in)`), both listed as compressed (type 2) entries; the page's `/MediaBox` is
`[0 0 13 17]`, a box no default gives. Object 7 is the name `/ObjStm` and object 8 is `null`,
both direct, for the rows that reach `/Type` through a reference (9 is past `/Size`, 5 is the
object stream itself, 6 a compressed object in it, 1 the catalog). The rows vary only `type`,
the text in place of `/Type /ObjStm` in the object stream's dictionary (`-` for none): absent,
null, each other object type, names one edit from `ObjStm` and `ObjStm` written with a `#`
escape. `/N 2` and `/First` are always right. A repeated `/Type` is read by P22's rule (ADR
0033) and is not measured here.

Each file is read by qpdf (`--show-object=6`, `--show-pages`), mutool (`show F 6`, `pages`) and
pdfinfo (`-box` over pages 1 to 100), recording each engine's whole reading: object 6 as qpdf and
mutool print it (`x` for an error), the pages (qpdf: the page objects it lists; mutool and
pdfinfo: each page's media box; `-` for none, `x` for an error), and the warnings. crates/jpdf-syntax/tests/objstm_type.rs builds
the same files; the `fnv` column (FNV-1a of the file) ties the two.

Run from the repository root, with a scratch directory outside the git tree:
    python3 -I crates/jpdf-syntax/tests/engines/objstm_type.py <scratch dir> \
        > crates/jpdf-syntax/tests/engines/objstm_type.tsv
"""

import os
import re
import shutil
import subprocess
import sys

# The text in place of `/Type /ObjStm`, `-` for no `/Type` at all.
TYPES = [
    "/Type /ObjStm",
    "-",
    "/Type null",
    "/Type /XRef",
    "/Type /objstm",
    "/Type /ObjSt",
    "/Type /ObjStmX",
    "/Type (ObjStm)",
    "/Type <4F626A53746D>",
    "/Type /",
    "/Type /Obj#53tm",
    "/Type 1",
    "/Type 1.5",
    "/Type true",
    "/Type [/ObjStm]",
    "/Type << /ObjStm 1 >>",
    "/Type 7 0 R",
    "/Type 8 0 R",
    "/Type 9 0 R",
    "/Type 5 0 R",
    "/Type 6 0 R",
    "/Type 1 0 R",
]

DIRECT = [
    (1, b"<< /Type /Catalog /Pages 2 0 R >>"),
    (2, b"<< /Type /Pages /Kids [3 0 R] /Count 1 >>"),
    (7, b"/ObjStm"),
    (8, b"null"),
]
COMPRESSED = [
    (3, b"<< /Type /Page /Parent 2 0 R /MediaBox [0 0 13 17] /Resources << >> >>"),
    (6, b"(in)"),
]


def fnv1a64(data):
    """FNV-1a, 64 bits: ties the test's file to this one by content (the `fnv` column)."""
    h = 0xCBF29CE484222325
    for b in data:
        h = ((h ^ b) * 0x100000001B3) & 0xFFFFFFFFFFFFFFFF
    return f"{h:016x}"


def build(type_text):
    """The file of one row."""
    data = bytearray(b"%PDF-1.7\n")
    offs = {}
    for num, body in DIRECT:
        offs[num] = len(data)
        data += b"%d 0 obj\n%s\nendobj\n" % (num, body)
    table, body = b"", b""
    for num, text in COMPRESSED:
        table += b"%d %d " % (num, len(body))
        body += text + b"\n"
    content = table + body
    offs[5] = len(data)
    head = b"" if type_text == "-" else type_text.encode() + b" "
    data += (b"5 0 obj\n<< %s/N %d /First %d /Length %d >>\nstream\n"
             % (head, len(COMPRESSED), len(table), len(content))
             + content + b"\nendstream\nendobj\n")
    offs[4] = len(data)
    recs = bytearray()
    for num in range(9):
        if num == 0:
            recs += bytes([0, 0, 0, 0xFF])
        elif num in offs:
            recs += bytes([1, offs[num] >> 8, offs[num] & 0xFF, 0])
        else:
            index = [n for n, _ in COMPRESSED].index(num)
            recs += bytes([2, 0, 5, index])
    data += (b"4 0 obj\n<< /Type /XRef /Size 9 /W [1 2 1] /Root 1 0 R /Length %d >>\nstream\n"
             % len(recs) + bytes(recs) + b"\nendstream\nendobj\n")
    data += b"startxref\n%d\n%%%%EOF\n" % offs[4]
    return bytes(data)


def run(cmd, cwd=None):
    p = subprocess.run(cmd, capture_output=True, text=True, errors="replace", cwd=cwd)
    return p.returncode, p.stdout, p.stderr


def warnings(text, name):
    """The engine's diagnostic lines, the file name taken out, each once (the engine runs twice),
    joined by ` | `; `-` for none."""
    lines = list(dict.fromkeys(line.replace(name, "F") for line in text.splitlines()
                               if line.strip() and line != "qpdf: operation succeeded with warnings"))
    return " | ".join(lines) if lines else "-"


def qpdf(path):
    name = os.path.basename(path)
    cwd = os.path.dirname(path)
    rc, out, err = run(["qpdf", "--show-object=6", name], cwd=cwd)
    obj = " ".join(out.split()) if rc in (0, 3) and out.strip() else "x"
    rc, out, err2 = run(["qpdf", "--show-pages", name], cwd=cwd)
    refs = [m[1] for m in (re.fullmatch(r"page \d+: (\d+ \d+ R)", line)
                           for line in out.splitlines()) if m]
    pages = (";".join(refs) or "-") if rc in (0, 3) else "x"
    return obj, pages, warnings(err + err2, name)


MUTOOL = shutil.which("mutool")


def mutool(path):
    name = os.path.basename(path)
    cwd = os.path.dirname(path)
    rc, out, err = run([MUTOOL, "show", name, "6"], cwd=cwd)
    lines = [line for line in out.splitlines() if line not in ("6 0 obj", "endobj")]
    obj = " ".join(" ".join(lines).split()) if rc == 0 and lines else "x"
    rc, out, err2 = run([MUTOOL, "pages", name], cwd=cwd)
    boxes = [" ".join(m.groups()) for m in
             (re.fullmatch(r'<MediaBox l="(\S+)" b="(\S+)" r="(\S+)" t="(\S+)" />', line)
              for line in out.splitlines()) if m]
    pages = (";".join(boxes) or "-") if rc == 0 else "x"
    return obj, pages, warnings(err + err2, name)


def pdfinfo(path):
    name = os.path.basename(path)
    rc, out, err = run(["pdfinfo", "-f", "1", "-l", "100", "-box", name], cwd=os.path.dirname(path))
    boxes = [" ".join(m.groups()) for m in
             (re.fullmatch(r"Page +\d+ MediaBox: +(\S+) +(\S+) +(\S+) +(\S+)", line)
              for line in out.splitlines()) if m]
    return ((";".join(boxes) or "-") if rc == 0 else "x"), warnings(err, name)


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
    print("type\tfnv\tqpdf\tqpdf_pages\tqpdf_warn\tmutool\tmutool_pages\tmutool_warn"
          "\tpdfinfo_pages\tpdfinfo_warn")
    for i, type_text in enumerate(TYPES):
        data = build(type_text)
        path = os.path.join(scratch, f"r{i}.pdf")
        with open(path, "wb") as f:
            f.write(data)
        cells = [*qpdf(path), *mutool(path), *pdfinfo(path)]
        print("\t".join([type_text, fnv1a64(data), *cells]))


if __name__ == "__main__":
    main()
