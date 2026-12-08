//! Valid and boundary COS objects from the Arlington model (specs/tooling/arlington.md item 12,
//! issue #591).
//!
//! For one object definition and one PDF version, [`generate`] builds a minimal valid object, a
//! full valid object and boundary variants, each labelled with what it breaks, as an in-memory
//! [`Cos`] tree (no engine dependency; #592 writes them as PDF bytes). It reads the typed
//! columns of [`crate::values`] and never guesses: every form it can't read is skipped and
//! counted in [`Samples::skipped`].

use std::collections::{BTreeMap, BTreeSet};
use std::fmt;

use crate::Model;
use crate::model::{
    Gate, Indirect, KeyDef, KeyName, ObjectDef, Required, Since, ValueType, Version,
};
use crate::values::{self, Decimal, Item, Literal, PerType, Range, Values};

/// The deepest link chain [`Options::max_depth`] may ask for.
pub const MAX_DEPTH: usize = 8;
/// Most COS nodes in one sample; a sample that needs more is not generated.
pub const MAX_NODES: usize = 10_000;

/// A COS value (ISO 32000-2 §7.3), in memory only.
#[derive(Debug, Clone, PartialEq, Eq)]
pub enum Cos {
    Null,
    Bool(bool),
    /// An integer (scale 0) or a real number (§7.3.3).
    Number(Decimal),
    /// A name, without the leading `/`.
    Name(String),
    String(Vec<u8>),
    Array(Vec<Cos>),
    /// Entries in key order of the object definition.
    Dict(Vec<(String, Cos)>),
    /// A stream's dictionary; its data is empty (so a `Length` key holds 0).
    Stream(Vec<(String, Cos)>),
    /// Written as an indirect object and referred to here (§7.3.10).
    Indirect(Box<Cos>),
}

/// What a sample is, or what it breaks.
#[derive(Debug, Clone, PartialEq, Eq)]
pub enum Label {
    /// Required keys only.
    Minimal,
    /// Every key valid for the version.
    Full,
    /// The full object without this required key (an array ends before this element).
    MissingRequired(String),
    /// This key holds a value of a type it doesn't allow.
    WrongType { key: String, given: &'static str },
    /// This key holds a value outside its possible values or range.
    OutsideValues { key: String, value: String },
    /// This key must be indirect and is direct.
    DirectForIndirect(String),
    /// This key must be direct and is indirect.
    IndirectForDirect(String),
}

impl fmt::Display for Label {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        match self {
            Self::Minimal => f.write_str("minimal"),
            Self::Full => f.write_str("full"),
            Self::MissingRequired(k) => write!(f, "{k}: required, missing"),
            Self::WrongType { key, given } => write!(f, "{key}: wrong type {given}"),
            Self::OutsideValues { key, value } => {
                write!(f, "{key}: outside possible values {value}")
            }
            Self::DirectForIndirect(k) => write!(f, "{k}: direct, must be indirect"),
            Self::IndirectForDirect(k) => write!(f, "{k}: indirect, must be direct"),
        }
    }
}

/// One generated object.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Sample {
    pub label: Label,
    pub value: Cos,
}

/// Everything generated for one object definition at one version.
#[derive(Debug, Clone, Default, PartialEq, Eq)]
pub struct Samples {
    pub samples: Vec<Sample>,
    /// A valid sample that couldn't be built, with the reason (its boundary variants are
    /// missing too when it is the full one).
    pub not_generated: Vec<(Label, String)>,
    /// Forms skipped, by reason: each (object, key, reason) counts once.
    pub skipped: BTreeMap<String, usize>,
}

/// What to generate.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct Options {
    pub version: Version,
    /// Link levels below the object itself: 0 generates no linked object.
    pub max_depth: usize,
}

/// Why [`generate`] refused to run.
#[derive(Debug, Clone, PartialEq, Eq)]
pub enum SampleError {
    UnknownObject(String),
    DepthOverCap(usize),
}

impl fmt::Display for SampleError {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        match self {
            Self::UnknownObject(n) => write!(f, "no object definition named {n}"),
            Self::DepthOverCap(d) => write!(f, "max_depth {d} is over the cap {MAX_DEPTH}"),
        }
    }
}

impl std::error::Error for SampleError {}

/// Generates the samples of `object` (specs/tooling/arlington.md item 12).
pub fn generate(model: &Model, object: &str, opts: &Options) -> Result<Samples, SampleError> {
    generate_capped(model, object, opts, MAX_NODES)
}

fn generate_capped(
    model: &Model,
    object: &str,
    opts: &Options,
    max_nodes: usize,
) -> Result<Samples, SampleError> {
    if opts.max_depth > MAX_DEPTH {
        return Err(SampleError::DepthOverCap(opts.max_depth));
    }
    let def = model
        .objects
        .get(object)
        .ok_or_else(|| SampleError::UnknownObject(object.into()))?;
    let mut g = Gen {
        model,
        version: opts.version,
        max_depth: opts.max_depth,
        max_nodes,
        nodes: 0,
        seen: BTreeSet::new(),
    };
    let shape = top_shape(model, def);
    let mut out = Samples::default();
    match g.sample(|g| g.object(def, shape, false, 0).map(|o| o.value)) {
        Ok(value) => out.samples.push(Sample {
            label: Label::Minimal,
            value,
        }),
        Err(reason) => out.not_generated.push((Label::Minimal, reason)),
    }
    match g.sample(|g| g.object(def, shape, true, 0)) {
        Ok(full) => {
            let variants = g.variants(def, &full);
            out.samples.push(Sample {
                label: Label::Full,
                value: full.value,
            });
            out.samples.extend(variants);
        }
        Err(reason) => out.not_generated.push((Label::Full, reason)),
    }
    for (_, _, reason) in g.seen {
        let n = out.skipped.entry(reason).or_default();
        *n = n.saturating_add(1);
    }
    Ok(out)
}

/// Whether an object is written as a dictionary, an array or a stream.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
enum Shape {
    Dict,
    Array,
    Stream,
}

/// The shape of an object generated on its own: an array if its keys are indexes, else a
/// stream or an array if some row links to it as one, else a dictionary.
fn top_shape(model: &Model, def: &ObjectDef) -> Shape {
    if def
        .keys
        .iter()
        .any(|k| matches!(k.key, KeyName::Index(_) | KeyName::IndexRepeat(_)))
    {
        return Shape::Array;
    }
    let linked_as = |ty: ValueType| {
        model.objects.values().flat_map(|o| &o.keys).any(|k| {
            k.types
                .iter()
                .any(|t| t.ty.value == ty && t.links.iter().any(|l| l.value == def.name))
        })
    };
    if linked_as(ValueType::Stream) {
        Shape::Stream
    } else if linked_as(ValueType::Array) {
        Shape::Array
    } else {
        Shape::Dict
    }
}

/// Whether gates hold at `v`; `None` for an extension gate (not generated).
fn gates_hold(gates: &[Gate], v: Version) -> Option<bool> {
    let mut holds = true;
    for gate in gates {
        holds &= match gate {
            Gate::SinceVersion(x) => v >= *x,
            Gate::BeforeVersion(x) => v < *x,
            Gate::IsPdfVersion(x) => v == *x,
            // A deprecated form is left out from its version on: valid samples write strictly.
            Gate::Deprecated(x) => v < *x,
            Gate::Extension(_) => return None,
        };
    }
    Some(holds)
}

/// The version a `SinceVersion` predicate gives without extensions: only the form
/// `fn:Eval(fn:Extension(NAME[,V]) || VERSION)` (either order) is read.
fn since_eval(text: &str) -> Option<Version> {
    let inner = text.strip_prefix("fn:Eval(")?.strip_suffix(')')?;
    let (a, b) = inner.split_once("||")?;
    let (a, b) = (a.trim(), b.trim());
    let is_extension = |s: &str| {
        s.strip_prefix("fn:Extension(")
            .and_then(|r| r.strip_suffix(')'))
            .is_some_and(|args| !args.contains(['(', ')', '|']))
    };
    match (Version::parse(a), Version::parse(b)) {
        (None, Some(v)) if is_extension(a) => Some(v),
        (Some(v), None) if is_extension(b) => Some(v),
        _ => None,
    }
}

/// How a key's value is placed in valid samples, and whether the other placement is a
/// boundary variant.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
struct Placement {
    indirect: bool,
    boundary: bool,
}

/// What a type alternative's PossibleValues and SpecialCase allow at the version.
#[derive(Debug, Clone, Default)]
struct Allowed {
    literals: Vec<Literal>,
    ranges: Vec<Range>,
    /// `*`, or an empty list: other values are allowed too.
    open: bool,
    /// An item was skipped, so the set is not fully known.
    unknown: bool,
    special: Vec<Range>,
}

impl Allowed {
    fn admits(&self, d: Decimal) -> bool {
        let listed = self.open
            || self.literals.contains(&Literal::Number(d))
            || self.ranges.iter().any(|r| meets(r, d));
        listed && self.special.iter().all(|r| meets(r, d))
    }
}

fn meets(r: &Range, d: Decimal) -> bool {
    use std::cmp::Ordering::{Greater, Less};
    let ok = |b: &values::Bound, want| match d.compare(b.value) {
        Some(o) => o == want || (b.inclusive && o.is_eq()),
        None => false,
    };
    r.min.as_ref().is_none_or(|b| ok(b, Greater)) && r.max.as_ref().is_none_or(|b| ok(b, Less))
}

/// `a + b` exactly, at the larger scale.
fn add(a: Decimal, b: Decimal) -> Option<Decimal> {
    let scale = a.scale.max(b.scale);
    let up = |d: Decimal| {
        10i128
            .checked_pow(u32::from(scale.checked_sub(d.scale)?))
            .and_then(|p| i128::from(d.mantissa).checked_mul(p))
    };
    let sum = up(a)?.checked_add(up(b)?)?;
    Some(Decimal {
        mantissa: i64::try_from(sum).ok()?,
        scale,
    })
}

fn is_numeric(ty: ValueType) -> bool {
    matches!(
        ty,
        ValueType::Integer | ValueType::Bitmask | ValueType::Number
    )
}

fn is_string(ty: ValueType) -> bool {
    matches!(
        ty,
        ValueType::String | ValueType::StringAscii | ValueType::StringByte | ValueType::StringText
    )
}

/// Whether a literal is a value of `ty`.
fn fits(l: &Literal, ty: ValueType) -> bool {
    match l {
        Literal::Null => ty == ValueType::Null,
        Literal::Bool(_) => ty == ValueType::Boolean,
        Literal::Number(d) => ty == ValueType::Number || (is_numeric(ty) && d.is_integer()),
        Literal::Name(_) => ty == ValueType::Name,
        Literal::String(_) => is_string(ty) || ty == ValueType::Date,
    }
}

fn cos_of(l: &Literal) -> Cos {
    match l {
        Literal::Null => Cos::Null,
        Literal::Bool(b) => Cos::Bool(*b),
        Literal::Number(d) => Cos::Number(*d),
        Literal::Name(n) => Cos::Name(n.clone()),
        Literal::String(s) => Cos::String(s.clone().into_bytes()),
    }
}

fn int(n: i64) -> Decimal {
    Decimal {
        mantissa: n,
        scale: 0,
    }
}

/// Values of other types for wrong-type variants, each with the types it would satisfy.
const WRONG: [(&str, &[ValueType]); 6] = [
    ("boolean", &[ValueType::Boolean]),
    (
        "integer",
        &[ValueType::Integer, ValueType::Bitmask, ValueType::Number],
    ),
    ("name", &[ValueType::Name]),
    (
        "string",
        &[
            ValueType::String,
            ValueType::StringAscii,
            ValueType::StringByte,
            ValueType::StringText,
            ValueType::Date,
        ],
    ),
    (
        "array",
        &[ValueType::Array, ValueType::Matrix, ValueType::Rectangle],
    ),
    (
        "dictionary",
        &[
            ValueType::Dictionary,
            ValueType::NameTree,
            ValueType::NumberTree,
        ],
    ),
];

fn wrong_value(given: &str) -> Cos {
    match given {
        "boolean" => Cos::Bool(true),
        "integer" => Cos::Number(int(1)),
        "name" => Cos::Name("Jpdf".into()),
        "string" => Cos::String(b"jpdf".to_vec()),
        "array" => Cos::Array(Vec::new()),
        _ => Cos::Dict(Vec::new()),
    }
}

/// Where a key's value sits in the object.
#[derive(Debug, Clone, PartialEq, Eq)]
enum Slot {
    Key(String),
    Element(usize),
}

/// One key's value in a generated object.
#[derive(Debug, Clone)]
struct Entry<'m> {
    def: &'m KeyDef,
    slot: Slot,
    ty_index: usize,
    ty: ValueType,
    placement: Placement,
    /// The value as placed (wrapped in [`Cos::Indirect`] when indirect).
    value: Cos,
}

#[derive(Debug, Clone)]
struct Built<'m> {
    shape: Shape,
    entries: Vec<Entry<'m>>,
    value: Cos,
}

fn assemble(shape: Shape, entries: &[Entry<'_>]) -> Cos {
    let pairs = || {
        entries
            .iter()
            .filter_map(|e| match &e.slot {
                Slot::Key(k) => Some((k.clone(), e.value.clone())),
                Slot::Element(_) => None,
            })
            .collect()
    };
    match shape {
        Shape::Dict => Cos::Dict(pairs()),
        Shape::Stream => Cos::Stream(pairs()),
        Shape::Array => Cos::Array(entries.iter().map(|e| e.value.clone()).collect()),
    }
}

struct Gen<'m> {
    model: &'m Model,
    version: Version,
    max_depth: usize,
    max_nodes: usize,
    nodes: usize,
    /// (object, key, reason) of every skipped form.
    seen: BTreeSet<(String, String, String)>,
}

impl<'m> Gen<'m> {
    fn sample<T>(&mut self, f: impl FnOnce(&mut Self) -> Result<T, String>) -> Result<T, String> {
        self.nodes = 0;
        // An optional value that crossed the cap was left out: the sample is cut short.
        match f(self) {
            Ok(_) if self.nodes > self.max_nodes => Err("node limit".into()),
            r => r,
        }
    }

    fn skip(&mut self, object: &str, key: &KeyDef, reason: String) {
        self.seen
            .insert((object.into(), key.key.to_string(), reason));
    }

    fn node(&mut self) -> Result<(), String> {
        self.nodes = self.nodes.saturating_add(1);
        match self.nodes > self.max_nodes {
            true => Err("node limit".into()),
            false => Ok(()),
        }
    }

    /// Whether a key exists at the version; `None` when its `SinceVersion` isn't read.
    fn key_applies(&mut self, object: &str, key: &KeyDef) -> Option<bool> {
        let since = match &key.since {
            Since::Version(v) => *v,
            Since::Extension { .. } => {
                self.skip(object, key, "SinceVersion fn:Extension".into());
                return None;
            }
            Since::Expr(text) => match since_eval(text) {
                Some(v) => v,
                None => {
                    self.skip(object, key, "SinceVersion fn:Eval".into());
                    return None;
                }
            },
        };
        Some(self.version >= since)
    }

    fn placement(&mut self, object: &str, key: &KeyDef, index: usize) -> Option<Placement> {
        let rule = match key.indirect.as_slice() {
            [only] => only,
            many => many.get(index)?,
        };
        let (indirect, boundary) = match rule {
            Indirect::Must => (true, true),
            Indirect::MustBeDirect => (false, true),
            Indirect::May => (false, false),
            // A conditional rule: the safe placement, with no boundary variant.
            Indirect::Expr(e) if e.starts_with("fn:MustBeDirect(") => (false, false),
            Indirect::Expr(e) if e.starts_with("fn:MustBeIndirect(") => (true, false),
            Indirect::Expr(e) => {
                let form = e.split_once('(').map_or(e.as_str(), |(h, _)| h);
                self.skip(object, key, format!("IndirectReference {form}"));
                return None;
            }
        };
        Some(Placement { indirect, boundary })
    }

    /// What PossibleValues and SpecialCase allow for the type at `index`.
    fn allowed(
        &mut self,
        object: &str,
        key: &KeyDef,
        v: &Values,
        index: usize,
        ty: ValueType,
    ) -> Allowed {
        let mut a = Allowed::default();
        let shared = matches!(v.possible, PerType::All(_)) && key.types.len() > 1;
        let possible = v.possible.for_type(index).map_or(&[][..], Vec::as_slice);
        a.open = possible.is_empty();
        let mut fitting = 0usize;
        for item in possible {
            match gates_hold(&item.gates, self.version) {
                None => {
                    self.skip(object, key, "PossibleValues gate fn:Extension".into());
                    a.unknown = true;
                    continue;
                }
                Some(false) => continue,
                Some(true) => {}
            }
            match &item.value {
                Item::Value(l) if fits(l, ty) => {
                    a.literals.push(l.clone());
                    fitting = fitting.saturating_add(1);
                }
                Item::Value(_) => {}
                Item::AnyOther => a.open = true,
                Item::Range(r) if is_numeric(ty) => {
                    a.ranges.push(*r);
                    fitting = fitting.saturating_add(1);
                }
                Item::Range(_) => {}
                Item::Unsupported(u) => {
                    self.skip(object, key, format!("PossibleValues {}", u.form));
                    a.unknown = true;
                }
            }
        }
        // One list for several types constrains only the types its items fit.
        if shared && fitting == 0 && !a.unknown {
            a.open = true;
        }
        let special = v.special.for_type(index).map_or(&[][..], Vec::as_slice);
        for item in special {
            match (gates_hold(&item.gates, self.version), &item.value) {
                (Some(true), Item::Range(r)) if is_numeric(ty) => a.special.push(*r),
                (Some(false), _) | (Some(true), Item::Range(_)) => {}
                (None, _) => self.skip(object, key, "SpecialCase gate fn:Extension".into()),
                (Some(true), Item::Unsupported(u)) => {
                    // Not checked: valid samples meet every interpreted constraint only.
                    self.skip(object, key, format!("SpecialCase {}", u.form));
                }
                (Some(true), _) => {}
            }
        }
        a
    }

    /// A value of `ty` that `a` allows, before placement.
    fn pick(
        &mut self,
        ty: ValueType,
        a: &Allowed,
        links: &[String],
        depth: usize,
    ) -> Result<Cos, String> {
        if !a.open && a.literals.is_empty() && a.ranges.is_empty() {
            return Err("no interpreted value".into());
        }
        if is_numeric(ty) {
            let step = |d: Decimal| match ty {
                ValueType::Number => Decimal {
                    mantissa: 1,
                    scale: d.scale.max(1),
                },
                _ => int(1),
            };
            let mut candidates: Vec<Decimal> = a
                .literals
                .iter()
                .filter_map(|l| match l {
                    Literal::Number(d) => Some(*d),
                    _ => None,
                })
                .collect();
            for r in a.ranges.iter().chain(&a.special) {
                for b in r.min.iter() {
                    candidates.push(b.value);
                    candidates.extend(add(b.value, step(b.value)));
                }
                for b in r.max.iter() {
                    candidates.push(b.value);
                    candidates.extend(add(
                        b.value,
                        Decimal {
                            mantissa: -1,
                            ..step(b.value)
                        },
                    ));
                }
            }
            candidates.extend([int(0), int(1)]);
            let whole = ty != ValueType::Number;
            return match candidates
                .into_iter()
                .find(|d| (!whole || d.is_integer()) && a.admits(*d))
            {
                Some(d) => {
                    self.node()?;
                    Ok(Cos::Number(d))
                }
                None => Err("no value meets the ranges".into()),
            };
        }
        if let Some(l) = a.literals.first() {
            self.node()?;
            return Ok(cos_of(l));
        }
        self.node()?;
        Ok(match ty {
            ValueType::Boolean => Cos::Bool(true),
            ValueType::Null => Cos::Null,
            ValueType::Name => Cos::Name("Jpdf".into()),
            ValueType::Date => Cos::String(b"D:20260101000000Z".to_vec()),
            ValueType::String
            | ValueType::StringAscii
            | ValueType::StringByte
            | ValueType::StringText => Cos::String(b"jpdf".to_vec()),
            ValueType::Matrix => {
                Cos::Array([1, 0, 0, 1, 0, 0].map(|n| Cos::Number(int(n))).to_vec())
            }
            ValueType::Rectangle => Cos::Array([0, 0, 1, 1].map(|n| Cos::Number(int(n))).to_vec()),
            // An empty tree (§7.9.6, §7.9.7); its value objects are not generated.
            ValueType::NameTree => Cos::Dict(vec![("Names".into(), Cos::Array(Vec::new()))]),
            ValueType::NumberTree => Cos::Dict(vec![("Nums".into(), Cos::Array(Vec::new()))]),
            ValueType::Array | ValueType::Dictionary | ValueType::Stream => {
                return self.linked(ty, links, depth);
            }
            ValueType::Integer | ValueType::Bitmask | ValueType::Number => Cos::Number(int(0)),
        })
    }

    /// The minimal object of the first link that can be generated one level down.
    fn linked(&mut self, ty: ValueType, links: &[String], depth: usize) -> Result<Cos, String> {
        let Some(child_depth) = depth.checked_add(1).filter(|d| *d <= self.max_depth) else {
            return Err("depth limit".into());
        };
        let shape = match ty {
            ValueType::Stream => Shape::Stream,
            ValueType::Array => Shape::Array,
            _ => Shape::Dict,
        };
        let mut last = String::from("no link at this version");
        let model = self.model;
        for name in links {
            let Some(def) = model.objects.get(name) else {
                continue;
            };
            match self.object(def, shape, false, child_depth) {
                Ok(b) => return Ok(b.value),
                Err(e) => last = format!("{name}: {e}"),
            }
        }
        Err(last)
    }

    /// The value of one key, trying its type alternatives (unlinked ones first).
    fn key_value(
        &mut self,
        object: &str,
        key: &'m KeyDef,
        slot: Slot,
        depth: usize,
    ) -> Result<Entry<'m>, String> {
        let vals = values::interpret(key);
        let mut order: Vec<usize> = (0..key.types.len()).collect();
        order.sort_by_key(|i| key.types.get(*i).is_some_and(|t| t.ty.value.needs_link()));
        let mut last = String::from("no type at this version");
        for index in order {
            let Some(alt) = key.types.get(index) else {
                continue;
            };
            match gates_hold(&alt.ty.gates, self.version) {
                None => {
                    self.skip(object, key, "Type gate fn:Extension".into());
                    continue;
                }
                Some(false) => continue,
                Some(true) => {}
            }
            let mut links = Vec::new();
            for l in &alt.links {
                match gates_hold(&l.gates, self.version) {
                    Some(true) => links.push(l.value.clone()),
                    Some(false) => {}
                    None => self.skip(object, key, "Link gate fn:Extension".into()),
                }
            }
            let ty = alt.ty.value;
            let Some(mut placement) = self.placement(object, key, index) else {
                continue;
            };
            if ty == ValueType::Stream {
                // Every stream is an indirect object (§7.3.8.1), so only a direct stream under
                // `TRUE` is a boundary variant.
                placement.boundary &= placement.indirect;
                placement.indirect = true;
            }
            let allowed = self.allowed(object, key, &vals, index, ty);
            match self.pick(ty, &allowed, &links, depth) {
                Ok(v) => {
                    let value = match placement.indirect {
                        true => Cos::Indirect(Box::new(v)),
                        false => v,
                    };
                    return Ok(Entry {
                        def: key,
                        slot,
                        ty_index: index,
                        ty,
                        placement,
                        value,
                    });
                }
                Err(e) => last = e,
            }
        }
        Err(format!("{}: {last}", key.key))
    }

    /// A valid object: required keys only, or (`full`) every key valid for the version.
    fn object(
        &mut self,
        def: &'m ObjectDef,
        shape: Shape,
        full: bool,
        depth: usize,
    ) -> Result<Built<'m>, String> {
        self.node()?;
        let mut wanted: Vec<(&'m KeyDef, bool)> = Vec::new();
        for key in &def.keys {
            match self.key_applies(&def.name, key) {
                Some(true) => {}
                Some(false) => continue,
                // A required key that may exist at this version can't be left out.
                None if key.required == Required::Always => {
                    return Err(format!("{}: SinceVersion not read", key.key));
                }
                None => continue,
            }
            let required = match &key.required {
                Required::Always => true,
                // Present is always allowed, so a conditionally required key is written.
                Required::If(_) => true,
                Required::Never => false,
            };
            let deprecated = key.deprecated.is_some_and(|d| self.version >= d);
            let always = key.required == Required::Always;
            if always || (required && !deprecated) || (full && !deprecated) {
                wanted.push((key, always));
            }
        }
        let mut entries = Vec::new();
        if shape == Shape::Array {
            // Elements by index; the minimal array runs up to its last required element.
            let mut indexed: Vec<(u32, &'m KeyDef, bool)> = wanted
                .iter()
                .filter_map(|(k, always)| match k.key {
                    KeyName::Index(i) => Some((i, *k, *always)),
                    _ => None,
                })
                .collect();
            indexed.sort_by_key(|(i, _, _)| *i);
            let defined: BTreeMap<u32, &'m KeyDef> = def
                .keys
                .iter()
                .filter_map(|k| match k.key {
                    KeyName::Index(i) => Some((i, k)),
                    _ => None,
                })
                .collect();
            let last = indexed.last().map(|(i, _, _)| *i);
            // An element with no value ends the array there, unless a required one follows.
            let mut ended = false;
            if let Some(last) = last {
                for i in 0..=last {
                    let Some(k) = defined.get(&i) else {
                        return Err(format!("no definition for element {i}"));
                    };
                    let pos = usize::try_from(i).map_err(|_| "index over usize")?;
                    match self.key_value(&def.name, k, Slot::Element(pos), depth) {
                        Ok(e) => entries.push(e),
                        // A required element or repeat after it: the array can't end here.
                        Err(e)
                            if indexed.iter().any(|(j, _, always)| *j >= i && *always)
                                || wanted.iter().any(|(k, always)| {
                                    *always
                                        && matches!(
                                            k.key,
                                            KeyName::IndexRepeat(_) | KeyName::Wildcard
                                        )
                                }) =>
                        {
                            return Err(e);
                        }
                        Err(_) => {
                            ended = true;
                            break;
                        }
                    }
                }
            }
            for (k, always) in &wanted {
                if let KeyName::Name(_) = k.key {
                    self.skip(&def.name, k, "name key in an array".into());
                    continue;
                }
                if ended {
                    continue;
                }
                if matches!(k.key, KeyName::IndexRepeat(_) | KeyName::Wildcard) {
                    let pos = entries.len();
                    match self.key_value(&def.name, k, Slot::Element(pos), depth) {
                        Ok(e) => entries.push(e),
                        Err(e) if *always => return Err(e),
                        Err(_) => {}
                    }
                }
            }
        } else {
            for (k, always) in &wanted {
                let name = match &k.key {
                    KeyName::Name(n) => n.clone(),
                    // Any key: a name no other row of the object uses.
                    KeyName::Wildcard => "JpdfAnyKey".into(),
                    KeyName::Index(_) | KeyName::IndexRepeat(_) => {
                        self.skip(&def.name, k, "index key in a dictionary".into());
                        continue;
                    }
                };
                match self.key_value(&def.name, k, Slot::Key(name), depth) {
                    Ok(e) => entries.push(e),
                    Err(e) if *always => return Err(e),
                    Err(_) => {}
                }
            }
        }
        let value = assemble(shape, &entries);
        Ok(Built {
            shape,
            entries,
            value,
        })
    }

    /// The boundary variants of a full object.
    fn variants(&mut self, def: &'m ObjectDef, full: &Built<'m>) -> Vec<Sample> {
        let mut out = Vec::new();
        let with = |entries: &[Entry<'m>], at: usize, value: Cos| {
            let mut e = entries.to_vec();
            if let Some(slot) = e.get_mut(at) {
                slot.value = value;
            }
            assemble(full.shape, &e)
        };
        for (at, e) in full.entries.iter().enumerate() {
            let key = e.def.key.to_string();
            if e.def.required == Required::Always {
                let kept: Vec<Entry<'m>> = match e.slot {
                    Slot::Element(pos) => full.entries.iter().take(pos).cloned().collect(),
                    Slot::Key(_) => full
                        .entries
                        .iter()
                        .filter(|o| o.slot != e.slot)
                        .cloned()
                        .collect(),
                };
                out.push(Sample {
                    label: Label::MissingRequired(key.clone()),
                    value: assemble(full.shape, &kept),
                });
            }
            let all: Vec<ValueType> = e.def.types.iter().map(|t| t.ty.value).collect();
            if let Some((given, _)) = WRONG
                .iter()
                .find(|(_, hits)| !hits.iter().any(|t| all.contains(t)))
            {
                out.push(Sample {
                    label: Label::WrongType {
                        key: key.clone(),
                        given,
                    },
                    value: with(&full.entries, at, place(e, wrong_value(given))),
                });
            }
            for v in self.outside(def, e) {
                out.push(Sample {
                    label: Label::OutsideValues {
                        key: key.clone(),
                        value: describe(&v),
                    },
                    value: with(&full.entries, at, v),
                });
            }
            if e.placement.boundary {
                let (label, value) = match &e.value {
                    Cos::Indirect(inner) => {
                        (Label::DirectForIndirect(key.clone()), (**inner).clone())
                    }
                    other => (
                        Label::IndirectForDirect(key.clone()),
                        Cos::Indirect(Box::new(other.clone())),
                    ),
                };
                out.push(Sample {
                    label,
                    value: with(&full.entries, at, value),
                });
            }
        }
        out
    }

    /// Values just outside what the entry's type allows (none for an open or unknown set).
    fn outside(&mut self, def: &ObjectDef, e: &Entry<'_>) -> Vec<Cos> {
        let vals = values::interpret(e.def);
        let a = self.allowed(&def.name, e.def, &vals, e.ty_index, e.ty);
        let place = |v: Cos| place(e, v);
        if is_numeric(e.ty) {
            if (a.open || a.unknown) && a.special.is_empty() {
                return Vec::new();
            }
            let whole = e.ty != ValueType::Number;
            // Just outside: an exclusive bound itself, else one step past it (1, or one unit
            // of the bound's last decimal place, at least 0.1, for a number key).
            let past = |b: Decimal, dir: i64| {
                let scale = if whole { 0 } else { b.scale.max(1) };
                add(
                    b,
                    Decimal {
                        mantissa: dir,
                        scale,
                    },
                )
            };
            let mut candidates: Vec<Option<Decimal>> = Vec::new();
            for r in a.ranges.iter().chain(&a.special) {
                for (bound, dir) in [(r.min, -1), (r.max, 1)] {
                    candidates.extend(bound.map(|b| match b.inclusive {
                        true => past(b.value, dir),
                        false => Some(b.value),
                    }));
                }
            }
            if !a.open && !a.unknown {
                for l in &a.literals {
                    if let Literal::Number(d) = l {
                        candidates.extend([past(*d, -1), past(*d, 1)]);
                    }
                }
            }
            let mut found: Vec<Decimal> = Vec::new();
            for d in candidates.into_iter().flatten() {
                let breaks = match !a.open && !a.unknown {
                    true => !a.admits(d),
                    false => !a.special.iter().all(|r| meets(r, d)),
                };
                if breaks && (!whole || d.is_integer()) && !found.contains(&d) {
                    found.push(d);
                }
            }
            found.sort_by(|x, y| x.compare(*y).unwrap_or(std::cmp::Ordering::Equal));
            return found.into_iter().map(|d| place(Cos::Number(d))).collect();
        }
        if a.open || a.unknown || a.literals.is_empty() {
            return Vec::new();
        }
        let candidate = match e.ty {
            ValueType::Name => Literal::Name("JpdfNotListed".into()),
            ValueType::Boolean => match a.literals.as_slice() {
                [Literal::Bool(b)] => Literal::Bool(!b),
                _ => return Vec::new(),
            },
            t if is_string(t) || t == ValueType::Date => Literal::String("jpdf-not-listed".into()),
            _ => return Vec::new(),
        };
        match a.literals.contains(&candidate) {
            true => Vec::new(),
            false => vec![place(cos_of(&candidate))],
        }
    }
}

/// A value placed as the entry's valid value is (indirect or direct).
fn place(e: &Entry<'_>, v: Cos) -> Cos {
    match e.placement.indirect {
        true => Cos::Indirect(Box::new(v)),
        false => v,
    }
}

/// A short form of a value for labels.
fn describe(v: &Cos) -> String {
    match v {
        Cos::Indirect(inner) => describe(inner),
        Cos::Number(d) => d.to_string(),
        Cos::Name(n) => format!("/{n}"),
        Cos::String(s) => format!("({})", String::from_utf8_lossy(s)),
        Cos::Bool(b) => b.to_string(),
        other => format!("{other:?}"),
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::parse::{HEADER, parse_object};

    /// Invented objects: rows of `Key|Type|Since|Deprecated|Required|Indirect|Default|Possible|
    /// Special|Link`, one per line (no Arlington text, #60).
    fn model(objects: &[(&str, &str)]) -> Model {
        let mut m = Model::default();
        for (name, rows) in objects {
            let mut text = HEADER.join("\t");
            for row in rows.lines().map(str::trim).filter(|r| !r.is_empty()) {
                // `||` inside a column is a predicate's "or", not two separators.
                let row = row.replace(" || ", "\u{0}");
                let c: Vec<String> = row.split('|').map(|c| c.replace('\u{0}', " || ")).collect();
                assert_eq!(c.len(), 10, "{row}");
                let (head, tail) = c.split_at(6);
                text.push_str(&format!(
                    "\n{}\tFALSE\t{}\t\n",
                    head.join("\t"),
                    tail.join("\t")
                ));
            }
            let def = parse_object(name, &text).expect("invented object parses");
            m.objects.insert((*name).into(), def);
        }
        crate::check::check(&m).expect("invented model checks");
        m
    }

    fn v(s: &str) -> Version {
        Version::parse(s).expect("a version")
    }

    fn run(m: &Model, object: &str, version: &str, depth: usize) -> Samples {
        let opts = Options {
            version: v(version),
            max_depth: depth,
        };
        generate(m, object, &opts).expect("generates")
    }

    /// A compact PDF-like form: `<</K 1>>`, `[1 /N]`, `S<<…>>` for a stream, `R(…)` indirect.
    fn show(c: &Cos) -> String {
        let dict = |e: &[(String, Cos)]| {
            let inner: Vec<String> = e.iter().map(|(k, v)| format!("/{k} {}", show(v))).collect();
            format!("<<{}>>", inner.join(" "))
        };
        match c {
            Cos::Null => "null".into(),
            Cos::Array(a) => format!("[{}]", a.iter().map(show).collect::<Vec<_>>().join(" ")),
            Cos::Dict(e) => dict(e),
            Cos::Stream(e) => format!("S{}", dict(e)),
            Cos::Indirect(i) => format!("R({})", show(i)),
            other => describe(other),
        }
    }

    fn get(s: &Samples, label: &str) -> String {
        let found = s.samples.iter().find(|x| x.label.to_string() == label);
        found.map_or_else(|| format!("no {label}"), |x| show(&x.value))
    }

    fn labels(s: &Samples) -> Vec<String> {
        s.samples.iter().map(|x| x.label.to_string()).collect()
    }

    const VERSIONED: &str = "
        Type|name|1.0||TRUE|FALSE||[O]||
        A|integer|1.5||FALSE|FALSE||||
        B|boolean|1.0|1.4|FALSE|FALSE||||
        C|name|1.0||fn:IsRequired(fn:IsPresent(A))|FALSE||||
        E|name|1.6|1.6|TRUE|FALSE||||";

    #[test]
    fn minimal_and_full_follow_the_version() {
        let m = model(&[("O", VERSIONED)]);
        let at = |ver| run(&m, "O", ver, 0);
        // Conditionally required C is written in both; deprecated B only before 1.4; required
        // E even when deprecated; A from 1.5.
        assert_eq!(get(&at("1.3"), "minimal"), "<</Type /O /C /Jpdf>>");
        assert_eq!(get(&at("1.3"), "full"), "<</Type /O /B true /C /Jpdf>>");
        assert_eq!(get(&at("1.4"), "full"), "<</Type /O /C /Jpdf>>");
        assert_eq!(get(&at("1.5"), "full"), "<</Type /O /A 0 /C /Jpdf>>");
        assert_eq!(get(&at("1.6"), "minimal"), "<</Type /O /C /Jpdf /E /Jpdf>>");
    }

    #[test]
    fn extension_forms_are_skipped_and_counted() {
        let m = model(&[(
            "O",
            "X|name|fn:Extension(Ext)||FALSE|FALSE||||
             Y|name|fn:Eval(fn:Extension(Ext,1.7) || 2.0)||TRUE|FALSE||||
             Z|fn:Extension(Ext,integer);name|1.0||FALSE|FALSE||[];[A,fn:Extension(Ext,B)]||
             W|name|fn:Eval(@Z==1)||FALSE|FALSE||||",
        )]);
        assert_eq!(get(&run(&m, "O", "1.7", 0), "full"), "<</Z /A>>");
        let s = run(&m, "O", "2.0", 0);
        assert_eq!(get(&s, "minimal"), "<</Y /Jpdf>>");
        let want = [
            ("PossibleValues gate fn:Extension", 1),
            ("SinceVersion fn:Eval", 1),
            ("SinceVersion fn:Extension", 1),
            ("Type gate fn:Extension", 1),
        ];
        let want: BTreeMap<String, usize> = want.iter().map(|(r, n)| ((*r).into(), *n)).collect();
        assert_eq!(s.skipped, want);
        // A required key whose SinceVersion isn't read stops the object.
        let m = model(&[("O", "X|name|fn:Extension(Ext)||TRUE|FALSE||||")]);
        let reasons: Vec<String> = run(&m, "O", "2.0", 0)
            .not_generated
            .into_iter()
            .map(|(_, r)| r)
            .collect();
        assert_eq!(reasons, ["X: SinceVersion not read"; 2]);
        let eval = |t: &str| since_eval(t).map(|x| x.to_string());
        assert_eq!(
            eval("fn:Eval(2.0 || fn:Extension(E))").as_deref(),
            Some("2.0")
        );
        for miss in [
            "fn:Eval(fn:Extension(E) && 2.0)",
            "fn:Eval(fn:Extension(E) || 2.1)",
            "fn:Eval(fn:Other(E) || 2.0)",
            "fn:Eval(fn:Extension(fn:X(E)) || 2.0)",
            "fn:Eval(1.7 || 2.0)",
            "fn:Eval(fn:Extension(E) || 2.0",
        ] {
            assert_eq!(eval(miss), None, "{miss}");
        }
    }

    #[test]
    fn values_come_from_lists_ranges_and_special_cases() {
        let m = model(&[(
            "O",
            "N|name|1.0||TRUE|FALSE||[P,Q]||
             I|integer|1.0||TRUE|FALSE||[fn:Eval(@I>2 && @I<=9)]||
             R|number|1.0||TRUE|FALSE||[fn:Eval(@R>0)]||
             S|integer|1.0||TRUE|FALSE|||[fn:Eval(@S>=5)]|
             T|integer;name|1.0||TRUE|FALSE||[A,B]||
             U|fn:SinceVersion(1.5,integer);name|1.0||TRUE|FALSE||[];[V]||
             L|string|1.0||TRUE|FALSE||['x y']||",
        )]);
        let at = |ver| get(&run(&m, "O", ver, 0), "minimal");
        let common = "/N /P /I 3 /R 0.1 /S 5 /T 0";
        assert_eq!(at("1.4"), format!("<<{common} /U /V /L (x y)>>"));
        assert_eq!(at("1.5"), format!("<<{common} /U 0 /L (x y)>>"));
    }

    #[test]
    fn keys_without_an_interpreted_value_are_left_out_or_stop_the_object() {
        let rows = "Opt|name|1.0||FALSE|FALSE||[fn:RequiredValue(@X==1,A)]||
             Req|integer|1.0||TRUE|FALSE||[fn:Eval(@Req mod 2)]||
             Ind|name|1.0||FALSE|fn:Foo()||||";
        let m = model(&[("O", rows)]);
        let s = run(&m, "O", "2.0", 0);
        assert!(s.samples.is_empty());
        let reason = "Req: no interpreted value";
        let want = vec![
            (Label::Minimal, reason.into()),
            (Label::Full, reason.into()),
        ];
        assert_eq!(s.not_generated, want);
        let m = model(&[(
            "O",
            &rows.replace("|TRUE|FALSE||[fn:Eval", "|FALSE|FALSE||[fn:Eval"),
        )]);
        let s = run(&m, "O", "2.0", 0);
        assert_eq!(get(&s, "full"), "<<>>");
        let skipped: Vec<&str> = s.skipped.keys().map(String::as_str).collect();
        let want = [
            "IndirectReference fn:Foo",
            "PossibleValues fn:Eval",
            "PossibleValues fn:RequiredValue",
        ];
        assert_eq!(skipped, want);
    }

    const BOUNDARY: &str = "
        Type|name|1.0||TRUE|FALSE||[O]||
        N|integer|1.0||FALSE|FALSE||[fn:Eval(@N>=0 && @N<10)]||
        B|boolean|1.0||FALSE|FALSE||[true]||
        R|dictionary|1.0||FALSE|TRUE||||[Leaf]
        D|integer|1.0||FALSE|fn:MustBeDirect()||[1,3]|[fn:Eval(@D<3)]|
        C|integer|1.0||FALSE|fn:MustBeIndirect(fn:BeforeVersion(2.0))||||
        Open|name|1.0||FALSE|FALSE||[A,*]||";

    #[test]
    fn boundary_variants_each_break_one_thing() {
        let m = model(&[("O", BOUNDARY), ("Leaf", "K|name|1.0||FALSE|FALSE||||")]);
        let s = run(&m, "O", "2.0", 1);
        let full = "/Type /O /N 0 /B true /R R(<<>>) /D 1 /C R(0) /Open /A";
        assert_eq!(get(&s, "full"), format!("<<{full}>>"));
        let want = [
            "minimal",
            "full",
            "Type: required, missing",
            "Type: wrong type boolean",
            "Type: outside possible values /JpdfNotListed",
            "N: wrong type boolean",
            "N: outside possible values -1",
            "N: outside possible values 10",
            "B: wrong type integer",
            "B: outside possible values false",
            "R: wrong type boolean",
            "R: direct, must be indirect",
            "D: wrong type boolean",
            "D: outside possible values 0",
            "D: outside possible values 2",
            "D: outside possible values 3",
            "D: outside possible values 4",
            "D: indirect, must be direct",
            "C: wrong type boolean",
            "Open: wrong type boolean",
        ];
        assert_eq!(labels(&s), want);
        // Each variant is the full object with one change.
        let cases = [
            ("Type: required, missing", "/Type /O ", ""),
            ("Type: wrong type boolean", "/Type /O", "/Type true"),
            ("N: outside possible values 10", "/N 0", "/N 10"),
            ("R: direct, must be indirect", "R(<<>>)", "<<>>"),
            ("D: indirect, must be direct", "/D 1", "/D R(1)"),
            ("R: wrong type boolean", "R(<<>>)", "R(true)"),
        ];
        for (label, from, to) in cases {
            assert_eq!(
                get(&s, label),
                format!("<<{}>>", full.replace(from, to)),
                "{label}"
            );
        }
    }

    #[test]
    fn arrays_streams_and_links_take_their_shape() {
        let m = model(&[
            (
                "Root",
                "Kids|array|1.0||TRUE|FALSE||||[Arr]
                 S|stream|1.0||TRUE|fn:MustBeDirect()||||[St]
                 W|array|1.0||FALSE|FALSE||||[Names]
                 T|name-tree|1.0||FALSE|FALSE||||[St]",
            ),
            (
                "Arr",
                "0|integer|1.0||TRUE|FALSE||||
                 1|name|1.0||FALSE|FALSE||||
                 2|integer|1.0||TRUE|FALSE||||
                 3*|name|1.0||FALSE|FALSE||||
                 4*|integer|1.0||FALSE|FALSE||[fn:Eval(@4* mod 2)]||",
            ),
            (
                "Short",
                "0|integer|1.0||TRUE|FALSE||||
                 1|integer|1.0||FALSE|FALSE||[fn:Eval(@1 mod 2)]||
                 2|integer|1.0||FALSE|FALSE||||
                 3*|name|1.0||FALSE|FALSE||||
                 Named|name|1.0||TRUE|FALSE||||",
            ),
            ("St", "Length|integer|1.0||TRUE|TRUE||||"),
            ("Names", "*|name|1.0||FALSE|FALSE||||"),
        ]);
        let s = run(&m, "Root", "2.0", 1);
        assert_eq!(
            get(&s, "minimal"),
            "<</Kids [0 /Jpdf 0] /S R(S<</Length R(0)>>)>>"
        );
        let full = "<</Kids [0 /Jpdf 0] /S R(S<</Length R(0)>>) /W [] /T <</Names []>>>>";
        assert_eq!(get(&s, "full"), full);
        assert!(
            !labels(&s).iter().any(|l| l.starts_with("S: direct")),
            "streams stay indirect"
        );
        let s = run(&m, "Arr", "2.0", 0);
        assert_eq!(get(&s, "full"), "[0 /Jpdf 0 /Jpdf]");
        assert_eq!(get(&s, "2: required, missing"), "[0 /Jpdf]");
        assert_eq!(
            get(&run(&m, "St", "2.0", 0), "minimal"),
            "S<</Length R(0)>>"
        );
        assert_eq!(
            get(&run(&m, "St", "2.0", 0), "Length: direct, must be indirect"),
            "S<</Length 0>>"
        );
        assert_eq!(get(&run(&m, "Names", "2.0", 0), "full"), "[/Jpdf]");
        assert_eq!(get(&run(&m, "Names", "2.0", 0), "minimal"), "[]");
        // An optional element with no value ends the full array; a name key is counted.
        let s = run(&m, "Short", "2.0", 0);
        assert_eq!(
            (get(&s, "minimal"), get(&s, "full")),
            ("[0]".into(), "[0]".into())
        );
        assert!(s.skipped.contains_key("name key in an array"));
        // A required repeat after an element with no value stops the object.
        let m = model(&[(
            "P",
            "0|integer|1.0||FALSE|FALSE||[fn:Eval(@0 mod 2)]||
             1*|name|1.0||TRUE|FALSE||||",
        )]);
        let s = run(&m, "P", "2.0", 0);
        assert_eq!(get(&s, "minimal"), "[/Jpdf]");
        assert_eq!(
            s.not_generated,
            vec![(Label::Full, "0: no interpreted value".into())]
        );
    }

    #[test]
    fn link_depth_is_bounded_exactly() {
        let m = model(&[
            ("A", "Next|dictionary|1.0||TRUE|FALSE||||[B]"),
            ("B", "Next|dictionary|1.0||TRUE|FALSE||||[C]"),
            ("C", "Leaf|name|1.0||TRUE|FALSE||||"),
            ("Loop", "Self|dictionary|1.0||TRUE|FALSE||||[Loop]"),
        ]);
        assert_eq!(
            get(&run(&m, "A", "2.0", 2), "minimal"),
            "<</Next <</Next <</Leaf /Jpdf>>>>>>"
        );
        let s = run(&m, "A", "2.0", 1);
        assert_eq!(
            s.not_generated.first().map(|(_, r)| r.as_str()),
            Some("Next: B: Next: depth limit")
        );
        let s = run(&m, "Loop", "2.0", MAX_DEPTH);
        assert_eq!(s.not_generated.len(), 2, "a required cycle never ends");
        let opts = |max_depth| Options {
            version: v("2.0"),
            max_depth,
        };
        assert!(generate(&m, "A", &opts(MAX_DEPTH)).is_ok());
        let over = generate(&m, "A", &opts(MAX_DEPTH + 1));
        assert_eq!(over, Err(SampleError::DepthOverCap(9)));
        assert_eq!(MAX_DEPTH, 8);
        let unknown = generate(&m, "Nope", &opts(0));
        assert_eq!(
            unknown.map_err(|e| e.to_string()),
            Err("no object definition named Nope".into())
        );
    }

    #[test]
    fn node_limit_is_exact() {
        let m = model(&[(
            "O",
            "A|name|1.0||TRUE|FALSE||||\nB|name|1.0||TRUE|FALSE||||",
        )]);
        let opts = Options {
            version: v("2.0"),
            max_depth: 0,
        };
        // The object and its two values: 3 nodes.
        let at = |cap| generate_capped(&m, "O", &opts, cap).expect("generates");
        assert_eq!(at(3).samples.len(), 6);
        let s = at(2);
        assert!(s.samples.is_empty());
        assert_eq!(
            s.not_generated,
            vec![
                (Label::Minimal, "B: node limit".into()),
                (Label::Full, "B: node limit".into())
            ]
        );
        // An optional value over the cap stops the sample too, in a dictionary and an array.
        let m = model(&[
            (
                "D",
                "A|name|1.0||TRUE|FALSE||||\nB|name|1.0||FALSE|FALSE||||",
            ),
            (
                "Q",
                "0|integer|1.0||TRUE|FALSE||||\n1|integer|1.0||FALSE|FALSE||||",
            ),
        ]);
        for object in ["D", "Q"] {
            let s = generate_capped(&m, object, &opts, 2).expect("generates");
            assert_eq!(labels(&s), ["minimal"], "{object}");
            assert_eq!(
                s.not_generated,
                vec![(Label::Full, "node limit".into())],
                "{object}"
            );
        }
        assert_eq!(MAX_NODES, 10_000);
    }

    #[test]
    fn gates_hold_at_their_boundary_versions() {
        let x = v("1.5");
        let cases = [
            (Gate::SinceVersion(x), [false, true, true]),
            (Gate::BeforeVersion(x), [true, false, false]),
            (Gate::IsPdfVersion(x), [false, true, false]),
            (Gate::Deprecated(x), [true, false, false]),
        ];
        for (gate, want) in cases {
            let got =
                ["1.4", "1.5", "1.6"].map(|at| gates_hold(std::slice::from_ref(&gate), v(at)));
            assert_eq!(got, want.map(Some), "{gate:?}");
        }
        let two = [Gate::SinceVersion(x), Gate::BeforeVersion(v("1.7"))];
        assert_eq!(
            ["1.6", "1.7"].map(|at| gates_hold(&two, v(at))),
            [Some(true), Some(false)]
        );
        let ext = [Gate::SinceVersion(v("2.0")), Gate::Extension("E".into())];
        assert_eq!(
            gates_hold(&ext, v("1.4")),
            None,
            "an extension is never generated"
        );
    }

    #[test]
    fn decimal_steps_and_ranges() {
        let d = |m, s| Decimal {
            mantissa: m,
            scale: s,
        };
        assert_eq!(add(d(5, 1), d(-1, 0)), Some(d(-5, 1)));
        assert_eq!(add(d(i64::MAX, 0), d(1, 0)), None);
        let r = |min: Option<(i64, bool)>, max: Option<(i64, bool)>| Range {
            min: min.map(|(m, inclusive)| values::Bound {
                value: int(m),
                inclusive,
            }),
            max: max.map(|(m, inclusive)| values::Bound {
                value: int(m),
                inclusive,
            }),
        };
        assert!(meets(&r(Some((0, true)), None), int(0)));
        assert!(!meets(&r(Some((0, false)), None), int(0)));
        assert!(meets(&r(None, Some((1, true))), int(1)));
        assert!(!meets(&r(None, Some((1, false))), int(1)));
        assert!(meets(&r(None, None), int(7)));
    }
}
