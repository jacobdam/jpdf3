"""The engine table of revisions 2 to 4 (specs/core/security-handler.md item 7; P14, ADR 0025):
one near-miss file per row, built from a vector of ../src/tests.rs with one entry of its
encryption dictionary changed, read with each password of its vector by qpdf and mutool. An
implementation of ISO 32000-2 Algorithms 1, 2 and 5 on hashlib, its own RC4 and the
`openssl enc` command (LibreSSL on macOS) for AES, written from the standard, not from jpdf.

    python3 -I r234.py probe <dir>     write each row's file into <dir> (an empty scratch
                                       directory outside the git tree) and open it with qpdf
                                       and mutool

The output is ../tests/engines/r234.tsv, read by ../src/tests/r234_table.rs, which builds the
same files (the `sha256` column ties them):
    python3 -I crates/jpdf-crypt/probe/r234.py probe <scratch dir> \\
        > crates/jpdf-crypt/tests/engines/r234.tsv
"""

import hashlib
import os
import re
import subprocess
import sys

HERE = os.path.dirname(os.path.abspath(__file__))
TESTS = os.path.join(HERE, "..", "src", "tests.rs")
UPAD = bytes.fromhex("0021446990b9e4114071a4d9104984c1")
PAD = bytes.fromhex("28bf4e5e4e758a4164004e56fffa01082e2e00b6d0683e802f0ca9fe6453697a")


def rc4(key, data):
    s = list(range(256))
    j = 0
    for i in range(256):
        j = (j + s[i] + key[i % len(key)]) % 256
        s[i], s[j] = s[j], s[i]
    out, i, j = bytearray(), 0, 0
    for c in data:
        i = (i + 1) % 256
        j = (j + s[i]) % 256
        s[i], s[j] = s[j], s[i]
        out.append(c ^ s[(s[i] + s[j]) % 256])
    return bytes(out)


def md5(b):
    return hashlib.md5(b).digest()


def file_key(pw, o, p, id0, n, rev):
    """Algorithm 2 (no /EncryptMetadata false: the bases encrypt their metadata)."""
    d = md5((pw.encode() + PAD)[:32] + o + (p & 0xFFFFFFFF).to_bytes(4, "little") + id0)
    if rev >= 3:
        for _ in range(50):
            d = md5(d[:n])
    return d[:n]


def user_field(key, id0):
    """Algorithm 5 (revisions 3 and 4): 16 bytes, then the 16 bytes qpdf pads with."""
    x = rc4(key, md5(PAD + id0))
    for i in range(1, 20):
        x = rc4(bytes(b ^ i for b in key), x)
    return x + UPAD


def vectors():
    """The vector table of ../src/tests.rs: name -> V, R, Length, CFM, O, U, ID, key."""
    src = open(TESTS, encoding="utf-8").read()
    block = re.search(r'const VECTORS: &str = "\\\n(.*?)";', src, re.S).group(1)
    out = {}
    for line in block.strip().splitlines():
        f = line.split()
        if f[8] == "long":
            continue
        out[f[0]] = dict(V=int(f[1]), R=int(f[2]), L=int(f[3]), CFM=f[4], EM=f[5] == "true",
                         O=bytes.fromhex(f[6]), U=bytes.fromhex(f[7].replace("_", UPAD.hex())),
                         ID=bytes.fromhex(f[8]), key=bytes.fromhex(f[9]))
    return out


# The bases and their passwords (user, owner, then "-": none).
BASES = {
    "r2": "user2 owner2 -", "r3": "user3 owner3 -", "r4rc4": "user4 owner4 -",
    "r4aes": "user4a owner4a -", "r3l40": "user40 owner40 -", "r3l40t": "user40 owner40 -",
    "r3l48t": "user owner -",
}
# The /P spellings of r3 (its /U recomputed from the low 32 bits, its /O kept).
PS = ("-4 4294967292 2147483647 2147483648 4294967295 -2147483648 -2147483649 4294967296 "
      "8589934588 -4294967300 9223372036854775807 -9223372036854775808 1 1.5")
# The crypt filter /Length values past -1 to 1024 ("-": no /Length; "@" for a space): the
# integer extremes, reals around 5, 16 and 128, and each other type, holding 16 or 128; `6 0 R`
# is a reference to 16, `5 0 R` one to the content stream.
LENGTHS = ("- -2147483648 2147483647 2147483648 4294967295 4294967296 -9223372036854775808 "
           "9223372036854775807 16.0 128.0 5.0 16.5 128.5 .5 0.0 -1.0 /16 /128 /Foo true false null "
           "(16) (128) <10> [16] [128] [] <<>> <<@/Length@128>> 6@0@R 5@0@R")
PLAIN = b"0 0 m 103 100 l S\n"
IV = bytes(range(16))


def rows():
    """(base, key, variant): `=` (the vector as it is), a length `n` of /O or /U (the vector's
    leading n bytes, then 0 bytes), `n.ff` (then 0xFF bytes), a /P spelling, or a /Length."""
    for base in BASES:
        yield base, "-", "="
    for base in ("r2", "r3", "r4rc4", "r4aes"):
        for key in ("O", "U"):
            yield from ((base, key, str(n)) for n in range(67))
            yield from ((base, key, "%d.ff" % n) for n in range(33, 67))
    yield from (("r3", "P", p) for p in PS.split())
    for base in ("r4rc4", "r4aes"):
        yield from ((base, "Length", str(n)) for n in range(-1, 1025))
        yield from ((base, "Length", t) for t in LENGTHS.split())


def lit(b):
    """A literal string: `\\`, the parentheses, CR and LF escaped, any other byte as itself."""
    esc = {0x5C: b"\\\\", 0x28: b"\\(", 0x29: b"\\)", 0x0D: b"\\r", 0x0A: b"\\n"}
    return b"(" + b"".join(esc.get(c, bytes([c])) for c in b) + b")"


def cut(base, variant):
    n, _, fill = variant.partition(".")
    n = int(n)
    return base[:n] + bytes.fromhex(fill or "00") * max(0, n - len(base))


def build(vs, base, key, variant):
    """The row's file: the content stream (object 5) encrypted with the vector's key (Algorithm
    1; a /P row's own key), so a reader that opens the file but reads another key decrypts it to
    other bytes."""
    v = vs[base]
    o, u, p, k = v["O"], v["U"], b"-4", v["key"]
    if key == "O":
        o = cut(o, variant)
    elif key == "U":
        u = cut(u, variant)
    elif key == "P":
        p = variant.encode()
        if re.fullmatch(r"-?\d+", variant):
            k = file_key("user3", o, int(variant), v["ID"], 16, 3)
            u = user_field(k, v["ID"])
    enc = [(b"Filter", b"/Standard"), (b"V", b"%d" % v["V"]), (b"R", b"%d" % v["R"]),
           (b"Length", b"%d" % v["L"]), (b"P", p), (b"O", lit(o)), (b"U", lit(u))]
    aes = v["CFM"] == "AESV2"
    if v["CFM"] != "-":
        length = variant.replace("@", " ") if key == "Length" else "16"
        cf = b"/CFM /" + v["CFM"].encode() + b" /AuthEvent /DocOpen"
        cf += b"" if length == "-" else b" /Length " + length.encode()
        enc += [(b"CF", b"<< /StdCF << " + cf + b" >> >>"), (b"StmF", b"/StdCF"),
                (b"StrF", b"/StdCF")]
    ok = md5(k + b"\x05\x00\x00\x00\x00" + (b"sAlT" if aes else b""))[:min(len(k) + 5, 16)]
    if aes:
        pad = 16 - len(PLAIN) % 16
        args = ["openssl", "enc", "-aes-128-cbc", "-nopad", "-K", ok.hex(), "-iv", IV.hex()]
        data = IV + subprocess.run(args, input=PLAIN + bytes([pad]) * pad, capture_output=True,
                                   check=True).stdout
    else:
        data = rc4(ok, PLAIN)
    objs = [b"<< /Type /Catalog /Pages 2 0 R >>", b"<< /Type /Pages /Kids [4 0 R] /Count 1 >>",
            b"<< " + b" ".join(b"/" + k + b" " + x for k, x in enc) + b" >>",
            b"<< /Type /Page /Parent 2 0 R /MediaBox [0 0 103 100] /Contents 5 0 R >>",
            b"<< /Length %d >>\nstream\n" % len(data) + data + b"\nendstream", b"16"]
    out, offs = b"%PDF-1.7\n", []
    for i, ob in enumerate(objs, 1):
        offs.append(len(out))
        out += b"%d 0 obj\n" % i + ob + b"\nendobj\n"
    x = len(out)
    out += b"xref\n0 7\n0000000000 65535 f \n" + b"".join(b"%010d 00000 n \n" % f for f in offs)
    i = v["ID"].hex().encode()
    out += (b"trailer\n<< /Size 7 /Root 1 0 R /Encrypt 3 0 R /ID [<" + i + b"> <" + i +
            b">] >>\nstartxref\n%d\n%%%%EOF\n" % x)
    return out


def tie(data):
    """The first 16 hex digits of the file's SHA-256, which the test computes too."""
    return hashlib.sha256(data).hexdigest()[:16]


def run(args):
    p = subprocess.run(args, capture_output=True)
    if p.returncode < 0:
        sys.exit("killed by a signal: %r" % args)
    return p.returncode, p.stdout, p.stderr.decode("utf-8", "replace")


# Each engine's refusals, by exit status and exact diagnostic (the file's path as <file>): `e`
# for a refused password, `x` for a refused dictionary. Any other exit status, diagnostic or
# extra error line stops the probe. qpdf refuses a password on stdout, with exit status 0.
QPDF_REFUSALS = {
    (2, "qpdf: <file>: invalid password"): "e",
    (2, "qpdf: <file> (encryption dictionary, offset <n>): incorrect length for /O and/or /U in "
        "encryption dictionary"): "x",
    (2, "qpdf: <file> (encryption dictionary, offset <n>): some encryption dictionary parameters "
        "are missing or the wrong type"): "x",
}
MUTOOL_REFUSALS = {
    (1, "argument error: cannot authenticate password: <file>"): "e",
    (1, "format error: encryption dictionary missing owner password"): "x",
    (1, "format error: encryption dictionary missing user password"): "x",
    (1, "format error: invalid key length: <n>"): "x",
}


def stop(engine, path, code, err):
    sys.exit("%s exit %d on %s, output %r: not a known reading" % (engine, code, path, err))


def qpdf(path, pw):
    """`U` or `O` (the password qpdf says was supplied), `:` and the file key's first 8 hex
    digits, `,t` when the content stream decrypts to PLAIN (`,t!` otherwise) and `,w` with
    warnings; or a refusal of QPDF_REFUSALS."""
    pa = [] if pw == "-" else ["--password=" + pw]
    code, out, err = run(["qpdf", "--show-encryption-key", "--show-encryption"] + pa + [path])
    lines = [re.sub(r"offset \d+\)", "offset <n>)", l.replace(path, "<file>")) for l in err.splitlines()]
    out = out.decode()
    if code not in (0, 3):
        if len(lines) == 1 and (code, lines[0]) in QPDF_REFUSALS:
            return QPDF_REFUSALS[(code, lines[0])]
        stop("qpdf", path, code, out + err)
    if code == 0 and not lines and out.startswith("Incorrect password supplied\n"):
        return "e"
    k = re.findall(r"^Encryption key = ([0-9a-f]+)$", out, re.M)
    who = re.findall(r"^Supplied password is (user|owner) password$", out, re.M)
    warned = code == 3 and lines[-1:] == ["qpdf: operation succeeded with warnings"]
    if len(k) != 1 or len(who) != 1 or (code == 3) != warned or (code == 0 and lines):
        stop("qpdf", path, code, out + err)
    cell = ("O" if who[0] == "owner" else "U") + ":" + k[0][:8]
    code2, s, _ = run(["qpdf", "--show-object=5", "--filtered-stream-data"] + pa + [path])
    if code2 not in (0, 3):
        stop("qpdf", path, code2, s)
    cell += ",t" if s == PLAIN else ",t!"
    return cell + (",w" if warned else "")


def mutool(path, pw):
    """`o` (`mutool info` opens it), `,t` or `,t!` as for qpdf (`mutool show -b`) and `,w`
    with warnings; or a refusal of MUTOOL_REFUSALS."""
    pa = [] if pw == "-" else ["-p", pw]
    code, _, err = run(["mutool", "info"] + pa + [path])
    lines = [re.sub(r"length: -?\d+$", "length: <n>", l.replace(path, "<file>")) for l in err.splitlines()]
    errors = [l for l in lines if "error" in l]
    if code != 0:
        if len(errors) == 1 and (code, errors[0]) in MUTOOL_REFUSALS:
            return MUTOOL_REFUSALS[(code, errors[0])]
        stop("mutool", path, code, err)
    if errors or any(not l.startswith("warning: ") for l in lines):
        stop("mutool", path, code, err)
    warned = bool(lines)
    code2, s, err2 = run(["mutool", "show", "-b"] + pa + [path, "5"])
    if code2 != 0 or any("error" in l for l in err2.splitlines()):
        stop("mutool", path, code2, err2)
    cell = "o" + (",t" if s == PLAIN else ",t!")
    return cell + (",w" if warned or err2.strip() else "")


def probe(d):
    if os.listdir(d):
        sys.exit(d + " is not empty")
    vs = vectors()
    q = run(["qpdf", "--version"])[1].decode().splitlines()[0]
    m = run(["mutool", "-v"])[2].splitlines()[0]
    print("# %s; %s; vectors from src/tests.rs" % (q, m))
    print("base\tkey\tvariant\tpassword\tsha256\tqpdf\tmutool")
    for i, (base, key, variant) in enumerate(rows()):
        data = build(vs, base, key, variant)
        path = os.path.join(d, "%d.pdf" % i)
        with open(path, "wb") as fh:
            fh.write(data)
        h = tie(data)
        for pw in BASES[base].split():
            cells = (qpdf(path, pw), mutool(path, pw))
            print("\t".join((base, key, variant, pw, h) + cells), flush=True)
        os.remove(path)


if __name__ == "__main__":
    if len(sys.argv) == 3 and sys.argv[1] == "probe":
        probe(sys.argv[2])
    else:
        sys.exit(__doc__)
