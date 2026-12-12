//! The page tree walk's continuation (ADR 0045 point 6, task 12; specs/core/page-walk.md):
//! every value `jpdf_cos::flat_page_tree` holds from one node to the next, as plain values of
//! this crate's types, so the walk keeps no state of its own between runs. It lives in
//! [`crate::doc_state::DocState`], which `jpdf-cos` reads and writes only through
//! [`crate::XrefDocument::page_walk`] and [`crate::XrefDocument::commit_page_walk`], each write
//! at one of the walk's commit points.

use std::collections::HashMap;

use crate::object::ObjRef;
use crate::recovery::Tolerances;

/// A dictionary value read for one question: answered from the direct value while its
/// dictionary was alive, or a reference to resolve once that dictionary is dropped (one hop,
/// ISO 32000-2 §7.3.10).
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Deferred<T> {
    Value(T),
    Indirect(ObjRef),
}

/// Where the page tree walk stands after its last commit point (ADR 0045 point 6): the
/// references it started from, the entries it reads before its loop and checks after it, the
/// root's kids, how many of them it has finished, the nodes seen (the "page tree node appears
/// twice" check) and the tolerance kinds so far.
#[derive(Debug)]
pub struct PageWalk {
    /// The trailer's `/Root`: the catalog.
    pub root: ObjRef,
    /// The catalog's `/Pages`: the page tree root.
    pub pages: ObjRef,
    /// Whether the catalog's `/Type` is `/Catalog`, read after the loop for the report.
    pub catalog_type: Deferred<bool>,
    /// Whether the root's `/Type` is `/Pages`, read after the loop for the report.
    pub root_type: Deferred<bool>,
    /// The root's `/Count` as an integer, read after the loop for the report.
    pub count: Deferred<Option<i64>>,
    /// The root's `/Kids`, in order.
    pub kids: Vec<ObjRef>,
    /// The kids finished: the next kid the walk reads is `kids[next]`.
    pub next: usize,
    /// The kids finished, as a set (a map to `()`, which `jpdf-mem` charges), reserved for
    /// every kid when the walk starts.
    pub seen: HashMap<ObjRef, ()>,
    /// The tolerance kinds the walk has applied so far.
    pub tolerances: Tolerances,
}
