//! Where a failed parse resumes (ADR 0040 rules 1 to 5; specs/core/resume.md): one row per
//! malformed path of the lexer and the parser, each pinning the bytes from the resume point to
//! the end of the input, and a near miss per row that parses.

use crate::Limits;
use crate::error::SyntaxError;
use crate::lexer::{LexBudget, ParseError, Parser, ResumeRule};

/// `parse_object` on `src` from byte 0 with the default limits.
fn parse(src: &[u8]) -> Result<crate::Object, ParseError> {
    let limits = Limits::default();
    let budget = LexBudget::new(src.len(), &limits);
    Parser::new(src, 0, &limits, &budget).parse_object()
}

use ResumeRule::{AfterReference, AfterToken, EndOfInput, Keyword, Unaccepted};

// `Malformed`'s texts, one per path.
const KEYWORD: &str = "unexpected keyword";
const KEY: &str = "dictionary key is not a name";
const END: &str = "unexpected container end";
const NO_VALUE: &str = "dictionary key without value";
const INTEGER: &str = "integer out of range";
const HEX: &str = "invalid hexadecimal string";
const GT: &str = "unexpected '>'";
const DELIMITER: &str = "unexpected delimiter";
const REFERENCE: &str = "invalid object reference";
const EOF: &str = "unexpected end of file";
const ARRAY: &str = "unterminated array";
const DICT: &str = "unterminated dictionary";
const STRING: &str = "unterminated literal string";
const HEX_EOF: &str = "unterminated hexadecimal string";

/// `(input, what, offset, rule, the input from the resume point)`. The offset is `Malformed`'s,
/// unchanged by ADR 0040. The last column pins the point to the byte: a point one byte later
/// drops the column's first byte. In every rule 1 row and in `<trailer`, the lexer's position
/// after the failure is past the point, so a scan resuming there would fail those rows.
const ROWS: &[(&str, &str, usize, ResumeRule, &str)] = &[
    // Rule 1: a keyword the grammar rejected; its first byte, after any white space or comment.
    (
        "[ trailer << /Root 1 0 R >>",
        KEYWORD,
        1,
        Keyword,
        "trailer << /Root 1 0 R >>",
    ),
    ("[ 1 0 obj", KEYWORD, 5, Keyword, "obj"),
    ("[ % c\nobj", KEYWORD, 1, Keyword, "obj"),
    ("[ 1 0 objXXXX", KEYWORD, 5, Keyword, "objXXXX"),
    ("truex", KEYWORD, 0, Keyword, "truex"),
    ("<< /A trailer >>", KEYWORD, 5, Keyword, "trailer >>"),
    ("<< trailer >>", KEY, 2, Keyword, "trailer >>"),
    ("<< endobj", KEY, 2, Keyword, "endobj"),
    // Rule 2: another token that lexed, rejected by the grammar; the byte after it.
    ("[ >>trailer << >>", END, 1, AfterToken, "trailer << >>"),
    ("]obj", END, 0, AfterToken, "obj"),
    ("<< /A ]obj", END, 5, AfterToken, "obj"),
    ("<< (x)trailer >>", KEY, 2, AfterToken, "trailer >>"),
    ("<< (1 0 obj) /X 1 >>", KEY, 2, AfterToken, " /X 1 >>"),
    ("[ (1 0 obj) >>\n", END, 11, AfterToken, "\n"),
    ("<< <41>obj", KEY, 2, AfterToken, "obj"),
    ("<< 12(x)", KEY, 2, AfterToken, "(x)"),
    ("<< 1.5/X", KEY, 2, AfterToken, "/X"),
    ("<< [obj", KEY, 2, AfterToken, "obj"),
    ("<< <<obj", KEY, 2, AfterToken, "obj"),
    ("<< ]obj", KEY, 2, AfterToken, "obj"),
    ("<< /A >>trailer", NO_VALUE, 5, AfterToken, "trailer"),
    ("[ 99999999999999999999(x)", INTEGER, 2, AfterToken, "(x)"),
    ("-9223372036854775809%c", INTEGER, 0, AfterToken, "%c"),
    // Rule 3: a token that failed to lex; the first byte it could not accept.
    ("<trailer", HEX, 1, Unaccepted, "trailer"),
    ("<41 4\ttrailer>", HEX, 1, Unaccepted, "trailer>"),
    ("[ <obj", HEX, 3, Unaccepted, "obj"),
    (">trailer", GT, 0, Unaccepted, "trailer"),
    ("[ >obj", GT, 2, Unaccepted, "obj"),
    (">", GT, 0, Unaccepted, ""),
    (")obj", DELIMITER, 0, Unaccepted, ")obj"),
    ("[ {obj", DELIMITER, 2, Unaccepted, "{obj"),
    ("<< /A }obj", DELIMITER, 6, Unaccepted, "}obj"),
    // Rule 4: a reference whose parts read but don't fit; the byte after its `R`.
    (
        "[ -1 0 R% 1 0 obj (x)\n",
        REFERENCE,
        1,
        AfterReference,
        "% 1 0 obj (x)\n",
    ),
    ("1 70000 R(x)", REFERENCE, 0, AfterReference, "(x)"),
    ("4294967296 0 R/X", REFERENCE, 0, AfterReference, "/X"),
    ("<< /A 1 -1 R>>", REFERENCE, 5, AfterReference, ">>"),
    // Rule 5: the input ends inside a value; the end of the input.
    ("", EOF, 0, EndOfInput, ""),
    ("  % c", EOF, 0, EndOfInput, ""),
    ("[ (1 0 obj)", ARRAY, 11, EndOfInput, ""),
    ("[ 1 0 R ", ARRAY, 7, EndOfInput, ""),
    ("<< /A 1", DICT, 7, EndOfInput, ""),
    ("<< /A", DICT, 5, EndOfInput, ""),
    ("(x 1 0 obj", STRING, 0, EndOfInput, ""),
    ("(x\\", STRING, 0, EndOfInput, ""),
    ("<41 4", HEX_EOF, 1, EndOfInput, ""),
];

#[test]
fn every_malformed_path_reports_its_resume_point() {
    for &(src, what, offset, rule, rest) in ROWS {
        let got = parse(src.as_bytes());
        let Err(ParseError::Malformed {
            what: got_what,
            offset: got_offset,
            resume,
        }) = got
        else {
            panic!("{src:?}: expected a malformed value, got {got:?}");
        };
        assert_eq!((got_what, got_offset), (what, offset), "{src:?}");
        assert_eq!(resume.rule(), rule, "{src:?}");
        assert_eq!(src.get(resume.at()..), Some(rest), "{src:?}");
    }
}

/// A real number lexed in full but out of range (rule 2); its text is too long for a row.
#[test]
fn a_real_out_of_range_resumes_after_its_run() {
    let mut src = b"1".to_vec();
    src.extend([b'0'; 400]);
    src.extend(b".0(x)");
    let Err(ParseError::Malformed { what, resume, .. }) = parse(&src) else {
        panic!("expected a malformed value");
    };
    assert_eq!(what, "real number out of range");
    assert_eq!(resume.rule(), AfterToken);
    assert_eq!(src.get(resume.at()..), Some(&b"(x)"[..]));
    // Near miss: a real in range parses.
    assert!(parse(b"1.0(x)").is_ok());
}

/// Each row's near miss: the input without the rule's condition parses.
#[test]
fn near_misses_parse() {
    let ok = [
        // Rule 1: the keywords the grammar takes, and a name where the keyword was.
        "[ true false null ]",
        "<< /A /trailer >>",
        "[ 1 0 R ]",
        // Rule 2: the tokens in places the grammar takes them.
        "[ << >> ]",
        "<< /A [ ] >>",
        "<< /A (x) /B <41> /C 12 /D 1.5 /E [ ] /F << >> >>",
        "[ 9223372036854775807 -9223372036854775808 ]",
        // Rule 3: the tokens that lex.
        "<41 4\t1>",
        "[ <> ]",
        "<< >> ",
        "(x) ",
        // Rule 4: the largest parts that fit.
        "[ 4294967295 65535 R ]",
        "[ 0 0 R ]",
        // Rule 5: the same values, closed.
        "[ (1 0 obj) ]",
        "<< /A 1 >>",
        "(x 1 0 obj)",
        "(x\\))",
        "<41 4>",
    ];
    for src in ok {
        assert!(
            parse(src.as_bytes()).is_ok(),
            "{src:?}: {:?}",
            parse(src.as_bytes())
        );
    }
}

/// A failure inside a container reports the inner point unchanged, however deep.
#[test]
fn an_inner_failure_keeps_its_point() {
    let src = b"<< /A [ << /B [ 1 trailer ] >> ] >>";
    let Err(ParseError::Malformed { resume, .. }) = parse(src) else {
        panic!("expected a malformed value");
    };
    assert_eq!(resume.rule(), Keyword);
    assert_eq!(src.get(resume.at()..), Some(&b"trailer ] >> ] >>"[..]));
}

/// A limit stops the parse with no resume point (nothing may go on after it), and converts to
/// the same `SyntaxError`; a malformed value converts to its `Malformed` with the same offset.
#[test]
fn a_limit_has_no_resume_point_and_conversion_keeps_the_error() {
    let deep = "[".repeat(Limits::default().max_nesting_depth.saturating_add(1));
    let err = parse(deep.as_bytes()).err();
    assert_eq!(err.as_ref().and_then(ParseError::resume), None);
    assert_eq!(
        err.map(SyntaxError::from),
        Some(SyntaxError::LimitExceeded("nesting depth"))
    );
    let err = parse(b"[ trailer").err();
    assert!(err.as_ref().and_then(ParseError::resume).is_some());
    assert_eq!(
        err.map(SyntaxError::from),
        Some(SyntaxError::Malformed {
            what: "unexpected keyword",
            offset: 1
        })
    );
}
