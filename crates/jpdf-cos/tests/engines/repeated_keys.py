"""Engine table for a repeated dictionary key (#974, part 1 of #739; P14, P22, ADR 0033).

ISO 32000-2 §7.3.7 says the keys of a dictionary are unique. This script builds one small file
per row: one key that the reader reads (`Dict::get`'s callers in jpdf-syntax and jpdf-cos,
`TrailerParts::fill_from`, the trailer `/Encrypt` check), in its dictionary, written in one
repeat shape, and records how qpdf, mutool and pdfinfo read it. Each key has two values, `a`
and `b`, that lead to different pages, so a reading tells which entry an engine took:

- `trailer.*`: the trailer of a one-revision file; `update.*`: the trailer of an update
  over a base revision whose trailer is `/Size 10 /Root 5 0 R` (the second catalog, so a
  reader that falls back to the base trailer's `/Root` is told from one that takes the
  update's `1 0 R`; every other row is a one-revision file);
- `catalog.*`: object 1, the catalog; `pages.*`: object 2, the page tree root;
  `page.*`: object 3, the root's one kid;
- `xrefstm.*` (#976): the dictionary of object 10, an unfiltered cross-reference stream that
  is the file's only section (ISO 32000-2 §7.5.8), with no trailer.

Objects 1 to 3 are a catalog, a root and a page (width 103); objects 5, 6 and 4 are a second
catalog, root and page (width 104), none typed. Object 9 is a /Standard R2 encryption
dictionary that no password opens. An update rewrites page 3 with width 113.

A reading is the page widths in page order (`103`, `104,103`), `e` (the engine asks for a
password) or `x` (an error, or no page). pdfinfo prints a size of 0 x 0 pts for a page it
could not read (its page count comes from `/Count`), recorded as width `0`. The file is the one
crates/jpdf-cos/tests/repeated_keys.rs builds from the same texts; the `fnv` column (FNV-1a of
the file) ties the two.

Run from the repository root, with a scratch directory outside the git tree:
    /opt/homebrew/bin/python3 -I crates/jpdf-cos/tests/engines/repeated_keys.py <scratch dir> \
        > crates/jpdf-cos/tests/engines/repeated_keys.tsv
and, for the cross-reference observation of `xrefstm.Type` (`xref_variant`, S2.4 of PR #1121):
    /opt/homebrew/bin/python3 -I crates/jpdf-cos/tests/engines/repeated_keys.py <scratch dir> \
        --xref > crates/jpdf-cos/tests/engines/repeated_keys_xref.tsv
"""

import json
import os
import shutil
import subprocess
import sys

# (row key, a, b): the two values of the key. A row key is `<dictionary>.<key>`, with a `~`
# suffix for a second pair of values. `update.Prev`'s `a` is the base section's offset, filled
# in by `build`.
KEYS = [
    ("trailer.Root", "1 0 R", "5 0 R"),
    # `fill_from` keeps the first `/Root` that is a reference: `b` here is not one.
    ("trailer.Root~str", "1 0 R", "(x)"),
    ("trailer.Size", "10", "/N"),
    # Two integers: object 9 is in use, so `/Size 9` is too small (`SizeTooSmall` in jpdf).
    ("trailer.Size~int", "10", "9"),
    ("trailer.Encrypt", "9 0 R", "99 0 R"),
    ("update.Root", "1 0 R", "5 0 R"),
    ("update.Root~str", "1 0 R", "(x)"),
    ("update.Prev", "PREV", "/N"),
    ("catalog.Pages", "2 0 R", "6 0 R"),
    ("catalog.Type", "/Catalog", "/Foo"),
    ("pages.Kids", "[3 0 R]", "[4 0 R]"),
    ("pages.Count", "1", "2"),
    ("pages.Type", "/Pages", "/Foo"),
    ("page.Type", "/Page", "/Foo"),
    ("page.Type~pages", "/Page", "/Pages"),
    ("page.Kids", "[4 0 R]", "[]"),
    # The stream at `startxref` is a cross-reference stream only with `/Type /XRef` (#575).
    ("xrefstm.Type", "/XRef", "/Catalog"),
]

# The repeat shapes: `-` no entry, `n` null; each letter is one entry, in file order.
SHAPES = ["-", "a", "b", "n", "aa", "ab", "ba", "na", "an", "nn", "anb", "abn"]


def entries(shape, a, b):
    """The values of the key's entries for `shape`."""
    if shape == "-":
        return []
    return [{"a": a, "b": b, "n": "null"}[c] for c in shape]


def dict_text(items, key, values):
    """`<< ... >>` from `items` (key, value) in order, the entry `key` replaced by one entry per
    value at its place (or appended when `items` has no such key); `key` None changes nothing."""
    out, placed = [], False
    for k, v in items:
        if k == key:
            out += [f"/{k} {x}" for x in values]
            placed = True
        else:
            out.append(f"/{k} {v}")
    if not placed and key is not None:
        out += [f"/{key} {x}" for x in values]
    return ("<< " + " ".join(out) + " >>").encode()


ENCRYPT = (b"<< /Filter /Standard /V 1 /R 2 /Length 40 /P -4 /O <" + b"11" * 32
           + b"> /U <" + b"22" * 32 + b"> >>")


def build(row, shape):
    """The file of `row` (a KEYS entry's name) written in `shape`."""
    where, key = row.split("~")[0].split(".")
    a, b = next((ka, kb) for n, ka, kb in KEYS if n == row)
    dicts = {
        "catalog": [("Type", "/Catalog"), ("Pages", "2 0 R")],
        "pages": [("Type", "/Pages"), ("Kids", "[3 0 R]"), ("Count", "1")],
        # `page.Kids` reads an untyped kid: with no /Type, its /Kids decides (jpdf-cos).
        "page": ([("Parent", "2 0 R"), ("MediaBox", "[0 0 103 50]")] if row == "page.Kids"
                 else [("Type", "/Page"), ("Parent", "2 0 R"), ("MediaBox", "[0 0 103 50]")]),
    }

    def obj(name):
        return dict_text(dicts[name], key if where == name else None, entries(shape, a, b))

    objs = [
        (1, obj("catalog")),
        (2, obj("pages")),
        (3, obj("page")),
        (4, b"<< /Parent 6 0 R /MediaBox [0 0 104 50] >>"),
        (5, b"<< /Pages 6 0 R >>"),
        (6, b"<< /Kids [4 0 R] /Count 1 >>"),
        (9, ENCRYPT),
    ]
    data = bytearray(b"%PDF-1.7\n")
    offs = {}
    for n, body in objs:
        offs[n] = len(data)
        data += b"%d 0 obj\n%s\nendobj\n" % (n, body)
    base = len(data)
    if where == "xrefstm":
        return xref_stream_file(data, offs, key, entries(shape, a, b))
    data += b"xref\n0 7\n0000000000 65535 f\r\n"
    for n in range(1, 7):
        data += b"%010d 00000 n\r\n" % offs[n]
    data += b"9 1\n%010d 00000 n\r\n" % offs[9]
    trailer = [("Size", "10"), ("Root", "1 0 R")]
    if where != "update":
        tkey = key if where == "trailer" else None
        data += b"trailer\n%s\n" % dict_text(trailer, tkey, entries(shape, a, b))
        data += b"startxref\n%d\n%%%%EOF\n" % base
        return bytes(data)
    data += b"trailer\n%s\n" % dict_text([("Size", "10"), ("Root", "5 0 R")], None, [])
    data += b"startxref\n%d\n%%%%EOF\n" % base
    page = len(data)
    data += b"3 0 obj\n<< /Type /Page /Parent 2 0 R /MediaBox [0 0 113 50] >>\nendobj\n"
    at = len(data)
    data += b"xref\n3 1\n%010d 00000 n\r\n" % page
    vals = [v.replace("PREV", str(base)) for v in entries(shape, a, b)]
    update = [("Size", "10"), ("Root", "1 0 R"), ("Prev", str(base))]
    data += b"trailer\n%s\n" % dict_text(update, key, vals)
    data += b"startxref\n%d\n%%%%EOF\n" % at
    return bytes(data)


def xref_stream_file(data, offs, key, values):
    """`data` (objects 1 to 6 and 9 at `offs`) closed by object 10, an unfiltered
    cross-reference stream (§7.5.8: `/W [1 4 2]`, one record per object 0 to 10, object 10 at
    the end of the file), whose `key` has `values`; `startxref` points at it."""
    at = len(data)
    rows = b""
    for n in range(11):
        if n in offs:
            rows += b"\x01" + offs[n].to_bytes(4, "big") + b"\x00\x00"
        elif n == 10:
            rows += b"\x01" + at.to_bytes(4, "big") + b"\x00\x00"
        else:
            rows += b"\x00" + b"\x00\x00\x00\x00" + (b"\xff\xff" if n == 0 else b"\x00\x00")
    items = [("Type", "/XRef"), ("Size", "11"), ("W", "[1 4 2]"), ("Root", "1 0 R"),
             ("Length", str(len(rows)))]
    data += b"10 0 obj\n%s\nstream\n" % dict_text(items, key, values)
    data += rows + b"\nendstream\nendobj\n"
    data += b"startxref\n%d\n%%%%EOF\n" % at
    return bytes(data)


def xref_variant(data):
    """An `xrefstm` row's file with object 9's stream record made free at generation 7 (S2.4 of
    PR #1121): a reader that uses the stream reads object 9 as free; one that rebuilds the table
    from the objects finds `9 0 obj` in use. The record is the tenth of 7 bytes each."""
    at = data.index(b"\nstream\n", data.index(b"10 0 obj\n")) + len(b"\nstream\n") + 9 * 7
    return data[:at] + b"\x00\x00\x00\x00\x00\x00\x07" + data[at + 7:]


def fnv1a64(data):
    """FNV-1a, 64 bits: ties the test's file to this one by content (the `fnv` column)."""
    h = 0xCBF29CE484222325
    for byte in data:
        h = ((h ^ byte) * 0x100000001B3) & 0xFFFFFFFFFFFFFFFF
    return f"{h:016x}"


def run(cmd, cwd=None):
    p = subprocess.run(cmd, capture_output=True, text=True, errors="replace", cwd=cwd)
    return p.returncode, p.stdout, p.stderr


def width(value):
    """A width printed as `103`, `103.0` or `103.000000`, as an integer string."""
    w = float(value)
    return str(int(w)) if w == int(w) else str(w)


def qpdf(path):
    # qpdf exits 3 when it succeeded with warnings (a duplicate key, say).
    rc, out, err = run(["qpdf", "--json=2", "--json-key=pages", "--json-key=qpdf", path])
    if rc not in (0, 3):
        lines = (out + err).splitlines()
        return "e" if any(line.endswith("invalid password") for line in lines) else "x"
    doc = json.loads(out)
    objects = doc["qpdf"][1]
    widths = []
    for p in doc["pages"]:
        box = objects["obj:" + p["object"]]["value"].get("/MediaBox")
        if not (isinstance(box, list) and len(box) == 4):
            return "x"
        widths.append(width(box[2]))
    return ",".join(widths) or "x"


# mutool runs from each file's directory (below), so it is found on PATH once, from the
# script's own working directory, and run by that absolute path (S6.1 of PR #870).
MUTOOL = shutil.which("mutool")
MUTOOL = MUTOOL and os.path.join(os.getcwd(), MUTOOL)


def mutool(path):
    # Run from the file's directory with its base name, as encrypt_trailers.py does: mutool
    # 1.28.6 cuts its diagnostic line at 255 bytes. The base names are the script's own.
    name = os.path.basename(path)
    rc, out, err = run([MUTOOL, "pages", name], cwd=os.path.dirname(path) or ".")
    if rc != 0:
        if f"argument error: cannot authenticate password: {name}" in err.splitlines():
            return "e"
        return "x"
    widths = []
    for line in out.splitlines():
        line = line.strip()
        if line.startswith("<MediaBox "):
            attrs = dict(part.split("=", 1) for part in line[len("<MediaBox "):-2].split())
            widths.append(width(attrs["r"].strip('"')))
    return ",".join(widths) or "x"


def pdfinfo(path):
    rc, out, err = run(["pdfinfo", "-f", "1", "-l", "100", path])
    if "Command Line Error: Incorrect password" in (out + err).splitlines():
        return "e"
    if rc != 0:
        return "x"
    widths = []
    for line in out.splitlines():
        parts = line.split()
        # `Page    1 size: 103 x 50 pts`
        if len(parts) >= 6 and parts[0] == "Page" and parts[2] == "size:":
            widths.append(width(parts[3]))
    return ",".join(widths) or "x"


def qpdf_xref(path):
    """Object 9 in qpdf's cross-reference table: `used` (it rebuilt the table), `free` (it read
    the stream, whose free records it doesn't list), `x` (no table)."""
    rc, out, _ = run(["qpdf", "--show-xref", path])
    lines = out.splitlines()
    if rc not in (0, 3) or not any(line.startswith("1/0: ") for line in lines):
        return "x"
    return "used" if any(line.startswith("9/0: ") for line in lines) else "free"


def mutool_xref(path):
    """Object 9's record in mutool's table: `free7` (the stream's), `used`, or `x`."""
    name = os.path.basename(path)
    rc, out, _ = run([MUTOOL, "show", name, "xref"], cwd=os.path.dirname(path) or ".")
    for line in out.splitlines() if rc == 0 else []:
        if line.startswith("00009: "):
            return {"0000000000 00007 f": "free7"}.get(line[7:].strip(), "used")
    return "x"


def readings(path):
    return [qpdf(path), mutool(path), pdfinfo(path)]


def controls(scratch):
    """The readers on known files, in a directory named after the diagnostic lines and in one
    whose path is over 255 bytes long (S5.1 of PR #870)."""
    d = os.path.join(scratch, "argument error: cannot authenticate password: Incorrect password")
    controls_in(d)
    controls_in(os.path.join(d, *(["l" * 100] * 3)))


def controls_in(d):
    """The plain file (103), the second catalog (104), an update (113), a locked file (e), a
    cut file (x), and a root with no `/Kids`, where pdfinfo prints a page of 0 x 0 pts after
    "Kids object (page 1) is wrong type" (0, a page it could not read)."""
    os.makedirs(d, exist_ok=True)
    cases = [
        ("plain.pdf", build("trailer.Root", "a"), ["103"] * 3),
        ("second.pdf", build("trailer.Root", "b"), ["104"] * 3),
        ("update.pdf", build("update.Root", "a"), ["113"] * 3),
        ("locked.pdf", build("trailer.Encrypt", "a"), ["e"] * 3),
        ("cut.pdf", b"%PDF-1.7\n", ["x"] * 3),
        ("nokids.pdf", build("pages.Kids", "-"), ["x", "x", "0"]),
    ]
    for name, data, want in cases:
        path = os.path.join(d, name)
        with open(path, "wb") as f:
            f.write(data)
        got = readings(path)
        if got != want:
            sys.exit(f"reader controls failed for {path}: {got}, expected {want}")


def version(cmd):
    _, out, err = run(cmd)
    return (out or err).splitlines()[0].strip()


def xref_main(scratch):
    """`--xref`: object 9 of `xref_variant` of the `xrefstm.Type` rows `a`, `b`, `ab`, `ba`."""
    print("# " + "; ".join(version(c) for c in (["qpdf", "--version"], [MUTOOL, "-v"])))
    print("shape\tfnv\tqpdf\tmutool")
    for shape in ["a", "b", "ab", "ba"]:
        data = xref_variant(build("xrefstm.Type", shape))
        path = os.path.join(scratch, f"xref__{shape}.pdf")
        with open(path, "wb") as f:
            f.write(data)
        print("\t".join([shape, fnv1a64(data), qpdf_xref(path), mutool_xref(path)]))


def main():
    scratch = sys.argv[1]
    if MUTOOL is None:
        sys.exit("mutool not found on PATH")
    os.makedirs(scratch, exist_ok=True)
    if sys.argv[2:] == ["--xref"]:
        xref_main(scratch)
        return
    tools = (["qpdf", "--version"], [MUTOOL, "-v"], ["pdfinfo", "-v"])
    print("# " + "; ".join(version(c) for c in tools))
    controls(scratch)
    print("key\tshape\tfnv\tqpdf\tmutool\tpdfinfo")
    for row, _, _ in KEYS:
        for shape in SHAPES:
            data = build(row, shape)
            path = os.path.join(scratch, f"{row}__{shape}.pdf")
            with open(path, "wb") as f:
                f.write(data)
            print("\t".join([row, shape, fnv1a64(data)] + readings(path)))


if __name__ == "__main__":
    main()
