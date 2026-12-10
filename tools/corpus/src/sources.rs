//! Pinned corpus sources (specs/tooling/corpus.md, item 3).
//!
//! Bumping a pin: change `commit`, run `jpdf-corpus build regress`, review the manifest diff.

/// One pinned git repository whose `*.pdf` blobs and [`Source::extra`] files feed a tier.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct Source {
    /// Short name: the cache directory and the manifest header use it.
    pub name: &'static str,
    /// Clone URL.
    pub repo: &'static str,
    /// Pinned commit (40 hex digits).
    pub commit: &'static str,
    /// Raw-file URL prefix; the row URL is `raw_prefix + commit + "/" + path`.
    pub raw_prefix: &'static str,
    /// License note for the header line (the repository's license; files may differ).
    pub license: &'static str,
    /// Files taken besides `*.pdf` (item 3): fuzz inputs a repository keeps under another
    /// extension.
    pub extra: &'static [Extra],
}

/// Regular files directly in `dir` whose name ends in `ext` (ASCII case-insensitive), taken
/// besides a source's `*.pdf` files: qpdf's OSS-Fuzz seed inputs `fuzz/qpdf_extra/*.fuzz`
/// (specs/tooling/corpus.md item 3).
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct Extra {
    /// Directory path relative to the repository root, ending in `/`.
    pub dir: &'static str,
    /// Name suffix, starting with `.`.
    pub ext: &'static str,
}

impl Extra {
    /// Whether `path` is a file directly in [`Extra::dir`] named `<stem><ext>` with a
    /// non-empty stem.
    pub fn takes(&self, path: &str) -> bool {
        path.strip_prefix(self.dir).is_some_and(|name| {
            !name.contains('/')
                && name.len() > self.ext.len()
                && name
                    .get(name.len().saturating_sub(self.ext.len())..)
                    .is_some_and(|e| e.eq_ignore_ascii_case(self.ext))
        })
    }
}

impl Source {
    /// The manifest URL of `path` in this source (unencoded, as in the judge's manifests).
    pub fn url(&self, path: &str) -> String {
        format!("{}{}/{}", self.raw_prefix, self.commit, path)
    }
}

/// Hosts a git row's URL may name (item 4).
pub const ALLOWED_HOSTS: [&str; 2] = ["raw.githubusercontent.com", "gitlab.freedesktop.org"];

/// Hosts of archive-member rows (item 4, ADR 0023 item 4). A row on one of these must carry
/// the `#zip=` fragment, and only a row on one of these is read as an archive row.
pub const ARCHIVE_HOSTS: [&str; 1] = ["digitalcorpora.s3.amazonaws.com"];

/// Largest file `build` takes into the regress tier.
pub const MAX_BUILD_FILE: u64 = 16 << 20;

/// Regress-tier sources in priority order (dedupe keeps the first occurrence).
pub const REGRESS: [Source; 12] = [
    Source {
        name: "pdfjs",
        repo: "https://github.com/mozilla/pdf.js.git",
        commit: "62466e5b8f75e14f288abdc10fc2deda94c86c26",
        raw_prefix: "https://raw.githubusercontent.com/mozilla/pdf.js/",
        license: "Apache-2.0 repository; test files carry their own terms",
        extra: &[],
    },
    Source {
        name: "verapdf",
        repo: "https://github.com/veraPDF/veraPDF-corpus.git",
        commit: "bb75f4f0073d9350dfd058c0162a367e6fadf25e",
        raw_prefix: "https://raw.githubusercontent.com/veraPDF/veraPDF-corpus/",
        license: "CC-BY-4.0 (README)",
        extra: &[],
    },
    Source {
        name: "qpdf",
        repo: "https://github.com/qpdf/qpdf.git",
        commit: "4eba95899886e851cc41d76886483b347612f2a8",
        raw_prefix: "https://raw.githubusercontent.com/qpdf/qpdf/",
        license: "Apache-2.0 repository",
        extra: &[Extra {
            dir: "fuzz/qpdf_extra/",
            ext: ".fuzz",
        }],
    },
    Source {
        name: "pdfbox",
        repo: "https://github.com/apache/pdfbox.git",
        commit: "fdfeaa44e27340fbe57e0667c2ba7e01e069638c",
        raw_prefix: "https://raw.githubusercontent.com/apache/pdfbox/",
        license: "Apache-2.0 repository; test files carry their own terms",
        extra: &[],
    },
    Source {
        name: "poppler",
        repo: "https://gitlab.freedesktop.org/poppler/test.git",
        commit: "0ef006dca68d2206387eca1d36ae06733812e387",
        raw_prefix: "https://gitlab.freedesktop.org/poppler/test/-/raw/",
        license: "GPL-2.0 COPYING in repository; test files carry their own terms",
        extra: &[],
    },
    Source {
        name: "tika",
        repo: "https://github.com/apache/tika.git",
        commit: "f1f785f533877ce7426f45b1460ed52e154bcaca",
        raw_prefix: "https://raw.githubusercontent.com/apache/tika/",
        license: "Apache-2.0 repository; test files carry their own terms",
        extra: &[],
    },
    Source {
        name: "pdf20examples",
        repo: "https://github.com/pdf-association/pdf20examples.git",
        commit: "c20f2c17bfcc4baab7cfe62e70fae64caf14d5fa",
        raw_prefix: "https://raw.githubusercontent.com/pdf-association/pdf20examples/",
        license: "CC-BY-SA-4.0 (LICENSE.md)",
        extra: &[],
    },
    Source {
        name: "samplefiles",
        repo: "https://github.com/py-pdf/sample-files.git",
        commit: "80d67b91f3e28909756ca7807bbe8f43b599d12f",
        raw_prefix: "https://raw.githubusercontent.com/py-pdf/sample-files/",
        license: "CC-BY-SA-4.0 repository",
        extra: &[],
    },
    Source {
        name: "pypdf",
        repo: "https://github.com/py-pdf/pypdf.git",
        commit: "d0620116c87df3dcb97365ae3d631af2f8c8dfa9",
        raw_prefix: "https://raw.githubusercontent.com/py-pdf/pypdf/",
        license: "BSD-3-Clause repository; test files carry their own terms",
        extra: &[],
    },
    Source {
        name: "pdfminer",
        repo: "https://github.com/pdfminer/pdfminer.six.git",
        commit: "a18de2a9c479b4c847538500017b449ddaec177e",
        raw_prefix: "https://raw.githubusercontent.com/pdfminer/pdfminer.six/",
        license: "MIT repository; test files carry their own terms",
        extra: &[],
    },
    Source {
        name: "pdfplumber",
        repo: "https://github.com/jsvine/pdfplumber.git",
        commit: "4c64b92d5caccd71c645e98e0fabb0c4dba7ff45",
        raw_prefix: "https://raw.githubusercontent.com/jsvine/pdfplumber/",
        license: "MIT repository; test files carry their own terms",
        extra: &[],
    },
    Source {
        name: "pdfpayloads",
        repo: "https://github.com/luigigubello/PayloadsAllThePDFs.git",
        commit: "62acf18e9c6ee9cbe535c56a826726838a671d3e",
        raw_prefix: "https://raw.githubusercontent.com/luigigubello/PayloadsAllThePDFs/",
        license: "Apache-2.0 repository",
        extra: &[],
    },
];

/// How a set names its archives and members (ADR 0023's table).
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Layout {
    /// GovDocs1: `zipfiles/NNN.zip`, members `NNN/DDDDDD.<ext>` (six-digit file numbers).
    GovDocs1,
    /// SafeDocs CC-MAIN-2021-31: `zipfiles/LLLL-HHHH/NNNN.zip` (folders of 1 000), members
    /// `DDDDDDD.pdf` (seven-digit file numbers).
    SafeDocs,
}

/// One archive set sampled into a tier (ADR 0023 items 5 to 7): every `every`-th archive
/// from `first` up to (not including) `end`, leaving out those divisible by `except_every`
/// (when not 0), and in each the `.pdf` members whose file number is divisible by `modulus`.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct ArchiveSource {
    /// Short name for the header line.
    pub name: &'static str,
    /// URL of the folder holding the archives (ends in `/`), on an archive host.
    pub base: &'static str,
    pub layout: Layout,
    /// Archives in the set, numbered from 0.
    pub archives: u32,
    /// The first archive considered.
    pub first: u32,
    /// One past the last archive considered (at most `archives`).
    pub end: u32,
    /// Archive step: archives `first, first + every, …` below `end` are sampled.
    pub every: u32,
    /// When not 0, archives whose number is divisible by this are left out (a `wide` shard
    /// leaves out the regress archives, ADR 0023 item 7).
    pub except_every: u32,
    /// Member file numbers divisible by this are sampled.
    pub modulus: u64,
    /// Terms note for the header line.
    pub license: &'static str,
}

impl ArchiveSource {
    /// Numbers of the sampled archives, in order.
    pub fn sampled(&self) -> impl Iterator<Item = u32> + use<> {
        let every = usize::try_from(self.every.max(1)).unwrap_or(usize::MAX);
        let except = self.except_every;
        (self.first..self.end.min(self.archives))
            .step_by(every)
            .filter(move |n| except == 0 || n.checked_rem(except) != Some(0))
    }

    /// The URL of archive `n`.
    pub fn archive_url(&self, n: u32) -> String {
        match self.layout {
            Layout::GovDocs1 => format!("{}{n:03}.zip", self.base),
            Layout::SafeDocs => {
                let low = n.saturating_sub(n.checked_rem(1000).unwrap_or(0));
                let high = low.saturating_add(999);
                format!("{}{low:04}-{high:04}/{n:04}.zip", self.base)
            }
        }
    }

    /// The file number of a member named the set's way with a `.pdf` extension (any case),
    /// else `None` (a member of another type or named otherwise is never sampled).
    pub fn file_number(&self, name: &str) -> Option<u64> {
        let (stem, ext) = name.rsplit_once('.')?;
        if !ext.eq_ignore_ascii_case("pdf") {
            return None;
        }
        let digits = |s: &str, n: usize| s.len() == n && s.bytes().all(|b| b.is_ascii_digit());
        let number = match self.layout {
            Layout::GovDocs1 => {
                let (dir, file) = stem.split_once('/')?;
                (digits(dir, 3) && digits(file, 6)).then_some(file)?
            }
            Layout::SafeDocs => digits(stem, 7).then_some(stem)?,
        };
        number.parse().ok()
    }

    /// Whether the member named `name` is in the sample (before the size bounds).
    pub fn takes(&self, name: &str) -> bool {
        self.file_number(name)
            .is_some_and(|n| n.checked_rem(self.modulus) == Some(0))
    }
}

/// Archive sets of the regress tier, after the git sources (ADR 0023 item 6). The moduli
/// were fixed on 2026-12-07 from the sampled archives' central directories: 23 331 GovDocs1
/// and 98 588 SafeDocs `.pdf` members within the size bounds, so 3 and 13 take 7 762 and
/// 7 581, about 15 300 rows and 20 600 with the git rows (specs/tooling/corpus.md item 10).
pub const REGRESS_ARCHIVES: [ArchiveSource; 2] = [
    ArchiveSource {
        name: "govdocs1",
        base: "https://digitalcorpora.s3.amazonaws.com/corpora/files/govdocs1/zipfiles/",
        layout: Layout::GovDocs1,
        archives: 1000,
        first: 0,
        end: 1000,
        every: 10,
        except_every: 0,
        modulus: 3,
        license: "Digital Corpora: freely redistributable to the best of their knowledge",
    },
    ArchiveSource {
        name: "safedocs",
        base: "https://digitalcorpora.s3.amazonaws.com/corpora/files/CC-MAIN-2021-31-PDF-UNTRUNCATED/zipfiles/",
        layout: Layout::SafeDocs,
        archives: 7933,
        first: 0,
        end: 7933,
        every: 80,
        except_every: 0,
        modulus: 13,
        license: "Common Crawl terms of use",
    },
];

/// SafeDocs archives per `wide` shard (ADR 0023 item 7).
pub const WIDE_ARCHIVES_PER_SHARD: u32 = 64;

/// The last `wide` shard: SafeDocs' 7 933 archives in shards of 64 (the last one short).
pub const WIDE_SHARDS: u16 = 124;

/// The archive set of shard `wide-<shard>` (ADR 0023 item 7): the SafeDocs archives numbered
/// `64 × (shard − 1)` to `64 × shard − 1` (the last shard ends at the set's last archive),
/// leaving out the regress archives (those divisible by the regress step, 80), with every
/// `.pdf` member named the set's way (modulus 1). `None` outside `1..=`[`WIDE_SHARDS`].
pub fn wide_source(shard: u16) -> Option<ArchiveSource> {
    if !(1..=WIDE_SHARDS).contains(&shard) {
        return None;
    }
    let [_, safedocs] = REGRESS_ARCHIVES;
    let first = u32::from(shard.checked_sub(1)?).checked_mul(WIDE_ARCHIVES_PER_SHARD)?;
    Some(ArchiveSource {
        first,
        end: first
            .saturating_add(WIDE_ARCHIVES_PER_SHARD)
            .min(safedocs.archives),
        every: 1,
        except_every: safedocs.every,
        modulus: 1,
        ..safedocs
    })
}

#[cfg(test)]
mod tests {
    use super::*;

    fn archives(s: &ArchiveSource) -> Vec<u32> {
        s.sampled().collect()
    }

    /// The regress sample is the one ADR 0023 item 6 fixes: 100 archives of each set.
    #[test]
    fn regress_archives_are_every_tenth_and_eightieth() {
        let [gov, safe] = REGRESS_ARCHIVES;
        let g = archives(&gov);
        assert_eq!((g.len(), g[0], g[1], g[99]), (100, 0, 10, 990));
        let s = archives(&safe);
        assert_eq!((s.len(), s[0], s[1], s[99]), (100, 0, 80, 7920));
    }

    /// ADR 0023 item 7: each shard's 64 archives minus the regress ones, shards disjoint from
    /// each other and from regress, covering every other SafeDocs archive exactly once.
    #[test]
    fn wide_shards_partition_the_non_regress_archives() {
        let one = wide_source(1).unwrap();
        assert_eq!(
            archives(&one),
            (1..64).collect::<Vec<_>>(),
            "0000 is regress"
        );
        assert_eq!(
            (one.modulus, one.name, one.base),
            (1, "safedocs", REGRESS_ARCHIVES[1].base)
        );
        let two = archives(&wide_source(2).unwrap());
        assert_eq!((two.len(), two[0], two[62]), (63, 64, 127));
        assert!(!two.contains(&80), "0080 is regress");
        assert!(two.contains(&79) && two.contains(&81));
        let last = archives(&wide_source(WIDE_SHARDS).unwrap());
        assert_eq!((last[0], *last.last().unwrap()), (7872, 7932));
        assert_eq!(last.len(), 60, "7872..=7932 without 7920");
        // A shard whose range holds no multiple of 80 keeps all 64 (0005: 256 to 319).
        assert_eq!(
            archives(&wide_source(5).unwrap()),
            (256..320).collect::<Vec<_>>()
        );
        let sizes: Vec<usize> = (1..=WIDE_SHARDS)
            .map(|n| archives(&wide_source(n).unwrap()).len())
            .collect();
        let count = |k| sizes.iter().filter(|&&s| s == k).count();
        assert_eq!((count(63), count(64), count(60)), (99, 24, 1));
        assert_eq!(wide_source(0), None);
        assert_eq!(wide_source(WIDE_SHARDS + 1), None);
        let regress: Vec<u32> = archives(&REGRESS_ARCHIVES[1]);
        let mut seen = std::collections::HashSet::new();
        for n in 1..=WIDE_SHARDS {
            for a in archives(&wide_source(n).unwrap()) {
                assert!(seen.insert(a), "archive {a} in two shards");
                assert!(!regress.contains(&a), "archive {a} is regress");
            }
        }
        assert_eq!(seen.len() + regress.len(), 7933);
        // A shard past the set's end would have no archives; the last one has some.
        assert!(u32::from(WIDE_SHARDS) * WIDE_ARCHIVES_PER_SHARD >= 7933);
        assert!(u32::from(WIDE_SHARDS - 1) * WIDE_ARCHIVES_PER_SHARD < 7933);
    }

    /// Modulus 1 takes every member named the set's way, and only those.
    #[test]
    fn wide_takes_every_safedocs_pdf() {
        let s = wide_source(3).unwrap();
        for name in "0000001.pdf 0000013.PDF 1234567.pdf".split(' ') {
            assert!(s.takes(name), "{name}");
        }
        for name in "000001.pdf 00000001.pdf 0000001.txt 000/000001.pdf a000001.pdf".split(' ') {
            assert!(!s.takes(name), "{name}");
        }
    }
}
