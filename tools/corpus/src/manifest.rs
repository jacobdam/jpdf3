//! Manifest format (specs/tooling/corpus.md, item 2): the judge's three-column TSV.

use std::collections::HashMap;

use jpdf_fsio::RepoInput;

use crate::Error;
use crate::sources::{ALLOWED_HOSTS, ARCHIVE_HOSTS, MAX_BUILD_FILE};

/// Largest manifest file we read.
pub const MAX_MANIFEST_BYTES: u64 = 32 << 20;
/// Most rows in one manifest.
pub const MAX_ROWS: usize = 200_000;
/// Longest URL.
pub const MAX_URL_BYTES: usize = 2048;
/// Largest file size a row may declare.
pub const MAX_ENTRY_BYTES: u64 = 64 << 20;
/// Largest decompressed size of an archive member (ADR 0023 item 3).
pub const MAX_MEMBER_BYTES: u64 = MAX_BUILD_FILE;
/// Largest compressed size of an archive member: 16 MiB plus 64 KiB, above deflate's
/// worst-case expansion of 16 MiB (ADR 0023 item 3).
pub const MAX_MEMBER_CSIZE: u64 = MAX_MEMBER_BYTES + (64 << 10);
/// Smallest `data` offset: a 30-byte local file header precedes the member's bytes.
pub const MIN_MEMBER_DATA: u64 = 30;
/// Longest member name.
pub const MAX_MEMBER_NAME: usize = 255;

/// How an archive member's bytes are stored (ZIP compression methods 0 and 8).
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Method {
    /// Method 0: the bytes are the file.
    Stored,
    /// Method 8: a raw deflate stream (RFC 1951).
    Deflate,
}

/// Where an archive row's file lies inside its archive (the URL's `#zip=` fragment,
/// ADR 0023 item 1).
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Member {
    /// The member's name in the archive; provenance only, never used to read anything.
    pub name: String,
    /// Absolute offset of the member's compressed bytes in the archive.
    pub data: u64,
    /// Length of the compressed bytes (≥ 1).
    pub csize: u64,
    pub method: Method,
}

impl Member {
    /// The inclusive byte range of the compressed bytes, as curl's `--range` takes it.
    /// Parsing checked `csize ≥ 1` and that `data + csize` doesn't overflow.
    pub fn range(&self) -> String {
        let last = self.data.saturating_add(self.csize).saturating_sub(1);
        format!("{}-{last}", self.data)
    }
}

/// One manifest row.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Entry {
    /// Git blob id, 40 lowercase hex digits (of the decompressed member for archive rows).
    pub blob: String,
    pub size: u64,
    /// Unencoded `https://` URL on an allowed host, as the manifest writes it (with the
    /// `#zip=` fragment on an archive row).
    pub url: String,
    /// The fragment of an archive row; `None` for a git row.
    pub member: Option<Member>,
}

impl Entry {
    /// The URL to request, percent-encoded: an archive row's URL without its fragment (the
    /// fragment is never sent).
    pub fn fetch_url(&self) -> String {
        let base = match &self.member {
            Some(_) => self
                .url
                .rsplit_once('#')
                .map_or(self.url.as_str(), |(b, _)| b),
            None => self.url.as_str(),
        };
        encode_url(base)
    }
}

/// A parsed manifest: header comments and rows, in file order.
#[derive(Debug, Clone, Default, PartialEq, Eq)]
pub struct Manifest {
    /// Comment lines without the leading `#` and one following space.
    pub comments: Vec<String>,
    pub entries: Vec<Entry>,
}

/// Parses a manifest read as a repository input (ADR 0044: only `jpdf_fsio::read_repo_input`
/// makes a `RepoInput`, so no manifest is parsed from a file opened another way). Errors name
/// the repository path.
pub fn load(input: &RepoInput) -> Result<Manifest, Error> {
    parse(&input.path().display().to_string(), input.bytes())
}

fn manifest_err(name: &str, line: usize, message: String) -> Error {
    Error::Manifest {
        manifest: name.to_string(),
        line,
        message,
    }
}

/// Parses manifest bytes; `name` is used in errors. An error names the line and what was wrong
/// with it, never bytes of the line (no field value, ADR 0044 clause 4).
pub(crate) fn parse(name: &str, bytes: &[u8]) -> Result<Manifest, Error> {
    let text = std::str::from_utf8(bytes)
        .map_err(|e| manifest_err(name, 0, format!("not UTF-8 ({e})")))?;
    let mut out = Manifest::default();
    let mut seen: HashMap<&str, (u64, usize)> = HashMap::new();
    for (i, line) in text.split('\n').enumerate() {
        let lineno = i.saturating_add(1);
        let err = |m: String| manifest_err(name, lineno, m);
        if let Some(c) = line.strip_prefix('#') {
            out.comments
                .push(c.strip_prefix(' ').unwrap_or(c).to_string());
            continue;
        }
        if line.trim().is_empty() {
            continue;
        }
        let cols: Vec<&str> = line.split('\t').collect();
        let [blob, size, url] = cols[..] else {
            return Err(err(format!(
                "expected 3 tab-separated columns, got {}",
                cols.len()
            )));
        };
        check_blob(blob).map_err(&err)?;
        let size = parse_size(size).map_err(&err)?;
        let member = check_url(url).map_err(&err)?;
        if member.is_some() && size > MAX_MEMBER_BYTES {
            return Err(err(format!(
                "archive member size is larger than {MAX_MEMBER_BYTES}"
            )));
        }
        // The judge's smoke manifest lists a few files under two names: the same blob and
        // size again is dropped; the same blob with another size is an error.
        match seen.get(blob) {
            Some(&(first, _)) if first == size => continue,
            Some(&(_, at)) => {
                return Err(err(format!(
                    "blob id listed with two sizes (first at line {at})"
                )));
            }
            None => {}
        }
        if out.entries.len() >= MAX_ROWS {
            return Err(err(format!("more than {MAX_ROWS} rows")));
        }
        seen.insert(blob, (size, lineno));
        out.entries.push(Entry {
            blob: blob.to_string(),
            size,
            url: url.to_string(),
            member,
        });
    }
    Ok(out)
}

fn check_blob(blob: &str) -> Result<(), String> {
    if blob.len() == 40
        && blob
            .bytes()
            .all(|b| b.is_ascii_digit() || (b'a'..=b'f').contains(&b))
    {
        Ok(())
    } else {
        Err("bad blob id (40 lowercase hex digits)".into())
    }
}

/// A decimal number with no sign or leading zero (so never 0), fitting `u64`.
pub(crate) fn parse_decimal(text: &str) -> Option<u64> {
    if text.is_empty() || !text.bytes().all(|b| b.is_ascii_digit()) || text.starts_with('0') {
        return None;
    }
    text.parse().ok()
}

fn parse_size(size: &str) -> Result<u64, String> {
    let n =
        parse_decimal(size).ok_or("bad size (a decimal number with no sign or leading zero)")?;
    if n > MAX_ENTRY_BYTES {
        return Err(format!("size is larger than {MAX_ENTRY_BYTES}"));
    }
    Ok(n)
}

/// Checks the URL rules: `https://<allowed host>/<path>`, ≤ 2048 bytes, no control chars.
/// On an archive host (ADR 0023 items 1 and 4) the URL must end in the `#zip=` fragment,
/// split at its last `#`, and the parsed fragment is returned; on a git host a `#` is part of
/// the path and `None` is returned.
pub fn check_url(url: &str) -> Result<Option<Member>, String> {
    if url.len() > MAX_URL_BYTES {
        return Err(format!("URL longer than {MAX_URL_BYTES} bytes"));
    }
    if url.chars().any(char::is_control) {
        return Err("URL contains a control character".into());
    }
    let rest = url.strip_prefix("https://").ok_or("URL is not https://")?;
    let (host, path) = rest.split_once('/').ok_or("URL has no path")?;
    if ARCHIVE_HOSTS.contains(&host) {
        let (path, fragment) = path
            .rsplit_once('#')
            .ok_or("archive URL has no #zip= fragment")?;
        if path.is_empty() {
            return Err("URL has no path".into());
        }
        return parse_fragment(fragment).map(Some);
    }
    if !ALLOWED_HOSTS.contains(&host) {
        return Err("URL host is not allowed".into());
    }
    if path.is_empty() {
        return Err("URL has no path".into());
    }
    Ok(None)
}

/// Parses `zip=<member name>;data=<offset>;csize=<bytes>;method=<0|8>`, keys in that order
/// (ADR 0023 item 1). The name holds no `;`, so the split is exact.
fn parse_fragment<'a>(fragment: &'a str) -> Result<Member, String> {
    let bad = |what: &str| format!("bad #zip= fragment: {what}");
    let parts: Vec<&str> = fragment.split(';').collect();
    let [name, data, csize, method] = parts[..] else {
        return Err(bad("expected zip=;data=;csize=;method="));
    };
    let value = |part: &'a str, key: &str| {
        part.strip_prefix(key)
            .ok_or_else(|| bad(&format!("expected {key}")))
    };
    let name = value(name, "zip=")?;
    check_member_name(name).map_err(|m| bad(&m))?;
    let number = |part: &'a str, key: &str| {
        let text = value(part, key)?;
        parse_decimal(text).ok_or_else(|| bad(&format!("bad number after {key}")))
    };
    let data = number(data, "data=")?;
    let csize = number(csize, "csize=")?;
    let method = match value(method, "method=")? {
        "0" => Method::Stored,
        "8" => Method::Deflate,
        _ => return Err(bad("method is not 0 or 8")),
    };
    if data < MIN_MEMBER_DATA {
        return Err(bad(&format!("data is less than {MIN_MEMBER_DATA}")));
    }
    if csize > MAX_MEMBER_CSIZE {
        return Err(bad(&format!("csize is larger than {MAX_MEMBER_CSIZE}")));
    }
    if data.checked_add(csize).is_none() {
        return Err(bad("data + csize overflows"));
    }
    Ok(Member {
        name: name.to_string(),
        data,
        csize,
        method,
    })
}

/// A member name the row form accepts: 1 to 255 bytes of printable ASCII, no `;` or `#`, no
/// leading `/`, no `..` path segment.
pub(crate) fn check_member_name(name: &str) -> Result<(), String> {
    if name.is_empty() || name.len() > MAX_MEMBER_NAME {
        return Err(format!("member name is not 1 to {MAX_MEMBER_NAME} bytes"));
    }
    if !name.bytes().all(|b| (b' '..=b'~').contains(&b)) || name.contains([';', '#']) {
        return Err("member name is not printable ASCII without ; or #".into());
    }
    if name.starts_with('/') || name.split('/').any(|seg| seg == "..") {
        return Err("member name starts with / or has a .. segment".into());
    }
    Ok(())
}

/// Percent-encodes a checked URL for fetching: in the path every byte except
/// `A–Z a–z 0–9 - _ . ~ / :` becomes `%XX` (the judge's `quote(url, safe=":/")`).
pub fn encode_url(url: &str) -> String {
    let Some(rest) = url.strip_prefix("https://") else {
        return url.to_string();
    };
    let (host, path) = rest.split_once('/').unwrap_or((rest, ""));
    let mut out = format!("https://{host}/");
    for b in path.bytes() {
        if b.is_ascii_alphanumeric() || b"-_.~/:".contains(&b) {
            out.push(char::from(b));
        } else {
            out.push_str(&format!("%{b:02X}"));
        }
    }
    out
}

/// Renders a manifest: `# ` comments, then rows.
pub fn write(m: &Manifest) -> String {
    let mut out = String::new();
    for c in &m.comments {
        out.push_str("# ");
        out.push_str(c);
        out.push('\n');
    }
    for e in &m.entries {
        out.push_str(&format!("{}\t{}\t{}\n", e.blob, e.size, e.url));
    }
    out
}

#[cfg(test)]
mod tests {
    use super::*;

    const B1: &str = "76e8430a4975ba221883c16a075a4e9fd28c66d0";
    const B2: &str = "9bd93307be15a053ae21638e1c9f5ec63cff8a23";

    fn row(blob: &str, size: &str, url: &str) -> String {
        format!("{blob}\t{size}\t{url}\n")
    }

    /// ADR 0044 clause 4: the message holds no field of the failing (last) line of 3 bytes
    /// or more, nor the line itself.
    fn no_field_in(text: &str, message: &str) {
        let line = text.lines().last().unwrap_or_default();
        assert!(!message.contains(line), "{message}");
        // Key names (and parts of them, as `size` of `csize`) are the format's, not values.
        let keys = "zip data csize method";
        for field in line
            .split(['\t', '#', ';', '='])
            .filter(|f| f.len() >= 3 && !keys.contains(f))
        {
            assert!(!message.contains(field), "{field:?} in {message}");
        }
    }

    fn err_of(text: &str) -> (usize, String) {
        match parse("m.tsv", text.as_bytes()) {
            Err(Error::Manifest { line, message, .. }) => (line, message),
            other => panic!("{text:?}: {other:?}"),
        }
    }

    #[test]
    fn valid_manifest_round_trips() {
        let text = format!(
            "# header one\n# columns: x\n{}\n{}",
            row(
                B1,
                "328400",
                "https://raw.githubusercontent.com/o/r/c/a b.pdf"
            )
            .trim_end(),
            row(B2, "1", "https://gitlab.freedesktop.org/p/t/-/raw/c/x.PDF"),
        );
        let m = parse("m.tsv", text.as_bytes()).unwrap();
        assert_eq!(m.comments, ["header one", "columns: x"]);
        assert_eq!(m.entries.len(), 2);
        assert_eq!(m.entries[0].size, 328_400);
        assert_eq!(
            m.entries[1].url,
            "https://gitlab.freedesktop.org/p/t/-/raw/c/x.PDF"
        );
        assert_eq!(parse("m.tsv", write(&m).as_bytes()).unwrap(), m);
    }

    #[test]
    fn errors_name_the_line() {
        let ok = row(B1, "5", "https://raw.githubusercontent.com/o/r/c/f.pdf");
        let cases: [(String, &str); 13] = [
            (
                format!("{B1}\t5\n"),
                "expected 3 tab-separated columns, got 2",
            ),
            (
                format!("{ok}{B2}\t5\thttps://raw.githubusercontent.com/x\tz\n"),
                "got 4",
            ),
            (
                row(
                    &B1.to_uppercase(),
                    "5",
                    "https://raw.githubusercontent.com/a",
                ),
                "bad blob id",
            ),
            (
                row(&B1[..39], "5", "https://raw.githubusercontent.com/a"),
                "bad blob id",
            ),
            (
                row(B1, "0", "https://raw.githubusercontent.com/a"),
                "bad size",
            ),
            (
                row(B1, "05", "https://raw.githubusercontent.com/a"),
                "bad size",
            ),
            (
                row(B1, "+5", "https://raw.githubusercontent.com/a"),
                "bad size",
            ),
            (
                row(B1, "67108865", "https://raw.githubusercontent.com/a"),
                "larger than",
            ),
            (
                row(B1, "5", "http://raw.githubusercontent.com/a"),
                "not https://",
            ),
            (row(B1, "5", "https://evil.example/a"), "is not allowed"),
            (
                row(B1, "5", "https://raw.githubusercontent.com.evil/a"),
                "is not allowed",
            ),
            (
                row(B1, "5", "https://raw.githubusercontent.com/"),
                "has no path",
            ),
            (
                format!(
                    "{ok}{}",
                    row(B1, "6", "https://raw.githubusercontent.com/o/r/c/g.pdf")
                ),
                "listed with two sizes",
            ),
        ];
        for (text, want) in cases {
            let (line, message) = err_of(&text);
            assert!(message.contains(want), "{text:?}: {message}");
            assert_eq!(line, text.lines().count(), "{text:?}");
            no_field_in(&text, &message);
        }
        let (_, m) = err_of(&row(B1, "5", "https://raw.githubusercontent.com/a\u{7}"));
        assert!(m.contains("control"), "{m}");
        let long = format!("https://raw.githubusercontent.com/{}", "a".repeat(2048));
        let (_, m) = err_of(&row(B1, "5", &long));
        assert!(m.contains("longer than"), "{m}");
        match parse("m.tsv", b"\xff\n") {
            Err(Error::Manifest {
                line: 0, message, ..
            }) => assert!(message.contains("UTF-8")),
            other => panic!("{other:?}"),
        }
    }

    #[test]
    fn repeated_blob_with_the_same_size_is_dropped() {
        let text = format!(
            "{}{}",
            row(B1, "5", "https://raw.githubusercontent.com/o/r/c/f.pdf"),
            row(B1, "5", "https://raw.githubusercontent.com/o/r/c/copy.pdf")
        );
        let m = parse("m", text.as_bytes()).unwrap();
        assert_eq!(m.entries.len(), 1);
        assert!(m.entries[0].url.ends_with("/f.pdf"));
    }

    #[test]
    fn size_cap_is_inclusive() {
        let text = row(B1, "67108864", "https://raw.githubusercontent.com/a");
        assert_eq!(
            parse("m", text.as_bytes()).unwrap().entries[0].size,
            MAX_ENTRY_BYTES
        );
    }

    #[test]
    fn row_cap() {
        let mut text = String::new();
        for i in 0..=MAX_ROWS {
            text.push_str(&row(
                &format!("{i:040x}"),
                "1",
                "https://raw.githubusercontent.com/a",
            ));
        }
        let (line, m) = err_of(&text);
        assert_eq!(line, MAX_ROWS + 1);
        assert!(m.contains("more than 200000 rows"), "{m}");
        let at_cap: String = text
            .lines()
            .take(MAX_ROWS)
            .map(|l| format!("{l}\n"))
            .collect();
        assert_eq!(
            parse("m", at_cap.as_bytes()).unwrap().entries.len(),
            MAX_ROWS
        );
    }

    /// A marker string in each field that can fail never reaches the error (ADR 0044
    /// clause 4), and neither does a failing number.
    #[test]
    fn errors_hold_no_field_values() {
        const MK: &str = "MARKERxyz";
        let git = "https://raw.githubusercontent.com/o/r/c/f.pdf";
        let a = |frag: &str| format!("{ARCH}#{frag}");
        let ok = "data=30;csize=1;method=8";
        let rows = [
            row(&format!("{MK}{}", &B1[9..]), "5", git),
            row(B1, &format!("5{MK}"), git),
            row(B1, "99999999999", git),
            row(B1, "5", &format!("http://{MK}/a")),
            row(B1, "5", &format!("https://{MK}.example/a")),
            row(
                B1,
                "5",
                &format!("https://raw.githubusercontent.com/{MK}\u{7}"),
            ),
            row(
                B1,
                "5",
                &format!("https://digitalcorpora.s3.amazonaws.com/{MK}"),
            ),
            row(B1, "5", &a(&format!("zip={MK}é;{ok}"))),
            row(B1, "5", &a(&format!("zip=../{MK};{ok}"))),
            row(B1, "5", &a(&format!("zip=a;data=0{MK};csize=1;method=8"))),
            row(B1, "5", &a(&format!("zip=a;data=30;csize=1;method={MK}"))),
            row(B1, "5", &a(&format!("{MK}=a;{ok}"))),
            row(B1, "5", &a("zip=a;data=29;csize=1;method=8")),
            row(B1, "5", &a("zip=a;data=30;csize=99999999999;method=8")),
            row(B1, "16777299", &a(&format!("zip=a;{ok}"))),
            format!("{}{}", row(B1, "5", git), row(B1, "77777", git)),
        ];
        for text in rows {
            let (_, message) = err_of(&text);
            for leak in [MK, "29;", "99999999999", "16777299", "77777", "\u{7}"] {
                assert!(!message.contains(leak), "{leak:?} in {message}");
            }
            no_field_in(&text, &message);
        }
        // Short numbers can't be told apart by a marker: the whole message is pinned.
        for (frag, want) in [
            (
                "zip=a;data=29;csize=1;method=8",
                "bad #zip= fragment: data is less than 30",
            ),
            (
                "zip=a;data=30;csize=0;method=8",
                "bad #zip= fragment: bad number after csize=",
            ),
            (
                "zip=a;data=07;csize=1;method=8",
                "bad #zip= fragment: bad number after data=",
            ),
            (
                "zip=a;data=30;csize=1;method=1",
                "bad #zip= fragment: method is not 0 or 8",
            ),
            (
                "zip=a;data=30;csize=1;method=08",
                "bad #zip= fragment: method is not 0 or 8",
            ),
        ] {
            assert_eq!(
                err_of(&row(B1, "5", &a(frag))),
                (1, want.to_string()),
                "{frag}"
            );
        }
        assert_eq!(
            err_of(&row(
                B1,
                "5",
                &a(&format!("zip=a;data={};csize=1;method=8", u64::MAX))
            )),
            (1, "bad #zip= fragment: data + csize overflows".to_string())
        );
        assert_eq!(
            err_of(&row(B1, "5", &a("zip=a;data=30;csize=+1;method=8"))),
            (1, "bad #zip= fragment: bad number after csize=".to_string())
        );
        for (size, want) in [
            (
                "+5",
                "bad size (a decimal number with no sign or leading zero)",
            ),
            (
                "0",
                "bad size (a decimal number with no sign or leading zero)",
            ),
            (
                "05",
                "bad size (a decimal number with no sign or leading zero)",
            ),
        ] {
            assert_eq!(err_of(&row(B1, size, git)), (1, want.to_string()), "{size}");
        }
        let (line, m) = err_of(&format!("{}\n{}", row(B1, "5", git), row(B1, "6", git)));
        assert_eq!(
            (line, m.as_str()),
            (3, "blob id listed with two sizes (first at line 1)")
        );
    }

    const ARCH: &str =
        "https://digitalcorpora.s3.amazonaws.com/corpora/files/govdocs1/zipfiles/000.zip";

    fn member_of(url: &str) -> Result<Option<Member>, String> {
        check_url(url)
    }

    #[test]
    fn archive_rows_parse_their_fragment() {
        let url = format!("{ARCH}#zip=000/000123.pdf;data=30;csize=7;method=8");
        let text = row(B1, "16777216", &url);
        let m = parse("m", text.as_bytes()).unwrap();
        let e = &m.entries[0];
        assert_eq!(
            e.member,
            Some(Member {
                name: "000/000123.pdf".into(),
                data: 30,
                csize: 7,
                method: Method::Deflate,
            })
        );
        assert_eq!(e.url, url, "the manifest keeps the whole URL");
        assert_eq!(e.fetch_url(), ARCH, "the fragment is never sent");
        assert_eq!(e.member.as_ref().unwrap().range(), "30-36");
        assert_eq!(parse("m", write(&m).as_bytes()).unwrap(), m);
        // Stored, a name with spaces and inner dots, and the largest bounds.
        let max = format!(
            "{ARCH}#zip=a b/x..y.PDF;data={};csize={MAX_MEMBER_CSIZE};method=0",
            u64::MAX - MAX_MEMBER_CSIZE
        );
        let got = member_of(&max).unwrap().unwrap();
        assert_eq!(got.method, Method::Stored);
        assert_eq!(
            got.range(),
            format!("{}-{}", u64::MAX - MAX_MEMBER_CSIZE, u64::MAX - 1)
        );
        let long_name = format!("{ARCH}#zip={};data=30;csize=1;method=0", "n".repeat(255));
        assert_eq!(member_of(&long_name).unwrap().unwrap().name.len(), 255);
        // The fragment starts at the last `#`: an earlier one is part of the archive path.
        let hashed =
            "https://digitalcorpora.s3.amazonaws.com/a#b.zip#zip=a;data=30;csize=1;method=0";
        let e = &parse("m", row(B1, "1", hashed).as_bytes()).unwrap().entries[0];
        assert_eq!(e.member.as_ref().unwrap().name, "a");
        assert_eq!(
            e.fetch_url(),
            "https://digitalcorpora.s3.amazonaws.com/a%23b.zip"
        );
        // A git row keeps its `#` in the path and is never an archive row.
        let git = "https://raw.githubusercontent.com/o/r/c/empty#zip=a;data=30;csize=1;method=0";
        assert_eq!(member_of(git), Ok(None));
        let e = &parse("m", row(B1, "5", git).as_bytes()).unwrap().entries[0];
        assert_eq!(e.member, None);
        assert!(
            e.fetch_url()
                .ends_with("/empty%23zip%3Da%3Bdata%3D30%3Bcsize%3D1%3Bmethod%3D0")
        );
    }

    #[test]
    fn archive_row_errors() {
        let f = |frag: &str| format!("{ARCH}#{frag}");
        let ok = "data=30;csize=1;method=8";
        let cases: Vec<(String, &str)> = vec![
            (ARCH.to_string(), "has no #zip= fragment"),
            (
                "https://digitalcorpora.s3.amazonaws.com/#zip=a;data=30;csize=1;method=8".into(),
                "has no path",
            ),
            (f(&format!("zip=;{ok}")), "member name is not 1 to 255"),
            (f(&format!("zip={};{ok}", "n".repeat(256))), "not 1 to 255"),
            (
                f(&format!("zip=a;b;{ok}")),
                "expected zip=;data=;csize=;method=",
            ),
            (f("zip=a;data=30;csize=1"), "expected zip=;data="),
            (f(&format!("zip=a;{ok};method=0")), "expected zip=;data="),
            (f(&format!("name=a;{ok}")), "expected zip="),
            (f("zip=a;csize=1;data=30;method=8"), "expected data="),
            (f("zip=a;data=30;size=1;method=8"), "expected csize="),
            (f("zip=a;data=30;csize=1;m=8"), "expected method="),
            (f(&format!("zip=/a;{ok}")), "starts with /"),
            (f(&format!("zip=a/../b;{ok}")), ".. segment"),
            (f(&format!("zip=../a;{ok}")), ".. segment"),
            (f(&format!("zip=a/..;{ok}")), ".. segment"),
            (f(&format!("zip=..;{ok}")), ".. segment"),
            (
                f(&format!("zip={};{ok}", char::from(0xe9))),
                "not printable ASCII",
            ),
            (f("zip=a;data=29;csize=1;method=8"), "data is less than 30"),
            (
                f("zip=a;data=030;csize=1;method=8"),
                "bad number after data=",
            ),
            (
                f("zip=a;data=30;csize=0;method=8"),
                "bad number after csize=",
            ),
            (f("zip=a;data=30;csize=+1;method=8"), "bad number"),
            (f("zip=a;data=30;csize=;method=8"), "bad number"),
            (
                f("zip=a;data=99999999999999999999;csize=1;method=8"),
                "bad number",
            ),
            (
                f(&format!(
                    "zip=a;data=30;csize={};method=8",
                    MAX_MEMBER_CSIZE + 1
                )),
                "is larger than 16842752",
            ),
            (
                f(&format!("zip=a;data={};csize=1;method=8", u64::MAX)),
                "data + csize overflows",
            ),
            (f("zip=a;data=30;csize=1;method=1"), "method is not 0 or 8"),
            (f("zip=a;data=30;csize=1;method=08"), "is not 0 or 8"),
            (
                "http://digitalcorpora.s3.amazonaws.com/x.zip#zip=a;data=30;csize=1;method=8"
                    .into(),
                "not https://",
            ),
            (
                "https://downloads.digitalcorpora.org/x.zip#zip=a;data=30;csize=1;method=8".into(),
                "is not allowed",
            ),
            (
                "https://digitalcorpora.s3.amazonaws.com.evil/x.zip#zip=a;data=30;csize=1;method=8"
                    .into(),
                "is not allowed",
            ),
        ];
        for (url, want) in cases {
            let text = row(B1, "5", &url);
            let (line, message) = err_of(&text);
            assert!(message.contains(want), "{url:?}: {message}");
            assert_eq!(line, 1, "{url:?}");
            no_field_in(&text, &message);
        }
        // The 2048-byte URL limit counts the whole URL, fragment included.
        let frag = format!("#zip=a;{ok}");
        let pad = |len: usize| {
            let head = "https://digitalcorpora.s3.amazonaws.com/";
            let url = format!("{head}{}{frag}", "p".repeat(len - head.len() - frag.len()));
            assert_eq!(url.len(), len);
            url
        };
        assert!(parse("m", row(B1, "5", &pad(2048)).as_bytes()).is_ok());
        let (_, m) = err_of(&row(B1, "5", &pad(2049)));
        assert!(m.contains("longer than 2048"), "{m}");
        // A `#` in the name: the split at the last `#` leaves no `zip=` key.
        let (_, m) = err_of(&row(B1, "5", &f(&format!("zip=a#b;{ok}"))));
        assert!(m.contains("expected zip="), "{m}");
        // The member size bound is 16 MiB, below the 64 MiB of git rows.
        let url = f(&format!("zip=a;{ok}"));
        let (_, m) = err_of(&row(B1, "16777217", &url));
        assert!(
            m.contains("archive member size is larger than 16777216") && !m.contains("16777217"),
            "{m}"
        );
        assert!(
            parse(
                "m",
                row(B1, "16777217", "https://raw.githubusercontent.com/a").as_bytes()
            )
            .is_ok()
        );
    }

    #[test]
    fn encoding_matches_the_judges_quote() {
        // urllib.parse.quote(url, safe=":/") for each input.
        for (raw, want) in [
            (
                "https://raw.githubusercontent.com/o/r/c/test/a b.pdf",
                "https://raw.githubusercontent.com/o/r/c/test/a%20b.pdf",
            ),
            (
                "https://raw.githubusercontent.com/o/r/c/100%.pdf",
                "https://raw.githubusercontent.com/o/r/c/100%25.pdf",
            ),
            (
                "https://raw.githubusercontent.com/o/r/c/é#?&+=~_-.pdf",
                "https://raw.githubusercontent.com/o/r/c/%C3%A9%23%3F%26%2B%3D~_-.pdf",
            ),
            (
                "https://gitlab.freedesktop.org/p/t/-/raw/c/ISO 32000-2/x(1):.pdf",
                "https://gitlab.freedesktop.org/p/t/-/raw/c/ISO%2032000-2/x%281%29:.pdf",
            ),
        ] {
            assert_eq!(encode_url(raw), want);
        }
    }
}
