//! Pinned corpus sources (specs/tooling/corpus.md, item 3).
//!
//! Bumping a pin: change `commit`, run `jpdf-corpus build regress`, review the manifest diff.

/// One pinned git repository whose `*.pdf` blobs feed a tier.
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
pub const REGRESS: [Source; 11] = [
    Source {
        name: "pdfjs",
        repo: "https://github.com/mozilla/pdf.js.git",
        commit: "62466e5b8f75e14f288abdc10fc2deda94c86c26",
        raw_prefix: "https://raw.githubusercontent.com/mozilla/pdf.js/",
        license: "Apache-2.0 repository; test files carry their own terms",
    },
    Source {
        name: "verapdf",
        repo: "https://github.com/veraPDF/veraPDF-corpus.git",
        commit: "bb75f4f0073d9350dfd058c0162a367e6fadf25e",
        raw_prefix: "https://raw.githubusercontent.com/veraPDF/veraPDF-corpus/",
        license: "CC-BY-4.0 (README)",
    },
    Source {
        name: "qpdf",
        repo: "https://github.com/qpdf/qpdf.git",
        commit: "4eba95899886e851cc41d76886483b347612f2a8",
        raw_prefix: "https://raw.githubusercontent.com/qpdf/qpdf/",
        license: "Apache-2.0 repository",
    },
    Source {
        name: "pdfbox",
        repo: "https://github.com/apache/pdfbox.git",
        commit: "fdfeaa44e27340fbe57e0667c2ba7e01e069638c",
        raw_prefix: "https://raw.githubusercontent.com/apache/pdfbox/",
        license: "Apache-2.0 repository; test files carry their own terms",
    },
    Source {
        name: "poppler",
        repo: "https://gitlab.freedesktop.org/poppler/test.git",
        commit: "0ef006dca68d2206387eca1d36ae06733812e387",
        raw_prefix: "https://gitlab.freedesktop.org/poppler/test/-/raw/",
        license: "GPL-2.0 COPYING in repository; test files carry their own terms",
    },
    Source {
        name: "tika",
        repo: "https://github.com/apache/tika.git",
        commit: "f1f785f533877ce7426f45b1460ed52e154bcaca",
        raw_prefix: "https://raw.githubusercontent.com/apache/tika/",
        license: "Apache-2.0 repository; test files carry their own terms",
    },
    Source {
        name: "pdf20examples",
        repo: "https://github.com/pdf-association/pdf20examples.git",
        commit: "c20f2c17bfcc4baab7cfe62e70fae64caf14d5fa",
        raw_prefix: "https://raw.githubusercontent.com/pdf-association/pdf20examples/",
        license: "CC-BY-SA-4.0 (LICENSE.md)",
    },
    Source {
        name: "samplefiles",
        repo: "https://github.com/py-pdf/sample-files.git",
        commit: "80d67b91f3e28909756ca7807bbe8f43b599d12f",
        raw_prefix: "https://raw.githubusercontent.com/py-pdf/sample-files/",
        license: "CC-BY-SA-4.0 repository",
    },
    Source {
        name: "pypdf",
        repo: "https://github.com/py-pdf/pypdf.git",
        commit: "d0620116c87df3dcb97365ae3d631af2f8c8dfa9",
        raw_prefix: "https://raw.githubusercontent.com/py-pdf/pypdf/",
        license: "BSD-3-Clause repository; test files carry their own terms",
    },
    Source {
        name: "pdfminer",
        repo: "https://github.com/pdfminer/pdfminer.six.git",
        commit: "a18de2a9c479b4c847538500017b449ddaec177e",
        raw_prefix: "https://raw.githubusercontent.com/pdfminer/pdfminer.six/",
        license: "MIT repository; test files carry their own terms",
    },
    Source {
        name: "pdfplumber",
        repo: "https://github.com/jsvine/pdfplumber.git",
        commit: "4c64b92d5caccd71c645e98e0fabb0c4dba7ff45",
        raw_prefix: "https://raw.githubusercontent.com/jsvine/pdfplumber/",
        license: "MIT repository; test files carry their own terms",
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

/// One archive set sampled into a tier (ADR 0023 items 5 and 6): every `every`-th of its
/// `archives` archives, and in each the `.pdf` members whose file number is divisible by
/// `modulus`.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct ArchiveSource {
    /// Short name for the header line.
    pub name: &'static str,
    /// URL of the folder holding the archives (ends in `/`), on an archive host.
    pub base: &'static str,
    pub layout: Layout,
    /// Archives in the set, numbered from 0.
    pub archives: u32,
    /// Archive step: archives `0, every, 2 × every, …` below `archives` are sampled.
    pub every: u32,
    /// Member file numbers divisible by this are sampled.
    pub modulus: u64,
    /// Terms note for the header line.
    pub license: &'static str,
}

impl ArchiveSource {
    /// Numbers of the sampled archives, in order.
    pub fn sampled(&self) -> impl Iterator<Item = u32> + use<> {
        let every = usize::try_from(self.every.max(1)).unwrap_or(usize::MAX);
        (0..self.archives).step_by(every)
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
        every: 10,
        modulus: 3,
        license: "Digital Corpora: freely redistributable to the best of their knowledge",
    },
    ArchiveSource {
        name: "safedocs",
        base: "https://digitalcorpora.s3.amazonaws.com/corpora/files/CC-MAIN-2021-31-PDF-UNTRUNCATED/zipfiles/",
        layout: Layout::SafeDocs,
        archives: 7933,
        every: 80,
        modulus: 13,
        license: "Common Crawl terms of use",
    },
];
