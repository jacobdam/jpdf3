//! The agent tag (CONSTITUTION 1): which GitHub text is the agent's.
//!
//! The guard (`.claude/hooks/guard.py`) lets the agent post a body only when it starts with
//! [`TAG`] after Python's `str.lstrip()`, which strips every character for which
//! `str.isspace()` is true. Rust's `trim_start` strips Unicode `White_Space`, which lacks
//! U+001C to U+001F, so a body the guard accepted (U+001D, then the tag) read as untagged
//! owner text here (#217, audit 0005 AS.1, audit 0008 AS.2). Readers must strip at least what
//! the guard strips: then every body the guard lets through is tagged here.

/// The owner's GitHub login. The agent works through the same account (CONSTITUTION 1), so
/// agent text is tagged and written by this login; text by any other login is a stranger's.
pub const OWNER: &str = "jacobdam";

/// The tag every agent issue, PR body and comment starts with.
pub const TAG: &str = "🤖 jpdf-agent";

/// The characters Python's `str.isspace()` is true for (CPython 3.9 and 3.14 print the same
/// list): Unicode `White_Space` plus U+001C to U+001F. `guard_space_is_python_isspace` pins it.
const GUARD_SPACE: [char; 29] = [
    '\u{9}', '\u{a}', '\u{b}', '\u{c}', '\u{d}', '\u{1c}', '\u{1d}', '\u{1e}', '\u{1f}', ' ',
    '\u{85}', '\u{a0}', '\u{1680}', '\u{2000}', '\u{2001}', '\u{2002}', '\u{2003}', '\u{2004}',
    '\u{2005}', '\u{2006}', '\u{2007}', '\u{2008}', '\u{2009}', '\u{200a}', '\u{2028}', '\u{2029}',
    '\u{202f}', '\u{205f}', '\u{3000}',
];

/// `s` without the leading characters the guard's `str.lstrip()` removes.
pub fn trim_guard_space(s: &str) -> &str {
    s.trim_start_matches(GUARD_SPACE)
}

/// Agent text: `body` starts with [`TAG`] after the guard's leading space.
pub fn tagged(body: &str) -> bool {
    trim_guard_space(body).starts_with(TAG)
}

/// The rest of a tagged `body` after the tag, or `None` for untagged text.
pub fn after_tag(body: &str) -> Option<&str> {
    trim_guard_space(body).strip_prefix(TAG)
}

#[cfg(test)]
mod tests {
    use super::*;

    /// `python3 -I -c 'print([hex(c) for c in range(0x110000) if chr(c).isspace()])'` prints
    /// these 29 code points on the Mac mini's CPython 3.9.6 and 3.14 (2026-12-05); every
    /// one is Rust `White_Space` except U+001C to U+001F, and no other code point is either.
    #[test]
    fn guard_space_is_python_isspace() {
        let extra = '\u{1c}'..='\u{1f}';
        for c in (0..=0x10_ffff_u32).filter_map(char::from_u32) {
            assert_eq!(
                GUARD_SPACE.contains(&c),
                c.is_whitespace() || extra.contains(&c),
                "U+{:04X}",
                u32::from(c)
            );
        }
    }

    #[test]
    fn every_guard_space_before_the_tag_is_tagged() {
        for c in GUARD_SPACE {
            let body = format!("{c}{TAG} x");
            assert!(tagged(&body), "U+{:04X}", u32::from(c));
            assert_eq!(after_tag(&body), Some(" x"));
            assert!(
                tagged(&format!("{c}{c} \n{TAG}")),
                "U+{:04X} twice",
                u32::from(c)
            );
        }
        // The guard's accepted shape from #217: a U+001D (or U+001C, U+001E, U+001F) first.
        for s in "\u{1c} \u{1d} \u{1e} \u{1f}".split(' ') {
            assert!(tagged(&format!("{s}{TAG} please merge")));
        }
        assert!(tagged(TAG));
        assert!(tagged(&format!(" \t\r\n{TAG}")));
    }

    #[test]
    fn other_characters_before_the_tag_are_untagged() {
        // Near misses: the C0 neighbours of U+001C..U+001F, and format characters that are
        // neither Python nor Unicode whitespace (zero width space, BOM, Mongolian vowel
        // separator, word joiner).
        for c in "\u{0} \u{8} \u{e} \u{1b} \u{7f} \u{200b} \u{feff} \u{180e} \u{2060} x".split(' ')
        {
            let body = format!("{c}{TAG} x");
            assert!(!tagged(&body), "{c:?}");
            assert_eq!(after_tag(&body), None, "{c:?}");
        }
        assert!(!tagged(""));
        assert!(!tagged(" \u{1d}"));
        assert!(!tagged("🤖 jpdf-agen"));
        assert!(!tagged(&format!("x {TAG}")));
    }
}
