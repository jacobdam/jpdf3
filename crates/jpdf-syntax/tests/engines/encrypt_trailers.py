"""Engine table for the trailer /Encrypt reading (#861, ADR 0025 points 2 and 4).

Builds a two-revision file for every pair of /Encrypt shapes (older trailer, update trailer)
and each shape of the update trailer's /Root, and records how qpdf, mutool and pdfinfo read
it: `u` (opens, unencrypted), `e` (encrypted: asks for a password) or `x` (an error). The
file is the one crates/jpdf-syntax/tests/encrypt_trailers.rs builds from the same trailer
texts; the `len` column ties the two. Object 9 is a /Standard R2 encryption dictionary that no password
opens, so an engine that reads it as the document's encryption asks for a password.

Run from the repository root, with a scratch directory outside the git tree:
    python3 -I crates/jpdf-syntax/tests/engines/encrypt_trailers.py <scratch dir> \
        > crates/jpdf-syntax/tests/engines/encrypt_trailers.tsv
"""

import itertools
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


# The update trailer's /Root: a reference (the older trailer's), absent, null, not a reference.
ROOTS = [("ref", "/Root 1 0 R"), ("absent", ""), ("null", "/Root null"), ("string", "/Root (x)")]


def build(old, new, root):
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
    first = len(data)
    data += b"xref\n0 4\n0000000000 65535 f\r\n"
    for n in (1, 2, 3):
        data += b"%010d 00000 n\r\n" % offs[n]
    data += b"9 1\n%010d 00000 n\r\n" % offs[9]
    ident = b"/ID [<00112233445566778899aabbccddeeff> <00112233445566778899aabbccddeeff>]"
    data += b"trailer\n<< /Size 10 /Root 1 0 R %s %s >>\n" % (ident, old.encode())
    data += b"startxref\n%d\n%%%%EOF\n" % first
    page = len(data)
    data += b"3 0 obj\n<< /Type /Page /Parent 2 0 R /MediaBox [0 0 20 20] >>\nendobj\n"
    second = len(data)
    data += b"xref\n3 1\n%010d 00000 n\r\n" % page
    data += b"trailer\n<< /Size 10 %s %s %s /Prev %d >>\n" % (root.encode(), ident, new.encode(), first)
    data += b"startxref\n%d\n%%%%EOF\n" % second
    return bytes(data)


def run(cmd):
    p = subprocess.run(cmd, capture_output=True, text=True, errors="replace")
    return p.returncode, p.stdout + p.stderr


def qpdf(path):
    rc, out = run(["qpdf", "--show-encryption", path])
    # qpdf exits 3 when it succeeded with warnings (a duplicate key, say).
    if rc in (0, 3) and "File is not encrypted" in out:
        return "u"
    return "e" if "invalid password" in out.lower() or "incorrect password" in out.lower() else "x"


def mutool(path):
    rc, out = run(["mutool", "info", path])
    if "password" in out.lower():
        return "e"
    return "u" if rc == 0 else "x"


def pdfinfo(path):
    rc, out = run(["pdfinfo", path])
    if "Incorrect password" in out:
        return "e"
    return "u" if rc == 0 and "Encrypted:       no" in out else "x"


def version(cmd):
    return run(cmd)[1].splitlines()[0].strip()


def main():
    scratch = sys.argv[1]
    os.makedirs(scratch, exist_ok=True)
    print("# " + "; ".join(version(c) for c in (["qpdf", "--version"], ["mutool", "-v"], ["pdfinfo", "-v"])))
    print("old\tnew\troot\tlen\tqpdf\tmutool\tpdfinfo")
    for (on, ov), (nn, nv), (rn, rv) in itertools.product(SHAPES, SHAPES, ROOTS):
        data = build(ov, nv, rv)
        path = os.path.join(scratch, f"{on}__{nn}__{rn}.pdf")
        with open(path, "wb") as f:
            f.write(data)
        print(f"{on}\t{nn}\t{rn}\t{len(data)}\t{qpdf(path)}\t{mutool(path)}\t{pdfinfo(path)}")


if __name__ == "__main__":
    main()
