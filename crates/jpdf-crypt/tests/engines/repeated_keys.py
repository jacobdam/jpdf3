"""Engine table for a repeated key in the encryption dictionary (#975, part 2 of #739; P14, P22,
ADR 0033 Decision point 2).

Part 1 (crates/jpdf-cos/tests/engines/repeated_keys.py) measured the dictionaries jpdf-syntax and
jpdf-cos read. This script measures the keys jpdf-crypt reads for revisions 2 to 4 (the
encryption dictionary, its `/CF` and a `/CF` entry) and the trailer's `/Encrypt` and `/ID` as
`XrefDocument::open` selects them. It builds one small encrypted file per row: one key, in its
dictionary, written in one repeat shape (part 1's), and records how qpdf, mutool and pdfinfo read
it with the user password, with the owner password and with none.

Each file is a one-page document (page width 103) whose page tree (objects 2 and 3) is in an
object stream (object 4), encrypted as the base encryption dictionary says, with a
cross-reference stream (object 10, not encrypted, ISO 32000-2 §7.6.2) for its trailer (#1092).
So an engine shows the page only where it decrypts that stream with the file key and the crypt
filter the passwords were computed for: a crypt filter key (`/V`, `/CF`, `/StmF`, `/CFM`,
`/Length`) changes a reading wherever the engine applies it to a stream. The base trailer names
the encryption dictionary `9 0 R` and an `/ID` of two different strings (the `trailer.*` rows
vary those two entries). The dictionary is a revision 4 one (`r4`: `/V 4`, a `/StdCF` crypt
filter with `/CFM /AESV2`); for `/Length`, which revision 4 doesn't read, a revision 3 one (`r3`:
`/V 2`, 128 bits, RC4); for `/U`'s last 16 bytes, which only revision 2 compares, a revision 2
one (`r2`, 40-bit RC4). Its `/O` and `/U` are computed here, by an independent implementation
of ISO 32000-2 §7.6.4.3.2 Algorithm 2 and §7.6.4.4 Algorithms 3 to 5 (hashlib MD5 and this
script's own RC4), so that the user password `user` and the owner password `owner` open it; the
object stream is encrypted by §7.6.3.2 Algorithm 1 with this script's RC4 (`r3`, `r2`) or
`openssl enc -aes-128-cbc` and a fixed IV (`r4`). Each key has two values, `a` (what the
passwords and the stream were computed for) and `b` (a value that changes the file key, the
scheme or the crypt filter), so a reading tells which entry an engine took, where `a` and `b`
read differently.

A reading is the page widths (`103`), `e` (the engine refuses the password, or asks for one) or
`x` (an error, or no page). It is what the engine shows, not whether it authenticated: an
engine may show no page for a password it accepted, when it decrypts the object stream to
other bytes. The file is the one crates/jpdf-crypt/tests/repeated_keys.rs builds from the same
texts and from the three encrypted streams this script prints to stderr (`OBJSTM`); the `fnv`
column (FNV-1a of the file) ties the two.

Run from the repository root, with a scratch directory outside the git tree:
    /opt/homebrew/bin/python3 -I crates/jpdf-crypt/tests/engines/repeated_keys.py <scratch dir> \
        > crates/jpdf-crypt/tests/engines/repeated_keys.tsv
"""

import hashlib
import json
import os
import shutil
import struct
import subprocess
import sys

USER, OWNER = b"user", b"owner"
# The first `/ID` element (`ID0`, the one the file key hashes) and three others, so that a reader
# taking the second element, or the other array, reads another key.
ID0 = bytes(range(16))
ID0B = bytes(range(32, 48))
ID1 = bytes(range(16, 32))
ID1B = bytes(range(48, 64))
P = -4

# ISO 32000-2 §7.6.4.3.2 Algorithm 2 step (a): the padding string.
PAD = bytes.fromhex("28bf4e5e4e758a4164004e56fffa01082e2e00b6d0683e802f0ca9fe6453697a")


def md5(data):
    return hashlib.md5(data).digest()


def rc4(key, data):
    """RC4, written here (not a library's), for Algorithms 3 and 5."""
    s = list(range(256))
    j = 0
    for i in range(256):
        j = (j + s[i] + key[i % len(key)]) % 256
        s[i], s[j] = s[j], s[i]
    out, i, j = bytearray(), 0, 0
    for byte in data:
        i = (i + 1) % 256
        j = (j + s[i]) % 256
        s[i], s[j] = s[j], s[i]
        out.append(byte ^ s[(s[i] + s[j]) % 256])
    return bytes(out)


def pad(password):
    return (password + PAD)[:32]


def xor_each(key, i):
    return bytes(b ^ i for b in key)


def owner_value(n):
    """Algorithm 3: `/O` for the owner and user passwords, revisions 3 and 4, an n-byte key."""
    d = md5(pad(OWNER))
    for _ in range(50):
        d = md5(d[:n])
    x = rc4(d[:n], pad(USER))
    for i in range(1, 20):
        x = rc4(xor_each(d[:n], i), x)
    return x


def file_key(o, n, metadata):
    """Algorithm 2: the n-byte file key of the user password, revisions 3 and 4."""
    d = md5(pad(USER) + o + struct.pack("<i", P) + ID0 + (b"" if metadata else b"\xff" * 4))
    for _ in range(50):
        d = md5(d[:n])
    return d[:n]


def user_value(o, n, metadata):
    """Algorithms 2 and 5: `/U` for the user password, revisions 3 and 4, an n-byte key (its
    last 16 bytes are arbitrary; zero here)."""
    d = file_key(o, n, metadata)
    x = rc4(d[:n], md5(PAD + ID0))
    for i in range(1, 20):
        x = rc4(xor_each(d[:n], i), x)
    return x + bytes(16)


O16 = owner_value(16)
U16 = user_value(O16, 16, True)


def revision2():
    """Algorithms 3, 2 and 4 for revision 2 (a 5-byte key): `/O`, then `/U`, all 32 bytes of
    which the user password check compares."""
    o = rc4(md5(pad(OWNER))[:5], pad(USER))
    key = md5(pad(USER) + o + struct.pack("<i", P) + ID0)[:5]
    return o, rc4(key, PAD)


O2, U2 = revision2()
# `/U` with its last 16 bytes changed: revision 2 compares them, revisions 3 and 4 don't.
U2_TAIL = U2[:16] + bytes([0x33]) * 16

# The object stream (object 4): objects 2 and 3, the page tree.
OBJSTM_OBJS = (b"<< /Type /Pages /Kids [3 0 R] /Count 1 >>\n"
               b"<< /Type /Page /Parent 2 0 R /MediaBox [0 0 103 50] >>\n")
OBJSTM_HEAD = b"2 0 3 %d\n" % OBJSTM_OBJS.index(b"<< /Type /Page ")
OBJSTM_PLAIN = OBJSTM_HEAD + OBJSTM_OBJS
# AESV2's initialization vector (ISO 32000-2 §7.6.3.2: the first 16 bytes of the stream).
IV = bytes([0x5A]) * 16


def object_key(key, aes):
    """Algorithm 1 steps (a) to (d): object 4's key, generation 0."""
    return md5(key + b"\x04\x00\x00\x00\x00" + (b"sAlT" if aes else b""))[:min(len(key) + 5, 16)]


def aes_cbc(key, data):
    """AES-128-CBC with PKCS#5 padding, by OpenSSL (not jpdf's code), after `IV`."""
    p = subprocess.run(["openssl", "enc", "-aes-128-cbc", "-K", key.hex(), "-iv", IV.hex()],
                       input=data, capture_output=True, check=True)
    return IV + p.stdout


# The object stream encrypted under each dictionary's `a` file key and crypt filter.
OBJSTM = {
    "r4": aes_cbc(object_key(file_key(O16, 16, True), True), OBJSTM_PLAIN),
    "r3": rc4(object_key(file_key(O16, 16, True), False), OBJSTM_PLAIN),
    "r2": rc4(object_key(md5(pad(USER) + O2 + struct.pack("<i", P) + ID0)[:5], False),
              OBJSTM_PLAIN),
}


def hexstr(data):
    return "<" + data.hex() + ">"


STDCF = "<< /CFM /AESV2 /Length 16 >>"
CF = f"<< /StdCF {STDCF} >>"

# The dictionaries, as (key, value) in file order: `r4` and `r3` the encryption dictionary of
# each revision, `cf` the `/CF` of `r4`, `stdcf` its `/StdCF` entry, `trailer` the trailer.
DICTS = {
    "r4": [("Filter", "/Standard"), ("V", "4"), ("R", "4"), ("Length", "128"), ("P", str(P)),
           ("O", hexstr(O16)), ("U", hexstr(U16)), ("CF", CF), ("StmF", "/StdCF"),
           ("StrF", "/StdCF")],
    "r2": [("Filter", "/Standard"), ("V", "1"), ("R", "2"), ("P", str(P)), ("O", hexstr(O2)),
           ("U", hexstr(U2))],
    "r3": [("Filter", "/Standard"), ("V", "2"), ("R", "3"), ("Length", "128"), ("P", str(P)),
           ("O", hexstr(O16)), ("U", hexstr(U16))],
    "cf": [("StdCF", STDCF)],
    "stdcf": [("CFM", "/AESV2"), ("Length", "16")],
    # The cross-reference stream's dictionary (object 10): 11 rows of 7 bytes.
    "trailer": [("Type", "/XRef"), ("Size", "11"), ("W", "[1 4 2]"), ("Root", "1 0 R"),
                ("Encrypt", "9 0 R"), ("ID", f"[{hexstr(ID0)} {hexstr(ID0B)}]"),
                ("Length", "77")],
}

# (row key, a, b): a row key is `<dictionary>.<key>`, the dictionary one of `DICTS`; `b`
# changes the file key (`/P`, `/O`, `/U`, `/EncryptMetadata`, `/Length`, `/ID`), the scheme
# (`/Filter`, `/V`, `/R`) or the crypt filter. `trailer.Encrypt`'s `b` is object 8, a copy of
# object 9 with another `/U`.
KEYS = [
    ("r4.Filter", "/Standard", "/Foo"),
    ("r4.V", "4", "2"),
    ("r4.R", "4", "2"),
    ("r4.P", str(P), "-8"),
    ("r4.O", hexstr(O16), hexstr(bytes([0x11]) * 32)),
    ("r4.U", hexstr(U16), hexstr(bytes([0x22]) * 32)),
    ("r4.EncryptMetadata", "true", "false"),
    ("r4.CF", CF, "<< /StdCF << /CFM /V2 /Length 16 >> >>"),
    ("r4.StmF", "/StdCF", "/Identity"),
    ("r4.StrF", "/StdCF", "/Foo"),
    ("r4.EFF", "/StdCF", "/Foo"),
    ("cf.StdCF", STDCF, "<< /CFM /V2 /Length 16 >>"),
    ("stdcf.CFM", "/AESV2", "/None"),
    ("stdcf.Length", "16", "5"),
    ("r3.Length", "128", "40"),
    ("r2.U", hexstr(U2), hexstr(U2_TAIL)),
    ("trailer.ID", f"[{hexstr(ID0)} {hexstr(ID0B)}]", f"[{hexstr(ID1)} {hexstr(ID1B)}]"),
    ("trailer.Encrypt", "9 0 R", "8 0 R"),
]

# Part 1's repeat shapes: `-` no entry, `n` null; each letter is one entry, in file order.
SHAPES = ["-", "a", "b", "n", "aa", "ab", "ba", "na", "an", "nn", "anb", "abn"]

# The passwords each file is read with: `-` none.
PASSWORDS = ["user", "owner", "-"]


def entries(shape, a, b):
    if shape == "-":
        return []
    return [{"a": a, "b": b, "n": "null"}[c] for c in shape]


def dict_text(items, key, values):
    """Part 1's `dict_text`: `items` in order, the entry `key` replaced by one entry per value at
    its place (or appended when `items` has no such key); `key` None changes nothing."""
    out, placed = [], False
    for k, v in items:
        if k == key:
            out += [f"/{k} {x}" for x in values]
            placed = True
        else:
            out.append(f"/{k} {v}")
    if not placed and key is not None:
        out += [f"/{key} {x}" for x in values]
    return "<< " + " ".join(out) + " >>"


def build(row, shape):
    """The file of `row` (a KEYS entry's name) written in `shape`."""
    where, key = row.split(".")
    a, b = next((ka, kb) for n, ka, kb in KEYS if n == row)
    vals = entries(shape, a, b)

    def text(name, items=None):
        return dict_text(items or DICTS[name], key if where == name else None, vals)

    if where == "stdcf":
        cf = "<< /StdCF " + text("stdcf") + " >>"
        encrypt = dict_text(DICTS["r4"], "CF", [cf])
    elif where == "cf":
        encrypt = dict_text(DICTS["r4"], "CF", [text("cf")])
    else:
        encrypt = text(where if where in ("r2", "r3") else "r4")
    wrong_u = dict(DICTS["r4"])
    wrong_u["U"] = hexstr(bytes([0x22]) * 32)
    stream = OBJSTM[where if where in ("r2", "r3") else "r4"]
    objs = [
        (1, b"<< /Type /Catalog /Pages 2 0 R >>"),
        (4, b"<< /Type /ObjStm /N 2 /First %d /Length %d >>\nstream\n%s\nendstream"
         % (len(OBJSTM_HEAD), len(stream), stream)),
        (8, dict_text(list(wrong_u.items()), None, []).encode()),
        (9, encrypt.encode()),
    ]
    data = bytearray(b"%PDF-1.7\n")
    offs = {}
    for n, body in objs:
        offs[n] = len(data)
        data += b"%d 0 obj\n%s\nendobj\n" % (n, body)
    at = len(data)
    # ISO 32000-2 §7.5.8.3: `/W [1 4 2]`; objects 2 and 3 are entries 0 and 1 of object 4.
    rows = bytearray()
    for n in range(11):
        if n in (2, 3):
            rows += struct.pack(">BIH", 2, 4, n - 2)
        elif n in offs or n == 10:
            rows += struct.pack(">BIH", 1, offs.get(n, at), 0)
        else:
            rows += struct.pack(">BIH", 0, 0, 65535 if n == 0 else 0)
    data += b"10 0 obj\n%s\nstream\n%s\nendstream\nendobj\n" % (text("trailer").encode(), rows)
    data += b"startxref\n%d\n%%%%EOF\n" % at
    return bytes(data)


def fnv1a64(data):
    h = 0xCBF29CE484222325
    for byte in data:
        h = ((h ^ byte) * 0x100000001B3) & 0xFFFFFFFFFFFFFFFF
    return f"{h:016x}"


def run(cmd, cwd=None):
    p = subprocess.run(cmd, capture_output=True, text=True, errors="replace", cwd=cwd)
    return p.returncode, p.stdout, p.stderr


def width(value):
    w = float(value)
    return str(int(w)) if w == int(w) else str(w)


def qpdf(path, password):
    # qpdf exits 3 when it succeeded with warnings (a duplicate key, say).
    cmd = (["qpdf"] + ([f"--password={password}"] if password != "-" else [])
           + ["--json=2", "--json-key=pages", "--json-key=qpdf", path])
    rc, out, err = run(cmd)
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


MUTOOL = shutil.which("mutool")
MUTOOL = MUTOOL and os.path.join(os.getcwd(), MUTOOL)


def mutool(path, password):
    # Run from the file's directory with its base name, as part 1 does: mutool 1.28.6 cuts its
    # diagnostic line at 255 bytes.
    name = os.path.basename(path)
    cmd = [MUTOOL, "pages"] + (["-p", password] if password != "-" else []) + [name]
    rc, out, err = run(cmd, cwd=os.path.dirname(path) or ".")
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


def pdfinfo(path, password):
    flag = {"user": ["-upw", "user"], "owner": ["-opw", "owner"], "-": []}[password]
    rc, out, err = run(["pdfinfo"] + flag + ["-f", "1", "-l", "100", path])
    if "Command Line Error: Incorrect password" in (out + err).splitlines():
        return "e"
    if rc != 0:
        return "x"
    widths = []
    for line in out.splitlines():
        parts = line.split()
        if len(parts) >= 6 and parts[0] == "Page" and parts[2] == "size:":
            widths.append(width(parts[3]))
    return ",".join(widths) or "x"


def readings(path, password):
    return [qpdf(path, password), mutool(path, password), pdfinfo(path, password)]


def controls(scratch):
    d = os.path.join(scratch, "argument error: cannot authenticate password: Incorrect password")
    controls_in(d)
    controls_in(os.path.join(d, *(["l" * 100] * 3)))


def controls_in(d):
    """The base file with each password (103, 103, `e`), a file whose `/U` no password matches
    (`e` with each), the base file with another IV, whose object stream both passwords unlock
    to other bytes (`x` with each, `e` with none), and a cut file (`x`)."""
    os.makedirs(d, exist_ok=True)
    base = build("r4.U", "a")
    assert base.count(IV) == 1
    cases = [
        ("base.pdf", base, {"user": "103", "owner": "103", "-": "e"}),
        ("iv.pdf", base.replace(IV, bytes([0xA5]) * 16), {"user": "x", "owner": "x", "-": "e"}),
        ("wrong.pdf", build("r4.U", "b"), {"user": "e", "owner": "e", "-": "e"}),
        ("cut.pdf", b"%PDF-1.7\n", {"user": "x", "owner": "x", "-": "x"}),
    ]
    for name, data, want in cases:
        path = os.path.join(d, name)
        with open(path, "wb") as f:
            f.write(data)
        for pw, w in want.items():
            got = readings(path, pw)
            if got != [w] * 3:
                sys.exit(f"reader controls failed for {path} {pw}: {got}, expected {w}")


def version(cmd):
    _, out, err = run(cmd)
    return (out or err).splitlines()[0].strip()


def main():
    scratch = sys.argv[1]
    if MUTOOL is None:
        sys.exit("mutool not found on PATH")
    os.makedirs(scratch, exist_ok=True)
    tools = (["qpdf", "--version"], [MUTOOL, "-v"], ["pdfinfo", "-v"])
    print("# " + "; ".join(version(c) for c in tools))
    for name, stream in OBJSTM.items():
        print(f"OBJSTM {name} {stream.hex()}", file=sys.stderr)
    controls(scratch)
    print("key\tshape\tpassword\tfnv\tqpdf\tmutool\tpdfinfo")
    for row, _, _ in KEYS:
        for shape in SHAPES:
            data = build(row, shape)
            path = os.path.join(scratch, f"{row}__{shape}.pdf")
            with open(path, "wb") as f:
                f.write(data)
            for pw in PASSWORDS:
                print("\t".join([row, shape, pw, fnv1a64(data)] + readings(path, pw)))


if __name__ == "__main__":
    main()
