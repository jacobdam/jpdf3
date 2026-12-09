"""Independent check of jpdf-crypt's revision 5 and 6 vectors (specs/core/security-handler.md
item 7): an implementation of ISO 32000-2 Algorithms 2.A, 2.B, 11, 12 and 13 on hashlib and the
`openssl enc` command (LibreSSL on macOS) for AES, written from the standard, not from jpdf.

    python3 -I r56.py forge            the forged vectors' table rows (deterministic)
    python3 -I r56.py check            unlock every case of the tests with this code: who, key,
                                       the rounds of each Algorithm 2.B run, the /Perms block
    python3 -I r56.py probe <dir>      the engine table of ADR 0033 Decision point 5 (P14): write
                                       one near-miss file per row into <dir> (an empty scratch
                                       directory outside the git tree) and open it with qpdf
                                       and mutool

`check` reads the vector table and the cases from ../src/tests/aesv3.rs, and first checks that
the table's forged rows are what `forge` prints. The output of both, with the tool versions,
is r56.txt next to this file. The output of `probe` is ../tests/engines/r56_tolerances.tsv, read
by ../src/tests/r56_table.rs, which builds the same files (the `sha256` column ties them):
    python3 -I crates/jpdf-crypt/probe/r56.py probe <scratch dir> \\
        > crates/jpdf-crypt/tests/engines/r56_tolerances.tsv
"""

import hashlib
import os
import re
import subprocess
import sys

HERE = os.path.dirname(os.path.abspath(__file__))
TESTS = os.path.join(HERE, "..", "src", "tests", "aesv3.rs")
X127 = "x" * 127
O127 = "o" * 127


def aes(mode, key, iv, data, decrypt=False):
    args = ["openssl", "enc", mode, "-nopad", "-K", key.hex()]
    if iv is not None:
        args += ["-iv", iv.hex()]
    if decrypt:
        args.append("-d")
    return subprocess.run(args, input=data, capture_output=True, check=True).stdout


# Readings of Algorithm 2.B step e, with n the number of rounds done and b E's last byte.
READINGS = {
    "at-most": lambda n, b: n >= 64 and b <= n - 32,
    "less-than": lambda n, b: n >= 64 and b < n - 32,
    "rounds-done-minus-one": lambda n, b: n - 1 >= 64 and b <= n - 1 - 32,
}


def h2b(pw, salt, udata, stop=READINGS["at-most"]):
    """Algorithm 2.B; the hash and the number of rounds done."""
    k = hashlib.sha256(pw + salt + udata).digest()
    rounds = 0
    while True:
        e = aes("-aes-128-cbc", k[:16], k[16:32], (pw + k + udata) * 64)
        rounds += 1
        k = [hashlib.sha256, hashlib.sha384, hashlib.sha512][int.from_bytes(e[:16], "big") % 3](e).digest()
        if stop(rounds, e[-1]):
            return k[:32], rounds


def h(rev, pw, salt, udata):
    if rev == 5:
        return hashlib.sha256(pw + salt + udata).digest(), 0
    return h2b(pw, salt, udata)


def unlock(v, pw):
    """Algorithms 11 and 12: (who, file key, rounds of each hash)."""
    pw = pw.encode()[:127]
    O, U, rev = v["O"][:48], v["U"][:48], v["R"]
    rounds = []
    for who, field, udata, wrapped in (("User", U, b"", v["UE"]), ("Owner", O, U, v["OE"])):
        hv, n = h(rev, pw, field[32:40], udata)
        rounds.append(n)
        if hv == field[:32]:
            k, n = h(rev, pw, field[40:48], udata)
            rounds.append(n)
            return who, aes("-aes-256-cbc", k, bytes(16), wrapped, True), rounds
    return None, None, rounds


def det(seed, n):
    out, i = b"", 0
    while len(out) < n:
        out += hashlib.sha256(seed.encode() + bytes([i])).digest()
        i += 1
    return out[:n]


def make(name, rev, upw, opw, P=-4, perms_p=None, marker=b"adb", uv_salt=None):
    """A dictionary from chosen salts and key (Algorithms 8, 9 and 10 of ISO 32000-2)."""
    upw, opw = upw.encode()[:127], opw.encode()[:127]
    fk = det(name + "fk", 32)
    uv, uk, ov, ok = (det(name + s, 8) for s in ("uv", "uk", "ov", "ok"))
    uv = uv_salt or uv
    U = h(rev, upw, uv, b"")[0] + uv + uk
    UE = aes("-aes-256-cbc", h(rev, upw, uk, b"")[0], bytes(16), fk)
    O = h(rev, opw, ov, U)[0] + ov + ok
    OE = aes("-aes-256-cbc", h(rev, opw, ok, U)[0], bytes(16), fk)
    pp = P if perms_p is None else perms_p
    block = (pp & 0xFFFFFFFF).to_bytes(4, "little") + b"\xff" * 4 + b"T" + marker + det(name + "pr", 4)
    perms = aes("-aes-256-ecb", fk, None, block)
    return dict(name=name, R=rev, P=P, EM=True, O=O, U=U, OE=OE, UE=UE, Perms=perms, key=fk)


FORGED = [
    ("r6cut", 6, X127 + "yz", X127 + "ow", {}),
    ("r6pmis", 6, "user", "owner", {"perms_p": -3392}),
    ("r6pnom", 6, "user", "owner", {"marker": b"xdb"}),
    ("r6pf", 6, "user", "owner", {"P": -3904}),
    ("r5f", 5, "user", "owner", {}),
    # The validation salt of /U whose Algorithm 2.B run stops at round 76 on a last byte of 44.
    ("r6eq", 6, "user", "owner", {"uv_salt": bytes.fromhex("a50ddbf8cbfa68d3")}),
    # An owner password of 128 bytes, cut to 127 that differ from the user password.
    ("r6long", 6, "user", O127 + "p", {}),
]


def row(v):
    f = [v["name"], str(v["R"]), str(v["P"]), "true" if v["EM"] else "false"]
    return " ".join(f + [v[k].hex() for k in ("O", "U", "OE", "UE", "Perms", "key")])


def tests_source():
    return open(TESTS, encoding="utf-8").read()


def vectors():
    block = re.search(r'const VECTORS: &str = "\\\n(.*?)";', tests_source(), re.S).group(1)
    out = {}
    for line in block.strip().splitlines():
        f = line.split()
        out[f[0]] = dict(name=f[0], R=int(f[1]), P=int(f[2]), EM=f[3] == "true",
                         **{k: bytes.fromhex(x) for k, x in zip(("O", "U", "OE", "UE", "Perms", "key"), f[4:])})
    return out


def cases():
    block = re.search(r'let cases = "\\\n(.*?)";', tests_source(), re.S).group(1)
    for case in block.replace("\\\n", "").split(";"):
        f = case.split()
        if f:
            yield f


def check():
    """Exits non-zero when a case's who, rounds or key differs from the tests' table."""
    vs = vectors()
    failed = []
    # The forged rows of the test file are forge's output, byte for byte.
    for n, r, u, o, kw in FORGED:
        if n not in vs or row(vs[n]) != row(make(n, r, u, o, **kw)):
            print(n, "FORGED-ROW-DIFFERS")
            failed.append(n + " forged row")
    for f in cases():
        pw = {"~": "", "X126": X127[1:]}.get(f[1], f[1].replace("X127", X127).replace("O127", O127))
        v = vs[f[0]]
        who, key, rounds = unlock(v, pw)
        rounds = ",".join(map(str, rounds))
        # A failure is "?" (PasswordRequired) without a password, "-" (IncorrectPassword) with one.
        token = who or ("?" if f[1] == "~" else "-")
        line = [f[0], f[1], token, rounds]
        # The tests' expectations: the exact result token and the rounds of each hash.
        if token != f[2] or rounds != f[3]:
            line.append("DIFFERS-FROM-THE-TESTS")
            failed.append(f[0] + " " + f[1])
        if key is not None:
            if key != v["key"]:
                line.append("KEY-DIFFERS")
                failed.append(f[0] + " " + f[1])
            if v["R"] == 6:
                line.append(aes("-aes-256-ecb", key, None, v["Perms"], True).hex())
        print(" ".join(line))
    # Which readings of step e open each /U with its user password (item 7).
    for name, pw in (("r6eq", "user"), ("r6perm", "user6p"), ("r6utf8", "日本")):
        U = vs[name]["U"]
        got = [n for n, stop in READINGS.items() if h2b(pw.encode(), U[32:40], b"", stop)[0] == U[:32]]
        print("reading", name, " ".join(got))
    for fill in ("ff", "00"):
        f48 = bytes.fromhex(fill * 48)
        print("hostile", fill, h2b(b"x", f48[32:40], b"")[1], h2b(b"x", f48[32:40], f48)[1])
    if failed:
        sys.exit("differs: " + "; ".join(failed))


# The probe (ADR 0033 Decision point 5). Each row is one file: a base vector of the tests' table
# with one entry of its encryption dictionary changed, read with each password of its base.

# Limits::default().max_string_bytes_per_parse (jpdf-syntax, #146).
STRING_LIMIT = 32 << 20
# The long tails: ADR 0025 point 2's eight-fold repeat and more, then the parser's string limit.
TAILS = (1024, 8 << 20, STRING_LIMIT - 1, STRING_LIMIT)
# The base vectors and their passwords ("-": none). r6empty's user password is the empty one,
# so "-" is its user.
BASES = {"r5": ("user5", "owner5", "-"), "r6": ("user6", "owner6", "-"), "r6empty": ("-", "owner6e")}
# The /Length values past -1 to 1024 ("-": no /Length), as written in the crypt filter: the
# integer extremes, reals (with the near misses of the integers the engines split on), and each
# other type, with values holding an integer the engines split on, an empty array and false.
LENGTHS = ("- -2147483648 2147483647 2147483648 4294967295 4294967296 -9223372036854775808 "
           "9223372036854775807 32.0 256.0 16.0 32.5 .5 0.0 -1.5 -2.0 40.9 41.0 47.9 48.5 1023.0 1024.9 "
           "2147483647.0 2147483648.0 4294967296.0 /32 /Foo /41 /255 true false null (32) (41) <20> <ff> "
           "[32] [41] [] <<>> <<@/Length@41>> 6@0@R")
PLAIN = b"0 0 m 103 100 l S\n"
IV = bytes(range(16))


def rows():
    """(base, key, variant): a length `n` (the base's leading n bytes, then 0 bytes), a tail
    `n.00` or `n.ff`, `-` (no entry), or a /Length value (`@` for a space)."""
    for base in ("r5", "r6"):
        for key in ("O", "U"):
            yield from ((base, key, str(n)) for n in range(67))
            yield from ((base, key, "%d.ff" % n) for n in range(49, 67))
            yield from ((base, key, "%d.%s" % (n, f)) for n in TAILS for f in ("00", "ff"))
        for key in ("OE", "UE", "Perms"):
            yield from ((base, key, str(n)) for n in range(34))
            if key == "Perms":
                yield from ((base, key, "%d.ff" % n) for n in range(17, 34))
            yield base, key, "-"
    yield from (("r6empty", "Length", str(n)) for n in range(-1, 1025))
    yield from (("r6empty", "Length", t) for t in LENGTHS.split())


def lit(b):
    """A literal string: `\\`, the parentheses, CR and LF escaped, any other byte as itself."""
    esc = {0x5C: b"\\\\", 0x28: b"\\(", 0x29: b"\\)", 0x0D: b"\\r", 0x0A: b"\\n"}
    return b"(" + b"".join(esc.get(c, bytes([c])) for c in b) + b")"


def value(v, key, variant):
    base = v[key]
    n, _, fill = variant.partition(".")
    n = int(n)
    return base[:n] + bytes.fromhex(fill or "00") * max(0, n - len(base))


def build(vs, base, key, variant):
    """The row's file."""
    v = vs[base]
    length = "32"
    enc = [(b"Filter", b"/Standard"), (b"V", b"5"), (b"R", b"%d" % v["R"]), (b"Length", b"256"),
           (b"P", b"%d" % v["P"])]
    for k in ("O", "U", "OE", "UE", "Perms"):
        if k != key:
            enc.append((k.encode(), lit(v[k])))
        elif variant != "-":
            enc.append((k.encode(), lit(value(v, k, variant))))
    if key == "Length":
        length = variant.replace("@", " ")
    cf = b"/CFM /AESV3 /AuthEvent /DocOpen" + (b"" if length == "-" else b" /Length " + length.encode())
    enc += [(b"EncryptMetadata", b"true" if v["EM"] else b"false"), (b"CF", b"<< /StdCF << " + cf + b" >> >>"),
            (b"StmF", b"/StdCF"), (b"StrF", b"/StdCF")]
    pad = 16 - len(PLAIN) % 16
    data = IV + aes("-aes-256-cbc", v["key"], IV, PLAIN + bytes([pad]) * pad)
    objs = [b"<< /Type /Catalog /Pages 2 0 R >>", b"<< /Type /Pages /Kids [4 0 R] /Count 1 >>",
            b"<< " + b" ".join(b"/" + k + b" " + x for k, x in enc) + b" >>",
            b"<< /Type /Page /Parent 2 0 R /MediaBox [0 0 103 100] /Contents 5 0 R >>",
            b"<< /Length %d >>\nstream\n" % len(data) + data + b"\nendstream", b"32"]
    out, offs = b"%PDF-1.7\n", []
    for i, o in enumerate(objs, 1):
        offs.append(len(out))
        out += b"%d 0 obj\n" % i + o + b"\nendobj\n"
    x = len(out)
    out += b"xref\n0 7\n0000000000 65535 f \n" + b"".join(b"%010d 00000 n \n" % o for o in offs)
    out += (b"trailer\n<< /Size 7 /Root 1 0 R /Encrypt 3 0 R /ID [<000102030405060708090a0b0c0d0e0f> "
            b"<000102030405060708090a0b0c0d0e0f>] >>\nstartxref\n%d\n%%%%EOF\n" % x)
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
# extra error line stops the probe (S4.9 of PR #888). qpdf refuses a password on stdout, with
# exit status 0.
QPDF_REFUSALS = {
    (2, "qpdf: <file>: invalid password"): "e",
    (2, "qpdf: <file> (encryption dictionary, offset <n>): some V=5 encryption dictionary "
        "parameters are missing or the wrong type"): "x",
}
MUTOOL_REFUSALS = {
    (1, "argument error: cannot authenticate password: <file>"): "e",
    (1, "format error: encryption dictionary missing user password"): "x",
    (1, "format error: encryption dictionary missing owner password"): "x",
    (1, "format error: encryption dictionary missing owner encryption key"): "x",
    (1, "format error: encryption dictionary missing user encryption key"): "x",
    (1, "format error: invalid key length: <n>"): "x",
}


def stop(engine, path, code, err):
    sys.exit("%s exit %d on %s, output %r: not a known reading" % (engine, code, path, err))


def qpdf(path, pw, text):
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
    k = re.findall(r"^Encryption key = ([0-9a-f]{64})$", out, re.M)
    who = re.findall(r"^Supplied password is (user|owner) password$", out, re.M)
    warned = code == 3 and lines[-1:] == ["qpdf: operation succeeded with warnings"]
    if len(k) != 1 or len(who) != 1 or (code == 3) != warned or (code == 0 and lines):
        stop("qpdf", path, code, out + err)
    cell = ("O" if who[0] == "owner" else "U") + ":" + k[0][:8]
    if text:
        code2, s, _ = run(["qpdf", "--show-object=5", "--filtered-stream-data"] + pa + [path])
        if code2 not in (0, 3):
            stop("qpdf", path, code2, s)
        cell += ",t" if s == PLAIN else ",t!"
    return cell + (",w" if warned else "")


def mutool(path, pw, text):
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
    cell = "o"
    if text:
        code2, s, err2 = run(["mutool", "show", "-b"] + pa + [path, "5"])
        if code2 != 0 or any("error" in l for l in err2.splitlines()):
            stop("mutool", path, code2, err2)
        cell += ",t" if s == PLAIN else ",t!"
        warned = warned or bool(err2.strip())
    return cell + (",w" if warned else "")


def probe(d):
    if os.listdir(d):
        sys.exit(d + " is not empty")
    vs = vectors()
    q = run(["qpdf", "--version"])[1].decode().splitlines()[0]
    m = run(["mutool", "-v"])[2].splitlines()[0]
    print("# %s; %s; base vectors from src/tests/aesv3.rs" % (q, m))
    print("base\tkey\tvariant\tpassword\tsha256\tqpdf\tmutool")
    for i, (base, key, variant) in enumerate(rows()):
        data = build(vs, base, key, variant)
        path = os.path.join(d, "%d.pdf" % i)
        with open(path, "wb") as fh:
            fh.write(data)
        h = tie(data)
        text = key == "Length"
        for pw in BASES[base]:
            cells = (qpdf(path, pw, text), mutool(path, pw, text))
            print("\t".join((base, key, variant, pw, h) + cells), flush=True)
        os.remove(path)


if __name__ == "__main__":
    cmd = sys.argv[1] if len(sys.argv) > 1 else ""
    if cmd == "forge":
        for n, r, u, o, kw in FORGED:
            print(row(make(n, r, u, o, **kw)))
    elif cmd == "check":
        check()
    elif cmd == "probe" and len(sys.argv) == 3:
        probe(sys.argv[2])
    else:
        sys.exit(__doc__)
