//! jpdf-cos — see PLAN.md §2.3.
//!
//! Document object model. For now: the document catalog and a flat page tree.
#![forbid(unsafe_code)]
// Input-derived arithmetic is checked; overflow panics in every profile (#77).
#![deny(clippy::arithmetic_side_effects)]

use std::collections::HashMap;
use std::fmt;

use jpdf_syntax::{
    Deferred, Limits, ObjRef, Object, PageWalk, SyntaxError, Tolerance, Tolerances, XrefDocument,
};

mod mem;
#[cfg(test)]
mod mem_tests;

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
/// `/Page` leaves: [`flat_page_tree`]'s count.
pub fn flat_page_count(doc: &XrefDocument, limits: &Limits) -> Result<usize, CosError> {
    flat_page_tree(doc, limits).map(|(pages, _)| pages)
}

/// Number of pages in a document whose page tree is a single `/Pages` node with only
/// `/Page` leaves, and the tolerance kinds the walk applied (specs/core/recovery.md).
/// ISO 32000-2 §7.7.2 (catalog), §7.7.3.2 (page tree nodes).
///
/// Any entry value read here may be an indirect reference (§7.3.10): `/Type` of the catalog,
/// `/Kids`, `/Type` and `/Count` of the root and `/Type` of each kid are resolved one hop, and
/// so is a kid's `/Kids` when the walk must know whether it is null. A reference to a free or
/// missing object is null (§7.3.10).
pub fn flat_page_tree(
    doc: &XrefDocument,
    limits: &Limits,
) -> Result<(usize, Tolerances), CosError> {
    let walked = walk(doc, limits);
    // The continuation stays only for a rerun after a supply (ADR 0045 point 6); an answer
    // takes it out at the walk's last commit point, inside `walk`, and any other error here.
    if !matches!(
        walked,
        Ok(_) | Err(CosError::Syntax(SyntaxError::NeedData(_)))
    ) {
        doc.drop_page_walk();
    }
    walked
}

/// [`flat_page_tree`] from the continuation `doc` holds (ADR 0045 point 6;
/// specs/core/page-walk.md), or from the trailer when it holds none. It makes a commit point
/// once the root's kids are read, after each kid it finishes and once the report is read, and
/// writes the continuation only there ([`XrefDocument::commit_page_walk`]): a run that ends in
/// `NeedData` leaves it at the last one, and the rerun goes on from there.
fn walk(doc: &XrefDocument, limits: &Limits) -> Result<(usize, Tolerances), CosError> {
    if doc.page_walk(|w| w.is_none()) {
        let started = start(doc, limits)?;
        doc.commit_page_walk(|w| {
            *w = Some(started);
            Ok::<_, CosError>(())
        })?;
    }
    // A rerun skips `kid_refs`, the page limit's check: `limits` comes with each call, so the
    // continuation's kids are checked against this call's limit again.
    if doc.page_walk(|w| w.map_or(0, |w| w.kids.len())) > limits.max_pages {
        return Err(CosError::LimitExceeded("pages"));
    }
    // `kids` and `seen` stay alive in the continuation while every kid is resolved. Both are
    // charged to the process's meter, and the walk checkpoints once per kid (ADR 0017 §2, P8;
    // specs/core/runtime-memory.md item 2). `seen` was reserved for every kid when the walk
    // started, so it never grows in the loop.
    while let Some(Next {
        kid: r,
        root,
        pages,
        mut tolerances,
        seen,
    }) = doc.page_walk(next)
    {
        mem::checkpoint()?;
        if r == root {
            return Err(CosError::Malformed("page tree kid is the catalog"));
        }
        if r == pages || seen {
            return Err(CosError::Malformed("page tree node appears twice"));
        }
        // A repeated `/Kids` is noted only when `/Kids` is read: when `/Type` names no type.
        let mut kids_seen = Tolerances::NONE;
        let (type_entry, kids_entry) = {
            let node = doc.resolve(r)?;
            let dict = node
                .as_dict()
                .ok_or(CosError::Malformed("page tree kid is not a dictionary"))?;
            (
                entry(dict.get_noting(b"Type", &mut tolerances), NodeType::of),
                entry(dict.get_noting(b"Kids", &mut kids_seen), is_present),
            )
        };
        // §7.7.3.2–§7.7.3.3 require /Type; real writers omit it. Read leniently
        // (CONSTITUTION 17, #78): with no name there, a node with /Kids is an intermediate
        // node, one without is a page (a null value is no entry, §7.3.7). A name other than
        // these two stays malformed.
        let node_type = match type_entry.read(doc, NodeType::of)? {
            Some(t) => t,
            None => {
                tolerances = tolerances.union(kids_seen);
                if kids_entry.read(doc, is_present)? {
                    NodeType::Pages
                } else {
                    tolerances = tolerances.with(Tolerance::UntypedPage);
                    NodeType::Page
                }
            }
        };
        match node_type {
            NodeType::Page => {}
            NodeType::Pages => return Err(CosError::Unsupported("nested page trees")),
            NodeType::Other => return Err(CosError::Malformed("page tree kid has no valid /Type")),
        }
        // The kid is finished: a commit point (ADR 0045 point 6). The insert comes first, so a
        // refused one leaves the continuation as it was.
        doc.commit_page_walk(|w| match w {
            Some(w) => {
                mem::hash_insert(&mut w.seen, r, ())?;
                w.next = w.next.saturating_add(1);
                w.tolerances = tolerances;
                Ok(())
            }
            None => Err(WALK_GONE),
        })?;
    }
    let (catalog_type, root_type, count, pages, mut tolerances) = doc
        .page_walk(|w| {
            w.map(|w| {
                (
                    w.catalog_type,
                    w.root_type,
                    w.count,
                    w.kids.len(),
                    w.tolerances,
                )
            })
        })
        .ok_or(WALK_GONE)?;
    // Tolerances (specs/core/recovery.md), read once the walk has succeeded. A malformed object
    // they read is the answer "not the expected value", so a malformed file opens as it did
    // before they were reported; any other error is passed on as it is (`read_for_report`,
    // item 4): a limit fails the open, and a request for more bytes or a cancel stops it as any
    // other read does. §7.7.2 and §7.7.3.2
    // require the catalog's /Type /Catalog and the root's /Type /Pages, and neither decides
    // anything here. §7.7.3.2 requires /Count to equal the number of leaves. Real files get it
    // wrong; read leniently (CONSTITUTION 17) and trust the kids we actually found.
    if !catalog_type.read_for_report(doc, is_catalog, false)? {
        tolerances = tolerances.with(Tolerance::CatalogType);
    }
    if !root_type.read_for_report(doc, is_pages, false)? {
        tolerances = tolerances.with(Tolerance::PageTreeRootType);
    }
    if count
        .read_for_report(doc, count_of, None)?
        .and_then(|c| usize::try_from(c).ok())
        != Some(pages)
    {
        tolerances = tolerances.with(Tolerance::PageCountMismatch);
    }
    // The walk's last commit point: it has answered, so its continuation goes.
    doc.commit_page_walk(|w| {
        *w = None;
        Ok::<_, CosError>(())
    })?;
    Ok((pages, tolerances))
}

/// The answer when a walk in progress finds no continuation: only a commit point or the walk's
/// answer takes it out, so no run of `walk` returns this.
const WALK_GONE: CosError = CosError::Malformed("page tree walk lost its place");

/// What the loop reads of the continuation for its next kid.
struct Next {
    kid: ObjRef,
    root: ObjRef,
    pages: ObjRef,
    tolerances: Tolerances,
    /// Whether the kid is among the kids finished.
    seen: bool,
}

/// The next kid of the walk `w`, if one is left.
fn next(w: Option<&PageWalk>) -> Option<Next> {
    let w = w?;
    let &kid = w.kids.get(w.next)?;
    Some(Next {
        kid,
        root: w.root,
        pages: w.pages,
        tolerances: w.tolerances,
        seen: w.seen.contains_key(&kid),
    })
}

/// The walk's first segment: the catalog, the root's kids and the entries the report reads,
/// with `seen` reserved for every kid.
fn start(doc: &XrefDocument, limits: &Limits) -> Result<PageWalk, CosError> {
    let mut tolerances = Tolerances::NONE;
    let root = doc
        .trailer()
        .get(b"Root")
        .and_then(Object::as_ref)
        .ok_or(CosError::Malformed("trailer /Root is not a reference"))?;
    // Beyond the resolve cache (bounded by `max_retained_bytes_per_document`), only one parsed
    // object is held at a time: each handle is dropped once the entries we need are extracted
    // (as references or classifications), before the next object is resolved, so an uncached
    // object is freed right away.
    let (pages_ref, catalog_type) = {
        let catalog = doc.resolve(root)?;
        let catalog = catalog
            .as_dict()
            .ok_or(CosError::Malformed("catalog is not a dictionary"))?;
        let pages_ref = catalog
            .get_noting(b"Pages", &mut tolerances)
            .and_then(Object::as_ref)
            .ok_or(CosError::Malformed("catalog /Pages is not a reference"))?;
        let catalog_type = catalog.get_noting(b"Type", &mut tolerances);
        (pages_ref, entry(catalog_type, is_catalog))
    };
    // §7.7.2: the catalog is not a page tree node. No reference engine counts a catalog that
    // is its own page tree root (qpdf and pdfinfo: 0 pages, mutool: an error; #555).
    if pages_ref == root {
        return Err(CosError::Malformed("catalog is its own page tree root"));
    }
    let (kids, root_type, count) = root_kids(doc, pages_ref, limits, &mut tolerances)?;
    // `seen` is a map to `()` because `jpdf-mem` charges map growth; reserved once, it never
    // grows in the loop.
    let mut seen: HashMap<ObjRef, ()> = HashMap::new();
    mem::hash_reserve(&mut seen, kids.len())?;
    Ok(PageWalk {
        root,
        pages: pages_ref,
        catalog_type,
        root_type,
        count,
        kids,
        next: 0,
        seen,
        tolerances,
    })
}

/// The page tree root's `/Kids` as compact references, with its `/Type` (whether it is
/// `/Pages`) and its `/Count` to read once the kids are walked.
type RootKids = (Vec<ObjRef>, Deferred<bool>, Deferred<Option<i64>>);

/// The page tree root's `/Kids` as compact references. ISO 32000-2 §7.7.3.2, Table 30. A
/// repeated `/Type`, `/Count` or `/Kids` key is noted in `tolerances`.
fn root_kids(
    doc: &XrefDocument,
    pages_ref: ObjRef,
    limits: &Limits,
    tolerances: &mut Tolerances,
) -> Result<RootKids, CosError> {
    // The root's /Type doesn't decide anything: qpdf, mutool and pdfinfo all count the kids of
    // a root typed /Page, /Catalog or /Foo, or untyped, so it is read as /Pages since it has
    // /Kids (CONSTITUTION 17, PR #734 R1.1).
    let (kids, root_type, count) = {
        let node = doc.resolve(pages_ref)?;
        let dict = node
            .as_dict()
            .ok_or(CosError::Malformed("page tree root is not a dictionary"))?;
        let root_type = entry(dict.get_noting(b"Type", tolerances), is_pages);
        let count = entry(dict.get_noting(b"Count", tolerances), count_of);
        let kids = dict.get_noting(b"Kids", tolerances);
        match kids.and_then(Object::as_ref) {
            Some(r) => (r, root_type, count),
            None => return Ok((kid_refs(kids, limits)?, root_type, count)),
        }
    };
    Ok((
        kid_refs(Some(&*doc.resolve(kids)?), limits)?,
        root_type,
        count,
    ))
}

fn is_catalog(value: Option<&Object>) -> bool {
    value.and_then(Object::as_name) == Some(b"Catalog")
}

fn is_pages(value: Option<&Object>) -> bool {
    value.and_then(Object::as_name) == Some(b"Pages")
}

fn count_of(value: Option<&Object>) -> Option<i64> {
    value.and_then(Object::as_integer)
}

/// A `/Kids` array as compact references. ISO 32000-2 §7.7.3.2, Table 30.
fn kid_refs(kids: Option<&Object>, limits: &Limits) -> Result<Vec<ObjRef>, CosError> {
    let kids = kids
        .and_then(Object::as_array)
        .ok_or(CosError::Malformed("page tree /Kids is not an array"))?;
    if kids.len() > limits.max_pages {
        return Err(CosError::LimitExceeded("pages"));
    }
    // Exact capacity, charged to the process's meter, with a checkpoint per kid (ADR 0017 §2,
    // P8; specs/core/runtime-memory.md item 2).
    let mut refs = mem::with_capacity(kids.len())?;
    for k in kids {
        mem::checkpoint()?;
        let r = k
            .as_ref()
            .ok_or(CosError::Malformed("page tree kid is not a reference"))?;
        mem::push(&mut refs, r)?;
    }
    Ok(refs)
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

/// `value` read for one question: answered now when it is direct, or the reference to resolve
/// once its dictionary is dropped.
fn entry<T>(value: Option<&Object>, read: fn(Option<&Object>) -> T) -> Deferred<T> {
    match value.and_then(Object::as_ref) {
        Some(r) => Deferred::Indirect(r),
        None => Deferred::Value(read(value)),
    }
}

/// Reading a [`Deferred`] entry.
trait Answer<T> {
    fn read(self, doc: &XrefDocument, read: fn(Option<&Object>) -> T) -> Result<T, CosError>;
    fn read_for_report(
        self,
        doc: &XrefDocument,
        read: fn(Option<&Object>) -> T,
        unread: T,
    ) -> Result<T, CosError>;
}

impl<T> Answer<T> for Deferred<T> {
    /// The answer, resolving the reference one hop (§7.3.10): a resolved value that is itself
    /// a reference is answered as it is, not followed again.
    fn read(self, doc: &XrefDocument, read: fn(Option<&Object>) -> T) -> Result<T, CosError> {
        match self {
            Deferred::Value(t) => Ok(t),
            Deferred::Indirect(r) => Ok(read(Some(&*doc.resolve(r)?))),
        }
    }

    /// The answer for the recovery report only: a reference whose object is malformed (its
    /// header doesn't match its entry, it overlaps another object, it fails to parse) answers
    /// `unread`, the answer of a value that is not the expected one, so the open goes on; any
    /// other error, a limit (the memory limit included, ADR 0017), is returned as it is
    /// (specs/core/recovery.md, Behavior item 4).
    fn read_for_report(
        self,
        doc: &XrefDocument,
        read: fn(Option<&Object>) -> T,
        unread: T,
    ) -> Result<T, CosError> {
        match self {
            Deferred::Value(t) => Ok(t),
            // A miss here is no used entry: it never starts the rebuild (specs/core/rebuild.md
            // item 1).
            Deferred::Indirect(r) => match doc.resolve_for_report(r) {
                Ok(v) => Ok(read(Some(&*v))),
                Err(SyntaxError::Malformed { .. }) => Ok(unread),
                Err(e) => Err(e.into()),
            },
        }
    }
}
