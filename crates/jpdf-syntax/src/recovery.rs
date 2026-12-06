//! The recovery report: what a reader accepted that ISO 32000-2 doesn't allow. ADR 0021 point 6;
//! the tolerances, their readings and their fixtures are listed in specs/core/recovery.md.

/// Why the rebuild replaced the file's cross-reference (ADR 0021 point 2). No reader starts the
/// rebuild yet (#577 builds it), so [`Recovery::rebuild`] is always `None` today.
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
    /// An entry the open used whose offset doesn't hold its object.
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
    /// An in-use entry whose offset is at or past the end of the file, read as free (#78).
    OffsetPastEnd,
    /// The `/Root` or `/Size` the reader keeps is not the newest trailer's own first entry: the
    /// newest has none, or a first one that is not usable, and a later entry or an older
    /// trailer gives it (§7.5.6; #78).
    TrailerEntryFallback,
    /// No trailer of the chain has an integer `/Size` (§7.5.5, Table 15).
    SizeMissing,
    /// An in-use entry whose number is `/Size` or more (§7.5.5, Table 15; #558 item 3).
    SizeTooSmall,
    /// The newest trailer with an `/Encrypt` key holds a lone `null`, which makes the document
    /// unencrypted although an older trailer has an `/Encrypt` value (#861, ADR 0022 point 5).
    EncryptNullOverOlder,
    /// A trailer has `/XRefStm`, which this reader doesn't read (§7.5.8.4; #575).
    XRefStmIgnored,
    /// An encrypted document's `/Encrypt` comes from an older trailer: every newer one has no
    /// `/Encrypt` key, or a lone `null` that decides nothing, since the newest trailer has no
    /// single `/Root` reference (§7.5.6 asks an update to repeat it; ADR 0022 point 5, #869).
    EncryptFromOlderTrailer,
    /// The trailer an encrypted document's `/Encrypt` comes from has no first `/ID` string
    /// (Table 15 requires `/ID` with `/Encrypt`): it comes from the newest trailer with one, or
    /// is the empty string (ADR 0022 point 5).
    IdMissing,
    /// A `#` in a name not followed by two hexadecimal digits, kept as `#`, or a `#00`, read as
    /// a 0 byte (§7.3.5).
    NameEscape,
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
}

impl Tolerance {
    /// Every kind, in declaration order.
    pub const ALL: [Self; 17] = [
        Self::StartxrefLayout,
        Self::XrefEntryLayout,
        Self::OffsetBeforeToken,
        Self::OffsetPastEnd,
        Self::TrailerEntryFallback,
        Self::SizeMissing,
        Self::SizeTooSmall,
        Self::EncryptNullOverOlder,
        Self::XRefStmIgnored,
        Self::EncryptFromOlderTrailer,
        Self::IdMissing,
        Self::NameEscape,
        Self::CatalogType,
        Self::PageTreeRootType,
        Self::UntypedPage,
        Self::PageCountMismatch,
        Self::PermissionsOutOfRange,
    ];

    const fn bit(self) -> u32 {
        1u32 << match self {
            Self::StartxrefLayout => 0,
            Self::XrefEntryLayout => 1,
            Self::OffsetBeforeToken => 2,
            Self::OffsetPastEnd => 3,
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
            Self::EncryptFromOlderTrailer => 15,
            Self::IdMissing => 16,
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
