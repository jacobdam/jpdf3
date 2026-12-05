//! Password candidates (ADR 0022 point 1): revisions 2 to 4 (ISO 32000-2 §7.6.4.3.2) and 5
//! and 6 (§7.6.4.3.3).

use crate::CryptError;
use crate::secret::Secret;

/// The longest password text the engine takes, in bytes of UTF-8 (ADR 0022 point 1). A
/// longer one is [`CryptError::PasswordInputTooLong`] before any work.
pub const MAX_PASSWORD_INPUT_BYTES: usize = 1024;

/// A password for revisions 2 to 4, cut to 32 bytes and not yet padded.
pub(crate) type Candidate = Secret<32>;

/// A password for revisions 5 and 6, cut to 127 bytes.
pub(crate) type AesCandidate = Secret<127>;

/// The length check every revision makes first: [`CryptError::PasswordInputTooLong`] past
/// [`MAX_PASSWORD_INPUT_BYTES`]. No password from the caller is the empty password.
pub(crate) fn text(password: Option<&str>) -> Result<&str, CryptError> {
    let text = password.unwrap_or("");
    if text.len() > MAX_PASSWORD_INPUT_BYTES {
        return Err(CryptError::PasswordInputTooLong);
    }
    Ok(text)
}

/// The candidate of `text` for revisions 5 and 6: its UTF-8 bytes cut to 127 bytes (a cut may
/// fall inside a character, as qpdf 12.4.2 and mutool 1.28.6 cut). ADR 0022 point 1 names two,
/// (a) the text prepared with SASLprep and (b) its UTF-8 bytes when they differ; until the
/// SASLprep task, (a) exists only for printable ASCII text, where SASLprep changes nothing, so
/// it is (b) and one candidate is all there is.
pub(crate) fn aes_candidate(text: &str) -> AesCandidate {
    Secret::from_prefix(text.as_bytes())
}

/// The candidates of `text`, in the order they are tried: (a) the text in PDFDocEncoding
/// when every character has a code there, (b) its UTF-8 bytes when they differ from (a).
/// Each is cut to 32 bytes, and the two are compared after the cut, so the same bytes are
/// never checked twice. No password from the caller is the empty password.
pub(crate) fn candidates(text: Option<&str>) -> Result<Candidates, CryptError> {
    let text = self::text(text)?;
    let utf8 = Secret::from_prefix(text.as_bytes());
    Ok(
        match pdfdoc(text).filter(|d| d.as_slice() != utf8.as_slice()) {
            Some(doc) => Candidates([Some(doc), Some(utf8)]),
            None => Candidates([Some(utf8), None]),
        },
    )
}

/// One or two candidates, in order, held without a heap allocation.
pub(crate) struct Candidates([Option<Candidate>; 2]);

impl Candidates {
    pub(crate) fn iter(&self) -> impl Iterator<Item = &Candidate> {
        self.0.iter().flatten()
    }
}

/// `text` in PDFDocEncoding, cut to 32 bytes, or `None` when a character has no code there.
/// Every character is checked, also those after the cut. The bytes go straight into a
/// `Secret`, so they are wiped on drop also when a later character has no code.
fn pdfdoc(text: &str) -> Option<Candidate> {
    let mut out = Secret::from_prefix(&[]);
    for c in text.chars() {
        out.push(pdfdoc_byte(c)?);
    }
    Some(out)
}

/// The PDFDocEncoding code of `c` (ISO 32000-2 Annex D, Table D.2), as qpdf 12.4.2 writes a
/// password after a non-ASCII character (checked with qpdf for U+0001 to U+007F except U+000A,
/// U+0080 to U+00FF and the 40 below): U+0000 to U+0017 and U+0020 to U+007E are themselves,
/// U+00A1 to U+00FF are themselves except U+00AD, and these 40 characters have the codes 0x18
/// to 0x1F and 0x80 to 0xA0.
fn pdfdoc_byte(c: char) -> Option<u8> {
    let u = u32::from(c);
    if u < 0x18 || (0x20..=0x7E).contains(&u) || (0xA1..=0xFF).contains(&u) && u != 0xAD {
        return u8::try_from(u).ok();
    }
    SPECIALS
        .iter()
        .find(|(ch, _)| *ch == c)
        .map(|(_, code)| *code)
}

const SPECIALS: [(char, u8); 40] = [
    ('\u{02D8}', 0x18), // breve
    ('\u{02C7}', 0x19), // caron
    ('\u{02C6}', 0x1A), // circumflex
    ('\u{02D9}', 0x1B), // dotaccent
    ('\u{02DD}', 0x1C), // hungarumlaut
    ('\u{02DB}', 0x1D), // ogonek
    ('\u{02DA}', 0x1E), // ring
    ('\u{02DC}', 0x1F), // tilde
    ('\u{2022}', 0x80), // bullet
    ('\u{2020}', 0x81), // dagger
    ('\u{2021}', 0x82), // daggerdbl
    ('\u{2026}', 0x83), // ellipsis
    ('\u{2014}', 0x84), // emdash
    ('\u{2013}', 0x85), // endash
    ('\u{0192}', 0x86), // florin
    ('\u{2044}', 0x87), // fraction
    ('\u{2039}', 0x88), // guilsinglleft
    ('\u{203A}', 0x89), // guilsinglright
    ('\u{2212}', 0x8A), // minus
    ('\u{2030}', 0x8B), // perthousand
    ('\u{201E}', 0x8C), // quotedblbase
    ('\u{201C}', 0x8D), // quotedblleft
    ('\u{201D}', 0x8E), // quotedblright
    ('\u{2018}', 0x8F), // quoteleft
    ('\u{2019}', 0x90), // quoteright
    ('\u{201A}', 0x91), // quotesinglbase
    ('\u{2122}', 0x92), // trademark
    ('\u{FB01}', 0x93), // fi
    ('\u{FB02}', 0x94), // fl
    ('\u{0141}', 0x95), // Lslash
    ('\u{0152}', 0x96), // OE
    ('\u{0160}', 0x97), // Scaron
    ('\u{0178}', 0x98), // Ydieresis
    ('\u{017D}', 0x99), // Zcaron
    ('\u{0131}', 0x9A), // dotlessi
    ('\u{0142}', 0x9B), // lslash
    ('\u{0153}', 0x9C), // oe
    ('\u{0161}', 0x9D), // scaron
    ('\u{017E}', 0x9E), // zcaron
    ('\u{20AC}', 0xA0), // Euro
];
