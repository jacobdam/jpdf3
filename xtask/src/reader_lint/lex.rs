//! The tokenizer of `cargo xtask reader-lint` (specs/tooling/reader-lint.md, Behavior item 1):
//! Rust source to a list of tokens with their line, comments dropped. It reads only what the
//! lint needs to tell code from text: comments (nested block comments too), string, byte,
//! C and raw string literals, character literals and lifetimes. A file it can't read that way
//! (an unterminated literal or comment, unbalanced brackets) is an error, which fails the run.

/// What a token is.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Kind {
    /// An identifier or keyword; a raw identifier keeps its `r#`.
    Ident,
    /// Punctuation: one character, or one of [`MULTI`].
    Punct,
    /// A string literal of any kind; `text` is what lies between its quotes.
    Str,
    /// A number or character literal.
    Lit,
    /// A lifetime or loop label.
    Life,
}

/// One token.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Tok {
    pub kind: Kind,
    pub text: String,
    pub line: usize,
}

impl Tok {
    /// Whether this is punctuation `p`.
    pub fn is(&self, p: &str) -> bool {
        self.kind == Kind::Punct && self.text == p
    }

    /// Whether this is identifier (or keyword) `w`.
    pub fn word(&self, w: &str) -> bool {
        self.kind == Kind::Ident && self.text == w
    }
}

/// Punctuation kept as one token, longest first. `=` alone is then always an assignment or a
/// `let`'s `=`, and `=>` always an arm's arrow.
const MULTI: [&str; 11] = [
    "..=", "...", "=>", "::", "..", "==", "!=", "<=", ">=", "->", "&&",
];

/// The tokens of `src`, or why it can't be read.
pub fn lex(src: &str) -> Result<Vec<Tok>, String> {
    let c: Vec<char> = src.chars().collect();
    let mut out = Vec::new();
    let (mut i, mut line) = (0usize, 1usize);
    while let Some(&ch) = c.get(i) {
        let next = c.get(i + 1).copied();
        if ch == '\n' {
            line += 1;
            i += 1;
        } else if ch.is_whitespace() {
            i += 1;
        } else if ch == '/' && next == Some('/') {
            while c.get(i).is_some_and(|&x| x != '\n') {
                i += 1;
            }
        } else if ch == '/' && next == Some('*') {
            i = block_comment(&c, i, &mut line)?;
        } else if ch == '"' {
            let start = line;
            let (end, text) = quoted(&c, i, &mut line)?;
            out.push(tok(Kind::Str, text, start));
            i = end;
        } else if ch == '\'' {
            i = quote(&c, i, line, &mut out)?;
        } else if ch.is_alphabetic() || ch == '_' {
            i = word(&c, i, &mut line, &mut out)?;
        } else if ch.is_ascii_digit() {
            let start = i;
            i += 1;
            while let Some(&x) = c.get(i) {
                let float = x == '.' && c.get(i + 1).is_some_and(char::is_ascii_digit);
                if x.is_alphanumeric() || x == '_' || float {
                    i += 1;
                } else {
                    break;
                }
            }
            out.push(tok(Kind::Lit, c[start..i].iter().collect(), line));
        } else {
            let rest: String = c[i..c.len().min(i + 3)].iter().collect();
            let p = MULTI
                .iter()
                .find(|m| rest.starts_with(*m))
                .map_or_else(|| ch.to_string(), |m| (*m).to_owned());
            i += p.chars().count();
            out.push(tok(Kind::Punct, p, line));
        }
    }
    Ok(out)
}

fn tok(kind: Kind, text: String, line: usize) -> Tok {
    Tok { kind, text, line }
}

/// Past a block comment opening at `i`, nested ones included.
fn block_comment(c: &[char], mut i: usize, line: &mut usize) -> Result<usize, String> {
    let start = *line;
    let mut depth = 0usize;
    loop {
        match (c.get(i), c.get(i + 1)) {
            (None, _) => return Err(format!("line {start}: unterminated block comment")),
            (Some('/'), Some('*')) => {
                depth += 1;
                i += 2;
            }
            (Some('*'), Some('/')) => {
                depth -= 1;
                i += 2;
                if depth == 0 {
                    return Ok(i);
                }
            }
            (Some(x), _) => {
                if *x == '\n' {
                    *line += 1;
                }
                i += 1;
            }
        }
    }
}

/// A `"`-quoted literal opening at `i`: where it ends, and its text.
fn quoted(c: &[char], i: usize, line: &mut usize) -> Result<(usize, String), String> {
    let start = *line;
    let mut j = i + 1;
    loop {
        match c.get(j) {
            None => return Err(format!("line {start}: unterminated string")),
            Some('"') => return Ok((j + 1, c[i + 1..j].iter().collect())),
            Some('\\') => {
                if c.get(j + 1) == Some(&'\n') {
                    *line += 1;
                }
                j += 2;
            }
            Some(x) => {
                if *x == '\n' {
                    *line += 1;
                }
                j += 1;
            }
        }
    }
}

/// A raw string whose `#`s start at `i` (just past its `r`): where it ends, and its text.
fn raw(c: &[char], i: usize, line: &mut usize) -> Result<(usize, String), String> {
    let start = *line;
    let mut j = i;
    while c.get(j) == Some(&'#') {
        j += 1;
    }
    let hashes = j - i;
    if c.get(j) != Some(&'"') {
        return Err(format!("line {start}: a raw string with no opening quote"));
    }
    let open = j + 1;
    j = open;
    loop {
        match c.get(j) {
            None => return Err(format!("line {start}: unterminated raw string")),
            Some('"') if (1..=hashes).all(|k| c.get(j + k) == Some(&'#')) => {
                return Ok((j + 1 + hashes, c[open..j].iter().collect()));
            }
            Some(x) => {
                if *x == '\n' {
                    *line += 1;
                }
                j += 1;
            }
        }
    }
}

/// A `'` at `i`: a character literal (`'x'`, `'\n'`, `'\u{..}'`) or a lifetime (`'a`).
fn quote(c: &[char], i: usize, line: usize, out: &mut Vec<Tok>) -> Result<usize, String> {
    let (end, kind) = char_or_life(c, i).ok_or_else(|| format!("line {line}: a stray `'`"))?;
    out.push(tok(kind, c[i..end].iter().collect(), line));
    Ok(end)
}

/// Where the character literal or lifetime starting with the `'` at `i` ends, and which it is.
fn char_or_life(c: &[char], i: usize) -> Option<(usize, Kind)> {
    match (c.get(i + 1), c.get(i + 2)) {
        (Some('\\'), _) => {
            // An escape: the literal ends at the next `'` after the escaped character.
            let mut j = i + 3;
            while c.get(j).is_some_and(|&x| x != '\'' && x != '\n') {
                j += 1;
            }
            (c.get(j) == Some(&'\'')).then_some((j + 1, Kind::Lit))
        }
        (Some(x), Some('\'')) if *x != '\n' => Some((i + 3, Kind::Lit)),
        (Some(x), _) if x.is_alphabetic() || *x == '_' => {
            let mut j = i + 2;
            while c.get(j).is_some_and(|&y| y.is_alphanumeric() || y == '_') {
                j += 1;
            }
            Some((j, Kind::Life))
        }
        _ => None,
    }
}

/// An identifier at `i`, or the literal it prefixes (`b"…"`, `c"…"`, `b'…'`, `r"…"`,
/// `r#"…"#`, `br…`, `cr…`), or a raw identifier (`r#match`).
fn word(c: &[char], i: usize, line: &mut usize, out: &mut Vec<Tok>) -> Result<usize, String> {
    let mut j = i;
    while c.get(j).is_some_and(|&x| x.is_alphanumeric() || x == '_') {
        j += 1;
    }
    let w: String = c[i..j].iter().collect();
    let start = *line;
    match (w.as_str(), c.get(j), c.get(j + 1)) {
        ("b" | "c", Some('"'), _) => {
            let (end, text) = quoted(c, j, line)?;
            out.push(tok(Kind::Str, text, start));
            Ok(end)
        }
        ("b", Some('\''), _) => {
            let (end, _) =
                char_or_life(c, j).ok_or_else(|| format!("line {start}: a bad byte literal"))?;
            out.push(tok(Kind::Lit, c[i..end].iter().collect(), start));
            Ok(end)
        }
        ("r" | "br" | "cr", Some('"'), _) | ("r" | "br" | "cr", Some('#'), Some('"' | '#')) => {
            let (end, text) = raw(c, j, line)?;
            out.push(tok(Kind::Str, text, start));
            Ok(end)
        }
        ("r", Some('#'), Some(x)) if x.is_alphabetic() || *x == '_' => {
            let mut k = j + 1;
            while c.get(k).is_some_and(|&y| y.is_alphanumeric() || y == '_') {
                k += 1;
            }
            out.push(tok(Kind::Ident, c[i..k].iter().collect(), start));
            Ok(k)
        }
        _ => {
            out.push(tok(Kind::Ident, w, start));
            Ok(j)
        }
    }
}

/// For each opening bracket (`(`, `[`, `{`) of `toks`, the index of its closing one, at the
/// same index; `usize::MAX` elsewhere. Unbalanced brackets are an error.
pub fn pairs(toks: &[Tok]) -> Result<Vec<usize>, String> {
    let mut close = vec![usize::MAX; toks.len()];
    let mut stack: Vec<(usize, &str)> = Vec::new();
    for (i, t) in toks.iter().enumerate() {
        if t.kind != Kind::Punct {
            continue;
        }
        match t.text.as_str() {
            "(" => stack.push((i, ")")),
            "[" => stack.push((i, "]")),
            "{" => stack.push((i, "}")),
            ")" | "]" | "}" => match stack.pop() {
                Some((o, want)) if want == t.text => close[o] = i,
                _ => return Err(format!("line {}: an unmatched `{}`", t.line, t.text)),
            },
            _ => {}
        }
    }
    match stack.last() {
        Some((o, _)) => Err(format!("line {}: an unclosed bracket", toks[*o].line)),
        None => Ok(close),
    }
}

/// Whether `t` opens a bracket group.
pub fn opens(t: &Tok) -> bool {
    t.kind == Kind::Punct && matches!(t.text.as_str(), "(" | "[" | "{")
}

/// Whether `t` closes a bracket group.
pub fn closes(t: &Tok) -> bool {
    t.kind == Kind::Punct && matches!(t.text.as_str(), ")" | "]" | "}")
}
