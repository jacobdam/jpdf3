"""Independent check of jpdf-crypt's revision 5 and 6 vectors (specs/core/security-handler.md
item 7): an implementation of ISO 32000-2 Algorithms 2.A, 2.B, 11, 12 and 13 on hashlib and the
`openssl enc` command (LibreSSL on macOS) for AES, written from the standard, not from jpdf.

    python3 -I r56.py forge            the forged vectors' table rows (deterministic)
    python3 -I r56.py check            unlock every case of the tests with this code: who, key,
                                       the rounds of each Algorithm 2.B run, the /Perms block
    python3 -I r56.py probe <dir>      write the near-miss PDFs into <dir> (an empty directory)
                                       and open each with qpdf and mutool

`check` and `forge` read the vector table and the cases from ../src/tests/aesv3.rs. The output
of all three, with the engine versions, is r56.txt next to this file.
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


def pdf(path, v, extra=None, drop=(), cfm="AESV3", cflen=32, V=5):
    e = {"Filter": "/Standard", "V": str(V), "R": str(v["R"]), "Length": "256", "P": str(v["P"])}
    e.update({k: "<%s>" % v[k].hex() for k in ("O", "U", "OE", "UE", "Perms")})
    e.update({"CF": "<< /StdCF << /CFM /%s /Length %d /AuthEvent /DocOpen >> >>" % (cfm, cflen),
              "StmF": "/StdCF", "StrF": "/StdCF"})
    e.update(extra or {})
    for k in drop:
        e.pop(k)
    objs = ["<< /Type /Catalog /Pages 2 0 R >>", "<< /Type /Pages /Kids [4 0 R] /Count 1 >>",
            "<< " + " ".join("/%s %s" % kv for kv in e.items()) + " >>",
            "<< /Type /Page /Parent 2 0 R /MediaBox [0 0 100 100] >>"]
    out, offs = b"%PDF-1.7\n", []
    for i, o in enumerate(objs, 1):
        offs.append(len(out))
        out += b"%d 0 obj\n%s\nendobj\n" % (i, o.encode())
    x = len(out)
    out += b"xref\n0 5\n0000000000 65535 f \n" + b"".join(b"%010d 00000 n \n" % o for o in offs)
    out += (b"trailer << /Root 1 0 R /Size 5 /Encrypt 3 0 R /ID [<00112233445566778899aabbccddeeff>"
            b"<00112233445566778899aabbccddeeff>] >>\nstartxref\n%d\n%%%%EOF\n" % x)
    with open(path, "wb") as fh:
        fh.write(out)


def opens(path, pw):
    """qpdf's and mutool's answer: opens (exit 0), refuses (an error line), or the probe stops."""
    q = subprocess.run(["qpdf", "--show-encryption-key", "--show-encryption", "--password=" + pw, path],
                       capture_output=True, text=True)
    qk = re.search(r"Encryption key = ([0-9a-f]*)", q.stdout)
    qtxt = "opens key %s" % qk.group(1)[:8] if qk and qk.group(1) else "refuses"
    if "doesn't match expected value" in q.stderr:
        qtxt += " (warns: /Perms)"
    m = subprocess.run(["mutool", "info", "-p", pw, path], capture_output=True, text=True)
    err = m.stderr.strip().splitlines()
    bad = [l for l in err if "error" in l]
    # The refusals this fixture set draws; any other error line is a tool failure.
    known = ("cannot authenticate password", "encryption dictionary missing", "invalid encryption key length",
             "invalid key length")
    if m.returncode != 0 and bad and not any(k in bad[0] for k in known):
        sys.exit("mutool exit %d, unknown error %r on %s" % (m.returncode, bad[0], path))
    if m.returncode < 0 or q.returncode < 0:
        sys.exit("an engine was killed by a signal on " + path)
    if m.returncode == 0 and not bad:
        mtxt = "opens"
    elif m.returncode != 0 and bad:
        mtxt = "refuses: " + bad[0].split(": ", 1)[-1].replace(path, "<file>")
    else:
        sys.exit("mutool exit %d with error lines %r on %s" % (m.returncode, bad, path))
    if any("warning" in l for l in err):
        mtxt += " (warns)"
    return qtxt, mtxt


def probe(d):
    b = make("r6pmis", 6, "user", "owner", perms_p=-3392)
    edits = {
        "o49": dict(extra={"O": "<%s00>" % b["O"].hex()}),
        "o64": dict(extra={"O": "<%s>" % (b["O"] + bytes(16)).hex()}),
        "o47": dict(extra={"O": "<%s>" % b["O"][:47].hex()}),
        "u49": dict(extra={"U": "<%s00>" % b["U"].hex()}),
        "u64": dict(extra={"U": "<%s>" % (b["U"] + bytes(16)).hex()}),
        "u47": dict(extra={"U": "<%s>" % b["U"][:47].hex()}),
        "u40": dict(extra={"U": "<%s>" % b["U"][:40].hex()}),
        "oe33": dict(extra={"OE": "<%s00>" % b["OE"].hex()}),
        "oe31": dict(extra={"OE": "<%s>" % b["OE"][:31].hex()}),
        "ue33": dict(extra={"UE": "<%s00>" % b["UE"].hex()}),
        "ue31": dict(extra={"UE": "<%s>" % b["UE"][:31].hex()}),
        "nooe": dict(drop=("OE",)),
        "noue": dict(drop=("UE",)),
        "perms17": dict(extra={"Perms": "<%s00>" % b["Perms"].hex()}),
        "perms15": dict(extra={"Perms": "<%s>" % b["Perms"][:15].hex()}),
        "noperms": dict(drop=("Perms",)),
        "cfaesv2": dict(cfm="AESV2", cflen=16),
        "cfv2": dict(cfm="V2", cflen=16),
        "cflen16": dict(cflen=16),
        "cflen256": dict(cflen=256),
        "v4r6": dict(V=4),
        # A key twice (the value text carries the second key): which one each engine reads.
        "udupwrong": dict(extra={"U": "<%s> /U /Wrong" % b["U"].hex()}),
        "udupright": dict(extra={"U": "/Wrong /U <%s>" % b["U"].hex()}),
        "odupwrong": dict(extra={"O": "<%s> /O /Wrong" % b["O"].hex()}),
        "pdupwrong": dict(extra={"P": "-4 /P /Wrong"}),
        "udupsame": dict(extra={"U": "<%s> /U <%s>" % (b["U"].hex(), b["U"].hex())}),
        "pdupsame": dict(extra={"P": "-4 /P -4"}),
        "lengthdup": dict(extra={"Length": "256 /Length 40"}),
        "foodup": dict(extra={"Foo": "1 /Foo 2"}),
        "u49dupwrong": dict(extra={"U": "<%sff> /U /Wrong" % b["U"].hex()}),
        "u49dupright": dict(extra={"U": "/Wrong /U <%sff>" % b["U"].hex()}),
        "emnulldup": dict(extra={"EncryptMetadata": "null /EncryptMetadata null"}),
        "cfreorder": dict(extra={"CF": "<< /StdCF << /CFM /AESV3 /Length 32 >> >> /CF "
                                       "<< /StdCF << /Length 32 /CFM /AESV3 >> >>"}),
    }
    runs = [("r6pmis", b, {}, "user"), ("v5r4", dict(b, R=4), {}, "user")]
    runs += [(n, b, kw, "user") for n, kw in edits.items()]
    runs += [(n, b, edits[n], "owner") for n in ("o49", "o64", "u49", "u64", "oe33", "nooe")]
    vs = {v["name"]: v for v in (make(n, r, u, o, **kw) for n, r, u, o, kw in FORGED)}
    runs += [("r6long", vs["r6long"], {}, pw) for pw in ("user", O127, O127 + "p", O127[1:])]
    for n, pws in (("r6cut", (X127, X127 + "y", X127 + "yz", X127 + "ow", X127[1:])), ("r6eq", ("user", "owner", "usex")),
                   ("r5f", ("user", "owner")), ("r6pnom", ("user",)), ("r6pf", ("user",))):
        runs += [(n, vs[n], {}, pw) for pw in pws]
    for name, v, kw, pw in runs:
        path = os.path.join(d, name + ".pdf")
        pdf(path, v, **kw)
        label = {O127: "O127", O127 + "p": "O127p", O127[1:]: "O126", X127: "X127", X127 + "y": "X127y", X127 + "yz": "X127yz", X127 + "ow": "X127ow", X127[1:]: "X126"}.get(pw, pw)
        q, m = opens(path, pw)
        print("%-9s %-7s | qpdf: %-36s | mutool: %s" % (name, label, q, m))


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
