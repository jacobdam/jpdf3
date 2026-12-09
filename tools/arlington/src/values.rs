//! Typed `DefaultValue`, `PossibleValues` and `SpecialCase` columns (specs/tooling/arlington.md
//! item 11, issue #61).
//!
//! The parser keeps these columns as text; this module reads the forms the object generator
//! (#591) can use and keeps every other form as an explicit [`Unsupported`] item, so nothing is
//! guessed. Interpretation never fails: the text was already bounded by the parser's field
//! limit (16 KiB) and nesting limit, and anything unexpected becomes an `Unsupported` item.

use std::collections::BTreeMap;
use std::fmt;

use crate::Model;
use crate::model::{Gate, Gated, KeyDef, ValueType};
use crate::parse::{MAX_FIELD_BYTES, MAX_GATES, is_ident, version};

/// Most significant digits a [`Decimal`] holds, so every mantissa fits in `i64`.
pub const MAX_DIGITS: usize = 18;

/// An exact decimal number: `mantissa / 10^scale` (ISO 32000-2 §7.3.3 numbers as Arlington
/// writes them: an optional `-`, digits, and optionally `.` and more digits).
#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash)]
pub struct Decimal {
    pub mantissa: i64,
    pub scale: u8,
}

impl Decimal {
    /// Parses `-?[0-9]+(\.[0-9]+)?` with at most [`MAX_DIGITS`] digits; anything else is `None`.
    pub fn parse(s: &str) -> Option<Self> {
        let (negative, body) = match s.strip_prefix('-') {
            Some(rest) => (true, rest),
            None => (false, s),
        };
        let (int, frac) = match body.split_once('.') {
            Some((i, f)) => (i, Some(f)),
            None => (body, None),
        };
        let all_digits = |t: &str| !t.is_empty() && t.bytes().all(|b| b.is_ascii_digit());
        if !all_digits(int) || frac.is_some_and(|f| !all_digits(f)) {
            return None;
        }
        let frac = frac.unwrap_or_default();
        if int.len().saturating_add(frac.len()) > MAX_DIGITS {
            return None;
        }
        let mut mantissa: i64 = 0;
        for b in int.bytes().chain(frac.bytes()) {
            let digit = i64::from(b.checked_sub(b'0')?);
            mantissa = mantissa.checked_mul(10)?.checked_add(digit)?;
        }
        if negative {
            mantissa = mantissa.checked_neg()?;
        }
        Some(Self {
            mantissa,
            scale: u8::try_from(frac.len()).ok()?,
        })
    }

    /// Exact comparison (`None` only if scaling overflowed, which ≤ 18 digits can't).
    pub fn compare(self, other: Self) -> Option<std::cmp::Ordering> {
        let scaled = |d: Self, by: u8| {
            10i128
                .checked_pow(u32::from(by))
                .and_then(|p| i128::from(d.mantissa).checked_mul(p))
        };
        Some(scaled(self, other.scale)?.cmp(&scaled(other, self.scale)?))
    }

    /// Whether it was written without a fractional part (`3`, not `3.0`).
    pub fn is_integer(self) -> bool {
        self.scale == 0
    }
}

/// The canonical form: what was written, except that leading zeros of the whole part are
/// dropped (`007` prints as `7`, `00.50` as `0.50`) and `-0` prints as `0` (`-0.0` as `0.0`).
impl fmt::Display for Decimal {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        let sign = if self.mantissa < 0 { "-" } else { "" };
        let abs = self.mantissa.unsigned_abs();
        let Some(pow) = 10u64.checked_pow(u32::from(self.scale)) else {
            return write!(f, "{sign}{abs}e-{}", self.scale);
        };
        let (int, frac) = (abs.checked_div(pow), abs.checked_rem(pow));
        match (int, frac) {
            (Some(i), Some(r)) if self.scale > 0 => {
                write!(f, "{sign}{i}.{r:0width$}", width = usize::from(self.scale))
            }
            _ => write!(f, "{sign}{abs}"),
        }
    }
}

/// One literal value as Arlington writes it.
#[derive(Debug, Clone, PartialEq, Eq)]
pub enum Literal {
    Null,
    Bool(bool),
    Number(Decimal),
    /// A name, without the leading `/` (Arlington omits it).
    Name(String),
    /// `'text'`: a string, without the quotes (Arlington writes strings in single quotes).
    String(String),
}

/// A bound of a [`Range`].
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct Bound {
    pub value: Decimal,
    pub inclusive: bool,
}

/// `fn:Eval` over the key itself: `@K>=0`, `(@K>=0) && (@K<=1)`, `@K<100`.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct Range {
    pub min: Option<Bound>,
    pub max: Option<Bound>,
}

/// A form this module does not interpret, kept with its text.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Unsupported {
    /// What kind of form it is: `fn:<Name>` for a predicate (`fn:Eval` for one that is not a
    /// range on the key itself), `malformed` for text that breaks the list structure, or
    /// `not <type>` for a literal that doesn't fit its key's type.
    pub form: String,
    pub text: String,
}

/// One item of a `PossibleValues` or `SpecialCase` list.
#[derive(Debug, Clone, PartialEq, Eq)]
pub enum Item {
    Value(Literal),
    /// `*`: any other value is allowed too (an open set).
    AnyOther,
    Range(Range),
    Unsupported(Unsupported),
}

/// A `DefaultValue`.
#[derive(Debug, Clone, PartialEq, Eq)]
pub enum DefaultValue {
    Literal(Literal),
    /// `[0 0 1]`: an array of literals.
    Array(Vec<Literal>),
    /// `@Other`: the value of another key of the same object.
    KeyRef(String),
    Unsupported(Unsupported),
}

/// A column with one entry for all of the key's types, or exactly one per type.
#[derive(Debug, Clone, PartialEq, Eq)]
pub enum PerType<T> {
    All(T),
    Each(Vec<T>),
}

impl<T> PerType<T> {
    /// The entry for the type at `index` (in the `Type` column's order).
    pub fn for_type(&self, index: usize) -> Option<&T> {
        match self {
            Self::All(t) => Some(t),
            Self::Each(v) => v.get(index),
        }
    }

    fn entries(&self) -> Vec<&T> {
        match self {
            Self::All(t) => vec![t],
            Self::Each(v) => v.iter().collect(),
        }
    }
}

/// The three columns of one key, interpreted.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Values {
    pub default: PerType<Option<DefaultValue>>,
    pub possible: PerType<Vec<Gated<Item>>>,
    pub special: PerType<Vec<Gated<Item>>>,
}

/// Interprets one row's `DefaultValue`, `PossibleValues` and `SpecialCase`.
/// A field over the parser's limit (only a hand-built [`KeyDef`] can hold one) is one
/// `malformed` item, read no further.
pub fn interpret(key: &KeyDef) -> Values {
    let types: Vec<ValueType> = key.types.iter().map(|t| t.ty.value).collect();
    let me = key.key.to_string();
    let over = |f: &str| f.len() > MAX_FIELD_BYTES;
    let too_long = || unsupported("malformed", "field over the parser's limit");
    let list = |f: &str, ranges_only: bool| match over(f) {
        true => PerType::All(vec![ungated(Item::Unsupported(too_long()))]),
        false => list_column(f, &types, &me, ranges_only),
    };
    let default = match over(&key.default_value) {
        true => PerType::All(Some(DefaultValue::Unsupported(too_long()))),
        false => default_column(&key.default_value, &types),
    };
    Values {
        default,
        possible: list(&key.possible_values, false),
        // SpecialCase is read for its ranges only.
        special: list(&key.special_case, true),
    }
}

/// Which column an item came from.
#[derive(Debug, Clone, Copy, PartialEq, Eq, PartialOrd, Ord, Hash)]
pub enum Column {
    DefaultValue,
    PossibleValues,
    SpecialCase,
}

impl fmt::Display for Column {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        f.write_str(match self {
            Self::DefaultValue => "DefaultValue",
            Self::PossibleValues => "PossibleValues",
            Self::SpecialCase => "SpecialCase",
        })
    }
}

/// Item counts over a whole model: interpreted items per column, and unsupported items per
/// column and form (the list in specs/tooling/arlington.md item 11).
#[derive(Debug, Clone, Default, PartialEq, Eq)]
pub struct Summary {
    pub supported: BTreeMap<Column, usize>,
    pub unsupported: BTreeMap<(Column, String), usize>,
}

impl fmt::Display for Summary {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        for (column, n) in &self.supported {
            writeln!(f, "{column} interpreted: {n}")?;
        }
        for ((column, form), n) in &self.unsupported {
            writeln!(f, "{column} {form}: {n}")?;
        }
        Ok(())
    }
}

/// Counts every item of every key in `model`.
pub fn summarize(model: &Model) -> Summary {
    let mut s = Summary::default();
    let mut count = |column: Column, unsupported: Option<&Unsupported>| match unsupported {
        None => {
            let n = s.supported.entry(column).or_default();
            *n = n.saturating_add(1);
        }
        Some(u) => {
            let n = s.unsupported.entry((column, u.form.clone())).or_default();
            *n = n.saturating_add(1);
        }
    };
    for key in model.objects.values().flat_map(|o| &o.keys) {
        let v = interpret(key);
        for d in v.default.entries().into_iter().flatten() {
            let u = match d {
                DefaultValue::Unsupported(u) => Some(u),
                _ => None,
            };
            count(Column::DefaultValue, u);
        }
        for (column, list) in [
            (Column::PossibleValues, &v.possible),
            (Column::SpecialCase, &v.special),
        ] {
            for item in list.entries().into_iter().flatten() {
                let u = match &item.value {
                    Item::Unsupported(u) => Some(u),
                    _ => None,
                };
                count(column, u);
            }
        }
    }
    s
}

fn unsupported(form: impl Into<String>, text: &str) -> Unsupported {
    Unsupported {
        form: form.into(),
        text: text.into(),
    }
}

/// The type a literal must have: the key's only type, or the type of its own per-type entry.
fn single(types: &[ValueType]) -> Option<ValueType> {
    match types {
        [t] => Some(*t),
        _ => None,
    }
}

/// `[...];[...]` with one entry per type, or one value for all types.
fn default_column(field: &str, types: &[ValueType]) -> PerType<Option<DefaultValue>> {
    if field.is_empty() {
        return PerType::All(None);
    }
    let Some(parts) = split_items(field, Sep::Semicolon) else {
        return PerType::All(Some(malformed_default(field)));
    };
    if let [only] = parts.as_slice() {
        return PerType::All(Some(default_value(only, single(types))));
    }
    if parts.len() != types.len() {
        return PerType::All(Some(malformed_default(field)));
    }
    PerType::Each(
        parts
            .iter()
            .zip(types)
            .map(|(part, ty)| match bracketed(part) {
                Some("") => None,
                Some(inner) => Some(default_value(inner, Some(*ty))),
                None => Some(malformed_default(part)),
            })
            .collect(),
    )
}

fn malformed_default(text: &str) -> DefaultValue {
    DefaultValue::Unsupported(unsupported("malformed", text))
}

fn default_value(s: &str, ty: Option<ValueType>) -> DefaultValue {
    if let Some(name) = s.strip_prefix('@') {
        if is_name_token(name) {
            return DefaultValue::KeyRef(name.into());
        }
        return malformed_default(s);
    }
    if s.starts_with("fn:") {
        return DefaultValue::Unsupported(unsupported(function_form(s), s));
    }
    if let Some(inner) = bracketed(s) {
        let mut elements = Vec::new();
        let Some(tokens) = split_items(inner, Sep::Space) else {
            return malformed_default(s);
        };
        for token in tokens {
            match literal(token, None) {
                Ok(l) => elements.push(l),
                Err(u) => return DefaultValue::Unsupported(unsupported(u.form, s)),
            }
        }
        return DefaultValue::Array(elements);
    }
    match literal(s, ty) {
        Ok(l) => DefaultValue::Literal(l),
        Err(u) => DefaultValue::Unsupported(u),
    }
}

/// `[a,b];[c]`: one list for all types, or one per type.
/// With `ranges_only` (SpecialCase), a literal or `*` is `not a range`.
fn list_column(
    field: &str,
    types: &[ValueType],
    me: &str,
    ranges_only: bool,
) -> PerType<Vec<Gated<Item>>> {
    let malformed = |text: &str| PerType::All(vec![ungated(malformed_item(text))]);
    if field.is_empty() {
        return PerType::All(Vec::new());
    }
    let Some(parts) = split_items(field, Sep::Semicolon) else {
        return malformed(field);
    };
    let one = |part: &str, ty: Option<ValueType>| -> Vec<Gated<Item>> {
        match bracketed(part) {
            Some("") => Vec::new(),
            Some(inner) => match split_items(inner, Sep::Comma) {
                Some(items) => items.iter().map(|i| item(i, ty, me, ranges_only)).collect(),
                None => vec![ungated(malformed_item(part))],
            },
            None => vec![ungated(malformed_item(part))],
        }
    };
    if let [only] = parts.as_slice() {
        return PerType::All(one(only, single(types)));
    }
    if parts.len() != types.len() {
        return malformed(field);
    }
    PerType::Each(
        parts
            .iter()
            .zip(types)
            .map(|(p, ty)| one(p, Some(*ty)))
            .collect(),
    )
}

fn ungated<T>(value: T) -> Gated<T> {
    Gated {
        gates: Vec::new(),
        value,
    }
}

fn malformed_item(text: &str) -> Item {
    Item::Unsupported(unsupported("malformed", text))
}

/// One list item: gates (`fn:SinceVersion(1.5,X)` …) around `*`, a range, a literal or
/// another predicate.
fn item(s: &str, ty: Option<ValueType>, me: &str, ranges_only: bool) -> Gated<Item> {
    let mut gates = Vec::new();
    let mut rest = s;
    loop {
        let Ok(parsed) = call_quoted(rest) else {
            return ungated(malformed_item(s));
        };
        let Some((name, args)) = parsed else { break };
        let gate = match (name, args.as_slice()) {
            ("SinceVersion", [v, _]) => version(v).map(Gate::SinceVersion),
            ("BeforeVersion", [v, _]) => version(v).map(Gate::BeforeVersion),
            ("IsPDFVersion", [v, _]) => version(v).map(Gate::IsPdfVersion),
            ("Deprecated", [v, _]) => version(v).map(Gate::Deprecated),
            ("Extension", [e, _]) if is_ident(e) => Ok(Gate::Extension((*e).into())),
            // A gate name with the wrong arguments is broken text, not another predicate.
            ("SinceVersion" | "BeforeVersion" | "IsPDFVersion" | "Deprecated" | "Extension", _) => {
                return ungated(malformed_item(s));
            }
            _ => break,
        };
        let (Ok(gate), Some(inner)) = (gate, args.get(1)) else {
            return ungated(malformed_item(s));
        };
        if gates.len() >= MAX_GATES {
            return ungated(malformed_item(s));
        }
        gates.push(gate);
        rest = inner;
    }
    let value = if ranges_only && !rest.starts_with("fn:") {
        Item::Unsupported(unsupported("not a range", rest))
    } else if rest == "*" {
        Item::AnyOther
    } else if rest.starts_with("fn:") {
        match call_quoted(rest) {
            Ok(Some(("Eval", args))) => match args.as_slice() {
                [expr] => range(expr, me, ty).map_or_else(
                    || Item::Unsupported(unsupported("fn:Eval", rest)),
                    Item::Range,
                ),
                _ => Item::Unsupported(unsupported("fn:Eval", rest)),
            },
            _ => Item::Unsupported(unsupported(function_form(rest), rest)),
        }
    } else {
        match literal(rest, ty) {
            Ok(l) => Item::Value(l),
            Err(u) => Item::Unsupported(u),
        }
    };
    Gated { gates, value }
}

/// `fn:Name(…)` → `fn:Name`.
fn function_form(s: &str) -> String {
    match s.split_once('(') {
        Some((head, _)) if head.strip_prefix("fn:").is_some_and(is_ident) => head.into(),
        _ => "malformed".into(),
    }
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
enum Sep {
    /// List items: `,`; an empty item is malformed.
    Comma,
    /// Per-type entries: `;`; an empty entry is malformed.
    Semicolon,
    /// Array elements: runs of ASCII whitespace.
    Space,
    /// No split: only the balance check.
    Never,
}

/// Splits list items or array elements outside `()`, `[]` and single-quoted strings, so
/// `'a,b'` and `'a b'` stay one string. A `'` opens a string only where an item can start (at
/// the beginning, or after whitespace, `,`, `(`, `[` or `=`), so the `'` of a key name such as
/// `@O'Brien` opens none; inside a string, the next `'` closes it. `None` for an unclosed
/// quote, unbalanced or too deeply nested brackets (the parser's depth limit), or an empty `,`
/// item.
fn split_items(s: &str, sep: Sep) -> Option<Vec<&str>> {
    let mut parts = Vec::new();
    let mut stack: Vec<char> = Vec::new();
    let mut quoted = false;
    let mut start = 0;
    fn push<'a>(parts: &mut Vec<&'a str>, item: &'a str, sep: Sep) -> Option<()> {
        match (sep, item.is_empty()) {
            (Sep::Comma | Sep::Semicolon, true) => None,
            (Sep::Space | Sep::Never, true) => Some(()),
            _ => {
                parts.push(item);
                Some(())
            }
        }
    }
    let mut prev: Option<char> = None;
    for (i, c) in s.char_indices() {
        let can_open =
            prev.is_none_or(|p| p.is_ascii_whitespace() || matches!(p, ',' | '(' | '[' | '='));
        prev = Some(c);
        match c {
            '\'' if quoted => quoted = false,
            '\'' if can_open => quoted = true,
            _ if quoted => {}
            '(' | '[' => {
                if stack.len() >= crate::parse::MAX_DEPTH {
                    return None;
                }
                stack.push(c);
            }
            ')' if stack.pop() != Some('(') => return None,
            ']' if stack.pop() != Some('[') => return None,
            _ if stack.is_empty()
                && match sep {
                    Sep::Comma => c == ',',
                    Sep::Semicolon => c == ';',
                    Sep::Space => c.is_ascii_whitespace(),
                    Sep::Never => false,
                } =>
            {
                push(&mut parts, s.get(start..i)?, sep)?;
                start = i.checked_add(c.len_utf8())?;
            }
            _ => {}
        }
    }
    if quoted || !stack.is_empty() {
        return None;
    }
    push(&mut parts, s.get(start..)?, sep)?;
    Some(parts)
}

/// `[inner]` → `inner`, when the outer brackets enclose the whole text.
fn bracketed(s: &str) -> Option<&str> {
    let inner = s.strip_prefix('[')?.strip_suffix(']')?;
    // `[a];[b]` strips to `a];[b`: the inner text must be balanced on its own.
    balanced(inner).then_some(inner)
}

/// Whether `()` and `[]` nest properly in `s`, outside single-quoted strings.
fn balanced(s: &str) -> bool {
    split_items(s, Sep::Never).is_some()
}

/// `fn:NAME(ARGS)` like the parser's `call`, but the arguments split outside quoted strings,
/// so a gate around `'a,b'` keeps it whole.
fn call_quoted(s: &str) -> Result<Option<(&str, Vec<&str>)>, ()> {
    let Some(rest) = s.strip_prefix("fn:") else {
        return Ok(None);
    };
    let (name, rest) = rest.split_once('(').ok_or(())?;
    let inner = rest.strip_suffix(')').ok_or(())?;
    if !is_ident(name) || !balanced(inner) {
        return Err(());
    }
    let args = match inner.is_empty() {
        true => Vec::new(),
        false => split_items(inner, Sep::Comma).ok_or(())?,
    };
    Ok(Some((name, args)))
}

/// A name as Arlington writes it in these columns: no whitespace, no PDF delimiter
/// (ISO 32000-2 §7.2.3), not empty, and none of Arlington's own markers (`@`, `*`, `,`, `;`, `'`).
fn is_name_token(s: &str) -> bool {
    !s.is_empty()
        && s.bytes()
            .all(|b| b.is_ascii_graphic() && !b"()<>[]{}/%@*,;'".contains(&b))
}

/// A literal of type `ty` (`None`: whatever the text looks like).
fn literal(s: &str, ty: Option<ValueType>) -> Result<Literal, Unsupported> {
    let mismatch = |t: ValueType| Err(unsupported(format!("not {}", t.arlington_name()), s));
    let quoted = || {
        s.strip_prefix('\'')
            .and_then(|t| t.strip_suffix('\''))
            .filter(|t| !t.contains('\''))
            .map(|t| Literal::String(t.into()))
    };
    // Without a type, text that starts like a number or a string must be one: `1e3`, `.5`,
    // a 19-digit number or `'it's'` is malformed, never read as a name.
    let generic = || match s {
        "null" => Some(Literal::Null),
        "true" => Some(Literal::Bool(true)),
        "false" => Some(Literal::Bool(false)),
        _ if s.starts_with('\'') => quoted(),
        _ if s.starts_with(|c: char| c.is_ascii_digit() || matches!(c, '-' | '+' | '.')) => {
            Decimal::parse(s).map(Literal::Number)
        }
        _ => is_name_token(s).then(|| Literal::Name(s.into())),
    };
    match ty {
        // A name-typed key's values are names even when they look like numbers (`1.4`).
        Some(t @ ValueType::Name) => match is_name_token(s) {
            true => Ok(Literal::Name(s.into())),
            false => mismatch(t),
        },
        Some(t @ ValueType::Boolean) => match s {
            "true" => Ok(Literal::Bool(true)),
            "false" => Ok(Literal::Bool(false)),
            _ => mismatch(t),
        },
        Some(t @ (ValueType::Integer | ValueType::Bitmask)) => match Decimal::parse(s) {
            Some(d) if d.is_integer() => Ok(Literal::Number(d)),
            _ => mismatch(t),
        },
        Some(t @ ValueType::Number) => match Decimal::parse(s) {
            Some(d) => Ok(Literal::Number(d)),
            None => mismatch(t),
        },
        Some(t @ ValueType::Null) => match s {
            "null" => Ok(Literal::Null),
            _ => mismatch(t),
        },
        Some(
            t @ (ValueType::String
            | ValueType::StringAscii
            | ValueType::StringByte
            | ValueType::StringText),
        ) => quoted().map_or_else(|| mismatch(t), Ok),
        // Dates, arrays and the other types have no literal form in this module:
        // the generator (#591) decides what to do with them.
        Some(t) => Err(unsupported(format!("{} literal", t.arlington_name()), s)),
        None => generic().ok_or_else(|| unsupported("malformed", s)),
    }
}

/// A range over the key itself, or `None` for any other expression, for a key whose type
/// isn't numeric, for a fractional bound on an integer key, and for a range no value meets.
fn range(expr: &str, me: &str, ty: Option<ValueType>) -> Option<Range> {
    let integer = match ty {
        None | Some(ValueType::Number) => false,
        Some(ValueType::Integer | ValueType::Bitmask) => true,
        Some(_) => return None,
    };
    let mut r = Range {
        min: None,
        max: None,
    };
    for conjunct in split_and(strip_parens(expr.trim()))? {
        let c = strip_parens(conjunct.trim());
        let rest = c.strip_prefix('@')?.strip_prefix(me)?.trim_start();
        let (op, number) = [">=", "<=", ">", "<"]
            .into_iter()
            .find_map(|op| rest.strip_prefix(op).map(|n| (op, n)))?;
        let value = Decimal::parse(number.trim())?;
        if integer && !value.is_integer() {
            return None;
        }
        let bound = Some(Bound {
            value,
            inclusive: op.len() == 2,
        });
        let slot = if op.starts_with('>') {
            &mut r.min
        } else {
            &mut r.max
        };
        if slot.is_some() {
            return None;
        }
        *slot = bound;
    }
    if let (Some(lo), Some(hi)) = (r.min, r.max) {
        if integer {
            // Whole bounds: the least and greatest whole numbers the range admits.
            let least = match lo.inclusive {
                true => lo.value.mantissa,
                false => lo.value.mantissa.checked_add(1)?,
            };
            let greatest = match hi.inclusive {
                true => hi.value.mantissa,
                false => hi.value.mantissa.checked_sub(1)?,
            };
            if least > greatest {
                return None;
            }
        }
        match lo.value.compare(hi.value)? {
            std::cmp::Ordering::Greater => return None,
            std::cmp::Ordering::Equal if !(lo.inclusive && hi.inclusive) => return None,
            _ => {}
        }
    }
    (r.min.is_some() || r.max.is_some()).then_some(r)
}

/// Removes parentheses that enclose the whole text, as often as they do.
fn strip_parens(mut s: &str) -> &str {
    while let Some(inner) = s.strip_prefix('(').and_then(|t| t.strip_suffix(')')) {
        // `(a) && (b)` starts and ends with parentheses that don't enclose the whole text.
        let mut depth: usize = 0;
        let encloses = inner.bytes().all(|b| {
            match b {
                b'(' => depth = depth.saturating_add(1),
                b')' => match depth.checked_sub(1) {
                    Some(d) => depth = d,
                    None => return false,
                },
                _ => {}
            }
            true
        });
        if !encloses || depth != 0 {
            break;
        }
        s = inner.trim();
    }
    s
}

/// Splits on `&&` outside parentheses; `None` if they don't balance.
fn split_and(s: &str) -> Option<Vec<&str>> {
    let mut parts = Vec::new();
    let mut depth: usize = 0;
    let mut start = 0;
    let bytes = s.as_bytes();
    let mut i = 0;
    while let Some(&b) = bytes.get(i) {
        match b {
            b'(' => depth = depth.checked_add(1)?,
            b')' => depth = depth.checked_sub(1)?,
            b'&' if depth == 0 && bytes.get(i.checked_add(1)?) == Some(&b'&') => {
                parts.push(s.get(start..i)?);
                start = i.checked_add(2)?;
                i = start;
                continue;
            }
            _ => {}
        }
        i = i.checked_add(1)?;
    }
    if depth != 0 {
        return None;
    }
    parts.push(s.get(start..)?);
    Some(parts)
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::model::Version;
    use crate::parse::{HEADER, parse_object};

    /// One invented row `K` with the given columns (no link: simple types only).
    fn key(ty: &str, default: &str, possible: &str, special: &str) -> KeyDef {
        let text = format!(
            "{}\nK\t{ty}\t1.0\t\tFALSE\tFALSE\tFALSE\t{default}\t{possible}\t{special}\t\t\n",
            HEADER.join("\t")
        );
        let obj = parse_object("Invented", &text).expect("invented row parses");
        obj.keys.into_iter().next().expect("one row")
    }

    fn num(mantissa: i64, scale: u8) -> Decimal {
        Decimal { mantissa, scale }
    }

    fn plain(value: Item) -> Gated<Item> {
        ungated(value)
    }

    fn form(item: &Gated<Item>) -> &str {
        match &item.value {
            Item::Unsupported(u) => &u.form,
            _ => "",
        }
    }

    #[test]
    fn decimals_parse_exactly_and_print_back() {
        for s in
            "0 -1 7 1.5 0.0 -0.25 0.05 10.10 123456789012345678 -0.12345678901234567".split(' ')
        {
            let d = Decimal::parse(s).unwrap_or_else(|| panic!("{s} parses"));
            assert_eq!(d.to_string(), s, "{s} prints back");
        }
        assert_eq!(Decimal::parse("-0.25"), Some(num(-25, 2)));
        assert!(Decimal::parse("3").is_some_and(Decimal::is_integer));
        assert!(!Decimal::parse("3.0").is_some_and(Decimal::is_integer));
        // 18 digits fit (above), 19 don't, in either part.
        for s in
            "- 1. .5 1.2.3 +1 1e3 0x1 --1 1,5 1234567890123456789 0.123456789012345678 ١".split(' ')
        {
            assert_eq!(Decimal::parse(s), None, "{s:?} is not a decimal");
        }
        assert_eq!(Decimal::parse(""), None);
    }

    #[test]
    fn literals_take_the_key_type() {
        // A name-typed key's values are names even when they look like numbers.
        let v = interpret(&key("name", "", "[1.4,Zip,*]", ""));
        assert_eq!(
            v.possible,
            PerType::All(vec![
                plain(Item::Value(Literal::Name("1.4".into()))),
                plain(Item::Value(Literal::Name("Zip".into()))),
                plain(Item::AnyOther),
            ])
        );
        let cases = [
            ("integer", "3", Item::Value(Literal::Number(num(3, 0)))),
            ("bitmask", "4", Item::Value(Literal::Number(num(4, 0)))),
            ("number", "0.5", Item::Value(Literal::Number(num(5, 1)))),
            ("boolean", "true", Item::Value(Literal::Bool(true))),
            ("boolean", "false", Item::Value(Literal::Bool(false))),
            ("null", "null", Item::Value(Literal::Null)),
            (
                "string-text",
                "'a b'",
                Item::Value(Literal::String("a b".into())),
            ),
        ];
        for (ty, text, want) in cases {
            let v = interpret(&key(ty, "", &format!("[{text}]"), ""));
            assert_eq!(v.possible, PerType::All(vec![plain(want)]), "{ty} {text}");
        }
        let misses = [
            ("integer", "1.5", "not integer"),
            ("number", "x", "not number"),
            ("boolean", "TRUE", "not boolean"),
            ("null", "0", "not null"),
            ("name", "a/b", "not name"),
            // Names are printable ASCII only: a non-ASCII letter makes the item no name (AC.1).
            ("name", "Caf\u{e9}", "not name"),
            ("string", "abc", "not string"),
            ("string-ascii", "'it''s'", "not string-ascii"),
            // The `'` after `t` closes the string and the one after `s` opens none: one item
            // `'it's'`, which is no string literal (no `'` inside).
            ("string-ascii", "'it's'", "not string-ascii"),
            ("date", "'D:2020'", "date literal"),
            ("rectangle", "0", "rectangle literal"),
        ];
        for (ty, text, want) in misses {
            let v = interpret(&key(ty, "", &format!("[{text}]"), ""));
            let item = v.possible.for_type(0).and_then(|l| l.first());
            assert_eq!(item.map(form), Some(want), "{ty} {text}");
        }
    }

    #[test]
    fn gates_wrap_items_up_to_the_cap() {
        let v = interpret(&key(
            "name",
            "",
            "[fn:SinceVersion(1.5,fn:Deprecated(2.0,A)),fn:Extension(X_1,B),fn:BeforeVersion(1.3,*),fn:IsPDFVersion(1.7,fn:Eval(@K>0))]",
            "",
        ));
        let v15 = Version { major: 1, minor: 5 };
        let v20 = Version { major: 2, minor: 0 };
        let PerType::All(items) = &v.possible else {
            panic!("one list")
        };
        assert_eq!(
            items.iter().map(|i| i.gates.clone()).collect::<Vec<_>>(),
            [
                vec![Gate::SinceVersion(v15), Gate::Deprecated(v20)],
                vec![Gate::Extension("X_1".into())],
                vec![Gate::BeforeVersion(Version { major: 1, minor: 3 })],
                vec![Gate::IsPdfVersion(Version { major: 1, minor: 7 })],
            ]
        );
        // The gate is read; a range on a name-typed key is not a range (R1.4).
        assert_eq!(items.get(3).map(form), Some("fn:Eval"));
        // Exactly MAX_GATES gates pass; one more is malformed.
        let nest = |n: usize| {
            let mut s = String::from("A");
            for _ in 0..n {
                s = format!("fn:SinceVersion(1.0,{s})");
            }
            interpret(&key("name", "", &format!("[{s}]"), ""))
        };
        // The cap is pinned as a literal, so changing the constant fails here.
        assert_eq!(MAX_GATES, 8);
        let v10 = Version { major: 1, minor: 0 };
        assert_eq!(
            nest(8).possible,
            PerType::All(vec![Gated {
                gates: vec![Gate::SinceVersion(v10); 8],
                value: Item::Value(Literal::Name("A".into())),
            }])
        );
        let nine = {
            let mut s = String::from("A");
            for _ in 0..9 {
                s = format!("fn:SinceVersion(1.0,{s})");
            }
            s
        };
        assert_eq!(
            nest(9).possible,
            PerType::All(vec![plain(Item::Unsupported(Unsupported {
                form: "malformed".into(),
                text: nine,
            }))])
        );
        // A gate with a bad version, the wrong arguments or a bad extension name, or a bad
        // call, is malformed, not a guess.
        let bad = "fn:SinceVersion(1.9,A) fn:SinceVersion(1.5) fn:SinceVersion(1.5,A,B) \
                   fn:Deprecated(2.0) fn:BeforeVersion(1.5) fn:IsPDFVersion(1.7) fn:Extension(a-b,A) fn:Extension(X) fn:(A) fn:SinceVersion(1.5,A";
        for text in bad.split_whitespace() {
            let v = interpret(&key("name", "", &format!("[{text}]"), ""));
            let got = v.possible.for_type(0).and_then(|l| l.first()).map(form);
            assert_eq!(got, Some("malformed"), "{text}");
        }
        // A call whose name is no identifier, inside a gate, makes the whole item malformed,
        // gates dropped, not a gated unsupported item.
        for text in [
            "fn:SinceVersion(1.5,fn:a-b(1))",
            "fn:SinceVersion(1.5,fn:(1))",
        ] {
            let v = interpret(&key("name", "", &format!("[{text}]"), ""));
            assert_eq!(
                v.possible,
                PerType::All(vec![plain(Item::Unsupported(Unsupported {
                    form: "malformed".into(),
                    text: text.into(),
                }))]),
                "{text}"
            );
        }
    }

    #[test]
    fn ranges_on_the_key_itself() {
        let b = |m: i64, s: u8, inclusive: bool| {
            Some(Bound {
                value: num(m, s),
                inclusive,
            })
        };
        let cases = [
            ("@K>0", b(0, 0, false), None),
            ("@K>=0", b(0, 0, true), None),
            ("@K<100", None, b(100, 0, false)),
            ("@K<=-1.5", None, b(-15, 1, true)),
            ("(@K>=0.0) && (@K<=1.0)", b(0, 1, true), b(10, 1, true)),
            ("((@K>=0) && (@K<1))", b(0, 0, true), b(1, 0, false)),
            ("@K >= 2 && @K < 3", b(2, 0, true), b(3, 0, false)),
        ];
        for (expr, min, max) in cases {
            let v = interpret(&key("number", "", "", &format!("[fn:Eval({expr})]")));
            assert_eq!(
                v.special,
                PerType::All(vec![plain(Item::Range(Range { min, max }))]),
                "{expr}"
            );
        }
        // Anything else is kept as unsupported `fn:Eval`, never half-read.
        for expr in [
            "@KK>0",
            "@J>0",
            "@K>@J",
            "@K==1",
            "@K>=0 && @K>=1",
            "@K<5 && @K<=1",
            "@K>5 && @K<1",
            "@K>1 && @K<1",
            "@K>=1 && @K<1",
            "(@K>=0) && (@K<=1) && ((@K mod 8)==0)",
            "@K<fn:NumberOfPages()",
            "(@K>0) || (@K<-1)",
            // A single `&` joins nothing.
            "@K>=0 & @K<=1",
            "fn:BitClear(5)",
        ] {
            let v = interpret(&key("number", "", "", &format!("[fn:Eval({expr})]")));
            let got = v.special.for_type(0).and_then(|l| l.first()).map(form);
            assert_eq!(got, Some("fn:Eval"), "{expr}");
        }
        // Unsupported items keep their text exactly.
        let v = interpret(&key(
            "number",
            "",
            "[fn:Eval(@KK>0),fn:SinceVersion(1.5,fn:Foo(1))]",
            "",
        ));
        assert_eq!(
            v.possible,
            PerType::All(vec![
                plain(Item::Unsupported(Unsupported {
                    form: "fn:Eval".into(),
                    text: "fn:Eval(@KK>0)".into(),
                })),
                Gated {
                    gates: vec![Gate::SinceVersion(Version { major: 1, minor: 5 })],
                    value: Item::Unsupported(Unsupported {
                        form: "fn:Foo".into(),
                        text: "fn:Foo(1)".into(),
                    }),
                },
            ])
        );
        let v = interpret(&key("integer", "fn:X(1)", "[1];[2]", ""));
        assert_eq!(
            v.default,
            PerType::All(Some(DefaultValue::Unsupported(Unsupported {
                form: "fn:X".into(),
                text: "fn:X(1)".into(),
            })))
        );
        assert_eq!(
            v.possible,
            PerType::All(vec![plain(Item::Unsupported(Unsupported {
                form: "malformed".into(),
                text: "[1];[2]".into(),
            }))])
        );
        // Other predicates are named by their function.
        let v = interpret(&key(
            "integer",
            "",
            "[fn:RequiredValue(@V==2,3)]",
            "[fn:IsMeaningful(@S==X)]",
        ));
        assert_eq!(
            v.possible.for_type(0).and_then(|l| l.first()).map(form),
            Some("fn:RequiredValue")
        );
        assert_eq!(
            v.special.for_type(0).and_then(|l| l.first()).map(form),
            Some("fn:IsMeaningful")
        );
        // The key's own name is what `@` must name: an index key and a repeat key.
        let text = format!(
            "{}\n1*\tnumber\t1.0\t\tFALSE\tFALSE\tFALSE\t\t[fn:Eval(@1*>=0)]\t\t\t\n",
            HEADER.join("\t")
        );
        let obj = parse_object("Invented", &text).expect("parses");
        let row = obj.keys.first().expect("one row");
        assert!(matches!(
            interpret(row)
                .possible
                .for_type(0)
                .and_then(|l| l.first())
                .map(|i| &i.value),
            Some(Item::Range(_))
        ));
    }

    #[test]
    fn lists_are_per_type_or_for_all() {
        let v = interpret(&key("integer;name", "", "[];[A,B]", ""));
        assert_eq!(
            v.possible,
            PerType::Each(vec![
                vec![],
                vec![
                    plain(Item::Value(Literal::Name("A".into()))),
                    plain(Item::Value(Literal::Name("B".into()))),
                ],
            ])
        );
        assert_eq!(v.possible.for_type(2), None);
        // One list for two types: literals are read without a type.
        let v = interpret(&key("integer;name", "", "[1,A]", ""));
        assert_eq!(
            v.possible,
            PerType::All(vec![
                plain(Item::Value(Literal::Number(num(1, 0)))),
                plain(Item::Value(Literal::Name("A".into()))),
            ])
        );
        assert_eq!(v.possible.for_type(5), v.possible.for_type(0));
        // Wrong list counts and unbracketed lists are malformed, as one item.
        for field in ["[1];[A];[B]", "[1];A", "1", "[1]x"] {
            let v = interpret(&key("integer;name", "", field, ""));
            let got: Vec<&str> = match &v.possible {
                PerType::All(l) => l.iter().map(form).collect(),
                PerType::Each(ls) => ls.iter().flatten().map(form).collect(),
            };
            assert!(got.contains(&"malformed"), "{field}: {got:?}");
        }
        assert_eq!(
            interpret(&key("name", "", "", "")).possible,
            PerType::All(vec![])
        );
    }

    #[test]
    fn defaults() {
        let d = |ty: &str, text: &str| interpret(&key(ty, text, "", "")).default;
        assert_eq!(d("integer", ""), PerType::All(None));
        assert_eq!(
            d("integer", "0"),
            PerType::All(Some(DefaultValue::Literal(Literal::Number(num(0, 0)))))
        );
        assert_eq!(
            d("rectangle", "[0 0.5 -1 false]"),
            PerType::All(Some(DefaultValue::Array(vec![
                Literal::Number(num(0, 0)),
                Literal::Number(num(5, 1)),
                Literal::Number(num(-1, 0)),
                Literal::Bool(false),
            ])))
        );
        assert_eq!(
            d("rectangle", "@Other"),
            PerType::All(Some(DefaultValue::KeyRef("Other".into())))
        );
        assert_eq!(
            d("string-text", "'a;b'"),
            PerType::All(Some(DefaultValue::Literal(Literal::String("a;b".into()))))
        );
        assert_eq!(
            d("string-text", "','"),
            PerType::All(Some(DefaultValue::Literal(Literal::String(",".into()))))
        );
        assert_eq!(
            d("integer;name", "[];[None]"),
            PerType::Each(vec![
                None,
                Some(DefaultValue::Literal(Literal::Name("None".into())))
            ])
        );
        assert_eq!(
            d("rectangle;integer", "[[]];[]"),
            PerType::Each(vec![Some(DefaultValue::Array(vec![])), None])
        );
        let unsupported = |ty: &str, text: &str| match d(ty, text) {
            PerType::All(Some(DefaultValue::Unsupported(u))) => u.form,
            PerType::Each(v) => match v.into_iter().flatten().next() {
                Some(DefaultValue::Unsupported(u)) => u.form,
                other => format!("{other:?}"),
            },
            other => format!("{other:?}"),
        };
        let cases = [
            (
                "integer",
                "fn:ImplementationDependent()",
                "fn:ImplementationDependent",
            ),
            ("integer", "1.5", "not integer"),
            ("rectangle", "[0 (x)]", "malformed"),
            ("rectangle", "@", "malformed"),
            ("integer;name", "[1];[A];[B]", "malformed"),
            ("integer;name", "1;[A]", "malformed"),
            // A key reference follows the name rule: no non-ASCII letter (AC.1).
            ("name", "@Caf\u{e9}", "malformed"),
            // A predicate default whose function name is no identifier is malformed, not named.
            ("integer", "fn:a-b(1)", "malformed"),
            ("integer", "fn:(1)", "malformed"),
            // A per-type entry whose outer brackets don't enclose it all (`fn:X(1)][fn:Y(2)`
            // inside) is malformed, not read as a predicate.
            ("integer;name", "[fn:X(1)][fn:Y(2)];[]", "malformed"),
            ("date", "'D:2020'", "date literal"),
        ];
        for (ty, text, want) in cases {
            assert_eq!(unsupported(ty, text), want, "{ty} {text}");
        }
    }

    #[test]
    fn ranges_need_a_numeric_key_and_fitting_bounds() {
        let read = |ty: &str, expr: &str| {
            let v = interpret(&key(ty, "", &format!("[fn:Eval({expr})]"), ""));
            v.possible
                .for_type(0)
                .and_then(|l| l.first())
                .map(|i| matches!(i.value, Item::Range(_)))
        };
        // A single point is a range; integer and bitmask keys take whole bounds only.
        for (ty, expr) in [
            ("number", "@K>=1 && @K<=1"),
            ("integer", "@K>=0 && @K<=1"),
            ("integer", "@K>0 && @K<2"),
            ("integer", "@K>=1 && @K<=1"),
            ("bitmask", "@K>=0"),
            ("bitmask", "@K>0 && @K<2"),
            ("number", "@K>=0.5 && @K<0.6"),
            ("integer;name", "@K>=0.5"),
        ] {
            assert_eq!(read(ty, expr), Some(true), "{ty} {expr}");
        }
        for (ty, expr) in [
            ("integer", "@K>=0.5"),
            ("bitmask", "@K<1.0"),
            ("name", "@K>0"),
            ("boolean", "@K>0"),
            ("string-text", "@K>0"),
            ("number", "@K>0.6 && @K<0.5"),
            ("integer", "@K>0 && @K<1"),
            ("bitmask", "@K>=1 && @K<1"),
            ("bitmask", "@K>0 && @K<1"),
            ("integer", "@K>0 && @K<=0"),
        ] {
            assert_eq!(read(ty, expr), Some(false), "{ty} {expr}");
        }
        assert_eq!(
            num(5, 1).compare(num(50, 2)),
            Some(std::cmp::Ordering::Equal)
        );
        assert_eq!(
            num(-1, 0).compare(num(-5, 1)),
            Some(std::cmp::Ordering::Less)
        );
    }

    #[test]
    fn index_and_wildcard_keys_name_themselves() {
        let row = |k: &str, expr: &str| {
            let text = format!(
                "{}\n{k}\tnumber\t1.0\t\tFALSE\tFALSE\tFALSE\t\t[fn:Eval({expr})]\t\t\t\n",
                HEADER.join("\t")
            );
            let obj = parse_object("Invented", &text).expect("parses");
            let row = obj.keys.into_iter().next().expect("one row");
            let v = interpret(&row);
            v.possible
                .for_type(0)
                .and_then(|l| l.first())
                .map(|i| matches!(i.value, Item::Range(_)))
        };
        assert_eq!(row("0", "@0>=0"), Some(true));
        assert_eq!(row("*", "@*>0"), Some(true));
        assert_eq!(row("2*", "@2*>=0"), Some(true));
        assert_eq!(row("0", "@1>=0"), Some(false));
        assert_eq!(row("2*", "@2>=0"), Some(false));
        assert_eq!(row("*", "@K>0"), Some(false));
        // A `'` inside a key name opens no string.
        assert_eq!(row("O'Brien", "@O'Brien>0"), Some(true));
        // A `'` opens a string after each start position, told apart by a `)` or a space inside
        // it: unopened, the `)` unbalances the item (`malformed`) or the space splits the array.
        let possible = |ty: &str, field: &str| {
            let v = interpret(&key(ty, "", field, ""));
            v.possible
                .for_type(0)
                .and_then(|l| l.first())
                .map(|i| form(i).to_string())
        };
        assert_eq!(
            possible("number", "[fn:Eval(@J==')')]").as_deref(),
            Some("fn:Eval")
        );
        assert_eq!(
            possible("number", "[fn:Foo('a)')]").as_deref(),
            Some("fn:Foo")
        );
        assert_eq!(
            possible("number", "[fn:Foo(1,')')]").as_deref(),
            Some("fn:Foo")
        );
        assert_eq!(possible("number", "[[')']]").as_deref(), Some("not number"));
        assert_eq!(possible("string-text", "[')']").as_deref(), Some(""));
        assert_eq!(
            interpret(&key("rectangle", "[1 'a b']", "", "")).default,
            PerType::All(Some(DefaultValue::Array(vec![
                Literal::Number(num(1, 0)),
                Literal::String("a b".into()),
            ])))
        );
        // An index is matched as the parser prints it: row `01` is index 1.
        assert_eq!(row("01", "@1>=0"), Some(true));
        assert_eq!(row("01", "@01>=0"), Some(false));
    }

    #[test]
    fn untyped_text_that_starts_like_a_number_or_string_must_be_one() {
        // One list for two types: read without a type.
        let forms = |field: &str| -> Vec<String> {
            let v = interpret(&key("integer;name", "", field, ""));
            match v.possible {
                PerType::All(l) => l
                    .iter()
                    .map(|i| match &i.value {
                        Item::Value(Literal::Name(n)) => format!("name {n}"),
                        Item::Value(l) => format!("{l:?}"),
                        other => form(&plain(other.clone())).to_string(),
                    })
                    .collect(),
                PerType::Each(_) => vec!["per type".into()],
            }
        };
        assert_eq!(
            forms("[1234567890123456789,1e3,.5,+1,-x,'it''s',1.4]"),
            [
                "malformed",
                "malformed",
                "malformed",
                "malformed",
                "malformed",
                "malformed",
                "Number(Decimal { mantissa: 14, scale: 1 })"
            ]
        );
        // A quoted string keeps its `,` (items split outside quotes); an unclosed quote or an
        // empty item is malformed.
        assert_eq!(forms("['a,b']"), ["String(\"a,b\")"]);
        assert_eq!(forms("['a,*,b',*]"), ["String(\"a,*,b\")", ""]);
        assert_eq!(forms("['a,b]"), ["malformed"]);
        assert_eq!(forms("[a,,b]"), ["malformed"]);
        // Brackets inside strings don't count, and a gate keeps a quoted `,` in its argument.
        assert_eq!(
            forms("['[',']','a(b']"),
            ["String(\"[\")", "String(\"]\")", "String(\"a(b\")"]
        );
        let v = interpret(&key(
            "string-text",
            "",
            "[fn:SinceVersion(1.5,'a,*,b'),'z']",
            "",
        ));
        assert_eq!(
            v.possible,
            PerType::All(vec![
                Gated {
                    gates: vec![Gate::SinceVersion(Version { major: 1, minor: 5 })],
                    value: Item::Value(Literal::String("a,*,b".into())),
                },
                plain(Item::Value(Literal::String("z".into()))),
            ])
        );
        // A `;` inside a list's brackets is kept.
        let v = interpret(&key("integer;string-text", "", "[1];['a;b']", ""));
        assert_eq!(
            v.possible,
            PerType::Each(vec![
                vec![plain(Item::Value(Literal::Number(num(1, 0))))],
                vec![plain(Item::Value(Literal::String("a;b".into())))],
            ])
        );
        assert_eq!(
            forms("[A1,'x y',null,true,false]"),
            [
                "name A1",
                "String(\"x y\")",
                "Null",
                "Bool(true)",
                "Bool(false)"
            ]
        );
        // A non-ASCII letter is in no name (AC.1).
        assert_eq!(forms("[Caf\u{e9}]"), ["malformed"]);
        let v = interpret(&key("string-text", "", "['a,b']", ""));
        assert_eq!(
            v.possible,
            PerType::All(vec![plain(Item::Value(Literal::String("a,b".into())))])
        );
        // Array elements split on whitespace outside quotes too.
        assert_eq!(
            interpret(&key("rectangle", "['a b' 1]", "", "")).default,
            PerType::All(Some(DefaultValue::Array(vec![
                Literal::String("a b".into()),
                Literal::Number(num(1, 0)),
            ])))
        );
        // Array defaults are read without a type too: `...` is no literal.
        let d = interpret(&key("rectangle", "[0 1 ...]", "", "")).default;
        assert!(matches!(
            d,
            PerType::All(Some(DefaultValue::Unsupported(ref u))) if u.form == "malformed"
        ));
    }

    #[test]
    fn special_case_reads_ranges_only() {
        let v = interpret(&key(
            "integer",
            "",
            "",
            "[fn:IsPDFVersion(1.7,fn:Eval(@K>0)),3,fn:SinceVersion(1.5,*),abc]",
        ));
        let v17 = Version { major: 1, minor: 7 };
        let v15 = Version { major: 1, minor: 5 };
        let not_range = |text: &str| {
            Item::Unsupported(Unsupported {
                form: "not a range".into(),
                text: text.into(),
            })
        };
        assert_eq!(
            v.special,
            PerType::All(vec![
                Gated {
                    gates: vec![Gate::IsPdfVersion(v17)],
                    value: Item::Range(Range {
                        min: Some(Bound {
                            value: num(0, 0),
                            inclusive: false
                        }),
                        max: None,
                    }),
                },
                plain(not_range("3")),
                Gated {
                    gates: vec![Gate::SinceVersion(v15)],
                    value: not_range("*"),
                },
                // A literal that doesn't fit the type is `not a range` too, not `not integer`.
                plain(not_range("abc")),
            ])
        );
        // Per type, the text is the item's own spelling, gates kept.
        let v = interpret(&key(
            "integer;name",
            "",
            "",
            "[fn:SinceVersion(1.5,003)];[*]",
        ));
        assert_eq!(
            v.special,
            PerType::Each(vec![
                vec![Gated {
                    gates: vec![Gate::SinceVersion(v15)],
                    value: not_range("003"),
                }],
                vec![plain(not_range("*"))],
            ])
        );
        // The same items in PossibleValues are values.
        let v = interpret(&key("integer", "", "[3,*]", ""));
        assert_eq!(
            v.possible,
            PerType::All(vec![
                plain(Item::Value(Literal::Number(num(3, 0)))),
                plain(Item::AnyOther)
            ])
        );
    }

    #[test]
    fn hand_built_fields_over_the_parser_limit_are_not_read() {
        // Pinned as a literal, so raising the cap fails here.
        assert_eq!(MAX_FIELD_BYTES, 16 << 10);
        let mut row = key("name", "", "", "");
        let at = format!("[{}]", "A".repeat(MAX_FIELD_BYTES - 2));
        let past = format!("[{}]", "A".repeat(MAX_FIELD_BYTES - 1));
        row.possible_values = at.clone();
        row.default_value = at.clone();
        row.special_case = format!("[fn:Foo({})]", "x".repeat(MAX_FIELD_BYTES - 10));
        assert_eq!(row.special_case.len(), MAX_FIELD_BYTES);
        let v = interpret(&row);
        // Whole values, nothing truncated.
        let name = "A".repeat(MAX_FIELD_BYTES - 2);
        assert_eq!(
            v.possible,
            PerType::All(vec![plain(Item::Value(Literal::Name(name.clone())))])
        );
        assert_eq!(
            v.default,
            PerType::All(Some(DefaultValue::Array(vec![Literal::Name(name)])))
        );
        let text = row
            .special_case
            .get(1..MAX_FIELD_BYTES - 1)
            .unwrap_or_default();
        assert_eq!(
            v.special,
            PerType::All(vec![plain(Item::Unsupported(Unsupported {
                form: "fn:Foo".into(),
                text: text.into(),
            }))])
        );
        row.possible_values = past.clone();
        row.special_case = past.clone();
        row.default_value = past;
        let v = interpret(&row);
        let too_long = "field over the parser's limit";
        for list in [&v.possible, &v.special] {
            assert_eq!(
                list,
                &PerType::All(vec![plain(Item::Unsupported(Unsupported {
                    form: "malformed".into(),
                    text: too_long.into(),
                }))])
            );
        }
        assert!(matches!(
            v.default,
            PerType::All(Some(DefaultValue::Unsupported(ref u)))
                if u.text == too_long && u.form == "malformed"
        ));
    }

    #[test]
    fn items_split_outside_quotes_and_brackets() {
        assert_eq!(
            split_items("'a(b' 1\t2  [3 4]", Sep::Space),
            Some(vec!["'a(b'", "1", "2", "[3 4]"])
        );
        assert_eq!(
            split_items("'a,]',fn:F(1,2),x", Sep::Comma),
            Some(vec!["'a,]'", "fn:F(1,2)", "x"])
        );
        for (text, sep) in [
            ("'a", Sep::Space),
            ("a,", Sep::Comma),
            ("(a", Sep::Comma),
            ("a)", Sep::Space),
            ("[a)", Sep::Comma),
        ] {
            assert_eq!(split_items(text, sep), None, "{text:?}");
        }
        // Exactly MAX_DEPTH brackets nest, `(` and `[` mixed; one more is malformed (AS.8).
        // Pinned as a literal, so changing the constant fails here.
        assert_eq!(crate::parse::MAX_DEPTH, 16);
        let nest = |n: usize| {
            let open: String = (0..n).map(|i| if i % 2 == 0 { '(' } else { '[' }).collect();
            let close: String = open
                .chars()
                .rev()
                .map(|c| if c == '(' { ')' } else { ']' })
                .collect();
            format!("{open}x{close}")
        };
        let at = nest(16);
        assert_eq!(split_items(&at, Sep::Comma), Some(vec![at.as_str()]));
        assert_eq!(split_items(&nest(17), Sep::Comma), None);
        // Brackets inside a string don't count toward the depth.
        let quoted = format!("'{}'", "(".repeat(17));
        assert_eq!(
            split_items(&quoted, Sep::Comma),
            Some(vec![quoted.as_str()])
        );
        // Through `interpret`, a hand-built list's own `[` is one level: 15 inside is read,
        // 16 is one malformed item with the whole field as its text.
        let mut row = key("name", "", "", "");
        row.possible_values = format!("[{}]", nest(15));
        let v = interpret(&row);
        assert_eq!(
            v.possible.for_type(0).and_then(|l| l.first()).map(form),
            Some("not name")
        );
        row.possible_values = format!("[{}]", nest(16));
        let v = interpret(&row);
        assert_eq!(
            v.possible,
            PerType::All(vec![plain(Item::Unsupported(Unsupported {
                form: "malformed".into(),
                text: row.possible_values.clone(),
            }))])
        );
    }

    #[test]
    fn summary_counts_every_item_once() {
        let text = format!(
            "{h}\nA\tinteger\t1.0\t\tFALSE\tFALSE\tFALSE\t0\t[1,2,fn:Eval(@A>0)]\t[fn:Ignore()]\t\t\n\
             B\tname;integer\t1.0\t\tFALSE\tFALSE\tFALSE\t[X];[fn:Eval(1)]\t[X,*];[fn:Eval(@B mod 2)]\t\t\t\n",
            h = HEADER.join("\t")
        );
        let mut model = Model::default();
        let obj = parse_object("Invented", &text).expect("parses");
        model.objects.insert(obj.name.clone(), obj);
        let s = summarize(&model);
        assert_eq!(
            s.to_string(),
            "DefaultValue interpreted: 2\nPossibleValues interpreted: 5\n\
             DefaultValue fn:Eval: 1\nPossibleValues fn:Eval: 1\nSpecialCase fn:Ignore: 1\n"
        );
    }
}
