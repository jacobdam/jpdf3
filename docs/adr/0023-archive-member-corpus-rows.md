# 23. Corpus rows for PDFs inside zip archives, and the `wide` shards

Status: accepted (#650, part 1 of 5 of #64, umbrella #22)
Amended 2026-12-06 (#944, #946, #949): `tools/corpus` is tooling, so CONSTITUTION 11 no longer
binds it. Item 2's use of the `jpdf_traits::Inflate` adapter, and the rejection of "Our own
inflate" and "A zip crate" under Alternatives, now stand by choice, not by rule. A zip crate is
still blocked by CONSTITUTION 10 (`libbz2-rs-sys`, `ppmd-rust`) and fits the ranged reads
badly (ops/proposals/tooling-deps.md, Follow-ups). The judge no longer refuses an `unsafe`
decoder in `tools/corpus` (the same proposal, Not covered).
Amended 2026-12-07 (#652, PR #942): item 5's reader reads a tail of exactly
`min(archive length, 65 577)` bytes (the 65 557 below plus the 20-byte zip64 locator, so the
locator check always has its bytes), and its
local header read is 30 bytes plus the name: it reads the extra field's length, never its
bytes (specs/tooling/corpus.md item 9).
Amended 2026-12-08 (#940, carried by ADR 0044 tasks 2 and 3, #1071 and #1072): item 6's moduli
are 3 for GovDocs1 and 13 for SafeDocs. The sampled archives hold 23 331 and 98 588 `.pdf`
members within item 3's bounds (fewer GovDocs1 PDFs than item 6's estimate), so 3 and 13 take
7 762 and 7 581, about 20 600 files with the git rows. Item 5's pins are
`tools/corpus/manifests/archive-pins.tsv`, written by `build regress --repin`: the archive
length and the git blob id of its bytes from the central directory to the end (the directory,
the end record and its comment). Item 5's archive length comes from a `HEAD` request's
`Content-Length`, not a `Content-Range` total; no response's `Content-Range` is read. `build`
checks each member's CRC-32 against the pinned directory, since its blob id is computed from
the same bytes (item 2's reason for skipping the check holds for `fetch` only).
specs/tooling/corpus.md item 10 describes the whole build. Since #941, `cargo xtask nightly`
runs item 9's fixed part (specs/tooling/nightly.md item 3), and `--all-regress` the whole tier.
Amended 2026-12-09 by ADR 0050 (#1192), items 5, 7 and 8: a build may span several runs, each
stopped by a deadline, through checked per-archive records in the cache, rereads each local
header when it publishes, and keeps the members it read as the tier's fetch cache; so item 8's
download "at each run" holds only on a machine without a build's kept files.

## Context
PLAN §6.1 samples two large real-world sets into the `regress` tier (about 20k files, nightly)
and the `wide` tier (rotating 50–100k shards, weekly): Digital Corpora GovDocs1 and SafeDocs
CC-MAIN-2021-31-PDF-UNTRUNCATED. `tools/corpus` (specs/tooling/corpus.md) builds `regress` from
pinned git test suites: each row is `git_blob_sha1<TAB>size<TAB>url`, the URL names one file,
and the blob id comes from the pinned commit's tree. Neither large set has per-file URLs.

What the hosts serve (checked on 2026-11-29 with `curl` and the bucket's public listing):

| | GovDocs1 | SafeDocs CC-MAIN-2021-31 |
|---|---|---|
| Archives | `corpora/files/govdocs1/zipfiles/000.zip` … `999.zip` (also `threads/`, `by_type/`); no per-file objects (`govdocs1/000/000003.pdf` is 404) | `corpora/files/CC-MAIN-2021-31-PDF-UNTRUNCATED/zipfiles/0000-0999/0000.zip` …, 7 933 archives |
| Archive size | 149 MB to 1.6 GB, mean about 333 MB (`000.zip` 486 762 106 bytes) | about 0.94–2.64 GB (`0000.zip` 1 266 879 273 bytes) |
| Members | about 1 000 files of every type, about 280 PDFs (`001.zip`: 977 entries, 284 `.pdf`, largest PDF 5 032 825 bytes) | up to 1 000 PDFs (`0000.zip`: 1 000 entries, mean 1 379 189 bytes, 14 over 16 MiB, largest 130 650 770; mean of the rest about 0.9 MB) |
| Compression | deflate (method 8); 5 of 977 stored (method 0) | deflate (method 8) |
| Flags | general-purpose bits 1 (compression option), no data descriptor, no encryption | bit 11 (UTF-8 names) only |
| Zip64 | none (no zip64 end-of-central-directory locator) | none |
| Per-file hashes | none published (the per-file metadata server is down; only the zip files' MD5/SHA-1 lists exist) | none (metadata CSVs: provenance, hosts, pdfinfo, Tika) |
| Terms | "may be (to the best of our knowledge) freely redistributed" (Digital Corpora) | Common Crawl terms of use |

Both are served from the S3 bucket `digitalcorpora` at `https://digitalcorpora.s3.amazonaws.com/`.
`https://downloads.digitalcorpora.org/...` answers every path with a 302 redirect to that host,
and `fetch` refuses redirects (specs/tooling/corpus.md item 6). The bucket answers HTTP range
requests with `206 Partial Content`.

So a row must address a byte range inside an archive, and someone must hash each member once,
since nobody publishes per-file hashes.

## Decision
1. **Row form.** An archive row keeps the three columns, so the manifest stays one format
   with one parser, and the `<blob>.pdf` cache naming (which `jpdf-bench --corpus` reads)
   stays:
   `git_blob_sha1<TAB>size<TAB>https://digitalcorpora.s3.amazonaws.com/<archive path>#zip=<member name>;data=<offset>;csize=<bytes>;method=<0|8>`
   - `git_blob_sha1` and `size` describe the decompressed member, exactly as for git rows.
   - `data` is the absolute offset of the member's compressed bytes in the archive (past its
     local file header), `csize` their length, `method` 0 (stored) or 8 (deflate). The member
     name is provenance only; fetch reads it for nothing but validation (printable ASCII, no
     `;` or `#`, no leading `/`, no `..` path segment, at most 255 bytes).
   - At parse time `csize` ≥ 1 and `data` ≥ 30 (a local file header comes first), `size` and
     `csize` within item 3's bounds, and `data + csize` must not overflow `u64`; any other
     row is a manifest error, so fetch never computes a range from it.
   - The form is chosen by host, so it is never ambiguous: a row whose host is an archive
     host (item 4) must carry the `#zip=` fragment, split at the URL's last `#`, and a row on
     any other host is never read as one: its `#` stays part of the path, percent-encoded at
     fetch as today (the committed `regress.tsv` has `.../test/pdfs/empty#hash.pdf`). The
     fragment is never sent: fetch requests the URL before it.
   - The judge's own reader takes three columns and would fetch the whole archive for such a
     row. It never reads `regress` or `wide` (the judge fetches `smoke` and the sealed tier
     only, through `ops/judge/fetch_corpus.py`; `cargo xtask nightly` fetches `regress` through
     the `jpdf_corpus` library), so the judge compatibility claim of
     specs/tooling/corpus.md item 2 becomes "for rows without a fragment".
2. **Fetch reads one range, parses no zip structure.** For an archive row, `fetch` runs the
   same hardened `curl` as today with `--max-filesize <csize>` in place of `<size>` (a
   deflated member can be longer than its output: GovDocs1's `990.zip` has 103 such
   members) plus `--range <data>-<data + csize - 1>`, copies at most `csize + 1` bytes (a server that ignores the range and sends
   the whole archive is cut there and is an integrity failure), then:
   - `method=0`: `csize` must equal `size`; the bytes are the file;
   - `method=8`: the bytes go through `jpdf_traits::Inflate` with `FlateFormat::Raw` and
     `max_output_bytes = size`; the stream must end (`DecodeStatus` complete, not truncated)
     and the output must be exactly `size` bytes. The trait reports no count of input
     consumed, so bytes after the final block are not detected; the blob id of the output is
     what the check rests on;
   - then the blob id is checked and the file renamed into place, as for any row.
   Every failure there is an integrity failure (no retry), like a wrong hash today. The
   member's CRC-32 is not checked: the blob id covers the same bytes and more.
   The `Inflate` implementation is the `miniz_oxide` adapter in `jpdf-backends` (#446; PLAN §3:
   the only flate candidate that passes admission). `tools/corpus` uses it only through the
   trait (CONSTITUTION 11) and writes no inflate of its own.
3. **Limits.** An archive row has `size` ≤ 16 MiB (the regress per-file cap of item 3, now
   for both tiers) and `csize` ≤ 16 MiB + 64 KiB (deflate's worst-case expansion of 16 MiB is
   about 1.3 KiB; stored members need `csize = size`). One job holds at most `csize + 1` input
   bytes plus `size` output bytes, so 32 jobs stay under 1.1 GiB. Members over 16 MiB (14 of 1 000 in SafeDocs `0000.zip`) are not sampled;
   that bias is recorded in the source's header line.
4. **Allowed hosts.** The archive hosts are `digitalcorpora.s3.amazonaws.com` only; the git
   hosts stay `raw.githubusercontent.com` and `gitlab.freedesktop.org`. `downloads.digitalcorpora.org`
   is not added: it only redirects. A later host joins either list only through an ADR.
5. **Build hashes each member once.** `build` is the only code that parses zip structures,
   and it treats them as hostile input with its own bounded reader (no zip crate):
   - per archive, one ranged read of the last 65 557 bytes (22 plus the longest comment):
     the end-of-central-directory record is the one whose signature sits exactly where its
     comment length makes it end at the archive's length (from the `Content-Range` total),
     never the first `PK\x05\x06` a backwards scan meets, and more than one such candidate
     in the tail (a fake record inside a real one's comment) is an archive error; no zip64
     locator before it (else the archive is an error); its central directory must end
     exactly at the record's offset
     (`cdoff + cdsize`, checked arithmetic), hold at most 2 MiB and 65 535 entries, and is
     read with a second ranged read when the tail doesn't contain it; every entry's offset
     and length is checked against the archive's length;
   - members that are directories, encrypted (bit 0), use a data descriptor (bit 3), use
     another method, or have a name the row form refuses are skipped and counted in the
     source's header line, never guessed at;
   - for each sampled member, one ranged read of its local file header (30 bytes plus the
     name and extra lengths, each ≤ 65 535), whose signature, name and method must match the
     central directory; `data` = header offset + 30 + name length + extra length; then the
     member is fetched exactly as item 2 and hashed. The archive's byte length and the git
     blob id of its central-directory bytes are pinned in the repository (part 3, #652,
     chooses the file), and a mismatch fails the build: a changed archive stops the build
     instead of silently changing the sample.
6. **The regress sample** (about 14 750 rows on top of the 5 250 git rows, PLAN §6.1's
   ~20k). A fixed rule over file numbers, so selection needs no download and no hash:
   - GovDocs1: every 10th archive (`000.zip`, `010.zip`, … `990.zip`, 100 archives), and in
     each the `.pdf` members (case-insensitive) whose six-digit file number is divisible by a
     fixed modulus (4 gives about 7 000);
   - SafeDocs: every 80th archive (`0000.zip`, `0080.zip`, … `7920.zip`, 100 archives), and
     in each the members whose seven-digit file number is divisible by a fixed modulus (13
     gives about 7 700);
   - both after the size bounds of item 3, and deduplicated by blob id after the git sources
     (the first row wins, as today). Part 3 (#652) fixes the moduli to land near 20k and
     records them, the archive list and the counts in `sources.rs` and the header lines.
7. **The `wide` shards.** Shard `wide-NNNN` (`NNNN` from `0001`, four digits) takes the SafeDocs
   archives numbered `64 × (NNNN − 1)` to `64 × NNNN − 1` that are **not** regress archives
   (item 6: not divisible by 80), all their members within item 3's bounds, minus every blob
   id already in `regress` or an earlier shard. That is about 62 000 files per shard (PLAN's
   50–100k), disjoint from `regress` by construction and by blob id. SafeDocs' 7 933 archives
   give 124 shards, about 2.4 years at one new shard a week, so the rotation is "the next
   shard number". Each shard's manifest is `tools/corpus/manifests/wide/NNNN.tsv` (about
   14 MB of rows at about 220 bytes each, under the 32 MiB manifest cap); only the shards in use are committed (the
   first one in part 4, #653). The fixed tier table gains the `wide-NNNN` pattern, which maps
   to that path only; there is still no sealed entry (CONSTITUTION 13), and a tier name is
   still parsed, never a path.
8. **Sizes and cost** (estimates from the members kept under item 3, about 0.95 MB mean in
   SafeDocs and about 0.55 MB in GovDocs1). A shard is about 60 GB to hash once at build and
   to download at each run; a regress build reads about 14 750 members once (about 7.3 GB of
   SafeDocs and 3.9 GB of GovDocs1) plus 200 archive tails and central directories (about
   35 MB). The weekly shard run (#583) owns its schedule and machine; nothing here runs on a
   PR.
9. **The nightly runs a fixed part of `regress`.** The nightly (`project-nightly` in
   .github/workflows/ci.yml) runs on a hosted runner with a fresh cache
   (specs/tooling/nightly.md item 3) and a 240-minute limit, so it can't download the whole
   tier (about 11.6 GB) every night. `cargo xtask nightly`, which is agent-owned, takes every
   git row and the archive rows whose blob id, read as a 160-bit number, is divisible by 7:
   about 2 100 archive rows (1.6 GB) on top of the 5 250 git rows (438 MB), the same files
   every night so the night-to-night diff stays meaningful. The whole tier (`--all-regress`, or
   the flag part 3 names) runs weekly with the shard run, on the machine #583 chooses. Part 3
   (#652) implements the selection and measures the nightly's time; if it doesn't fit, it
   lowers the share (a larger divisor) and says so in the spec.

## Alternatives considered
- **Download whole archives and extract.** The regress sample would need about 200 archives
  (roughly 35 GB of GovDocs1 and 150 GB of SafeDocs) at every cold fetch, for well under a
  tenth of their bytes. Rejected.
- **Mirror the members to a host we control.** CONSTITUTION 2 (no outward actions) and 18 (no
  corpus PDFs in the repository) rule it out.
- **Record only the member's offset and let fetch parse the local header.** Two requests per
  file, and a zip parser in the path every nightly runs. Item 5 parses once at build instead.
- **A SHA-256 column.** The blob id is a SHA-1 that we compute ourselves, so unlike a git
  row nobody's collision detection stood between the host and our hash: someone who could
  plant a chosen-prefix colliding pair in the corpus before our build could later swap one
  member for its twin. Not taken, because the bytes are hostile test input anyway (this
  tool never parses them; engines open them under their own limits), the archives were
  published in 2009 and 2021 and are static, and a swap would show as one file's result
  changing in the nightly, not as a security failure. A SHA-256 needs the `Hasher` adapter
  (#569) and a fourth column the judge's format lacks; a later ADR may add it.
- **Our own inflate.** CONSTITUTION 11 allows our own implementation only when no candidate
  passes admission; `miniz_oxide` passes (ADR 0016).
- **A zip crate.** None is in PLAN §3 or admitted, and the reader needs about four record
  types; a bounded reader of our own is smaller than an admission.
- **`wide` from GovDocs1.** Its whole PDF set (about 230 000) is under four shards; SafeDocs
  has about 7.9 million. GovDocs1 stays in `regress` only.

## Consequences
- Part 2 (#651) adds the row form, the ranged fetch and the host list (depends on #446 for
  the `Inflate` adapter); part 3 (#652) the build reader, the pins and the regress sample;
  part 4 (#653) the shards and the tier pattern; part 5 (#654) the OSS-Fuzz and CVE sources.
- specs/tooling/corpus.md changes with part 2 in item 2 ("either tool can fetch either
  manifest"), item 4 (the host list), Limits (fetch memory per job: about 32 MiB, item 3,
  not the 64 KiB buffer), Security "Integrity" (archive rows' ids are computed by `build`,
  not taken from a pinned git tree: the residual risk under Alternatives) and Security
  "CONSTITUTION 8–11" (tools/corpus then depends on `jpdf-traits` and `jpdf-backends`); until
  then the spec describes main, and its Planned section cites this ADR.
- The nightly's cold download grows from 438 MB to about 2 GB (item 9); the whole tier is
  about 11.6 GB and runs weekly.
- A file that turns up a bug is minimized and kept in `regress` (PLAN §6.1) by the usual
  `tests/regress/` route; archive rows don't change that.
