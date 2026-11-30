//! jpdf-cos — see PLAN.md §2.3.
//!
//! Document object model. For now: the document catalog and a flat page tree.
#![forbid(unsafe_code)]
// Input-derived arithmetic is checked; overflow panics in every profile (#77).
#![deny(clippy::arithmetic_side_effects)]

use std::collections::HashSet;
use std::fmt;

use jpdf_syntax::{Limits, ObjRef, Object, SyntaxError, XrefDocument};

/// Typed errors from the object-model layer.
#[derive(Debug, Clone, PartialEq, Eq)]
pub enum CosError {
    Syntax(SyntaxError),
    /// The object graph violates ISO 32000-2.
    Malformed(&'static str),
    /// A `Limits` bound was hit.
    LimitExceeded(&'static str),
    /// Valid structure this build does not handle yet.
    Unsupported(&'static str),
}

impl fmt::Display for CosError {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        match self {
            Self::Syntax(e) => e.fmt(f),
            Self::Malformed(what) => write!(f, "malformed PDF: {what}"),
            Self::LimitExceeded(which) => write!(f, "limit exceeded: {which}"),
            Self::Unsupported(what) => write!(f, "not implemented: {what}"),
        }
    }
}

impl std::error::Error for CosError {
    fn source(&self) -> Option<&(dyn std::error::Error + 'static)> {
        match self {
            Self::Syntax(e) => Some(e),
            _ => None,
        }
    }
}

impl From<SyntaxError> for CosError {
    fn from(e: SyntaxError) -> Self {
        Self::Syntax(e)
    }
}

/// Number of pages in a document whose page tree is a single `/Pages` node with only
/// `/Page` leaves. ISO 32000-2 §7.7.2 (catalog), §7.7.3.2 (page tree nodes).
///
/// Any entry value read here may be an indirect reference (§7.3.10): `/Kids` of the root and
/// `/Type` of the root and of each kid are resolved one hop, and so is a kid's `/Kids` when the
/// walk must know whether it is null. A reference to a free or missing object is null (§7.3.10).
pub fn flat_page_count(doc: &XrefDocument<'_>, limits: &Limits) -> Result<usize, CosError> {
    let root = doc
        .trailer()
        .get(b"Root")
        .and_then(Object::as_ref)
        .ok_or(CosError::Malformed("trailer /Root is not a reference"))?;
    // Beyond the resolve cache (bounded by `max_retained_bytes_per_document`), only one parsed
    // object is held at a time: each handle is dropped once the entries we need are extracted
    // (as references or classifications), before the next object is resolved, so an uncached
    // object is freed right away.
    let pages_ref = doc
        .resolve(root)?
        .as_dict()
        .ok_or(CosError::Malformed("catalog is not a dictionary"))?
        .get(b"Pages")
        .and_then(Object::as_ref)
        .ok_or(CosError::Malformed("catalog /Pages is not a reference"))?;
    // §7.7.2: the catalog is not a page tree node. No reference engine counts a catalog that
    // is its own page tree root (qpdf and pdfinfo: 0 pages, mutool: an error; #555).
    if pages_ref == root {
        return Err(CosError::Malformed("catalog is its own page tree root"));
    }
    let kids = root_kids(doc, pages_ref, limits)?;
    // `kids` and `seen` stay alive while every kid is resolved. The memory budget counts them
    // as `jpdf_syntax::PAGE_WALK_BYTES` per page, assuming this exact-capacity set (no resize
    // peak); change both together (specs/core/memory-budget.md).
    let mut seen = HashSet::with_capacity(kids.len());
    for &r in &kids {
        if r == root {
            return Err(CosError::Malformed("page tree kid is the catalog"));
        }
        if r == pages_ref || !seen.insert(r) {
            return Err(CosError::Malformed("page tree node appears twice"));
        }
        let (type_entry, kids_entry) = {
            let node = doc.resolve(r)?;
            let dict = node
                .as_dict()
                .ok_or(CosError::Malformed("page tree kid is not a dictionary"))?;
            (
                Entry::of(dict.get(b"Type"), NodeType::of),
                Entry::of(dict.get(b"Kids"), is_present),
            )
        };
        // §7.7.3.2–§7.7.3.3 require /Type; real writers omit it. Read leniently
        // (CONSTITUTION 17, #78): with no name there, a node with /Kids is an intermediate
        // node, one without is a page (a null value is no entry, §7.3.7). A name other than
        // these two stays malformed.
        let node_type = match type_entry.read(doc, NodeType::of)? {
            Some(t) => t,
            None if kids_entry.read(doc, is_present)? => NodeType::Pages,
            None => NodeType::Page,
        };
        match node_type {
            NodeType::Page => {}
            NodeType::Pages => return Err(CosError::Unsupported("nested page trees")),
            NodeType::Other => return Err(CosError::Malformed("page tree kid has no valid /Type")),
        }
    }
    // ISO 32000-2 §7.7.3.2 requires /Count to equal the number of leaves. Real files get it
    // wrong; read leniently (CONSTITUTION 17) and trust the kids we actually found.
    Ok(kids.len())
}

/// The page tree root's `/Kids` as compact references, after checking its `/Type`.
/// ISO 32000-2 §7.7.3.2, Table 30.
fn root_kids(
    doc: &XrefDocument<'_>,
    pages_ref: ObjRef,
    limits: &Limits,
) -> Result<Vec<ObjRef>, CosError> {
    let (type_entry, kids) = {
        let node = doc.resolve(pages_ref)?;
        let dict = node
            .as_dict()
            .ok_or(CosError::Malformed("page tree root is not a dictionary"))?;
        let kids = match dict.get(b"Kids").and_then(Object::as_ref) {
            Some(r) => Entry::Indirect(r),
            None => Entry::Value(kid_refs(dict.get(b"Kids"), limits)?),
        };
        (Entry::of(dict.get(b"Type"), NodeType::of), kids)
    };
    // The root has /Kids (checked below), so a missing /Type, or one that is not a name, is
    // read as /Pages, the kids' rule (#78). A name other than /Pages is malformed (#555).
    match type_entry.read(doc, NodeType::of)? {
        None | Some(NodeType::Pages) => {}
        Some(NodeType::Page | NodeType::Other) => {
            return Err(CosError::Malformed("page tree root has no valid /Type"));
        }
    }
    match kids {
        Entry::Value(kids) => Ok(kids),
        Entry::Indirect(r) => kid_refs(Some(&*doc.resolve(r)?), limits),
    }
}

/// A `/Kids` array as compact references. ISO 32000-2 §7.7.3.2, Table 30.
fn kid_refs(kids: Option<&Object>, limits: &Limits) -> Result<Vec<ObjRef>, CosError> {
    let kids = kids
        .and_then(Object::as_array)
        .ok_or(CosError::Malformed("page tree /Kids is not an array"))?;
    if kids.len() > limits.max_pages {
        return Err(CosError::LimitExceeded("pages"));
    }
    kids.iter()
        .map(|k| {
            k.as_ref()
                .ok_or(CosError::Malformed("page tree kid is not a reference"))
        })
        .collect()
}

/// A page tree node's `/Type` name. ISO 32000-2 §7.7.3.2–§7.7.3.3.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
enum NodeType {
    Page,
    Pages,
    /// Any other name.
    Other,
}

impl NodeType {
    /// The node type a `/Type` value names, or `None` when the value is missing or not a name.
    fn of(value: Option<&Object>) -> Option<Self> {
        Some(match value?.as_name()? {
            b"Page" => Self::Page,
            b"Pages" => Self::Pages,
            _ => Self::Other,
        })
    }
}

/// Whether a dictionary value counts as present: missing and null are the same (§7.3.7).
fn is_present(value: Option<&Object>) -> bool {
    !matches!(value, None | Some(Object::Null))
}

/// A dictionary value read for one question: answered from the direct value while its
/// dictionary is alive, or a reference to resolve once that dictionary is dropped.
enum Entry<T> {
    Value(T),
    Indirect(ObjRef),
}

impl<T> Entry<T> {
    fn of(value: Option<&Object>, read: fn(Option<&Object>) -> T) -> Self {
        match value.and_then(Object::as_ref) {
            Some(r) => Self::Indirect(r),
            None => Self::Value(read(value)),
        }
    }

    /// The answer, resolving the reference one hop (§7.3.10): a resolved value that is itself
    /// a reference is answered as it is, not followed again.
    fn read(self, doc: &XrefDocument<'_>, read: fn(Option<&Object>) -> T) -> Result<T, CosError> {
        match self {
            Self::Value(t) => Ok(t),
            Self::Indirect(r) => Ok(read(Some(&*doc.resolve(r)?))),
        }
    }
}
