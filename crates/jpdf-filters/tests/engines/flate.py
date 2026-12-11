"""Engine table for FlateDecode's lenient readings (#1006, ADR 0025 points 2 and 4; P14).

Every input is a FlateDecode stream, read by qpdf and mutool, decoded, with the same files and
rule as lzw.py: each engine's reading is the decoded bytes, or `x` when it gives none (qpdf
leaves `/Filter` in the stream dictionary when it can't decode the data, or exits without JSON
for the input read alone; mutool throws, or warns: each mutool reading is read again alone, and
any warning makes it `x`, #985's rule). The `iso` column is ISO 32000-2 §7.4.4's strict reading
(RFC 1950 framing around RFC 1951 data), computed here by this Python's zlib on its own: a zlib
header (check bits right, CM 8, CINFO 7 or less, no preset dictionary), the deflate data to its
final block, and the Adler-32 of the decoded bytes, which must match; bytes after that trailer
are not part of the stream and not read. crates/jpdf-filters/tests/flate_table.rs reads every
input through jpdf-syntax and jpdf-filters.

Every row names a payload (`text`, `dyn`, `stored`: the decoded bytes of its base stream), and a
reading that is the first N bytes of it is written `=N` (`=0` for none decoded); any other
reading is hex. The `form` column is the stream dictionary's filter entries (`FORMS`); form 6
hex-encodes the data, then `>`, for ASCIIHexDecode before FlateDecode.

Base streams (`flate-base`, form 0): `text` (a sentence 8 times, 360 bytes) compressed by zlib
at level 9 (fixed Huffman codes), `dyn` (400 bytes over a small alphabet, `lcg`) at level 9
(dynamic Huffman codes), `stored` (300 `lcg` bytes) at level 0 (stored blocks), and `multi`
(`text` in two halves with a full flush between them: a fixed block, an empty stored block, a
fixed block). The other families are built from them (`base(name)`):
- `flate-cut`: each base stream cut at every length from 0 to its length less one: inside a
  block, after the last block with no trailer, inside the trailer, the empty stream, a header
  alone.
- `flate-flg`: `text` with each of the 256 values of its header's second byte (FLG: the check
  bits, FDICT and FLEVEL).
- `flate-cmf`: `text` with each of the 256 values of its header's first byte (CMF: CM and
  CINFO), and FLG the lowest value with FDICT clear that makes the check bits right.
- `flate-dict`: `text`'s header with FDICT set and the right check bits, then a DICTID (the
  Adler-32 of no bytes, then of `text`), then the rest: 2 inputs.
- `flate-raw`: each base stream's deflate data with no header (`[2:-4]`), with and without its
  trailer, and in a gzip member (`gzip`): 12 inputs.
- `flate-adler`: `text` and `stored` with each of the 32 trailer bits flipped, a zero trailer
  and the Adler-32 of no bytes (1): 68 inputs.
- `flate-after`: `text` then each byte value, then `text` again, CR LF, 300 zero bytes: 259
  inputs.
- `flate-invalid` (payload `stored`): no block or a valid non-final stored block of the first
  k bytes of `stored` (k in `PREFIXES`), then a final block that is invalid (`INVALID`: a block
  type 3, a stored block whose NLEN is not LEN's complement, a fixed-code literal/length code
  286 or a distance code 30, a distance one past the start, a dynamic block whose code-length
  code is over-subscribed, a complete dynamic block whose first length is a repeat) or valid (a
  distance exactly at the start, the same dynamic block with its 97 zero lengths as one 18, or
  as an explicit 0, a 16 that repeats it, then an 18, or a dynamic block whose 16 repeats a
  length 3 for `b` to `d`), then the Adler-32 of the bytes the final block would leave: the
  prefix, then `a` and the copy for `near`, `a` for the other complete dynamic blocks, `abcd`
  for `clen-nonzero`, `abcde` for `nlen`: 55 inputs.
- `flate-window` (payload `stored`): the `near` rows with the header `08` and its FLG: CINFO 0,
  a 256-byte window (RFC 1950 §2.2), so the rows with a prefix of 256 and 300 bytes use a
  distance past the window: 5 inputs. zlib doesn't check a distance against the window, so the
  `iso` cell of those two is `x` by construction (`PAST_WINDOW`).
- `flate-form`: `text` complete, cut at half, with no trailer, with half a trailer, with a bad
  Adler-32, with a byte after it, as raw deflate, and empty, in each form 1 to 6: 48 inputs.

Many inputs go into one file (one object each, a correct cross-reference table); a fixed sample
is also read one object per file, and the script stops if any reading differs, so batching
changes nothing.

Run from the repository root, with a scratch directory outside the git tree (the script works in
a new directory inside it and removes only that):
    python3 -I crates/jpdf-filters/tests/engines/flate.py <scratch dir> \\
        > crates/jpdf-filters/tests/engines/flate.tsv
"""

import base64
import json
import os
import random
import shutil
import subprocess
import sys
import tempfile
import zlib

BATCH = 200
SAMPLE = 200

FORMS = [
    b"/Filter /FlateDecode",
    b"/Filter /FlateDecode /DecodeParms null",
    b"/Filter /FlateDecode /DecodeParms << >>",
    b"/Filter /FlateDecode /DecodeParms << /Predictor 1 >>",
    b"/Filter [/FlateDecode]",
    b"/Filter [/FlateDecode] /DecodeParms [null]",
    b"/Filter [/ASCIIHexDecode /FlateDecode]",
]
PREFIXES = [None, 1, 255, 256, 300]
INVALID = ["btype3", "nlen", "code286", "dist30", "far", "clen-over", "clen-repeat", "clen-first",
           "clen-sixteen", "clen-nonzero", "near"]
# The code-length codes of the complete dynamic blocks (RFC 1951 §3.2.7), in HCLEN order:
# (code, bits) per symbol. `clen-repeat` and `clen-first`: symbol 1 of length 1 (code 0), 16 and
# 18 of length 2 (codes 10 and 11); `clen-sixteen`: 0, 1, 16 and 18 of length 2 (00 to 11).
CLEN_ORDER = [16, 17, 18, 0, 8, 7, 9, 6, 10, 5, 11, 4, 12, 3, 13, 2, 14, 1]
CLEN_CODES = {1: (0, 1), 16: (2, 2), 18: (3, 2)}
CLEN_SIXTEEN = {0: (0, 2), 1: (1, 2), 16: (2, 2), 18: (3, 2)}
# `clen-nonzero`: 1, 3, 16 and 18 of length 2. Its lengths: 0 for 0 to 96 (an 18), 3 for 97 (`a`),
# then a 16 that repeats the 3 for 98 to 100 (`b` to `d`), 0 for 101 to 255 (two 18s), 1 for 256
# and for the one distance code. Literal codes: 256 is 0, `a` to `d` are 100 to 111.
CLEN_NONZERO = {1: (0, 2), 3: (1, 2), 16: (2, 2), 18: (3, 2)}
NONZERO_LENGTHS = [(18, 97 - 11, 7), (3, 0, 0), (16, 0, 2), (18, 127, 7), (18, 17 - 11, 7), (1, 0, 0),
                   (1, 0, 0)]
# The (symbol, extra value, extra bits) that write the 97 zero lengths before `a`.
CLEN_LEADS = {
    "clen-first": [(18, 97 - 11, 7)],
    "clen-repeat": [(16, 0, 2), (18, 94 - 11, 7)],
    "clen-sixteen": [(0, 0, 0), (16, 0, 2), (18, 93 - 11, 7)],
}

MUTOOL_JS = """var doc = Document.openDocument(scriptArgs[0]);
var n = doc.countObjects();
for (var i = 3; i < n; i++) {
  var s = "x";
  try {
    var b = doc.newIndirect(i, 0).readStream();
    s = "";
    for (var j = 0; j < b.length; j++) {
      var h = b.readByte(j).toString(16);
      s += (h.length < 2 ? "0" : "") + h;
    }
  } catch (e) {
    s = "x";
  }
  print(i + "\\t" + s);
}
"""

# --- payloads and base streams ---------------------------------------------------------------


def lcg(n):
    """n values of a linear congruential generator (the C library's constants), from seed 1."""
    x, out = 1, []
    for _ in range(n):
        x = (x * 1103515245 + 12345) & 0x7FFFFFFF
        out.append(x >> 16)
    return out


ALPHABET = b"aaaaaaaabbbbccd e\n"
PAYLOADS = {
    "text": b"The quick brown fox jumps over the lazy dog. " * 8,
    "dyn": bytes(ALPHABET[v % len(ALPHABET)] for v in lcg(400)),
    "stored": bytes(v & 0xFF for v in lcg(300)),
}


def btype(stream):
    """The first block's BTYPE (bits 1 and 2 of the byte after the zlib header)."""
    return stream[2] >> 1 & 3


def bases():
    text = PAYLOADS["text"]
    c = zlib.compressobj(9)
    multi = c.compress(text[:180]) + c.flush(zlib.Z_FULL_FLUSH) + c.compress(text[180:]) + c.flush()
    out = {
        "text": zlib.compress(text, 9),
        "dyn": zlib.compress(PAYLOADS["dyn"], 9),
        "stored": zlib.compress(PAYLOADS["stored"], 0),
        "multi": multi,
    }
    assert [btype(out[k]) for k in ("text", "dyn", "stored", "multi")] == [1, 2, 0, 1], out
    assert zlib.decompress(multi) == text
    return out


def payload_of(base):
    return "text" if base == "multi" else base


def adler(data):
    return zlib.adler32(data).to_bytes(4, "big")


# --- hand-built deflate blocks ---------------------------------------------------------------


class Bits:
    """RFC 1951 §3.1.1: data elements packed from each byte's low-order bit; Huffman codes
    high-order bit first."""

    def __init__(self):
        self.bits = []

    def value(self, v, n):
        self.bits += [v >> i & 1 for i in range(n)]

    def code(self, v, n):
        self.bits += [v >> i & 1 for i in reversed(range(n))]

    def align(self):
        self.bits += [0] * (-len(self.bits) % 8)

    def bytes(self):
        self.align()
        return bytes(sum(b << i for i, b in enumerate(self.bits[at:at + 8])) for at in range(0, len(self.bits), 8))


def fixed_lit(w, v):
    """§3.2.6's fixed literal/length code for `v`."""
    if v < 144:
        w.code(0x30 + v, 8)
    elif v < 256:
        w.code(0x190 + v - 144, 9)
    elif v < 280:
        w.code(v - 256, 7)
    else:
        w.code(0xC0 + v - 280, 8)


DIST_BASE = [1, 2, 3, 4, 5, 7, 9, 13, 17, 25, 33, 49, 65, 97, 129, 193, 257, 385, 513, 769]


def fixed_dist(w, d):
    """The distance `d` (1 to 1024): its 5-bit code, then its extra bits."""
    code = max(i for i, b in enumerate(DIST_BASE) if b <= d)
    w.code(code, 5)
    w.value(d - DIST_BASE[code], max(0, code // 2 - 1))


def invalid(k, kind):
    """`flate-invalid`'s input: the header, a non-final stored block of `stored`'s first k bytes
    (none for None), the final block `kind`, and the trailer."""
    prefix = b"" if k is None else PAYLOADS["stored"][:k]
    w = Bits()
    if k is not None:
        w.value(0, 1)
        w.value(0, 2)
        w.align()
        w.value(k, 16)
        w.value(k ^ 0xFFFF, 16)
        for b in prefix:
            w.value(b, 8)
    decoded = prefix
    w.value(1, 1)
    if kind == "btype3":
        w.value(3, 2)
    elif kind == "nlen":
        w.value(0, 2)
        w.align()
        w.value(5, 16)
        w.value(0, 16)
        for b in b"abcde":
            w.value(b, 8)
        decoded = prefix + b"abcde"
    elif kind in ("code286", "dist30", "far", "near"):
        w.value(1, 2)
        fixed_lit(w, 0x61)
        if kind == "code286":
            fixed_lit(w, 286)
        else:
            fixed_lit(w, 257)  # length 3
            if kind == "dist30":
                w.code(30, 5)
            else:
                start = len(prefix) + 1
                fixed_dist(w, start + 1 if kind == "far" else start)
                if kind == "near":
                    out = bytearray(prefix + b"a")
                    for _ in range(3):
                        out.append(out[-start])
                    decoded = bytes(out)
        fixed_lit(w, 256)
    elif kind.startswith("clen"):
        w.value(2, 2)
        w.value(0, 5)  # HLIT: 257 codes
        w.value(0, 5)  # HDIST: 1 code
        if kind == "clen-over":
            w.value(0, 4)  # HCLEN: 4 code-length codes, for 16, 17, 18 and 0
            for n in (1, 1, 1, 0):
                w.value(n, 3)
        else:
            # A complete block: literal/length lengths 1 for `a` (97) and 256, 0 elsewhere, and
            # one distance length 1. `clen-first` writes the 97 zeros before `a` as an 18 (97
            # zeros); `clen-repeat` starts with a 16 (repeat the previous length 3 times), which
            # has no previous length, then an 18 of 94 zeros: a decoder that read the 16 as
            # three zeros would finish the block as `clen-first` does. `clen-sixteen` writes a
            # 0, then a 16 that repeats it 3 times, then an 18 of 93 zeros.
            # `clen-nonzero` writes a 16 that repeats a 3 (`CLEN_NONZERO`), and `abcd`.
            codes = {"clen-sixteen": CLEN_SIXTEEN, "clen-nonzero": CLEN_NONZERO}.get(kind, CLEN_CODES)
            w.value(len(CLEN_ORDER) - 4, 4)
            for sym in CLEN_ORDER:
                w.value(codes[sym][1] if sym in codes else 0, 3)
            rest = [(1, 0, 0), (18, 127, 7), (18, 9, 7), (1, 0, 0), (1, 0, 0)]
            lengths = NONZERO_LENGTHS if kind == "clen-nonzero" else CLEN_LEADS[kind] + rest
            for sym, extra, n in lengths:
                w.code(*codes[sym])
                w.value(extra, n)
            if kind == "clen-nonzero":
                for code in (4, 5, 6, 7):
                    w.code(code, 3)
                w.code(0, 1)
                decoded = prefix + b"abcd"
                return b"\x78\x01" + w.bytes() + adler(decoded)
            w.code(0, 1)  # `a`
            w.code(1, 1)  # 256, the end of the block
            decoded = prefix + b"a"
    return b"\x78\x01" + w.bytes() + adler(decoded)


# --- inputs ----------------------------------------------------------------------------------


def with_flg(stream, flg):
    return stream[:1] + bytes([flg]) + stream[2:]


def right_flg(cmf, fdict=0):
    return min(f for f in range(fdict << 5, 256) if (cmf * 256 + f) % 31 == 0 and f >> 5 & 1 == fdict)


def gzip(stream, payload):
    """RFC 1952: a gzip member around the zlib stream's deflate data (`[2:-4]`): the magic
    bytes, CM 8, no flags, no time, no extra flags, OS 255, then the data, the CRC-32 and the
    length of `payload`."""
    head = b"\x1f\x8b\x08\x00" + bytes(4) + b"\x00\xff"
    return head + stream[2:-4] + zlib.crc32(payload).to_bytes(4, "little") + len(payload).to_bytes(4, "little")


def flip(stream, bit):
    out = bytearray(stream)
    out[len(out) - 4 + bit // 8] ^= 0x80 >> bit % 8
    return bytes(out)


def shapes(stream):
    """`flate-form`'s shapes of a stream."""
    return [stream, stream[:len(stream) // 2], stream[:-4], stream[:-2], flip(stream, 31),
            stream + b"x", stream[2:-4], b""]


def inputs():
    """(family, form, payload, data) for every input, in table order."""
    b = bases()
    for name in ("text", "dyn", "stored", "multi"):
        yield "flate-base", 0, payload_of(name), b[name]
    for name in ("text", "dyn", "stored", "multi"):
        for n in range(len(b[name])):
            yield "flate-cut", 0, payload_of(name), b[name][:n]
    text = b["text"]
    for flg in range(256):
        yield "flate-flg", 0, "text", with_flg(text, flg)
    for cmf in range(256):
        yield "flate-cmf", 0, "text", bytes([cmf, right_flg(cmf)]) + text[2:]
    for dict_of in (b"", PAYLOADS["text"]):
        yield "flate-dict", 0, "text", bytes([0x78, right_flg(0x78, 1)]) + adler(dict_of) + text[2:]
    for name in ("text", "dyn", "stored", "multi"):
        yield "flate-raw", 0, payload_of(name), b[name][2:-4]
        yield "flate-raw", 0, payload_of(name), b[name][2:]
        yield "flate-raw", 0, payload_of(name), gzip(b[name], PAYLOADS[payload_of(name)])
    for name in ("text", "stored"):
        for bit in range(32):
            yield "flate-adler", 0, name, flip(b[name], bit)
        yield "flate-adler", 0, name, b[name][:-4] + bytes(4)
        yield "flate-adler", 0, name, b[name][:-4] + adler(b"")
    for v in range(256):
        yield "flate-after", 0, "text", text + bytes([v])
    for after in (text, b"\r\n", bytes(300)):
        yield "flate-after", 0, "text", text + after
    for k in PREFIXES:
        for kind in INVALID:
            yield "flate-invalid", 0, "stored", invalid(k, kind)
    for k in PREFIXES:
        near = invalid(k, "near")
        data = bytes([0x08, right_flg(0x08)]) + near[2:]
        if k is not None and k + 1 > 256:
            PAST_WINDOW.add(data)
        yield "flate-window", 0, "stored", data
    for form in range(1, len(FORMS)):
        for shape in shapes(text):
            yield "flate-form", form, "text", shape


def body(form, data):
    return data.hex().encode() + b">" if form == 6 else data


# --- the engines -----------------------------------------------------------------------------


def build(rows):
    """A file with a catalog (1), an empty page tree (2) and one stream per row from 3."""
    out = bytearray(b"%PDF-1.7\n")
    offsets = []
    objs = [b"<< /Type /Catalog /Pages 2 0 R >>\nendobj\n", b"<< /Type /Pages /Kids [] /Count 0 >>\nendobj\n"]
    for i, obj in enumerate(objs):
        offsets.append(len(out))
        out += b"%d 0 obj\n" % (i + 1) + obj
    for i, (_, form, _, data) in enumerate(rows):
        d = body(form, data)
        offsets.append(len(out))
        out += b"%d 0 obj\n<< /Length %d %s >>\nstream\n" % (i + 3, len(d), FORMS[form])
        out += d + b"\nendstream\nendobj\n"
    xref = len(out)
    n = len(offsets) + 1
    out += b"xref\n0 %d\n0000000000 65535 f \n" % n
    for o in offsets:
        out += b"%010d 00000 n \n" % o
    out += b"trailer\n<< /Size %d /Root 1 0 R >>\nstartxref\n%d\n%%%%EOF\n" % (n, xref)
    return bytes(out)


def qpdf_batch(rows, path):
    with open(path, "wb") as f:
        f.write(build(rows))
    run = subprocess.run(["qpdf", "--json=2", "--json-key=qpdf", "--json-stream-data=inline",
                          "--decode-level=all", path], capture_output=True)
    try:
        objects = json.loads(run.stdout)["qpdf"][1]
    except (ValueError, KeyError, IndexError):
        return None
    got = []
    for i in range(len(rows)):
        stream = objects.get("obj:%d 0 R" % (i + 3), {}).get("stream")
        if stream is None or "data" not in stream or "/Filter" in stream["dict"]:
            got.append(None)
        else:
            got.append(base64.b64decode(stream["data"]))
    return got


def qpdf(rows, path):
    """qpdf's readings; a batch qpdf gives no JSON for is split until each input is read
    alone."""
    got = qpdf_batch(rows, path)
    if got is not None:
        return got
    if len(rows) == 1:
        return [None]
    half = len(rows) // 2
    return qpdf(rows[:half], path) + qpdf(rows[half:], path)


def mutool_batch(rows, path, script):
    with open(path, "wb") as f:
        f.write(build(rows))
    run = subprocess.run(["mutool", "run", script, path], capture_output=True)
    got = [None] * len(rows)
    for line in run.stdout.decode().splitlines():
        num, hexed = line.split("\t")
        got[int(num) - 3] = None if hexed == "x" else bytes.fromhex(hexed)
    return got, run.stderr.strip()


def mutool(rows, path, script):
    """mutool's readings; every reading is read again alone, and a warning (or no line alone)
    makes it none (PR #1338 S1.6)."""
    got, _ = mutool_batch(rows, path, script)
    for i, reading in enumerate(got):
        if reading is not None:
            alone, warned = mutool_batch([rows[i]], path, script)
            got[i] = None if warned else alone[0]
    return got


def read(rows, scratch, script, name):
    path = os.path.join(scratch, name)
    return list(zip(qpdf(rows, path), mutool(rows, path, script)))


# The `flate-window` inputs whose distance (the prefix's length plus one) is past the 256-byte
# window their header declares: zlib doesn't check it, so `iso` refuses them by construction.
PAST_WINDOW = set()


def iso_flate(data):
    """§7.4.4's strict reading, by this Python's zlib: the whole zlib stream through its
    checked Adler-32; bytes after it are not read."""
    d = zlib.decompressobj()
    try:
        out = d.decompress(data)
    except zlib.error:
        return None
    return out if d.eof else None


def cell(reading, payload):
    if reading is None:
        return "x"
    if PAYLOADS[payload].startswith(reading):
        return "=%d" % len(reading)
    return reading.hex()


def version(cmd):
    run = subprocess.run(cmd, capture_output=True, text=True)
    return (run.stdout + run.stderr).splitlines()[0].strip()


def main():
    scratch = tempfile.mkdtemp(prefix="flate-", dir=sys.argv[1])
    script = os.path.join(scratch, "decoded.js")
    with open(script, "w") as f:
        f.write(MUTOOL_JS)
    rows = list(inputs())
    readings = []
    for at in range(0, len(rows), BATCH):
        readings += read(rows[at:at + BATCH], scratch, script, "batch.pdf")
    for i in random.Random(1006).sample(range(len(rows)), SAMPLE):
        alone = read([rows[i]], scratch, script, "one.pdf")[0]
        if alone != readings[i]:
            sys.exit("row %d reads %s alone, %s batched" % (i, alone, readings[i]))
    print("# %s; %s; zlib %s; %d inputs; readings are =N (the payload's first N bytes), hex, or x for none"
          % (version(["qpdf", "--version"]), version(["mutool", "-v"]), zlib.ZLIB_RUNTIME_VERSION, len(rows)))
    print("family\tform\tpayload\tdata\tiso\tqpdf\tmutool")
    for (family, form, payload, data), (q, m) in zip(rows, readings):
        print("%s\t%d\t%s\t%s\t%s\t%s\t%s" % (family, form, payload, data.hex(), cell(None if data in PAST_WINDOW else iso_flate(data), payload),
                                              cell(q, payload), cell(m, payload)))
    shutil.rmtree(scratch)


if __name__ == "__main__":
    main()
