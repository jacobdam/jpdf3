//! `cargo xtask limits [--out DIR] [--mib N]`: the adversarial resource-limit harness (#25).
//! Fifteen generated attack files of about N MiB each go through `jpdf-cli info` under the
//! judge's 2 GiB address-space limit and its 20 s `info` limit; each run's memory report is
//! checked against the baseline `ops/metrics/limits-peaks.json` (ADR 0017 §4, #517). Spec:
//! specs/tooling/limits.md (specs/cli/jpdf-cli.md §Limits, ops/judge/CONTRACT.md §1).
//! `cargo xtask nightly` and `cargo xtask ci linux` run it.

use std::io::{self, BufWriter, Write};
use std::path::{Path, PathBuf};
use std::time::Duration;

use jpdf_bench::engine::{Outcome, Status};

/// The judge's `info` time limit (CONTRACT §1).
const INFO_LIMIT: Duration = Duration::from_secs(20);
/// Default size of each attack file, in MiB (spec item 2).
pub const DEFAULT_MIB: u64 = 500;
/// Largest `--mib`: one below `jpdf-cli`'s 512 MiB `max_file_size`, so no file is refused by
/// its size alone.
const MAX_MIB: u64 = 511;
const MIB: u64 = 1024 * 1024;

/// What a case must end with (spec item 3).
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Expect {
    /// Exit 0: a hostile-but-valid file that must open within the limits.
    Opens,
    /// Exit 2 with this text on stderr: the defence the case is built for.
    Refused(&'static str),
}

/// One attack class (spec item 4).
#[derive(Debug, Clone, Copy)]
pub struct Case {
    pub id: &'static str,
    pub expect: Expect,
    generate: fn(&mut Out, u64) -> io::Result<()>,
    /// `JPDF_MEM_CAP_MIB` for the run; `None` runs at the full cap `H` (spec item 5).
    pub cap_mib: Option<u64>,
    /// Run on a macOS host only (`re-resolve`, spec item 4).
    pub macos_only: bool,
}

/// The lowered cap of `memory-cap`: `jpdf-cli`'s floor, where the soft cap `S` is 1 MiB
/// (specs/core/allocator.md item 4).
pub const MEMORY_CAP_MIB: u64 = 129;
/// `jpdf-cli`'s hard cap `H` when nothing lowers it (specs/core/allocator.md item 1).
pub const HARD_CAP_MIB: u64 = 1536;

/// The fifteen classes, in run order.
pub const CASES: [Case; 15] = [
    Case {
        id: "nested-strings",
        // The overlap is a missed entry, so the rebuild runs, and its view has no later kid
        // (#999; specs/core/rebuild.md item 1).
        expect: Expect::Refused("malformed PDF: page tree kid is not a dictionary"),
        generate: nested_strings,
        cap_mib: None,
        macos_only: false,
    },
    Case {
        id: "shared-body",
        expect: Expect::Refused("malformed PDF: page tree kid is not a dictionary"),
        generate: shared_body,
        cap_mib: None,
        macos_only: false,
    },
    Case {
        id: "stacked-prev",
        expect: Expect::Refused("malformed PDF: cross-reference sections overlap"),
        generate: stacked_prev,
        cap_mib: None,
        macos_only: false,
    },
    Case {
        id: "xref-entries",
        expect: Expect::Refused("limit exceeded: cross-reference entries"),
        generate: xref_entries,
        cap_mib: None,
        macos_only: false,
    },
    Case {
        id: "max-per-object",
        expect: Expect::Opens,
        generate: max_per_object,
        cap_mib: None,
        macos_only: false,
    },
    Case {
        id: "dense-kids",
        expect: Expect::Opens,
        generate: dense_kids,
        cap_mib: None,
        macos_only: false,
    },
    Case {
        id: "long-comment",
        expect: Expect::Opens,
        generate: long_comment,
        cap_mib: None,
        macos_only: false,
    },
    Case {
        id: "memory-cap",
        expect: Expect::Refused("limit exceeded: memory"),
        generate: long_comment,
        cap_mib: Some(MEMORY_CAP_MIB),
        macos_only: false,
    },
    Case {
        id: "cache-history",
        expect: Expect::Opens,
        generate: cache_history,
        cap_mib: None,
        macos_only: false,
    },
    Case {
        id: "many-small",
        expect: Expect::Opens,
        generate: many_small,
        cap_mib: None,
        macos_only: false,
    },
    Case {
        id: "rebuild-entries",
        expect: Expect::Opens,
        generate: rebuild_entries,
        cap_mib: None,
        macos_only: false,
    },
    Case {
        id: "rebuild-entries-over",
        expect: Expect::Refused("limit exceeded: cross-reference entries"),
        generate: rebuild_entries_over,
        cap_mib: None,
        macos_only: false,
    },
    Case {
        id: "rebuild-strings",
        expect: Expect::Opens,
        generate: rebuild_strings,
        cap_mib: None,
        macos_only: false,
    },
    Case {
        id: "rebuild-used",
        expect: Expect::Opens,
        generate: rebuild_used,
        cap_mib: None,
        macos_only: false,
    },
    Case {
        id: "re-resolve",
        expect: Expect::Opens,
        generate: re_resolve,
        cap_mib: None,
        macos_only: true,
    },
];

/// A writer that knows its position (the byte offsets the xref tables need).
pub struct Out<'a> {
    w: &'a mut dyn Write,
    pos: u64,
}

impl std::fmt::Debug for Out<'_> {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        f.debug_struct("Out").field("pos", &self.pos).finish()
    }
}

impl<'a> Out<'a> {
    pub fn new(w: &'a mut dyn Write) -> Self {
        Out { w, pos: 0 }
    }

    fn put(&mut self, b: &[u8]) -> io::Result<()> {
        self.w.write_all(b)?;
        self.pos = self.pos.saturating_add(len(b));
        Ok(())
    }

    fn text(&mut self, s: &str) -> io::Result<()> {
        self.put(s.as_bytes())
    }

    /// `n` copies of `byte`, in 64 KiB writes.
    fn fill(&mut self, byte: u8, n: u64) -> io::Result<()> {
        let chunk = [byte; 65536];
        let mut left = n;
        while left > 0 {
            let k = left.min(len(&chunk));
            self.put(
                chunk
                    .get(..usize::try_from(k).unwrap_or(0))
                    .unwrap_or_default(),
            )?;
            left = left.saturating_sub(k);
        }
        Ok(())
    }

    /// `n` copies of `pattern`, 4096 copies a write.
    fn fill_pattern(&mut self, pattern: &[u8], n: u64) -> io::Result<()> {
        let block = pattern.repeat(4096);
        let mut left = n;
        while left > 0 {
            let k = left.min(4096);
            let bytes = usize::try_from(k.saturating_mul(len(pattern))).unwrap_or(0);
            self.put(block.get(..bytes).unwrap_or_default())?;
            left = left.saturating_sub(k);
        }
        Ok(())
    }

    /// A classic xref table with one subsection from object 0 (free) and `offsets` for
    /// objects 1.., then the trailer and `startxref` (ISO 32000-2 §7.5.4, §7.5.5).
    fn xref(&mut self, offsets: &[u64], trailer_extra: &str) -> io::Result<()> {
        let at = self.pos;
        let size = offsets.len().saturating_add(1);
        self.text(&format!("xref\n0 {size}\n0000000000 65535 f\r\n"))?;
        for o in offsets {
            self.text(&format!("{o:010} 00000 n\r\n"))?;
        }
        self.text(&format!(
            "trailer\n<< /Size {size} /Root 1 0 R{trailer_extra} >>\nstartxref\n{at:010}\n%%EOF\n"
        ))
    }
}

fn len(b: &[u8]) -> u64 {
    u64::try_from(b.len()).unwrap_or(u64::MAX)
}

/// The header plus a comment line that pads the file so that `body` bytes follow and the
/// file is `target` bytes long (or as short as possible when `body` is already longer). The
/// engine finds objects through the xref, so it never lexes this comment; it only makes the
/// CLI read and hold a file of the target size.
fn padded_header(o: &mut Out, target: u64, body: u64) -> io::Result<()> {
    let head = b"%PDF-1.7\n%";
    let pad = target
        .saturating_sub(body)
        .saturating_sub(len(head).saturating_add(1));
    o.put(head)?;
    o.fill(b'x', pad)?;
    o.put(b"\n")
}

/// Writes `body(base)` after a padded header, where `body` lays out its objects assuming it
/// starts at file offset `base`. Every offset is written with a fixed width, so the body's
/// length doesn't depend on `base`: it is built once at 0 to measure it, then at its place.
fn with_padding(o: &mut Out, target: u64, body: impl Fn(u64) -> Vec<u8>) -> io::Result<()> {
    let measured = len(&body(0));
    let start = o.pos;
    padded_header(o, target, measured)?;
    let base = o.pos.saturating_sub(start);
    o.put(&body(base))
}

/// Pushes `s` and returns the offset (`base` + position) it starts at.
fn push(v: &mut Vec<u8>, base: u64, s: &str) -> u64 {
    let at = base.saturating_add(len(v));
    v.extend_from_slice(s.as_bytes());
    at
}

/// A classic xref + trailer for a body built in memory that starts at file offset `base`
/// (see [`Out::xref`]).
fn push_xref(v: &mut Vec<u8>, base: u64, offsets: &[u64]) {
    let mut sink = Vec::new();
    let mut o = Out {
        w: &mut sink,
        pos: base.saturating_add(len(v)),
    };
    // Writing to a Vec can't fail.
    let _ = o.xref(offsets, "");
    v.extend_from_slice(&sink);
}

/// Class 1: each page object hides the next one inside a literal string (open.rs
/// `objects_nested_in_strings_are_rejected_as_overlapping`). Resolving every kid would rescan
/// the rest of the file; the second kid starts inside the first one's span. The page count
/// keeps the first kid's string under the 32 MiB string limit, so the overlap check is what
/// fires, not that limit.
fn nested_strings(o: &mut Out, target: u64) -> io::Result<()> {
    let pages = nested_pages(target);
    with_padding(o, target, |base| {
        let mut v = Vec::new();
        let mut offsets = vec![push(
            &mut v,
            base,
            "1 0 obj << /Type /Catalog /Pages 2 0 R >> endobj\n",
        )];
        let kids: Vec<String> = (0..pages)
            .map(|i| format!("{} 0 R", i.saturating_add(3)))
            .collect();
        offsets.push(push(
            &mut v,
            base,
            &format!(
                "2 0 obj << /Type /Pages /Kids [{}] /Count {pages} >> endobj\n",
                kids.join(" ")
            ),
        ));
        for i in 0..pages {
            offsets.push(push(
                &mut v,
                base,
                &format!("{:07} 0 obj << /Type /Page /S (", i.saturating_add(3)),
            ));
        }
        for _ in 0..pages {
            v.extend_from_slice(b") >> endobj ");
        }
        v.push(b'\n');
        push_xref(&mut v, base, &offsets);
        v
    })
}

/// Class 2: the kid headers sit on one comment line, so every kid shares the one expensive
/// body that follows it (open.rs `overlapping_objects_sharing_one_body_are_rejected`). The
/// body holds a string just under the 32 MiB string limit.
fn shared_body(o: &mut Out, target: u64) -> io::Result<()> {
    let kids = shared_kids(target);
    let string = (target / 2).min(32 * MIB - 4096);
    with_padding(o, target, |base| {
        let mut v = Vec::new();
        let mut offsets = vec![push(
            &mut v,
            base,
            "1 0 obj << /Type /Catalog /Pages 2 0 R >> endobj\n",
        )];
        let refs: Vec<String> = (0..kids)
            .map(|i| format!("{} 0 R", i.saturating_add(3)))
            .collect();
        offsets.push(push(
            &mut v,
            base,
            &format!(
                "2 0 obj << /Type /Pages /Kids [{}] >> endobj\n%",
                refs.join(" ")
            ),
        ));
        for i in 0..kids {
            offsets.push(push(
                &mut v,
                base,
                &format!("{:07} 0 obj << /Type /Page %", i.saturating_add(3)),
            ));
        }
        v.extend_from_slice(b"\n/S (");
        v.resize(
            v.len().saturating_add(usize::try_from(string).unwrap_or(0)),
            b'a',
        );
        v.extend_from_slice(b") >> endobj\n");
        push_xref(&mut v, base, &offsets);
        v
    })
}

/// Class 3: stacked `/Prev` sections, each trailer's `/Prev` pointing at a section hidden
/// inside its own string (open.rs `overlapping_prev_sections_are_rejected`), 1000 sections
/// (under the 1024-section limit). The innermost string carries filler up to 30 MiB, below
/// the 32 MiB string limit.
fn stacked_prev(o: &mut Out, target: u64) -> io::Result<()> {
    let sections = STACKED_SECTIONS;
    let filler = (target / 2).min(30 * MIB);
    with_padding(o, target, |base| {
        let opening =
            |next: u64| format!("xref\n0 0\ntrailer << /Root 1 0 R /Prev {next:010} /S (");
        let step = len(opening(0).as_bytes());
        let mut v = Vec::new();
        for i in 0..sections {
            let next = if i.saturating_add(1) < sections {
                i.saturating_add(1)
                    .saturating_mul(step)
                    .saturating_add(base)
            } else {
                base
            };
            v.extend_from_slice(opening(next).as_bytes());
        }
        v.resize(
            v.len().saturating_add(usize::try_from(filler).unwrap_or(0)),
            b'x',
        );
        for _ in 0..sections {
            v.extend_from_slice(b") >> ");
        }
        v.extend_from_slice(format!("\nstartxref\n{base:010}\n%%EOF\n").as_bytes());
        v
    })
}

/// Class 4: one xref subsection with about `target / 20` entries (26 M at 500 MiB), far over
/// the 2^21-entry limit. Streamed: the entries are the file.
fn xref_entries(o: &mut Out, target: u64) -> io::Result<()> {
    o.text("%PDF-1.7\n")?;
    let catalog = o.pos;
    o.text("1 0 obj << /Type /Catalog /Pages 2 0 R >> endobj\n")?;
    let pages = o.pos;
    o.text("2 0 obj << /Type /Pages /Kids [] /Count 0 >> endobj\n")?;
    let at = o.pos;
    let tail = 128;
    let entries = target.saturating_sub(at.saturating_add(tail)) / 20;
    o.text(&format!("xref\n0 {entries:010}\n0000000000 65535 f\r\n"))?;
    o.text(&format!("{catalog:010} 00000 n\r\n{pages:010} 00000 n\r\n"))?;
    let free = b"0000000000 00000 f\r\n";
    let mut block = Vec::with_capacity(free.len().saturating_mul(4096));
    for _ in 0..4096 {
        block.extend_from_slice(free);
    }
    let mut left = entries.saturating_sub(3);
    while left > 0 {
        let k = left.min(4096);
        let n = usize::try_from(k.saturating_mul(20)).unwrap_or(0);
        o.put(block.get(..n).unwrap_or_default())?;
        left = left.saturating_sub(k);
    }
    o.text(&format!(
        "trailer\n<< /Size {entries} /Root 1 0 R >>\nstartxref\n{at}\n%%EOF\n"
    ))
}

/// The string of a `max-per-object` string page: just under the 32 MiB string limit.
const MAX_STRING: u64 = 32 * MIB - 4096;
/// The entries of a `max-per-object` dictionary page: 2 objects each, just under 2^20.
const MAX_ENTRIES: u64 = (1 << 19) - 1024;

/// The bytes of the dictionary entries ` /k0 0` to ` /k{n-1} 0`: 5 bytes each plus the
/// decimal digits of `k`, summed one digit count at a time (k in [10^(d-1), 10^d) has d
/// digits; 0 has one). AC.119 (audit 0007): computed once, not by formatting each entry.
const fn entry_bytes(n: u64) -> u64 {
    let mut total = n.saturating_mul(5);
    let mut digits: u64 = 1;
    let mut lo: u64 = 0;
    let mut hi: u64 = 10;
    while lo < n {
        let end = if hi < n { hi } else { n };
        total = total.saturating_add(end.saturating_sub(lo).saturating_mul(digits));
        lo = hi;
        hi = hi.saturating_mul(10);
        digits = digits.saturating_add(1);
    }
    total
}

/// The bytes of one `max-per-object` page pair's two payloads (the string and the dictionary
/// entries), a lower bound on the pair's size.
const PAIR_BYTES: u64 = MAX_STRING.saturating_add(entry_bytes(MAX_ENTRIES));

/// `max-per-object` page pairs for `target`: as many whole pairs as fit, at least one. Each
/// pair is at least [`PAIR_BYTES`], so the file reaches half the target (one pair when the
/// target is under two pairs, else ⌊T / pair⌋ pairs ≥ T − pair ≥ T/2).
fn max_pairs(target: u64) -> u64 {
    target.checked_div(PAIR_BYTES).unwrap_or(0).max(1)
}

/// `nested-strings` pages: the first kid's string holds every later header and close (45
/// bytes a page), so 600 000 keeps it at 27 MB, under the 32 MiB string limit.
fn nested_pages(target: u64) -> u64 {
    (target / 256).clamp(2, 600_000)
}

/// `shared-body` kids.
fn shared_kids(target: u64) -> u64 {
    (target / 1024).clamp(2, 100_000)
}

/// `stacked-prev` sections: under the 1024-section limit.
const STACKED_SECTIONS: u64 = 1000;

/// `dense-kids` pages: the 1 000 000-page limit from 128 MiB up.
fn dense_pages(target: u64) -> u64 {
    (target / 128).clamp(1, 1_000_000)
}

/// Class 5: pages that each hold one per-parse maximum: a string just under the 32 MiB
/// string limit, or a dictionary of just under 2^19 entries (2^20 objects, the
/// objects-per-parse limit). A valid file: it must open, with every page resolved.
fn max_per_object(o: &mut Out, target: u64) -> io::Result<()> {
    let (string, entries) = (MAX_STRING, MAX_ENTRIES);
    let pages = max_pairs(target).saturating_mul(2);
    o.text("%PDF-1.7\n")?;
    let mut offsets = vec![o.pos];
    o.text("1 0 obj << /Type /Catalog /Pages 2 0 R >> endobj\n")?;
    offsets.push(o.pos);
    let kids: Vec<String> = (0..pages)
        .map(|i| format!("{} 0 R", i.saturating_add(3)))
        .collect();
    o.text(&format!(
        "2 0 obj << /Type /Pages /Kids [{}] /Count {pages} >> endobj\n",
        kids.join(" ")
    ))?;
    for i in 0..pages {
        offsets.push(o.pos);
        o.text(&format!(
            "{} 0 obj << /Type /Page /Parent 2 0 R ",
            i.saturating_add(3)
        ))?;
        if i % 2 == 0 {
            o.text("/S (")?;
            o.fill(b'a', string)?;
            o.text(")")?;
        } else {
            o.text("/D <<")?;
            for k in 0..entries {
                o.text(&format!(" /k{k} 0"))?;
            }
            o.text(" >>")?;
        }
        o.text(" >> endobj\n")?;
    }
    o.xref(&offsets, "")
}

/// Class 6: dense, non-overlapping kids: 1 000 000 pages (the page limit), each padded with
/// a string so the file reaches the target size. A valid file: it must open.
fn dense_kids(o: &mut Out, target: u64) -> io::Result<()> {
    let pages = dense_pages(target);
    // Per page: the kid reference, the object and its xref entry, at most 100 bytes.
    let pad = target
        .checked_div(pages)
        .unwrap_or(0)
        .saturating_sub(100)
        .max(1);
    o.text("%PDF-1.7\n")?;
    let mut offsets = Vec::with_capacity(usize::try_from(pages.saturating_add(2)).unwrap_or(0));
    offsets.push(o.pos);
    o.text("1 0 obj << /Type /Catalog /Pages 2 0 R >> endobj\n")?;
    offsets.push(o.pos);
    o.text("2 0 obj << /Type /Pages /Kids [")?;
    for i in 0..pages {
        o.text(&format!("{} 0 R ", i.saturating_add(3)))?;
    }
    o.text(&format!("] /Count {pages} >> endobj\n"))?;
    let filler = vec![b'p'; usize::try_from(pad).unwrap_or(1)];
    for i in 0..pages {
        offsets.push(o.pos);
        o.text(&format!(
            "{} 0 obj << /Type /Page /Parent 2 0 R /P (",
            i.saturating_add(3)
        ))?;
        o.put(&filler)?;
        o.text(") >> endobj\n")?;
    }
    o.xref(&offsets, "")
}

/// Class 7: one comment line of almost the whole file inside the catalog dictionary, which
/// the lexer must skip to reach `/Pages`. A valid file: it must open.
fn long_comment(o: &mut Out, target: u64) -> io::Result<()> {
    o.text("%PDF-1.7\n")?;
    let catalog = o.pos;
    o.text("1 0 obj << /Type /Catalog %")?;
    let tail = 512;
    let comment = target.saturating_sub(o.pos.saturating_add(tail));
    o.fill(b'c', comment)?;
    o.text("\n/Pages 2 0 R >> endobj\n")?;
    let pages = o.pos;
    o.text("2 0 obj << /Type /Pages /Kids [3 0 R] /Count 1 >> endobj\n")?;
    let page = o.pos;
    o.text("3 0 obj << /Type /Page /Parent 2 0 R >> endobj\n")?;
    o.xref(&[catalog, pages, page], "")
}

/// Items in one array of `cache-history` and `many-small`: 2048 under the 2^20
/// objects-per-parse limit, which the page dictionary's own objects fit in.
const MAX_ITEMS: u64 = (1 << 20) - 2048;
/// `cache-history`'s array pages: ten that double from 1024 items to [`MAX_ITEMS`], then six
/// at it, about 7.3 M objects, well under the 20 M objects-per-document limit.
const ARRAY_PAGES: u64 = 16;
/// `many-small`'s pages: 19 × [`MAX_ITEMS`] names, about 19.9 M objects, the most whole
/// pages under the 20 M objects-per-document limit with the other objects of the run.
const SMALL_PAGES: u64 = 19;

/// The item count of `cache-history`'s array page `i`.
fn array_items(i: u64) -> u64 {
    // 1024 << 10 is already past MAX_ITEMS; the shift is clamped there so it never wraps.
    (1024u64 << i.min(10)).min(MAX_ITEMS)
}

/// The string sizes of `cache-history`'s string pages for `target`: doubling from 1 MiB to
/// [`MAX_STRING`], then at it, for as many as fit in what the array pages leave of the target.
fn history_strings(target: u64) -> Vec<u64> {
    let arrays: u64 = (0..ARRAY_PAGES)
        .map(|i| array_items(i).saturating_mul(2))
        .sum();
    let room = target.saturating_sub(arrays.saturating_add(MIB));
    let mut sizes = Vec::new();
    let mut used: u64 = 0;
    loop {
        // MIB << 5 is already past MAX_STRING; the shift is clamped there so it never wraps.
        let next = (MIB << sizes.len().min(5)).min(MAX_STRING);
        if used.saturating_add(next) > room {
            return sizes;
        }
        used = used.saturating_add(next);
        sizes.push(next);
    }
}

/// Writes a valid file of `pages` pages (objects 3..) whose page `i` carries the entry that
/// `entry(o, i)` writes, after a header comment that pads the file to about `target` bytes
/// when the pages are `body` bytes; pages are streamed, so offsets are taken as they go.
fn padded_pages(
    o: &mut Out,
    target: u64,
    body: u64,
    pages: u64,
    entry: &dyn Fn(&mut Out, u64) -> io::Result<()>,
) -> io::Result<()> {
    padded_header(o, target, body)?;
    let mut offsets = vec![o.pos];
    o.text("1 0 obj << /Type /Catalog /Pages 2 0 R >> endobj\n")?;
    offsets.push(o.pos);
    let kids: Vec<String> = (0..pages)
        .map(|i| format!("{} 0 R", i.saturating_add(3)))
        .collect();
    o.text(&format!(
        "2 0 obj << /Type /Pages /Kids [{}] /Count {pages} >> endobj\n",
        kids.join(" ")
    ))?;
    for i in 0..pages {
        offsets.push(o.pos);
        o.text(&format!(
            "{} 0 obj << /Type /Page /Parent 2 0 R ",
            i.saturating_add(3)
        ))?;
        entry(o, i)?;
        o.text(" >> endobj\n")?;
    }
    o.xref(&offsets, "")
}

/// Class 9, #146's history (ADR 0017 §4): many growing containers kept in the resolve cache,
/// then requests of growing sizes. Ten array pages double from 1024 integers to
/// [`MAX_ITEMS`] and six more stay there (each array's vector grows by doubling while it is
/// parsed); then string pages double from 1 MiB to [`MAX_STRING`] and stay there until the
/// target. Under glibc the parse's small blocks can pin the heap while the large strings take
/// new mappings, which the OS peak shows. A valid file: it must open.
fn cache_history(o: &mut Out, target: u64) -> io::Result<()> {
    let strings = history_strings(target);
    let arrays = ARRAY_PAGES;
    let pages = arrays.saturating_add(len_u64(strings.len()));
    let body: u64 = (0..arrays)
        .map(|i| array_items(i).saturating_mul(2))
        .chain(strings.iter().copied())
        .sum::<u64>()
        .saturating_add(pages.saturating_mul(PAGE_OVERHEAD));
    padded_pages(o, target, body, pages, &|o, i| {
        if i < arrays {
            o.text("/A [")?;
            o.fill_pattern(b"0 ", array_items(i))?;
            o.text("]")
        } else {
            let k = usize::try_from(i.saturating_sub(arrays)).unwrap_or(usize::MAX);
            o.text("/S (")?;
            o.fill(b's', strings.get(k).copied().unwrap_or(0))?;
            o.text(")")
        }
    })
}

/// Class 10, `many-small` (ADR 0017 §4): the most tiny allocations the limits allow. Each of
/// [`SMALL_PAGES`] pages holds one array of [`MAX_ITEMS`] one-byte names (`/a`, two file bytes
/// each, one heap block each); the C allocator's per-block overhead, which the counter doesn't
/// see, is largest per counted byte here. The header comment pads the file to the target. A
/// valid file: it must open.
fn many_small(o: &mut Out, target: u64) -> io::Result<()> {
    let pages = SMALL_PAGES;
    let body = pages.saturating_mul(MAX_ITEMS.saturating_mul(2).saturating_add(PAGE_OVERHEAD));
    padded_pages(o, target, body, pages, &|o, _| {
        o.text("/N [")?;
        o.fill_pattern(b"/a", MAX_ITEMS)?;
        o.text("]")
    })
}

/// The sizes of a `re-resolve` file: the case's are [`RE_RESOLVE`]; the engine test scales
/// them down together with the retained budget.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct Resolve {
    /// Filler pages, each holding a string of `filler_len` bytes, resolved before the object.
    pub fillers: u64,
    pub filler_len: u64,
    /// Pages whose `/Type` refers to the object, so the page walk resolves it once each.
    pub resolves: u64,
    /// The object: a literal string of this many bytes.
    pub resolved_len: u64,
    /// The smallest file: the header comment pads it to at least this.
    pub min_size: u64,
}

/// `re-resolve`'s sizes (#165, ADR 0017 §4).
/// - The object is a string of 16 MiB + 64 KiB, whose buffer grows by doubling to 32 MiB while
///   it is parsed: the buffer #165's 2^20-slot object grew to (2^20 slots of 32 bytes). A
///   string, since 64 parses of 2^20 objects would pass the 20 M objects per job; half
///   full, since 64 parses of a 32 MiB string and the fillers would pass the lexing budget of
///   the largest file `jpdf-cli` reads (2049 MiB for 512 MiB).
/// - 64 resolves: ADR 0017 §4's "at least 64", where #165's 34 MB per resolve would pass
///   [`OS_CEILING`].
/// - 136 fillers of 1 MiB − 4 KiB (a 1 MiB buffer each): 136 MiB, past the 128 MiB retained
///   budget, so the cache is full before the object is first resolved and less than one
///   filler of room is left, far under the object's 32 MiB (specs/core/resolve-cache.md
///   item 2).
/// - 320 MiB at least: what the file lexes (the fillers once, the object 64 times, about
///   1164 MiB) stays under the lexing budget of 4 × file + 1 MiB.
pub const RE_RESOLVE: Resolve = Resolve {
    fillers: 136,
    filler_len: MIB - 4096,
    resolves: 64,
    resolved_len: 16 * MIB + 64 * 1024,
    min_size: 320 * MIB,
};

/// Class 15, `re-resolve` (#165, ADR 0017 §4; macOS only): one object resolved
/// `resolves` times and never cached, so it is parsed again each time ([`RE_RESOLVE`]).
fn re_resolve(o: &mut Out, target: u64) -> io::Result<()> {
    resolve_file(o, target, RE_RESOLVE)
}

/// A `re-resolve` file of about `max(target, r.min_size)` bytes: `r.fillers` pages fill the
/// resolve cache first; then each of `r.resolves` pages has `/Type` as a reference to the
/// object (a string, so the page is read as an untyped page, specs/core/recovery.md), which
/// the page walk resolves once per page. A valid file: it must open.
fn resolve_file(o: &mut Out, target: u64, r: Resolve) -> io::Result<()> {
    let pages = r.fillers.saturating_add(r.resolves);
    // The object comes after the pages, so each page's /Type points forward.
    let object = pages.saturating_add(3);
    let body = r
        .fillers
        .saturating_mul(r.filler_len.saturating_add(PAGE_OVERHEAD))
        .saturating_add(r.resolves.saturating_mul(PAGE_OVERHEAD))
        .saturating_add(r.resolved_len.saturating_add(PAGE_OVERHEAD));
    padded_header(o, target.max(r.min_size), body)?;
    let mut offsets = vec![o.pos];
    o.text("1 0 obj << /Type /Catalog /Pages 2 0 R >> endobj\n")?;
    offsets.push(o.pos);
    let kids: Vec<String> = (0..pages)
        .map(|i| format!("{} 0 R", i.saturating_add(3)))
        .collect();
    o.text(&format!(
        "2 0 obj << /Type /Pages /Kids [{}] /Count {pages} >> endobj\n",
        kids.join(" ")
    ))?;
    for i in 0..pages {
        offsets.push(o.pos);
        let n = i.saturating_add(3);
        if i < r.fillers {
            o.text(&format!("{n} 0 obj << /Type /Page /Parent 2 0 R /S ("))?;
            o.fill(b'f', r.filler_len)?;
            o.text(") >> endobj\n")?;
        } else {
            o.text(&format!(
                "{n} 0 obj << /Type {object} 0 R /Parent 2 0 R >> endobj\n"
            ))?;
        }
    }
    offsets.push(o.pos);
    o.text(&format!("{object} 0 obj ("))?;
    o.fill(b'r', r.resolved_len)?;
    o.text(") endobj\n")?;
    o.xref(&offsets, "")
}

/// The `max_xref_entries` default (specs/cli/jpdf-cli.md §Limits), which the rebuild scan
/// counts every header it records against (specs/core/rebuild.md, Limits, Entries).
pub const REBUILD_ENTRIES: u64 = 1 << 21;

/// A one-page document's objects 1 to 3 (catalog, page tree, page), as the rebuild cases
/// write them.
const ONE_PAGE: [&str; 3] = [
    "1 0 obj << /Type /Catalog /Pages 2 0 R >> endobj\n",
    "2 0 obj << /Type /Pages /Kids [3 0 R] /Count 1 >> endobj\n",
    "3 0 obj << /Type /Page /Parent 2 0 R >> endobj\n",
];

/// A filler header of the `rebuild-entries` classes.
fn null_object(n: u64) -> String {
    format!("{n} 0 obj null endobj\n")
}

/// The `rebuild-entries` classes: no `startxref`, so the chain read fails and the rebuild scans
/// the file (specs/core/rebuild.md item 1, `NoStartxref`), which finds `headers` headers: the
/// one-page document's three and null objects 4 to `headers`. The scan takes the root from the
/// catalog's definition (its item 5, rule 2). A header comment pads the file to the target.
fn rebuild_headers(o: &mut Out, target: u64, headers: u64) -> io::Result<()> {
    let body: u64 = ONE_PAGE
        .iter()
        .map(|s| len(s.as_bytes()))
        .chain((4..=headers).map(|n| len(null_object(n).as_bytes())))
        .sum();
    padded_header(o, target, body)?;
    for s in ONE_PAGE {
        o.text(s)?;
    }
    for n in 4..=headers {
        o.text(&null_object(n))?;
    }
    Ok(())
}

/// Class 11, `rebuild-entries`: exactly [`REBUILD_ENTRIES`] headers. A valid file once
/// rebuilt: it must open.
fn rebuild_entries(o: &mut Out, target: u64) -> io::Result<()> {
    rebuild_headers(o, target, REBUILD_ENTRIES)
}

/// Class 12, `rebuild-entries-over`: one header more than [`REBUILD_ENTRIES`], refused at the
/// limit.
fn rebuild_entries_over(o: &mut Out, target: u64) -> io::Result<()> {
    rebuild_headers(o, target, REBUILD_ENTRIES.saturating_add(1))
}

/// The fake header `rebuild-strings` nests in its strings: one the scan found would be the
/// last definition of object 3, a string, so the page tree's kid would not be a dictionary.
const FAKE_HEADER: &[u8] = b"3 0 obj (";

/// The bytes after a filler string's content: its close, `endobj` and room for the next
/// object's header.
const STRING_TAIL: u64 = 64;

/// Writes objects `first`, `first + 1`, … until the file is within `tail` bytes of `target`,
/// each a literal string of at most [`MAX_STRING`] bytes: `u` bytes, or with `nested`, `k`
/// copies of [`FAKE_HEADER`] and then `k` closing parentheses (balanced, so the string ends
/// after them, ISO 32000-2 §7.3.4.2). The scan lexes each string once and never searches
/// inside it (specs/core/rebuild.md item 3). Every object written is at least 64 bytes, so
/// the loop ends.
fn string_objects(o: &mut Out, target: u64, first: u64, tail: u64, nested: bool) -> io::Result<()> {
    let mut n = first;
    loop {
        let room = target.saturating_sub(o.pos.saturating_add(tail).saturating_add(STRING_TAIL));
        if room < 64 {
            return Ok(());
        }
        let content = room.min(MAX_STRING);
        o.text(&format!("{n} 0 obj ("))?;
        if nested {
            let k = content
                .checked_div(len(FAKE_HEADER).saturating_add(1))
                .unwrap_or(0);
            o.fill_pattern(FAKE_HEADER, k)?;
            o.fill(b')', k)?;
        } else {
            o.fill(b'u', content)?;
        }
        o.text(") endobj\n")?;
        n = n.saturating_add(1);
    }
}

/// Class 13, `rebuild-strings`: no `startxref`, so the rebuild scans the file, which after the
/// one-page document is string objects to the target, each holding nested fake headers
/// ([`FAKE_HEADER`]). A valid file once rebuilt: it must open with its one page.
fn rebuild_strings(o: &mut Out, target: u64) -> io::Result<()> {
    o.text("%PDF-1.7\n")?;
    for s in ONE_PAGE {
        o.text(s)?;
    }
    string_objects(o, target, 4, 0, true)
}

/// The bytes the classic xref section of `rebuild-used` takes at most (three entries).
const USED_XREF: u64 = 256;

/// Class 14, `rebuild-used`: a valid chain whose entry for the page holds the page tree's
/// offset, so the page walk's resolve of the kid finds `2 0 obj` there, a used entry whose
/// header doesn't match (specs/core/rebuild.md item 1, the used entry), and the rebuild scans
/// the whole file: the one-page document, then string objects to the target. The scan keeps
/// the trailer's `/Root` (its item 5, rule 1). A valid file once rebuilt: it must open.
fn rebuild_used(o: &mut Out, target: u64) -> io::Result<()> {
    o.text("%PDF-1.7\n")?;
    let mut offsets = Vec::new();
    for s in ONE_PAGE {
        offsets.push(o.pos);
        o.text(s)?;
    }
    string_objects(o, target, 4, USED_XREF, false)?;
    let pages = offsets.get(1).copied().unwrap_or(0);
    o.xref(&[offsets.first().copied().unwrap_or(0), pages, pages], "")
}

/// A page's bytes besides its entry's payload (object header, kid reference, xref entry),
/// an upper bound used to size the padding.
const PAGE_OVERHEAD: u64 = 128;

fn len_u64(n: usize) -> u64 {
    u64::try_from(n).unwrap_or(u64::MAX)
}

/// Smallest `--mib` (spec item 1): every class still reaches half its target.
const MIN_MIB: u64 = 64;

#[derive(Debug, PartialEq, Eq)]
pub struct Options {
    pub out: PathBuf,
    pub mib: u64,
}

/// Parses the arguments after `limits` (spec item 1).
pub fn parse(args: &[String]) -> Result<Options, String> {
    let (mut out, mut mib) = (None, None);
    let mut it = args.iter();
    while let Some(flag) = it.next() {
        let v = it.next().ok_or_else(|| format!("{flag} needs a value"))?;
        let dup = match flag.as_str() {
            "--out" => out.replace(PathBuf::from(v)).is_some(),
            "--mib" => mib
                .replace(crate::nightly::number(flag, v, MIN_MIB, MAX_MIB)?)
                .is_some(),
            other => return Err(format!("unknown argument {other:?}")),
        };
        if dup {
            return Err(format!("{flag} given twice"));
        }
    }
    Ok(Options {
        out: out.unwrap_or_else(|| PathBuf::from("target/xtask-out")),
        mib: mib.unwrap_or(DEFAULT_MIB),
    })
}

/// How one case ended (spec items 5 and 6).
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct CaseResult {
    pub id: &'static str,
    pub bytes: u64,
    /// `pass`, `crash`, `timeout`, `wrong_exit`, `wrong_error`, or one of the memory statuses
    /// of [`memory_status`].
    pub status: &'static str,
    pub exit: Option<i32>,
    pub signal: Option<i32>,
    pub ms: Option<u128>,
    /// The run's memory report, when its stderr has one.
    pub report: Option<Report>,
    /// The case's baseline counted peak, when the baseline has its platform and target.
    pub baseline: Option<u64>,
    /// On macOS, the run's `peak memory footprint` from `/usr/bin/time -l`, when its stderr
    /// has one ([`parse_footprint`]).
    pub footprint: Option<u64>,
    /// The case's baseline footprint (macOS), when the baseline has its platform and target.
    pub footprint_baseline: Option<u64>,
    /// The first run's footprint when that run was `over_footprint` and the case ran again
    /// (spec item 6); the other fields are the second run's.
    pub footprint_first: Option<u64>,
    /// Kept for every status but `pass`.
    pub stderr: Option<String>,
}

/// The verdict for one run (spec item 5). `None`: `jpdf-cli` could not be started.
fn verdict(expect: Expect, o: Option<&Outcome>) -> &'static str {
    let Some(o) = o else { return "crash" };
    match (o.status, expect) {
        (Status::Crash, _) => "crash",
        (Status::Timeout, _) => "timeout",
        (Status::Ok, Expect::Opens) => "pass",
        (Status::Error, Expect::Refused(text)) => {
            let stderr = String::from_utf8_lossy(&o.stderr);
            if stderr.contains(&format!("jpdf-cli: {text}")) {
                "pass"
            } else {
                "wrong_error"
            }
        }
        _ => "wrong_exit",
    }
}

/// `jpdf-cli`'s memory report (`JPDF_MEM_REPORT=1`, specs/core/allocator.md item 5).
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct Report {
    /// The counted peak, in bytes.
    pub peak: u64,
    /// The allocator's cap, in bytes.
    pub cap: u64,
    /// `VmPeak` in bytes: `None` when the line has no `VmPeak` part (not Linux),
    /// `Some(None)` for `VmPeak unknown`.
    pub vm_peak: Option<Option<u64>>,
}

const REPORT_PREFIX: &str = "jpdf-cli: memory: peak ";

/// The last line of `stderr` that starts with the report's prefix, parsed exactly:
/// `jpdf-cli: memory: peak <P> bytes, cap <C> bytes`, then nothing, `, VmPeak <K> kB` or
/// `, VmPeak unknown` (spec item 6). Numbers are ASCII digits; a line of any other shape, or
/// none, is `None`.
pub fn parse_report(stderr: &[u8]) -> Option<Report> {
    let text = String::from_utf8_lossy(stderr);
    let line = text.lines().rev().find(|l| l.starts_with(REPORT_PREFIX))?;
    let rest = line.strip_prefix(REPORT_PREFIX)?;
    let (peak, rest) = rest.split_once(" bytes, cap ")?;
    let (cap, rest) = rest.split_once(" bytes")?;
    let vm_peak = match rest {
        "" => None,
        ", VmPeak unknown" => Some(None),
        other => {
            let kb = other.strip_prefix(", VmPeak ")?.strip_suffix(" kB")?;
            Some(Some(digits(kb)?.checked_mul(1024)?))
        }
    };
    Some(Report {
        peak: digits(peak)?,
        cap: digits(cap)?,
        vm_peak,
    })
}

/// A non-empty run of ASCII digits as a `u64` (no sign, no space; `None` on overflow).
fn digits(s: &str) -> Option<u64> {
    if s.is_empty() || !s.bytes().all(|b| b.is_ascii_digit()) {
        return None;
    }
    s.parse().ok()
}

const FOOTPRINT_SUFFIX: &str = "  peak memory footprint";

/// The `peak memory footprint` in bytes that macOS `/usr/bin/time -l` writes last on stderr
/// (spec item 6): the last line that is spaces, ASCII digits and `  peak memory footprint`,
/// nothing else. A line of any other shape, or none, is `None`.
pub fn parse_footprint(stderr: &[u8]) -> Option<u64> {
    let text = String::from_utf8_lossy(stderr);
    let line = text.lines().rev().find(|l| l.ends_with(FOOTPRINT_SUFFIX))?;
    digits(line.strip_suffix(FOOTPRINT_SUFFIX)?.trim_start_matches(' '))
}

/// The OS peak a case may reach (ADR 0017 §4): 2 GiB − 64 MiB, under the judge's 2 GiB
/// `RLIMIT_AS`; on Linux the `VmPeak`, on macOS the footprint. Exactly this passes.
pub const OS_CEILING: u64 = 2048 * MIB - 64 * MIB;

/// The most a counted peak may reach over its baseline `b`: `b + b / 10 + 1 MiB`, the
/// division rounding down (ADR 0017 §4). Exactly this passes.
pub fn counted_limit(b: u64) -> u64 {
    b.saturating_add(b / 10).saturating_add(MIB)
}

/// The most a macOS footprint may reach over its baseline `b`: `b + b / 4 + 16 MiB`, the
/// division rounding down (ADR 0017 §4). Exactly this passes.
pub fn footprint_limit(b: u64) -> u64 {
    b.saturating_add(b / 4).saturating_add(16 * MIB)
}

/// The host a run measures on (spec item 6): which OS peak is read and which baseline key
/// applies.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Host {
    /// `VmPeak` from the report line, under the 2 GiB limit.
    Linux,
    /// The footprint from `/usr/bin/time -l`; the `macos_only` cases run.
    Macos,
    /// No OS peak; the baseline holds no entry for it.
    Other,
}

impl Host {
    /// This build's host.
    pub fn current() -> Host {
        if cfg!(target_os = "linux") {
            Host::Linux
        } else if cfg!(target_os = "macos") {
            Host::Macos
        } else {
            Host::Other
        }
    }
}

/// The host's key in the baseline (spec item 6): `linux`, `macos-<major>` from `version` (the
/// output of `sw_vers -productVersion`, [`macos_major`]), or `other` (which the file never
/// holds). `Err`: a macOS host whose version is missing or not that shape.
pub fn platform_key(host: Host, version: Option<&str>) -> Result<String, String> {
    match host {
        Host::Linux => Ok("linux".into()),
        Host::Other => Ok("other".into()),
        Host::Macos => {
            let text = version.ok_or("cannot read the macOS version")?;
            let major =
                macos_major(text).ok_or_else(|| format!("{text:?} is not a macOS version"))?;
            Ok(format!("macos-{major}"))
        }
    }
}

/// The major version in `sw_vers -productVersion`'s output: `M`, `M.N` or `M.N.P`, then one
/// optional `\n` and nothing else; `M` is [`major_digits`], `N` and `P` ASCII digits with no
/// leading zero (`0` itself is one: `15.0`).
pub fn macos_major(text: &str) -> Option<u64> {
    let line = text.strip_suffix('\n').unwrap_or(text);
    let mut parts = line.split('.');
    let major = major_digits(parts.next()?)?;
    let rest: Vec<&str> = parts.collect();
    let minor_ok = |p: &&str| digits(p).is_some() && (*p == "0" || !p.starts_with('0'));
    (rest.len() <= 2 && rest.iter().all(minor_ok)).then_some(major)
}

/// Digits with no leading zero, 1 or more, so each version has one spelling.
fn major_digits(s: &str) -> Option<u64> {
    digits(s).filter(|&n| n > 0 && !s.starts_with('0'))
}

/// Whether a baseline platform key is a macOS one: `Some(false)` for `linux`, `Some(true)` for
/// `macos-<major>` ([`major_digits`]), `None` for anything else.
fn platform_is_macos(key: &str) -> Option<bool> {
    if key == "linux" {
        return Some(false);
    }
    key.strip_prefix("macos-")
        .and_then(major_digits)
        .map(|_| true)
}

/// One case's baseline: its counted peak and, on macOS, its footprint.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct Peaks {
    pub counted: u64,
    /// `Some` exactly under a `macos-<major>` key (the parser requires it there and refuses it
    /// under `linux`).
    pub footprint: Option<u64>,
}

/// The baseline for one run: `None` when the baseline file has no entry for the platform and
/// target, else the case's peaks (`None` inside when the entry lacks the case).
pub type Baselines = Option<std::collections::BTreeMap<String, Peaks>>;

/// The memory status of a run whose verdict is `pass` (spec item 6), `None` when it passes.
/// In this order: no report line (or, on Linux, `VmPeak unknown` or missing; on macOS, no
/// footprint) is `no_report`; a reported cap other than `cap` (the case's `JPDF_MEM_CAP_MIB`,
/// else `H`, in bytes) is `wrong_cap`; a counted peak of 0 is `no_allocator`; an OS peak (the
/// Linux `VmPeak`, the macOS footprint) over [`OS_CEILING`] is `over_ceiling`; with the
/// platform's entry present, a case it lacks is `no_baseline`, a counted peak over
/// [`counted_limit`] is `over_baseline`, and a footprint over [`footprint_limit`] of its
/// baseline is `over_footprint`.
pub fn memory_status(
    report: Option<&Report>,
    footprint: Option<u64>,
    cap: u64,
    host: Host,
    entry_present: bool,
    baseline: Option<Peaks>,
) -> Option<&'static str> {
    let Some(r) = report else {
        return Some("no_report");
    };
    let os = match (host, r.vm_peak, footprint) {
        (Host::Linux, Some(Some(bytes)), _) | (Host::Macos, _, Some(bytes)) => Some(bytes),
        (Host::Linux | Host::Macos, _, _) => return Some("no_report"),
        (Host::Other, _, _) => None,
    };
    if r.cap != cap {
        return Some("wrong_cap");
    }
    if r.peak == 0 {
        return Some("no_allocator");
    }
    if os.is_some_and(|bytes| bytes > OS_CEILING) {
        return Some("over_ceiling");
    }
    if entry_present {
        let Some(b) = baseline else {
            return Some("no_baseline");
        };
        if r.peak > counted_limit(b.counted) {
            return Some("over_baseline");
        }
        if let (Host::Macos, Some(f), Some(fb)) = (host, footprint, b.footprint)
            && f > footprint_limit(fb)
        {
            return Some("over_footprint");
        }
    }
    None
}

/// The baseline file, relative to the repository root (spec item 6).
pub const BASELINE: &str = "ops/metrics/limits-peaks.json";
/// Largest baseline file read.
const MAX_BASELINE_BYTES: u64 = 1 << 20;

/// The platform key of this build's host in the baseline ([`platform_key`]); on macOS it runs
/// `sw_vers -productVersion`. `Err`: that run failed or wrote no version.
pub fn platform() -> Result<String, String> {
    let host = Host::current();
    let version = match host {
        Host::Macos => Some(macos_version()?),
        Host::Linux | Host::Other => None,
    };
    platform_key(host, version.as_deref())
}

/// `sw_vers -productVersion`'s output (at most 64 bytes of it are needed: longer is refused).
fn macos_version() -> Result<String, String> {
    let shown = |e: String| format!("cannot read the macOS version: {SW_VERS}: {e}");
    let o = std::process::Command::new(SW_VERS)
        .arg("-productVersion")
        .stdin(std::process::Stdio::null())
        .output()
        .map_err(|e| shown(e.to_string()))?;
    if !o.status.success() {
        return Err(shown(o.status.to_string()));
    }
    if o.stdout.len() > 64 {
        return Err(shown("more than 64 bytes of output".into()));
    }
    String::from_utf8(o.stdout).map_err(|_| shown("output is not UTF-8".into()))
}

/// macOS `sw_vers`, which prints the OS version.
const SW_VERS: &str = "/usr/bin/sw_vers";

/// The peaks of `platform` at `mib` from the baseline file's text:
/// `{"schema":3,"<platform>":{"<mib>":{"<case>":{"counted":N},…},…},…}`, the platforms `linux`
/// and `macos-<major>`, each `macos-<major>` case `{"counted":N,"footprint":F}` (spec item 6).
/// `Ok(None)`: no entry for that platform and `mib`. `Err`: the text is not that shape (a
/// number that is not a plain `u64`, a case without `counted`, a `macos-<major>` case without
/// `footprint` or a `linux` one with it, an unknown member).
pub fn baselines(text: &str, platform: &str, mib: u64) -> Result<Baselines, String> {
    use jpdf_testgen::json::{self, Value};
    let root = json::parse(text)?;
    let Value::Object(members) = &root else {
        return Err("not an object".into());
    };
    let mut found = None;
    for (key, v) in members {
        if key == "schema" {
            if *v != Value::Number("3".into()) {
                return Err("schema is not 3".into());
            }
            continue;
        }
        let Some(macos) = platform_is_macos(key) else {
            return Err(format!("unknown member {key:?}"));
        };
        let Value::Object(targets) = v else {
            return Err(format!("{key}: not an object"));
        };
        for (m, cases) in targets {
            // Digits without a leading zero, so each `--mib` value has one spelling.
            if digits(m).is_none() || (m.len() > 1 && m.starts_with('0')) {
                return Err(format!("{key}: {m:?} is not a --mib value"));
            }
            let Value::Object(cases) = cases else {
                return Err(format!("{key}.{m}: not an object"));
            };
            let mut peaks = std::collections::BTreeMap::new();
            for (id, c) in cases {
                let p = case_peaks(c, macos).ok_or_else(|| {
                    let want = if macos {
                        "{\"counted\":N,\"footprint\":F}"
                    } else {
                        "{\"counted\":N}"
                    };
                    format!("{key}.{m}.{id}: expected {want}")
                })?;
                peaks.insert(id.clone(), p);
            }
            if key == platform && digits(m) == Some(mib) {
                found = Some(peaks);
            }
        }
    }
    if root.get("schema").is_none() {
        return Err("no schema".into());
    }
    Ok(found)
}

/// One case's entry: exactly `{"counted":N}`, or under `macos-<major>` exactly
/// `{"counted":N,"footprint":F}` in that order, each a plain `u64`.
fn case_peaks(c: &jpdf_testgen::json::Value, macos: bool) -> Option<Peaks> {
    use jpdf_testgen::json::Value;
    let Value::Object(f) = c else { return None };
    let number = |i: usize, name: &str| match f.get(i) {
        Some((k, Value::Number(n))) if k == name => digits(n),
        _ => None,
    };
    let want = if macos { 2 } else { 1 };
    if f.len() != want {
        return None;
    }
    Some(Peaks {
        counted: number(0, "counted")?,
        footprint: if macos {
            Some(number(1, "footprint")?)
        } else {
            None
        },
    })
}

/// Reads [`BASELINE`] under `root` and returns `platform`'s entry at `mib`. `Err`: missing or
/// unreadable, over 1 MiB, or not the shape of [`baselines`].
pub fn read_baselines(root: &Path, platform: &str, mib: u64) -> Result<Baselines, String> {
    use std::io::Read as _;
    let path = root.join(BASELINE);
    let file =
        std::fs::File::open(&path).map_err(|e| format!("cannot read {}: {e}", path.display()))?;
    let mut text = String::new();
    file.take(MAX_BASELINE_BYTES.saturating_add(1))
        .read_to_string(&mut text)
        .map_err(|e| format!("cannot read {}: {e}", path.display()))?;
    if len(text.as_bytes()) > MAX_BASELINE_BYTES {
        return Err(format!("{}: larger than 1 MiB", path.display()));
    }
    baselines(&text, platform, mib).map_err(|e| format!("{}: {e}", path.display()))
}

/// Builds each case's file at `file` (removed afterwards), checks its size, runs
/// `exec(file, cap_mib)` once (twice when the first run is `over_footprint`, [`measure`]) and
/// checks the run's memory report against `base` (spec items 2–6; `host`: which OS peak is
/// required and checked, and whether the `macos_only` cases run). `Err`: a file could not be
/// written or missed its size, a tool failure.
pub fn run_cases(
    target: u64,
    file: &Path,
    host: Host,
    base: &Baselines,
    exec: &mut dyn FnMut(&Path, Option<u64>) -> Option<Outcome>,
) -> Result<Vec<CaseResult>, String> {
    let mut results = Vec::with_capacity(CASES.len());
    for case in CASES {
        if case.macos_only && host != Host::Macos {
            continue;
        }
        let bytes = generate(case, target, file);
        let result = bytes.and_then(|bytes| {
            if !size_ok(bytes, target) {
                return Err(format!(
                    "{bytes} bytes, outside {}..={}",
                    target / 2,
                    512 * MIB
                ));
            }
            Ok(measure(case, bytes, host, base, &mut || {
                exec(file, case.cap_mib)
            }))
        });
        let _ = std::fs::remove_file(file);
        results.push(result.map_err(|e| format!("case {}: {e}", case.id))?);
    }
    Ok(results)
}

/// Runs `case` once through `exec` and judges the run (spec items 5 and 6); a run that ends
/// `over_footprint` runs once more, and the second run is the result (#1452). `bytes`: the
/// case's file size, reported.
fn measure(
    case: Case,
    bytes: u64,
    host: Host,
    base: &Baselines,
    exec: &mut dyn FnMut() -> Option<Outcome>,
) -> CaseResult {
    let peaks = base.as_ref().and_then(|b| b.get(case.id).copied());
    let judge = |o: Option<&Outcome>| {
        let report = o.and_then(|o| parse_report(&o.stderr));
        let footprint = match host {
            Host::Macos => o.and_then(|o| parse_footprint(&o.stderr)),
            Host::Linux | Host::Other => None,
        };
        let mut status = verdict(case.expect, o);
        if status == "pass"
            && let Some(m) = memory_status(
                report.as_ref(),
                footprint,
                case.cap_mib.unwrap_or(HARD_CAP_MIB).saturating_mul(MIB),
                host,
                base.is_some(),
                peaks,
            )
        {
            status = m;
        }
        (report, footprint, status)
    };
    let mut o = exec();
    let (mut report, mut footprint, mut status) = judge(o.as_ref());
    // A footprint over its baseline alone is measured again once (#1452): the hosted
    // runner's footprint was once 38 % over five other runs of the same code, with the
    // counted peak the same to the byte. The second run is the case's result.
    let mut footprint_first = None;
    if status == "over_footprint" {
        footprint_first = footprint;
        o = exec();
        (report, footprint, status) = judge(o.as_ref());
    }
    CaseResult {
        id: case.id,
        bytes,
        status,
        exit: o.as_ref().and_then(|o| o.code),
        signal: o.as_ref().and_then(|o| o.signal),
        ms: o.as_ref().map(|o| o.took.as_millis()),
        report,
        baseline: peaks.map(|p| p.counted),
        footprint,
        footprint_baseline: peaks.and_then(|p| p.footprint),
        footprint_first,
        stderr: (status != "pass").then(|| {
            o.as_ref().map_or("cannot start jpdf-cli".into(), |o| {
                String::from_utf8_lossy(&o.stderr).into_owned()
            })
        }),
    }
}

/// A case's file must reach half the target, so a generator bug can't pass with a small file,
/// and must not pass `jpdf-cli`'s 512 MiB `max_file_size`, which would refuse it unread
/// (spec item 3).
fn size_ok(bytes: u64, target: u64) -> bool {
    (target / 2..=512 * MIB).contains(&bytes)
}

/// Writes one case's file; returns its size.
fn generate(case: Case, target: u64, file: &Path) -> Result<u64, String> {
    let shown = |e: io::Error| format!("cannot write {}: {e}", file.display());
    let f = std::fs::File::create(file).map_err(shown)?;
    let mut w = BufWriter::with_capacity(1 << 20, f);
    let mut o = Out::new(&mut w);
    (case.generate)(&mut o, target).map_err(shown)?;
    let pos = o.pos;
    w.flush().map_err(shown)?;
    let size = std::fs::metadata(file).map_err(shown)?.len();
    if size != pos {
        return Err(format!("wrote {pos} bytes but the file has {size}"));
    }
    Ok(size)
}

/// `limits.json` (spec item 7). `platform`: the baseline's key for this host; `based`:
/// whether the baseline had its entry.
pub fn results_json(
    results: &[CaseResult],
    target: u64,
    mem: bool,
    platform: &str,
    based: bool,
) -> String {
    let failed = results.iter().filter(|r| r.status != "pass").count();
    let mut s = format!(
        "{{\"schema\":4,\"target_bytes\":{target},\"memory_limit_kib\":{},\"time_limit_ms\":{},\"platform\":\"{platform}\",\"baseline\":{based},\"failed\":{failed},\"cases\":[",
        if mem {
            crate::nightly::MEM_KIB.to_string()
        } else {
            "null".into()
        },
        INFO_LIMIT.as_millis()
    );
    for (i, r) in results.iter().enumerate() {
        if i > 0 {
            s.push(',');
        }
        let opt = |v: Option<String>| v.unwrap_or_else(|| "null".into());
        let report = r.report.as_ref();
        s.push_str(&format!(
            "{{\"id\":\"{}\",\"bytes\":{},\"status\":\"{}\",\"exit\":{},\"signal\":{},\"ms\":{},\"counted_peak\":{},\"os_peak\":{},\"baseline\":{},\"footprint\":{},\"footprint_baseline\":{},\"footprint_first\":{}",
            r.id,
            r.bytes,
            r.status,
            opt(r.exit.map(|x| x.to_string())),
            opt(r.signal.map(|x| x.to_string())),
            opt(r.ms.map(|x| x.to_string())),
            opt(report.map(|r| r.peak.to_string())),
            opt(report.and_then(|r| r.vm_peak.flatten()).map(|x| x.to_string())),
            opt(r.baseline.map(|x| x.to_string())),
            opt(r.footprint.map(|x| x.to_string())),
            opt(r.footprint_baseline.map(|x| x.to_string())),
            opt(r.footprint_first.map(|x| x.to_string())),
        ));
        if let Some(e) = &r.stderr {
            s.push_str(",\"stderr\":");
            jpdf_bench::json::string(&mut s, e);
        }
        s.push('}');
    }
    s.push_str("]}\n");
    s
}

/// Runs the cases with `cli` and writes `DIR/limits.json` (spec items 2–7). `Ok(true)`: every
/// case passed. The caller has started the watchdog and decided `mem`; the baseline is read
/// from `root`.
pub fn run_with(root: &Path, cli: &Path, mem: bool, out: &Path, mib: u64) -> Result<bool, String> {
    run_results(root, cli, mem, out, mib).map(|r| r.iter().all(|c| c.status == "pass"))
}

/// [`run_with`], returning every case's result (the nightly files issues from them,
/// specs/tooling/nightly.md item 16).
pub fn run_results(
    root: &Path,
    cli: &Path,
    mem: bool,
    out: &Path,
    mib: u64,
) -> Result<Vec<CaseResult>, String> {
    let target = mib.saturating_mul(MIB);
    let platform = platform()?;
    let platform = platform.as_str();
    let base = read_baselines(root, platform, mib)?;
    if base.is_none() {
        eprintln!(
            "xtask: limits: {BASELINE} has no entry for {platform} at --mib {mib}: counted peaks are recorded, not checked"
        );
    }
    let work = out.join("work");
    std::fs::create_dir_all(&work).map_err(|e| format!("cannot write {}: {e}", work.display()))?;
    let file = std::path::absolute(work.join("limits.pdf")).map_err(|e| e.to_string())?;
    let host = Host::current();
    let results = run_cases(target, &file, host, &base, &mut |f, cap| {
        let cap = cap.map(|c| c.to_string());
        let env = [
            ("JPDF_MEM_REPORT", Some("1")),
            ("JPDF_MEM_CAP_MIB", cap.as_deref()),
        ];
        let (program, args) = command(host, cli, f);
        crate::nightly::exec_env(&program, mem, &args, &env, INFO_LIMIT)
    })?;
    let shown = |v: Option<u64>| v.map_or("-".into(), |m| m.to_string());
    for r in &results {
        let footprint = match host {
            Host::Macos => format!(
                ", footprint {}, baseline {}{}",
                shown(r.footprint),
                shown(r.footprint_baseline),
                r.footprint_first
                    .map_or(String::new(), |f| format!(", first run's footprint {f}"))
            ),
            Host::Linux | Host::Other => String::new(),
        };
        eprintln!(
            "xtask: limits: {}: {} ({} bytes, {} ms, counted peak {}, baseline {}{footprint})",
            r.id,
            r.status,
            r.bytes,
            r.ms.map_or("-".into(), |m| m.to_string()),
            shown(r.report.map(|m| m.peak)),
            shown(r.baseline),
        );
    }
    let path = out.join("limits.json");
    let json = results_json(&results, target, mem, platform, base.is_some());
    crate::nightly::write(&path, &json)?;
    let failed = results.iter().filter(|r| r.status != "pass").count();
    eprintln!(
        "xtask: limits: {failed} of {} cases failed; wrote {}",
        results.len(),
        path.display()
    );
    Ok(results)
}

/// The program and arguments of one run (spec item 5): `jpdf-cli info FILE`, and on macOS
/// under `/usr/bin/time -l`, which writes the run's footprint to stderr after it ends and
/// exits with `jpdf-cli`'s code (when a signal ended `jpdf-cli`, `time` ends by the same
/// signal).
pub fn command(host: Host, cli: &Path, file: &Path) -> (PathBuf, Vec<std::ffi::OsString>) {
    let run = vec!["info".into(), file.into()];
    match host {
        Host::Macos => {
            let mut a: Vec<std::ffi::OsString> = vec!["-l".into(), cli.into()];
            a.extend(run);
            (PathBuf::from(TIME), a)
        }
        Host::Linux | Host::Other => (cli.to_path_buf(), run),
    }
}

/// macOS `time`, whose `-l` reports the peak memory footprint.
const TIME: &str = "/usr/bin/time";

/// `cargo xtask limits` (spec item 8): 0 when every case passed, 4 when one failed;
/// `Err` is a tool failure (exit 1).
pub fn run(root: &Path, opts: &Options) -> Result<u8, String> {
    let passed = run_at(root, &opts.out, opts.mib)?;
    Ok(if passed { 0 } else { 4 })
}

/// Builds `jpdf-cli`, decides the memory limit, starts the watchdog and runs the cases at
/// `mib` into `out` (spec items 2–8; also `cargo xtask ci linux`'s `limits` step).
/// `Ok(true)`: every case passed.
pub fn run_at(root: &Path, out: &Path, mib: u64) -> Result<bool, String> {
    // Before cargo, which would find an enclosing workspace from anywhere below it.
    let manifest = root.join("tools/jpdf-cli/Cargo.toml");
    if !manifest.is_file() {
        return Err(format!(
            "{} not found (run from the repository root)",
            manifest.display()
        ));
    }
    let cli = std::path::absolute(crate::nightly::build_cli(root)?).map_err(|e| e.to_string())?;
    if !crate::nightly::is_executable_file(&cli) {
        return Err(format!("no executable jpdf-cli at {}", cli.display()));
    }
    let mem = crate::nightly::memory_limit_allowed(
        crate::nightly::memory_limit_applies(),
        cfg!(target_os = "linux"),
    )?;
    jpdf_bench::engine::start_watchdog()?;
    run_with(root, &cli, mem, out, mib)
}

#[cfg(test)]
mod tests;
