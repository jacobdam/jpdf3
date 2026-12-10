//! The recovery report: what a reader accepted that ISO 32000-2 doesn't allow. ADR 0021 point 6;
//! the tolerances, their readings and their fixtures are listed in specs/core/recovery.md.

/// Why the rebuild replaced the file's cross-reference (ADR 0021 point 2; specs/core/rebuild.md
/// item 1): the chain read's causes, and [`RebuildCause::UsedEntry`], set by
/// `jpdf_engine::Document::open` through [`crate::XrefDocument::rebuild_used_entry`].
#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash)]
pub enum RebuildCause {
    /// No `startxref` keyword in the last 64 KiB.
    NoStartxref,
    /// A `startxref` or `/Prev` offset that holds no cross-reference section.
    NoSectionAtOffset,
    /// A section that fails to parse.
    BadSection,
    /// A `/Prev` chain that comes back to a section it already read.
    PrevLoop,
    /// Two sections that overlap.
    SectionsOverlap,
    /// An entry the open used whose offset doesn't hold its object (#999).
    UsedEntry,
}

/// One kind of tolerance: a deviation from ISO 32000-2 that has one reading, given the file's
/// own cross-reference data (ADR 0021 point 1). Each layer adds its own kinds; each kind has
/// its row in specs/core/recovery.md. The match in [`Tolerance::bit`] is exhaustive, so a new
/// kind must be given its bit.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash)]
pub enum Tolerance {
    // jpdf-syntax
    /// `startxref`, its offset and `%%EOF` are not the file's last three lines (§7.5.5).
    StartxrefLayout,
    /// A cross-reference entry that is not a 20-byte record (§7.5.4), read as three tokens.
    XrefEntryLayout,
    /// A `startxref`, `/Prev` or entry offset at white space or a comment before the `xref`
    /// keyword or the object header it points to (§7.5.4, §7.5.5).
    OffsetBeforeToken,
    /// The `/Size` the reader keeps is not the newest trailer's own: the newest has none usable
    /// (its entry as `Dict::get` reads it, P22: absent, null or another type), and an older
    /// trailer gives it (§7.5.6; #78). `/Root` comes from the newest trailer only (ADR 0039
    /// point 3), so it never sets this.
    TrailerEntryFallback,
    /// No trailer of the chain has an integer `/Size` (§7.5.5, Table 15).
    SizeMissing,
    /// An in-use entry whose number is `/Size` or more (§7.5.5, Table 15; #558 item 3).
    SizeTooSmall,
    /// The newest trailer's `/Encrypt` is null (alone, or the last entry of a repeated key,
    /// P22) and its `/Root` is a reference, which makes
    /// the document unencrypted although an older trailer has an `/Encrypt` value (§7.3.7;
    /// #861, ADR 0022 point 5).
    EncryptNullOverOlder,
    /// The newest trailer has no `/Encrypt` key and its `/Root` is a reference, which makes the
    /// document unencrypted although an older trailer has an `/Encrypt` value (§7.5.6; the
    /// owner's ruling on #869, ADR 0022 point 5).
    EncryptAbsentOverOlder,
    /// A table's trailer has a non-null `/XRefStm` that isn't the offset of a readable
    /// unfiltered cross-reference stream, so the table is read alone (§7.5.8.4; #575; filtered
    /// ones until #1024).
    XRefStmIgnored,
    /// A `#` in a name not followed by two hexadecimal digits, kept as `#`, or a `#00`, read as
    /// a 0 byte (§7.3.5).
    NameEscape,
    /// A key with more than one entry in a dictionary, read by a caller that reports
    /// (§7.3.7: keys are unique; P22, ADR 0033; #1120). Set whatever the entries' values.
    RepeatedKey,
    /// A `/Prev 0` where offset 0 holds no cross-reference section (the file header is there),
    /// read as no `/Prev`, so the chain ends at the section that has it (§7.5.5: `/Prev` is the
    /// offset of the previous section; ADR 0021 point 2, row 6; #558 item 2).
    PrevZero,
    /// A stream's data that doesn't start right after CR LF or LF after `stream` (§7.3.8.1): it
    /// starts after spaces, a lone CR, or a tab, form feed or (after a space) vertical tab
    /// where the reference engines agree (ADR 0025 point 5; specs/core/streams.md item 4).
    StreamDataStart,
    /// A usable `/Length` whose data is followed, after white space, by `endstream` with a
    /// regular byte right after it (`endstreamendobj`, one token by §7.2.3), read as
    /// `endstream` (ADR 0025 point 3's exception; specs/core/streams.md item 5).
    EndstreamGlued,
    /// A stream whose `/Length` is missing, unusable or not followed by `endstream`, whose data
    /// runs to the first `endstream` instead (§7.3.8.2; ADR 0021 point 7; specs/core/streams.md
    /// item 7).
    StreamLengthRecovered,
    // jpdf-cos
    /// The catalog's `/Type` is not the name `Catalog` (§7.7.2).
    CatalogType,
    /// The page tree root's `/Type` is not the name `Pages` (§7.7.3.2).
    PageTreeRootType,
    /// A kid without a name as `/Type`, read as a page from its shape (§7.7.3.3; #78).
    UntypedPage,
    /// The page tree root's `/Count` is not an integer equal to the number of kids (§7.7.3.2).
    PageCountMismatch,
    // jpdf-crypt
    /// An encryption dictionary's `/P` outside the signed 32-bit range, read by its low 32 bits
    /// (§7.6.4.2, Table 21; specs/core/security-handler.md item 7).
    PermissionsOutOfRange,
    /// A revision 5 or 6 `/O` or `/U` longer than 48 bytes, read by its leading 48 (§7.6.4.4,
    /// Table 21; ADR 0022 point 11, ADR 0033 Decision point 5).
    PasswordFieldLong,
    /// A revision 5 or 6 `/O` of 32 bytes: no owner password unlocks it, the user password
    /// does (§7.6.4.4, Table 21; ADR 0033 Decision point 5).
    OwnerFieldShort,
    /// A revision 5 or 6 `/Perms` that is not 16 bytes long (§7.6.4.4, Table 21): one of 17
    /// to 33 bytes read by its leading 16, a shorter one not checked (ADR 0033 Decision
    /// point 5).
    PermsLength,
    /// A crypt filter `/Length` other than the value Table 25 gives (an `/AESV3` one other
    /// than 32 or 256, a `/V2` or `/AESV2` one other than 16), read as no `/Length`: the file
    /// key of `/V 4` is 16 bytes and of `/V 5` 32 whatever it says (§7.6.5, Table 25; ADR 0033
    /// Decision point 5; specs/core/security-handler.md item 7).
    CryptFilterLength,
    /// A revision 3 or 4 `/U` of 16 to 31 bytes, read by its leading 16, the bytes Algorithm 6
    /// compares (§7.6.4.4, Table 21: 32 bytes; specs/core/security-handler.md item 7).
    UserFieldShort,
    // jpdf-filters
    /// An ASCIIHexDecode or RunLengthDecode stream with no end-of-data marker (`>`, 128) whose
    /// data ends after a whole pair or run, read to its end (§7.4.2, §7.4.5;
    /// specs/core/filters.md item 3).
    FilterEodMissing,
    /// A `/Filter` name that is one of Table 92's abbreviations `AHx`, `A85`, `LZW`, `Fl` or
    /// `RL`, which only inline images may use (§8.9.7), read as its filter
    /// (specs/core/filters.md item 1).
    FilterAbbreviation,
    /// A `/DecodeParms` value or array entry that names no parameters in a shape Table 5 doesn't
    /// allow (another type, an empty array or dictionary where it can't stand, a one-entry
    /// array after a `/Filter` name), read as no parameters (§7.3.8.2; specs/core/filters.md
    /// item 1).
    DecodeParmsIgnored,
}

impl Tolerance {
    /// Every kind, in declaration order.
    pub const ALL: [Self; 28] = [
        Self::StartxrefLayout,
        Self::XrefEntryLayout,
        Self::OffsetBeforeToken,
        Self::TrailerEntryFallback,
        Self::SizeMissing,
        Self::SizeTooSmall,
        Self::EncryptNullOverOlder,
        Self::EncryptAbsentOverOlder,
        Self::XRefStmIgnored,
        Self::NameEscape,
        Self::RepeatedKey,
        Self::PrevZero,
        Self::StreamDataStart,
        Self::EndstreamGlued,
        Self::StreamLengthRecovered,
        Self::CatalogType,
        Self::PageTreeRootType,
        Self::UntypedPage,
        Self::PageCountMismatch,
        Self::PermissionsOutOfRange,
        Self::PasswordFieldLong,
        Self::OwnerFieldShort,
        Self::PermsLength,
        Self::CryptFilterLength,
        Self::UserFieldShort,
        Self::FilterEodMissing,
        Self::FilterAbbreviation,
        Self::DecodeParmsIgnored,
    ];

    const fn bit(self) -> u32 {
        1u32 << match self {
            Self::StartxrefLayout => 0,
            Self::XrefEntryLayout => 1,
            Self::OffsetBeforeToken => 2,
            Self::RepeatedKey => 3,
            Self::TrailerEntryFallback => 4,
            Self::SizeMissing => 5,
            Self::SizeTooSmall => 6,
            Self::EncryptNullOverOlder => 7,
            Self::XRefStmIgnored => 8,
            Self::NameEscape => 9,
            Self::CatalogType => 10,
            Self::PageTreeRootType => 11,
            Self::UntypedPage => 12,
            Self::PageCountMismatch => 13,
            Self::PermissionsOutOfRange => 14,
            Self::EncryptAbsentOverOlder => 15,
            Self::PrevZero => 16,
            Self::PasswordFieldLong => 17,
            Self::OwnerFieldShort => 18,
            Self::PermsLength => 19,
            Self::CryptFilterLength => 20,
            Self::UserFieldShort => 21,
            Self::StreamDataStart => 22,
            Self::EndstreamGlued => 23,
            Self::StreamLengthRecovered => 24,
            Self::FilterEodMissing => 25,
            Self::FilterAbbreviation => 26,
            Self::DecodeParmsIgnored => 27,
        }
    }
}

/// A set of [`Tolerance`] kinds, one bit each: bounded, with no per-object log.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash, Default)]
pub struct Tolerances(u32);

impl Tolerances {
    /// The empty set.
    pub const NONE: Self = Self(0);

    /// The set of `kinds`.
    pub fn of(kinds: &[Tolerance]) -> Self {
        kinds.iter().fold(Self::NONE, |set, k| set.with(*k))
    }

    /// This set with `kind` added.
    #[must_use]
    pub const fn with(self, kind: Tolerance) -> Self {
        Self(self.0 | kind.bit())
    }

    /// Both sets together.
    #[must_use]
    pub const fn union(self, other: Self) -> Self {
        Self(self.0 | other.0)
    }

    pub const fn contains(self, kind: Tolerance) -> bool {
        self.0 & kind.bit() != 0
    }

    pub const fn is_empty(self) -> bool {
        self.0 == 0
    }

    /// The kinds in the set, in [`Tolerance::ALL`] order.
    pub fn iter(self) -> impl Iterator<Item = Tolerance> {
        Tolerance::ALL
            .into_iter()
            .filter(move |k| self.contains(*k))
    }
}

/// What a reader recovered from (ADR 0021 point 6): the rebuild's cause, if the rebuild
/// replaced the file's cross-reference, and the tolerance kinds that changed what was read.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash, Default)]
pub struct Recovery {
    rebuild: Option<RebuildCause>,
    tolerances: Tolerances,
}

impl Recovery {
    /// A report with the rebuild's cause, if any, and the given tolerances.
    pub const fn new(rebuild: Option<RebuildCause>, tolerances: Tolerances) -> Self {
        Self {
            rebuild,
            tolerances,
        }
    }

    /// A report with no rebuild and the given tolerances.
    pub const fn with_tolerances(tolerances: Tolerances) -> Self {
        Self {
            rebuild: None,
            tolerances,
        }
    }

    /// The rebuild's cause; `None` when the file's own cross-reference is the view.
    pub const fn rebuild(&self) -> Option<RebuildCause> {
        self.rebuild
    }

    pub const fn tolerances(&self) -> Tolerances {
        self.tolerances
    }

    /// This report with `more` tolerances (a later layer's kinds).
    #[must_use]
    pub const fn adding(self, more: Tolerances) -> Self {
        Self {
            rebuild: self.rebuild,
            tolerances: self.tolerances.union(more),
        }
    }

    /// Whether the document was read exactly as ISO 32000-2 says: no rebuild, no tolerance.
    pub const fn is_intact(&self) -> bool {
        self.rebuild.is_none() && self.tolerances.is_empty()
    }
}

#[cfg(test)]
mod tests {
    use super::{Tolerance, Tolerances};

    /// Every kind has its own bit, so no two kinds can be told apart only by name.
    #[test]
    fn every_kind_has_its_own_bit() {
        let mut all = Tolerances::NONE;
        for (i, k) in Tolerance::ALL.iter().enumerate() {
            assert!(!all.contains(*k), "{k:?} shares a bit");
            all = all.with(*k);
            assert_eq!(all.iter().count(), i + 1);
        }
        assert_eq!(all.iter().collect::<Vec<_>>(), Tolerance::ALL.to_vec());
        assert!(Tolerances::NONE.is_empty());
        assert_eq!(Tolerances::of(&[Tolerance::NameEscape]).iter().count(), 1);
    }
}
