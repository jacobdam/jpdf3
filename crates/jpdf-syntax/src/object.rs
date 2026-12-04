//! PDF objects. ISO 32000-2 §7.3.

use std::ops::Range;

/// An indirect reference `num gen R`. ISO 32000-2 §7.3.10.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash, PartialOrd, Ord)]
pub struct ObjRef {
    pub num: u32,
    pub generation: u16,
}

/// Dictionary entries in file order. Keys are decoded name bytes (without the `/`).
/// ISO 32000-2 §7.3.7: a later duplicate key is not meaningful; `get` returns the first.
#[derive(Debug, Clone, PartialEq, Default)]
pub struct Dict(pub Vec<(Vec<u8>, Object)>);

impl Dict {
    pub fn get(&self, key: &[u8]) -> Option<&Object> {
        self.0
            .iter()
            .find(|(k, _)| k.as_slice() == key)
            .map(|(_, v)| v)
    }
}

/// A stream object (ISO 32000-2 §7.3.8): its dictionary and where its raw data lies in the file.
/// The data is not copied and not decoded (filters, §7.4, read it through
/// [`crate::XrefDocument::stream_data`]).
#[derive(Debug, Clone, PartialEq)]
pub struct Stream {
    pub dict: Dict,
    /// Byte range of the raw (still encoded) data in the file the stream was read from: after
    /// the end-of-line marker that follows `stream`, up to the end-of-line marker before
    /// `endstream`. specs/core/streams.md says how the end is found.
    pub data: Range<usize>,
}

#[derive(Debug, Clone, PartialEq)]
pub enum Object {
    Null,
    Bool(bool),
    Integer(i64),
    Real(f64),
    /// Decoded string bytes (literal or hexadecimal).
    String(Vec<u8>),
    /// Decoded name bytes, without the leading `/`.
    Name(Vec<u8>),
    Array(Vec<Object>),
    Dict(Dict),
    Ref(ObjRef),
    /// Only an indirect object can be a stream (§7.3.8.1), so only `XrefDocument::resolve`
    /// returns one. Boxed so `Object` stays 32 bytes (crate::budget's size test).
    Stream(Box<Stream>),
}

impl Object {
    pub fn as_dict(&self) -> Option<&Dict> {
        match self {
            Self::Dict(d) => Some(d),
            _ => None,
        }
    }

    pub fn as_stream(&self) -> Option<&Stream> {
        match self {
            Self::Stream(s) => Some(s),
            _ => None,
        }
    }

    pub fn as_integer(&self) -> Option<i64> {
        match self {
            Self::Integer(i) => Some(*i),
            _ => None,
        }
    }

    pub fn as_name(&self) -> Option<&[u8]> {
        match self {
            Self::Name(n) => Some(n),
            _ => None,
        }
    }

    pub fn as_ref(&self) -> Option<ObjRef> {
        match self {
            Self::Ref(r) => Some(*r),
            _ => None,
        }
    }

    pub fn as_array(&self) -> Option<&[Object]> {
        match self {
            Self::Array(a) => Some(a),
            _ => None,
        }
    }
}
