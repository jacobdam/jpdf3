"""Engine table for the trailer /Encrypt reading (#861, ADR 0025 points 2 and 4).

Builds a two-revision file for every pair of /Encrypt shapes (older trailer, update trailer)
and each shape of the update trailer's /Root, and three-revision files with a middle update
for the first three shapes, and records how qpdf, mutool and pdfinfo read
it: `u` (opens, unencrypted), `e` (encrypted: asks for a password) or `x` (an error). The
file is the one crates/jpdf-syntax/tests/encrypt_trailers.rs builds from the same trailer
texts; the `fnv` column (FNV-1a of the file) ties the two. Object 9 is a /Standard R2 encryption dictionary that no password
opens, so an engine that reads it as the document's encryption asks for a password.

Run from the repository root, with a scratch directory outside the git tree:
    python3 -I crates/jpdf-syntax/tests/engines/encrypt_trailers.py <scratch dir> \
        > crates/jpdf-syntax/tests/engines/encrypt_trailers.tsv
"""

import itertools
import shutil
import os
import subprocess
import sys

# One value of each shape ADR 0025 requirement 1 lists for an entry: absent, the accepted
# value (null), each other object type, a reference to the dictionary and to a missing
# object, and the key twice.
SHAPES = [
    ("absent", ""),
    ("null", "/Encrypt null"),
    ("ref", "/Encrypt 9 0 R"),
    ("missing-ref", "/Encrypt 99 0 R"),
    ("bool", "/Encrypt true"),
    ("int", "/Encrypt 5"),
    ("real", "/Encrypt 1.5"),
    ("string", "/Encrypt (x)"),
    ("name", "/Encrypt /N"),
    ("array", "/Encrypt []"),
    ("dict", "/Encrypt << >>"),
    ("null-null", "/Encrypt null /Encrypt null"),
    ("ref-null", "/Encrypt 9 0 R /Encrypt null"),
    ("null-ref", "/Encrypt null /Encrypt 9 0 R"),
]


# The update trailer's /Root: a reference (the older trailer's), absent, null, not a reference,
# and the key twice in each order (the engines and, since #976, jpdf-syntax keep the last entry).
ROOTS = [
    ("ref", "/Root 1 0 R"),
    ("absent", ""),
    ("null", "/Root null"),
    ("string", "/Root (x)"),
    ("ref-null", "/Root 1 0 R /Root null"),
    ("null-ref", "/Root null /Root 1 0 R"),
    # A second reference (to the page tree node, not the catalog) and one value of each other
    # object type (ADR 0025 requirement 1), the direct catalog dictionary among them.
    ("ref2", "/Root 2 0 R"),
    ("dict", "/Root << /Type /Catalog /Pages 2 0 R >>"),
    ("bool", "/Root true"),
    ("int", "/Root 1"),
    ("real", "/Root 1.5"),
    ("name", "/Root /Catalog"),
    ("array", "/Root [1 0 R]"),
    # References the engines can't resolve to the catalog (#871): object 0 (the free list's
    # head, which no reference names, §7.3.10), an object no section lists, and object 1 with a
    # generation its entry doesn't have.
    ("zero", "/Root 0 0 R"),
    ("missing", "/Root 99 0 R"),
    ("gen", "/Root 1 1 R"),
]


def fnv1a64(data):
    """FNV-1a, 64 bits: ties the test's file to this one by content (the `fnv` column)."""
    h = 0xCBF29CE484222325
    for b in data:
        h = ((h ^ b) * 0x100000001B3) & 0xFFFFFFFFFFFFFFFF
    return f"{h:016x}"


def build(old, mids, new, root):
    """The base revision with trailer `old`, one update per entry of `mids` (each with its own
    `/Root 1 0 R`), then the newest update with `new` and `root`. Each update rewrites page 3."""
    data = bytearray(b"%PDF-1.7\n")
    objs = [
        (1, b"<< /Type /Catalog /Pages 2 0 R >>"),
        (2, b"<< /Type /Pages /Kids [3 0 R] /Count 1 >>"),
        (3, b"<< /Type /Page /Parent 2 0 R /MediaBox [0 0 10 10] >>"),
        (9, b"<< /Filter /Standard /V 1 /R 2 /Length 40 /P -4 /O <" + b"11" * 32
         + b"> /U <" + b"22" * 32 + b"> >>"),
    ]
    offs = {}
    for n, body in objs:
        offs[n] = len(data)
        data += b"%d 0 obj\n%s\nendobj\n" % (n, body)
    prev = len(data)
    data += b"xref\n0 4\n0000000000 65535 f\r\n"
    for n in (1, 2, 3):
        data += b"%010d 00000 n\r\n" % offs[n]
    data += b"9 1\n%010d 00000 n\r\n" % offs[9]
    ident = b"/ID [<00112233445566778899aabbccddeeff> <00112233445566778899aabbccddeeff>]"
    data += b"trailer\n<< /Size 10 /Root 1 0 R %s %s >>\n" % (ident, old.encode())
    data += b"startxref\n%d\n%%%%EOF\n" % prev
    updates = [(m, "/Root 1 0 R") for m in mids] + [(new, root)]
    for i, (enc, rt) in enumerate(updates):
        page = len(data)
        data += b"3 0 obj\n<< /Type /Page /Parent 2 0 R /MediaBox [0 0 %d 20] >>\nendobj\n" % (20 + i)
        at = len(data)
        data += b"xref\n3 1\n%010d 00000 n\r\n" % page
        data += b"trailer\n<< /Size 10 %s %s %s /Prev %d >>\n" % (rt.encode(), ident, enc.encode(), prev)
        data += b"startxref\n%d\n%%%%EOF\n" % at
        prev = at
    return bytes(data)


def run(cmd):
    p = subprocess.run(cmd, capture_output=True, text=True, errors="replace")
    return p.returncode, p.stdout + p.stderr


# Each reading is matched on the engine's own diagnostic lines, not on any text of the output
# (mutool prints the file name, which may contain "password").
def qpdf(path):
    rc, out = run(["qpdf", "--show-encryption", path])
    lines = out.splitlines()
    # qpdf exits 3 when it succeeded with warnings (a duplicate key, say).
    if rc in (0, 3) and "File is not encrypted" in lines:
        return "u"
    if rc in (0, 3) and any(line.startswith("R = ") for line in lines):
        return "e"  # opened with the empty password
    return "e" if any(line.endswith("invalid password") for line in lines) else "x"


# mutool runs from each file's directory (below), so it is found on PATH once, from the
# script's own working directory, and run by that absolute path (S6.1 of PR #870).
MUTOOL = shutil.which("mutool")
MUTOOL = MUTOOL and os.path.join(os.getcwd(), MUTOOL)


def mutool(path):
    # Run from the file's directory with its base name: mutool 1.28.6 cuts its diagnostic line
    # at 255 bytes, so a long path would lose its end (S5.1 of PR #870). The base names are the
    # script's own, none starting with "-".
    name = os.path.basename(path)
    p = subprocess.run([MUTOOL, "info", name], capture_output=True, text=True, errors="replace",
                       cwd=os.path.dirname(path) or ".")
    rc, lines = p.returncode, (p.stdout + p.stderr).splitlines()
    # Its diagnostic line on stderr, exactly, on a failing exit: the file name heading, on both
    # streams, can hold any text (S4.1).
    if rc != 0 and f"argument error: cannot authenticate password: {name}" in p.stderr.splitlines():
        return "e"
    # mutool prints the trailer's /Encrypt value under this line whatever it is (`null`,
    # `true`); a dictionary with a /Filter is a document it opened encrypted, with the empty
    # password.
    shown = [nxt for line, nxt in zip(lines, lines[1:]) if line.startswith("Encryption object")]
    if rc == 0 and any(v.startswith("<<") and "/Filter" in v for v in shown):
        return "e"
    return "u" if rc == 0 else "x"


def pdfinfo(path):
    rc, out = run(["pdfinfo", path])
    lines = out.splitlines()
    if "Command Line Error: Incorrect password" in lines:
        return "e"
    if rc == 0 and any(line.startswith("Encrypted:") and line.split()[1] == "yes" for line in lines):
        return "e"  # opened with the empty password
    return "u" if rc == 0 and any(line.split() == ["Encrypted:", "no"] for line in lines) else "x"


def readings(path):
    return qpdf(path) + mutool(path) + pdfinfo(path)


def controls(scratch):
    """The classifiers on known files, in a directory named after the diagnostic lines and in
    one whose path is over 255 bytes long (S5.1)."""
    d = os.path.join(scratch, "argument error: cannot authenticate password: Incorrect password")
    controls_in(d)
    controls_in(os.path.join(d, *(["l" * 100] * 3)))


def controls_in(d):
    """A plain file, one that no password opens, and one encrypted with the empty user
    password, in directory `d`."""
    os.makedirs(d, exist_ok=True)
    plain, locked, empty = (os.path.join(d, n) for n in ("plain.pdf", "locked.pdf", "empty.pdf"))
    with open(plain, "wb") as f:
        f.write(build("", [], "", "/Root 1 0 R"))
    with open(locked, "wb") as f:
        f.write(build("", [], "/Encrypt 9 0 R", "/Root 1 0 R"))
    run(["qpdf", "--encrypt", "", "owner", "256", "--", plain, empty])
    got = (readings(plain), readings(locked), readings(empty))
    if got != ("uuu", "eee", "eee"):
        sys.exit(f"classifier controls failed in {d}: {got}")


def version(cmd):
    return run(cmd)[1].splitlines()[0].strip()


def main():
    scratch = sys.argv[1]
    if MUTOOL is None:
        sys.exit("mutool not found on PATH")
    os.makedirs(scratch, exist_ok=True)
    print("# " + "; ".join(version(c) for c in (["qpdf", "--version"], [MUTOOL, "-v"], ["pdfinfo", "-v"])))
    controls(scratch)
    print("old\tmid\tnew\troot\tfnv\tqpdf\tmutool\tpdfinfo")
    rows = [(o, ("none", None), n, r) for o, n, r in itertools.product(SHAPES, SHAPES, ROOTS)]
    # Three revisions (S2.2 of PR #870): a middle update, with its own /Root, between the
    # first three shapes in the oldest and the newest trailer.
    three = SHAPES[:3]
    rows += itertools.product(three, three, three, ROOTS)
    for (on, ov), (mn, mv), (nn, nv), (rn, rv) in rows:
        data = build(ov, [] if mv is None else [mv], nv, rv)
        path = os.path.join(scratch, f"{on}__{mn}__{nn}__{rn}.pdf")
        with open(path, "wb") as f:
            f.write(data)
        r = readings(path)
        print(f"{on}\t{mn}\t{nn}\t{rn}\t{fnv1a64(data)}\t{r[0]}\t{r[1]}\t{r[2]}")


if __name__ == "__main__":
    main()
