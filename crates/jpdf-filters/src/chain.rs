//! A stream's filter chain: `/Filter` and `/DecodeParms` read from its dictionary.
//! ISO 32000-2 §7.3.8.2 (Table 5), §7.4.1 (Table 6). Spec: specs/core/filters.md, item 1.

use jpdf_syntax::{Dict, Object, Tolerance, Tolerances};

use crate::error::{FilterError, malformed};

/// Most filters one stream may name. Real files use one to three; the bound keeps the chain in
/// a fixed array (no allocation) and every stage's output is also charged to the document's
/// decode budget ([`crate::DecodeBudget`]).
pub const MAX_FILTERS: usize = 16;

/// A standard filter (ISO 32000-2 Table 6), by its full name. The abbreviations of Table 92 are
/// valid only in inline images (§8.9.7); five of them are read in a stream dictionary as a
/// tolerance ([`Filter::from_abbreviation`]).
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Filter {
    AsciiHex,
    Ascii85,
    Lzw,
    Flate,
    RunLength,
    CcittFax,
    Jbig2,
    Dct,
    Jpx,
    Crypt,
}

/// Every filter, in Table 6's order.
pub const ALL_FILTERS: [Filter; 10] = [
    Filter::AsciiHex,
    Filter::Ascii85,
    Filter::Lzw,
    Filter::Flate,
    Filter::RunLength,
    Filter::CcittFax,
    Filter::Jbig2,
    Filter::Dct,
    Filter::Jpx,
    Filter::Crypt,
];

impl Filter {
    /// The filter's name as it appears after `/Filter`, without the slash.
    pub fn name(self) -> &'static str {
        match self {
            Self::AsciiHex => "ASCIIHexDecode",
            Self::Ascii85 => "ASCII85Decode",
            Self::Lzw => "LZWDecode",
            Self::Flate => "FlateDecode",
            Self::RunLength => "RunLengthDecode",
            Self::CcittFax => "CCITTFaxDecode",
            Self::Jbig2 => "JBIG2Decode",
            Self::Dct => "DCTDecode",
            Self::Jpx => "JPXDecode",
            Self::Crypt => "Crypt",
        }
    }

    /// The filter named exactly `name` (case-sensitive, as names are, §7.3.5).
    pub fn from_name(name: &[u8]) -> Option<Self> {
        ALL_FILTERS
            .into_iter()
            .find(|f| f.name().as_bytes() == name)
    }

    /// The filter whose Table 92 abbreviation is exactly `name`, for the five that qpdf and mutool
    /// both read in a stream dictionary (`AHx`, `A85`, `LZW`, `Fl`, `RL`; #985's engine table,
    /// specs/core/filters.md item 1). `CCF` and `DCT` name image filters, which the pipeline
    /// doesn't run, so they are not measured and stay unknown names.
    pub fn from_abbreviation(name: &[u8]) -> Option<Self> {
        match name {
            b"AHx" => Some(Self::AsciiHex),
            b"A85" => Some(Self::Ascii85),
            b"LZW" => Some(Self::Lzw),
            b"Fl" => Some(Self::Flate),
            b"RL" => Some(Self::RunLength),
            _ => None,
        }
    }

    /// An image filter (§7.4.1: its output is image samples, decoded with the image's own
    /// dictionary). The pipeline stops before the first one ([`crate::decode`]).
    pub fn is_image(self) -> bool {
        matches!(self, Self::CcittFax | Self::Jbig2 | Self::Dct | Self::Jpx)
    }
}

/// One filter of a chain with its parameter dictionary (`None`: the defaults).
#[derive(Debug, Clone, Copy, PartialEq)]
pub struct Stage<'d> {
    pub filter: Filter,
    pub parms: Option<&'d Dict>,
}

/// The filters of one stream, in the order they decode (§7.3.8.2: the first is applied first).
#[derive(Debug, Clone, Copy, PartialEq)]
pub struct Chain<'d> {
    stages: [Stage<'d>; MAX_FILTERS],
    len: usize,
    tolerances: Tolerances,
}

impl<'d> Chain<'d> {
    /// The empty chain: the stream's data is not encoded.
    pub fn empty() -> Self {
        let unused = Stage {
            filter: Filter::AsciiHex,
            parms: None,
        };
        Self {
            stages: [unused; MAX_FILTERS],
            len: 0,
            tolerances: Tolerances::NONE,
        }
    }

    /// The tolerance kinds reading the dictionary applied: `FilterAbbreviation` and
    /// `DecodeParmsIgnored` (specs/core/recovery.md). A chain from [`Chain::empty`] or the rest
    /// of a decode ([`crate::Decoded::rest`]) has none; [`crate::decode`] reports them in
    /// [`crate::Decoded::tolerances`].
    pub fn tolerances(&self) -> Tolerances {
        self.tolerances
    }

    /// The stages, first to decode first.
    pub fn stages(&self) -> &[Stage<'d>] {
        self.stages.get(..self.len).unwrap_or_default()
    }

    /// Appends a stage; fails past [`MAX_FILTERS`].
    fn push(&mut self, stage: Stage<'d>) -> Result<(), FilterError> {
        let slot = self
            .stages
            .get_mut(self.len)
            .ok_or(FilterError::LimitExceeded("filters per stream"))?;
        *slot = stage;
        self.len = self.len.saturating_add(1);
        Ok(())
    }

    /// The chain from stage `at` on (empty past the end).
    pub(crate) fn tail_from(&self, at: usize) -> Self {
        let mut rest = Self::empty();
        for stage in self.stages().iter().skip(at) {
            // At most as many stages as `self`, so this never fails.
            let _ = rest.push(*stage);
        }
        rest
    }
}

/// The filter chain of a stream dictionary (§7.3.8.2):
///
/// Each key is read through [`entry`]: `Dict::get`, with a null answer read as no entry
/// (§7.3.7), so a repeated key reads as the dictionary rebuilt from `Dict::get`'s answer (P22).
///
/// - `/F` present (the data is in an external file): `Unsupported`; jpdf never opens other
///   files (CONSTITUTION 7).
/// - `/Filter` absent or null: no filter. A name: one filter. An array: its names in order (an
///   empty array is no filter). More than [`MAX_FILTERS`]: `LimitExceeded`. A reference, as the
///   value or as an element: `Unsupported` (the caller has no resolver here yet). Any other
///   value or element: `Malformed`. A name that is a standard filter's full name is that
///   filter; one of the five abbreviations of [`Filter::from_abbreviation`] is its filter and
///   notes `FilterAbbreviation`; any other name is `Malformed`. `Crypt` anywhere but first
///   (§7.4.10): `Malformed`, as soon as it is read.
/// - `/DecodeParms` is read only when there is a filter (`DecodeParmsIgnored` marks each
///   reading Table 5 doesn't allow, all of them no parameters, from #985's engine table):
///   - absent or null: every filter has its defaults;
///   - a dictionary: the parameters of the only filter; with two or more filters, an empty
///     dictionary is every filter's defaults (ignored), one with entries `Malformed`;
///   - an array when `/Filter` is an array: one entry per filter, each a dictionary, null, or
///     (ignored) a boolean, number, string, name or array, which is that filter's defaults; an
///     empty array is every filter's defaults (ignored); another length is `Malformed`;
///   - an array after a `/Filter` name (Table 5 gives the dictionary itself): empty, or one
///     entry that is null, an empty dictionary, a boolean, number, string, name or array, is the
///     filter's defaults (ignored); a dictionary with entries, or two or more entries,
///     `Malformed`;
///   - a boolean, number, string or name: every filter's defaults (ignored);
///   - a reference, as the value or as an entry: `Unsupported`.
pub fn chain(dict: &Dict) -> Result<Chain<'_>, FilterError> {
    if entry(dict, b"F").is_some() {
        return Err(FilterError::Unsupported(
            "stream data in an external file (/F)",
        ));
    }
    let mut chain = Chain::empty();
    let mut add = |name: &Object| match name {
        Object::Name(n) => match Filter::from_name(n).or_else(|| {
            let short = Filter::from_abbreviation(n);
            if short.is_some() {
                chain.tolerances = chain.tolerances.with(Tolerance::FilterAbbreviation);
            }
            short
        }) {
            // Checked as the name is read, so an error in a later element can't hide it.
            Some(Filter::Crypt) if chain.len > 0 => {
                Err(malformed("Crypt is not the first filter", 0))
            }
            Some(filter) => chain.push(Stage {
                filter,
                parms: None,
            }),
            None => Err(malformed("unknown filter name", 0)),
        },
        Object::Ref(_) => Err(FilterError::Unsupported("indirect /Filter")),
        _ => Err(malformed("/Filter entry is not a name", 0)),
    };
    let filter = entry(dict, b"Filter");
    match filter {
        None => {}
        Some(Object::Array(names)) => {
            if names.len() > MAX_FILTERS {
                return Err(FilterError::LimitExceeded("filters per stream"));
            }
            for name in names {
                add(name)?;
            }
        }
        Some(name) => add(name)?,
    }
    if chain.len == 0 {
        return Ok(chain);
    }
    let ignored = Tolerances::NONE.with(Tolerance::DecodeParmsIgnored);
    match entry(dict, b"DecodeParms") {
        None => {}
        Some(Object::Dict(d)) if chain.len == 1 => set_parms(&mut chain, 0, d),
        Some(Object::Dict(d)) if d.0.is_empty() => {
            chain.tolerances = chain.tolerances.union(ignored)
        }
        Some(Object::Dict(_)) => {
            return Err(malformed(
                "one /DecodeParms dictionary for several filters",
                0,
            ));
        }
        Some(Object::Array(entries)) if entries.is_empty() => {
            chain.tolerances = chain.tolerances.union(ignored);
        }
        Some(Object::Array(entries)) if !matches!(filter, Some(Object::Array(_))) => {
            match entries.as_slice() {
                [Object::Ref(_)] => return Err(FilterError::Unsupported("indirect /DecodeParms")),
                [Object::Dict(d)] if !d.0.is_empty() => {
                    return Err(malformed("/DecodeParms array for a single /Filter name", 0));
                }
                [one] if gives_defaults(one) => chain.tolerances = chain.tolerances.union(ignored),
                _ => return Err(malformed("/DecodeParms array for a single /Filter name", 0)),
            }
        }
        Some(Object::Array(entries)) => {
            if entries.len() != chain.len {
                return Err(malformed("/DecodeParms length differs from /Filter's", 0));
            }
            for (at, entry) in entries.iter().enumerate() {
                match entry {
                    Object::Null => {}
                    Object::Dict(d) => set_parms(&mut chain, at, d),
                    Object::Ref(_) => {
                        return Err(FilterError::Unsupported("indirect /DecodeParms"));
                    }
                    other if gives_defaults(other) => {
                        chain.tolerances = chain.tolerances.union(ignored);
                    }
                    _ => {
                        return Err(malformed(
                            "/DecodeParms entry is not a dictionary or null",
                            0,
                        ));
                    }
                }
            }
        }
        Some(Object::Ref(_)) => return Err(FilterError::Unsupported("indirect /DecodeParms")),
        Some(other) if gives_defaults(other) => chain.tolerances = chain.tolerances.union(ignored),
        Some(_) => {
            return Err(malformed(
                "/DecodeParms entry is not a dictionary or null",
                0,
            ));
        }
    }
    Ok(chain)
}

/// The value of `key`: `Dict::get`'s answer (P22: a repeated key's last entry, none when that
/// is null, §7.3.7), the one reading of a repeated key.
pub(crate) fn entry<'d>(dict: &'d Dict, key: &[u8]) -> Option<&'d Object> {
    dict.get(key)
}

/// A `/DecodeParms` value or entry that both engines read as no parameters where Table 5 doesn't
/// allow it (#985's engine table): null, an empty dictionary, a boolean, a number, a string, a
/// name or an array. A dictionary with entries, a reference and a stream (which a dictionary
/// can't hold directly) are not.
fn gives_defaults(value: &Object) -> bool {
    match value {
        Object::Null
        | Object::Bool(_)
        | Object::Integer(_)
        | Object::Real(_)
        | Object::String(_)
        | Object::Name(_)
        | Object::Array(_) => true,
        Object::Dict(d) => d.0.is_empty(),
        Object::Ref(_) | Object::Stream(_) => false,
    }
}

fn set_parms<'d>(chain: &mut Chain<'d>, at: usize, d: &'d Dict) {
    if let Some(stage) = chain.stages.get_mut(at) {
        stage.parms = Some(d);
    }
}
