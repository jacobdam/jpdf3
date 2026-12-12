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
use crate::recovery::Recovery;
use crate::xref::{EncryptEntry, XrefDocument, alloc_bytes, retained_cost, size_u64};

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
pub struct EncryptedDocument {
    doc: XrefDocument,
    /// The encryption dictionary, as written (an `Object::Dict`).
    dict: Arc<Object>,
    /// Its reference when it is an indirect object.
    dict_ref: Option<ObjRef>,
    /// The objects this document resolves: `dict_ref` and every reference in the dictionary.
    exempt: BTreeMap<ObjRef, ()>,
    first_id: Vec<u8>,
}

/// Names the reference and counts only: the document's bytes and objects are not printed, so
/// `Debug` reads nothing `resolve` refuses (S1.1).
impl fmt::Debug for EncryptedDocument {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        f.debug_struct("EncryptedDocument")
            .field("encryption_ref", &self.dict_ref)
            .field("exempt", &self.exempt.len())
            .field("first_id_bytes", &self.first_id.len())
            .finish_non_exhaustive()
    }
}

/// What [`EncryptedDocument::encryption`] returns if the dictionary were not one (never: `new`
/// checks it).
static NO_DICT: Dict = Dict(Vec::new());

/// The retained cost of one entry of the exempt set: a map entry, as a cache entry is counted.
const EXEMPT_ENTRY_BYTES: u64 = 64;

impl EncryptedDocument {
    /// The typestate of `doc`, whose chain read selected `entry` in its newest trailer (ADR 0022
    /// point 5).
    pub(crate) fn new(doc: XrefDocument, entry: EncryptEntry) -> Result<Self, SyntaxError> {
        let offset = entry.offset;
        let not_a_dict = || malformed("/Encrypt is not a dictionary", offset);
        let (dict, dict_ref) = match entry.value {
            Object::Dict(d) => (mem::arc(Object::Dict(d))?, None),
            // Point 5: an indirect encryption dictionary is at a type 1 (uncompressed) entry;
            // one in an object stream (a type 2 entry of a cross-reference stream) is
            // `Malformed`, since that stream would need the key it holds (§7.5.7).
            Object::Ref(r) if doc.is_compressed(r) => {
                return Err(malformed("/Encrypt in an object stream", offset));
            }
            Object::Ref(r) => {
                // A stream's dictionary is not a dictionary object (§7.3.8.1): `resolve` gives
                // a stream as `Object::Stream`, refused below.
                (doc.resolve(r)?, Some(r))
            }
            _ => return Err(not_a_dict()),
        };
        let Object::Dict(d) = &*dict else {
            return Err(not_a_dict());
        };
        // ADR 0022 point 5 reads a missing `/ID` as the empty string, a tolerance with no engine
        // table yet (P14): refused until #948 measures it.
        let Some(first_id) = entry.id else {
            return Err(SyntaxError::Unsupported(
                "encrypted document without a first /ID string",
            ));
        };
        let mut exempt = BTreeMap::new();
        if let Some(r) = dict_ref {
            mem::btree_insert(&mut exempt, r, ())?;
        }
        for (_, v) in &d.0 {
            collect_refs(v, &mut exempt)?;
        }
        // Point 5: a reference among its values to an object in an object stream is `Malformed`.
        if exempt
            .keys()
            .any(|r| Some(*r) != dict_ref && doc.is_compressed(*r))
        {
            return Err(malformed(
                "/Encrypt references an object in an object stream",
                offset,
            ));
        }
        // Kept until `attach` (ADR 0017 requirement 5): the dictionary unless the job admitted
        // it (the cache holds and charges it and evicts it only once released, which nothing
        // does while the document is locked), the `/ID` string and the exempt set.
        let dict_cost = match dict_ref {
            Some(r) if doc.is_admitted(r) => 0,
            _ => retained_cost(&dict),
        };
        let exempt_cost = EXEMPT_ENTRY_BYTES.saturating_mul(size_u64(exempt.len()));
        doc.retain(
            dict_cost
                .saturating_add(alloc_bytes(size_u64(first_id.capacity())))
                .saturating_add(exempt_cost),
        )?;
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

    /// The first element of the `/ID` of the trailer the `/Encrypt` comes from (ADR 0022 point
    /// 5).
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
    /// object is [`LOCKED`], with nothing read. Resolving never adds to the set: a reference
    /// within a resolved object is exempt only if the dictionary itself names it.
    pub fn resolve(&self, r: ObjRef) -> Result<Arc<Object>, SyntaxError> {
        if self.exempt.contains_key(&r) {
            self.doc.resolve(r)
        } else {
            Err(LOCKED)
        }
    }

    /// What the reader recovered from while reading the cross-reference and the exempt
    /// objects.
    pub fn recovery(&self) -> Recovery {
        self.doc.recovery()
    }

    /// Bytes charged to `Limits::max_retained_bytes_per_document`: the cache, the dictionary,
    /// the `/ID` string and the exempt set.
    pub fn retained_bytes(&self) -> u64 {
        self.doc.retained_bytes()
    }

    /// Bytes lexed so far (tests).
    #[cfg(test)]
    pub(crate) fn lexed(&self) -> usize {
        self.doc.lexed()
    }

    /// [`XrefDocument::entry_extra`] (tests).
    #[cfg(test)]
    pub(crate) fn entry_extra(&self, r: crate::ObjRef) -> u64 {
        self.doc.entry_extra(r)
    }

    /// The document, which from now on gives every object it parses to `decryptor` (ADR 0022
    /// point 7), the encryption dictionary and the objects referenced in it included.
    pub fn attach(mut self, decryptor: Box<dyn Decryptor>) -> XrefDocument {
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
        Object::Stream(s) => {
            for (_, v) in &s.dict.0 {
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
