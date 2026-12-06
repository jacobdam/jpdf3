//! The encrypted-document typestate: ADR 0022 Enforcement 1 (task 1, #720) and point 5;
//! specs/core/security-handler.md, Encrypted open.
//!
//! [`XrefDocument::open`] returns an [`EncryptedDocument`] for a file whose trailers select an
//! `/Encrypt` value. It resolves the encryption dictionary and the objects referenced in it,
//! undecrypted, and refuses every other object, until [`EncryptedDocument::attach`] gives it
//! the handler that decrypts (jpdf-crypt's, through the [`Decryptor`] seam, ADR 0022 point 7).

use std::collections::BTreeMap;
use std::fmt;
use std::sync::Arc;

use crate::error::{SyntaxError, malformed};
use crate::mem;
use crate::object::{Dict, ObjRef, Object};
use crate::recovery::{Recovery, Tolerance};
use crate::xref::{EncryptEntry, XrefDocument};

/// The error of [`EncryptedDocument::resolve`] for an object that is not the encryption
/// dictionary or referenced in it.
pub const LOCKED: SyntaxError =
    SyntaxError::Unsupported("an encrypted document's object before its handler is attached");

/// The seam of ADR 0022 point 7: the one place where jpdf-syntax hands an encrypted document's
/// objects to the handler, which alone decides what is decrypted (jpdf-crypt's rule function)
/// and decrypts it. jpdf-syntax calls it on every indirect object a document with a handler
/// parses (#581 adds stream data, #576 object streams).
pub trait Decryptor: fmt::Debug + Send {
    /// Decrypts in place the strings of the indirect object `r`, as parsed from the file, that
    /// the rule says are encrypted, and leaves the rest (the encryption dictionary and the
    /// objects referenced in it among them: [`EncryptedDocument::exempt`]). The output is never
    /// longer than its input (ADR 0022 point 9). An error fails the resolve, and nothing of the
    /// object is cached.
    fn decrypt_object(&self, r: ObjRef, object: &mut Object) -> Result<(), SyntaxError>;
}

/// An encrypted document before its handler is attached (ADR 0022 Enforcement 1).
#[derive(Debug)]
pub struct EncryptedDocument<'a> {
    doc: XrefDocument<'a>,
    /// The encryption dictionary, as written (an `Object::Dict`).
    dict: Arc<Object>,
    /// Its reference when it is an indirect object.
    dict_ref: Option<ObjRef>,
    /// The objects this document resolves: `dict_ref` and every reference in the dictionary.
    exempt: BTreeMap<ObjRef, ()>,
    first_id: Vec<u8>,
}

/// What [`EncryptedDocument::encryption`] returns if the dictionary were not one (never: `new`
/// checks it).
static NO_DICT: Dict = Dict(Vec::new());

impl<'a> EncryptedDocument<'a> {
    /// The typestate of `doc`, whose chain read selected `entry` (ADR 0022 point 5).
    /// `fallback_id` is the first `/ID` string of the newest other trailer that has one.
    pub(crate) fn new(
        mut doc: XrefDocument<'a>,
        entry: EncryptEntry,
        fallback_id: Option<Vec<u8>>,
    ) -> Result<Self, SyntaxError> {
        let offset = entry.offset;
        let (dict, dict_ref) = match entry.value {
            Object::Dict(d) => (mem::arc(Object::Dict(d))?, None),
            // Point 5: an indirect encryption dictionary is at a type 1 (uncompressed) entry,
            // and every entry of a classic table is one. Type 2 entries (an object stream's
            // members) come with cross-reference streams (#575, #576), which add the check that
            // one there, or referenced in it, is `Malformed`.
            Object::Ref(r) => (doc.resolve(r)?, Some(r)),
            _ => return Err(malformed("/Encrypt is not a dictionary", offset)),
        };
        let Object::Dict(d) = &*dict else {
            return Err(malformed("/Encrypt is not a dictionary", offset));
        };
        let mut exempt = BTreeMap::new();
        if let Some(r) = dict_ref {
            mem::btree_insert(&mut exempt, r, ())?;
        }
        for (_, v) in &d.0 {
            collect_refs(v, &mut exempt)?;
        }
        if !entry.newest {
            doc.note(Tolerance::EncryptFromOlderTrailer);
        }
        let first_id = match entry.id {
            Some(id) => id,
            None => {
                doc.note(Tolerance::IdMissing);
                fallback_id.unwrap_or_default()
            }
        };
        Ok(Self {
            doc,
            dict,
            dict_ref,
            exempt,
            first_id,
        })
    }

    /// The encryption dictionary as written: its values undecrypted, and a reference among
    /// them left as it is ([`EncryptedDocument::resolve`] reads it).
    pub fn encryption(&self) -> &Dict {
        match &*self.dict {
            Object::Dict(d) => d,
            _ => &NO_DICT,
        }
    }

    /// The encryption dictionary's reference, when it is an indirect object.
    pub fn encryption_ref(&self) -> Option<ObjRef> {
        self.dict_ref
    }

    /// The first element of the selected `/ID` (ADR 0022 point 5); empty when no trailer has
    /// one.
    pub fn first_id(&self) -> &[u8] {
        &self.first_id
    }

    /// The objects this document resolves, in order: the encryption dictionary (when indirect)
    /// and every reference in it, at any depth of its direct value. A handler records them, a
    /// set fixed here, and exempts them from decryption by number (ADR 0022 point 7).
    pub fn exempt(&self) -> impl Iterator<Item = ObjRef> + '_ {
        self.exempt.keys().copied()
    }

    /// Resolves `r`, undecrypted, when it is one of [`EncryptedDocument::exempt`]; any other
    /// object is [`LOCKED`]. A reference within a resolved object is not in the set.
    pub fn resolve(&self, r: ObjRef) -> Result<Arc<Object>, SyntaxError> {
        if self.exempt.contains_key(&r) {
            self.doc.resolve(r)
        } else {
            Err(LOCKED)
        }
    }

    /// What the reader recovered from, the open's `/Encrypt` and `/ID` kinds included.
    pub fn recovery(&self) -> Recovery {
        self.doc.recovery()
    }

    /// The document, which from now on gives every object it parses to `decryptor` (ADR 0022
    /// point 7), the encryption dictionary and the objects referenced in it included.
    pub fn attach(mut self, decryptor: Box<dyn Decryptor + 'a>) -> XrefDocument<'a> {
        self.doc.set_decryptor(decryptor);
        self.doc
    }
}

/// Adds every reference in `value` to `refs`. Recursion depth is the value's nesting depth,
/// which the parser already bounded by `Limits::max_nesting_depth`.
fn collect_refs(value: &Object, refs: &mut BTreeMap<ObjRef, ()>) -> Result<(), SyntaxError> {
    match value {
        Object::Ref(r) => {
            // An input loop that allocates (P8).
            mem::checkpoint()?;
            mem::btree_insert(refs, *r, ())?;
        }
        Object::Array(items) => {
            for item in items {
                collect_refs(item, refs)?;
            }
        }
        Object::Dict(d) => {
            for (_, v) in &d.0 {
                collect_refs(v, refs)?;
            }
        }
        Object::Null
        | Object::Bool(_)
        | Object::Integer(_)
        | Object::Real(_)
        | Object::String(_)
        | Object::Name(_) => {}
    }
    Ok(())
}
