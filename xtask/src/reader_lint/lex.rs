//! The tokenizer of `cargo xtask reader-lint` (specs/tooling/reader-lint.md, Behavior item 1):
//! Rust source to tokens with their line, comments dropped. It reads only what the lint needs
//! to tell code from text: comments (nested block comments too), string, byte, C and raw
//! string literals, character literals and lifetimes. A file it can't read that way (an
//! unterminated literal or comment, unbalanced brackets) is an error, which fails the run.

/// What a token is.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Kind {
    /// An identifier or keyword; a raw identifier keeps its `r#`.
    Ident,
    /// One punctuation character, or one of [`MULTI`].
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

    pub fn opens(&self) -> bool {
        ["(", "[", "{"].iter().any(|p| self.is(p))
    }

    pub fn closes(&self) -> bool {
        [")", "]", "}"].iter().any(|p| self.is(p))
    }
}

/// What [`Toks::t`] gives past the end: no token's text is empty.
static EOF: Tok = Tok {
    kind: Kind::Punct,
    text: String::new(),
    line: 0,
};

/// Punctuation kept as one token, longest first, so `=` alone is an assignment or a `let`'s
/// `=`, and `=>` always an arm's arrow.
const MULTI: [&str; 11] = [
    "..=", "...", "=>", "::", "..", "==", "!=", "<=", ">=", "->", "&&",
];

/// The keywords the lint compares a word to. A raw identifier of one keeps its `r#`.
const KEYWORDS: [&str; 20] = [
    "match", "if", "while", "let", "fn", "mod", "return", "loop", "for", "else", "async", "const",
    "move", "mut", "ref", "true", "false", "self", "pub", "in",
];

/// A file's tokens with each bracket's partner. Every access is bounds-checked: past the end
/// is [`EOF`].
#[derive(Debug)]
pub struct Toks {
    v: Vec<Tok>,
    /// For each opening bracket, the index of its closing one; for a closing one, its opening
    /// one; `usize::MAX` elsewhere.
    pair: Vec<usize>,
}

impl Toks {
    /// Pairs the brackets of `v`; unbalanced brackets are an error.
    pub fn new(v: Vec<Tok>) -> Result<Self, String> {
        let mut pair = vec![usize::MAX; v.len()];
        let mut stack: Vec<(usize, &str)> = Vec::new();
        for (i, t) in v.iter().enumerate() {
            let want = match t.text.as_str() {
                "(" => ")",
                "[" => "]",
                "{" => "}",
                _ => "",
            };
            if t.kind != Kind::Punct {
                continue;
            } else if !want.is_empty() {
                stack.push((i, want));
            } else if t.closes() {
                match stack.pop() {
                    Some((o, w)) if w == t.text => {
                        set(&mut pair, o, i);
                        set(&mut pair, i, o);
                    }
                    _ => return Err(format!("line {}: an unmatched `{}`", t.line, t.text)),
                }
            }
        }
        match stack.last() {
            Some((_, w)) => Err(format!("an unclosed bracket (wanting `{w}`)")),
            None => Ok(Self { v, pair }),
        }
    }

    pub fn len(&self) -> usize {
        self.v.len()
    }

    pub fn t(&self, i: usize) -> &Tok {
        self.v.get(i).unwrap_or(&EOF)
    }

    /// The tokens `a..b` (empty when out of range).
    pub fn s(&self, a: usize, b: usize) -> &[Tok] {
        self.v.get(a..b).unwrap_or(&[])
    }

    /// The partner of the bracket at `i` (the end, for any other token).
    pub fn pair(&self, i: usize) -> usize {
        match self.pair.get(i) {
            Some(&p) if p != usize::MAX => p,
            _ => self.len(),
        }
    }

    /// Past the group opening at `i`, or past `i` for any other token.
    pub fn skip(&self, i: usize) -> usize {
        if self.t(i).opens() {
            self.pair(i).saturating_add(1)
        } else {
            i.saturating_add(1)
        }
    }
}

fn set(v: &mut [usize], i: usize, x: usize) {
    if let Some(p) = v.get_mut(i) {
        *p = x;
    }
}

/// The characters of the source, bounds-checked.
struct Chars(Vec<char>);

impl Chars {
    fn at(&self, i: usize) -> Option<char> {
        self.0.get(i).copied()
    }

    fn text(&self, a: usize, b: usize) -> String {
        self.0.get(a..b).unwrap_or(&[]).iter().collect()
    }

    /// Past the identifier characters from `i`.
    fn ident_end(&self, mut i: usize) -> usize {
        while self.at(i).is_some_and(|x| x.is_alphanumeric() || x == '_') {
            i = i.saturating_add(1);
        }
        i
    }
}

fn starts_ident(c: Option<char>) -> bool {
    c.is_some_and(|x| x.is_alphabetic() || x == '_')
}

/// The tokens of `src`, or why it can't be read.
pub fn lex(src: &str) -> Result<Toks, String> {
    let c = Chars(src.chars().collect());
    let mut out = Vec::new();
    let (mut i, mut line) = (0usize, 1usize);
    let push = |out: &mut Vec<Tok>, kind, text, line| out.push(Tok { kind, text, line });
    while let Some(ch) = c.at(i) {
        let next = c.at(i.saturating_add(1));
        let start = line;
        if ch == '\n' {
            line = line.saturating_add(1);
            i = i.saturating_add(1);
        } else if ch.is_whitespace() {
            i = i.saturating_add(1);
        } else if ch == '/' && next == Some('/') {
            while c.at(i).is_some_and(|x| x != '\n') {
                i = i.saturating_add(1);
            }
        } else if ch == '/' && next == Some('*') {
            i = block_comment(&c, i, &mut line)?;
        } else if ch == '"' {
            let (end, text) = quoted(&c, i, &mut line)?;
            push(&mut out, Kind::Str, text, start);
            i = end;
        } else if ch == '\'' {
            let end = char_or_life(&c, i).ok_or_else(|| format!("line {line}: a stray `'`"))?;
            push(&mut out, end.1, c.text(i, end.0), line);
            i = end.0;
        } else if starts_ident(Some(ch)) {
            let (end, kind, text) = word(&c, i, &mut line)?;
            push(&mut out, kind, text, start);
            i = end;
        } else if ch.is_ascii_digit() {
            let mut j = i.saturating_add(1);
            while let Some(x) = c.at(j) {
                let float = x == '.'
                    && c.at(j.saturating_add(1))
                        .is_some_and(|d| d.is_ascii_digit());
                if !(x.is_alphanumeric() || x == '_' || float) {
                    break;
                }
                j = j.saturating_add(1);
            }
            push(&mut out, Kind::Lit, c.text(i, j), line);
            i = j;
        } else {
            let rest = c.text(i, i.saturating_add(3));
            let p = MULTI
                .iter()
                .find(|m| rest.starts_with(*m))
                .map_or_else(|| ch.to_string(), |m| (*m).to_owned());
            i = i.saturating_add(p.chars().count());
            push(&mut out, Kind::Punct, p, line);
        }
    }
    Toks::new(out)
}

/// Past a block comment opening at `i`, nested ones included.
fn block_comment(c: &Chars, mut i: usize, line: &mut usize) -> Result<usize, String> {
    let start = *line;
    let mut depth = 0usize;
    loop {
        match (c.at(i), c.at(i.saturating_add(1))) {
            (None, _) => return Err(format!("line {start}: unterminated block comment")),
            (Some('/'), Some('*')) => {
                depth = depth.saturating_add(1);
                i = i.saturating_add(2);
            }
            (Some('*'), Some('/')) => {
                depth = depth.saturating_sub(1);
                i = i.saturating_add(2);
                if depth == 0 {
                    return Ok(i);
                }
            }
            (Some(x), _) => {
                if x == '\n' {
                    *line = line.saturating_add(1);
                }
                i = i.saturating_add(1);
            }
        }
    }
}

/// A `"`-quoted literal opening at `i`: where it ends, and its text.
fn quoted(c: &Chars, i: usize, line: &mut usize) -> Result<(usize, String), String> {
    let start = *line;
    let mut j = i.saturating_add(1);
    loop {
        let x = c
            .at(j)
            .ok_or_else(|| format!("line {start}: unterminated string"))?;
        if x == '"' {
            return Ok((j.saturating_add(1), c.text(i.saturating_add(1), j)));
        }
        // An escape takes the next character with it, a newline included.
        let step = if x == '\\' { 2 } else { 1 };
        for k in 0..step {
            if c.at(j.saturating_add(k)) == Some('\n') {
                *line = line.saturating_add(1);
            }
        }
        j = j.saturating_add(step);
    }
}

/// A raw string whose `#`s start at `i` (just past its `r`): where it ends, and its text.
fn raw(c: &Chars, i: usize, line: &mut usize) -> Result<(usize, String), String> {
    let start = *line;
    let mut j = i;
    while c.at(j) == Some('#') {
        j = j.saturating_add(1);
    }
    let hashes = j.saturating_sub(i);
    if c.at(j) != Some('"') {
        return Err(format!("line {start}: a raw string with no opening quote"));
    }
    let open = j.saturating_add(1);
    j = open;
    loop {
        match c.at(j) {
            None => return Err(format!("line {start}: unterminated raw string")),
            Some('"') if (1..=hashes).all(|k| c.at(j.saturating_add(k)) == Some('#')) => {
                return Ok((j.saturating_add(1).saturating_add(hashes), c.text(open, j)));
            }
            Some(x) => {
                if x == '\n' {
                    *line = line.saturating_add(1);
                }
                j = j.saturating_add(1);
            }
        }
    }
}

/// Where the character literal (`'x'`, `'\n'`, `'\u{..}'`) or lifetime (`'a`) starting with
/// the `'` at `i` ends, and which it is.
fn char_or_life(c: &Chars, i: usize) -> Option<(usize, Kind)> {
    let (one, two) = (c.at(i.saturating_add(1)), c.at(i.saturating_add(2)));
    if one == Some('\\') {
        // An escape: the literal ends at the next `'` after the escaped character.
        let mut j = i.saturating_add(3);
        while c.at(j).is_some_and(|x| x != '\'' && x != '\n') {
            j = j.saturating_add(1);
        }
        (c.at(j) == Some('\'')).then_some((j.saturating_add(1), Kind::Lit))
    } else if two == Some('\'') && one.is_some_and(|x| x != '\n') {
        Some((i.saturating_add(3), Kind::Lit))
    } else if starts_ident(one) {
        Some((c.ident_end(i.saturating_add(2)), Kind::Life))
    } else {
        None
    }
}

/// An identifier at `i`, or the literal it prefixes (`b"…"`, `c"…"`, `b'…'`, `r"…"`,
/// `r#"…"#`, `br…`, `cr…`), or a raw identifier (`r#match`): where it ends, what, its text.
fn word(c: &Chars, i: usize, line: &mut usize) -> Result<(usize, Kind, String), String> {
    let j = c.ident_end(i);
    let w = c.text(i, j);
    let (one, two) = (c.at(j), c.at(j.saturating_add(1)));
    let raw_prefix = matches!(w.as_str(), "r" | "br" | "cr");
    if matches!(w.as_str(), "b" | "c") && one == Some('"') {
        let (end, text) = quoted(c, j, line)?;
        Ok((end, Kind::Str, text))
    } else if w == "b" && one == Some('\'') {
        let start = *line;
        let (end, _) =
            char_or_life(c, j).ok_or_else(|| format!("line {start}: a bad byte literal"))?;
        Ok((end, Kind::Lit, c.text(i, end)))
    } else if raw_prefix
        && (one == Some('"') || (one == Some('#') && matches!(two, Some('"' | '#'))))
    {
        let (end, text) = raw(c, j, line)?;
        Ok((end, Kind::Str, text))
    } else if w == "r" && one == Some('#') && starts_ident(two) {
        // `r#X` names `X`; only a keyword the lint reads keeps its `r#`, so `r#match` is no
        // `match` while `r#Cell` is `Cell`.
        let end = c.ident_end(j.saturating_add(1));
        let name = c.text(j.saturating_add(1), end);
        let text = if KEYWORDS.contains(&name.as_str()) {
            c.text(i, end)
        } else {
            name
        };
        Ok((end, Kind::Ident, text))
    } else {
        Ok((j, Kind::Ident, w))
    }
}
