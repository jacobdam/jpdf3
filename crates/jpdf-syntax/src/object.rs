//! PDF objects. ISO 32000-2 §7.3.

/// An indirect reference `num gen R`. ISO 32000-2 §7.3.10.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash, PartialOrd, Ord)]
pub struct ObjRef {
    pub num: u32,
    pub generation: u16,
}

/// Dictionary entries in file order, null values included. Keys are decoded name bytes
/// (without the `/`).
#[derive(Debug, Clone, PartialEq, Default)]
pub struct Dict(pub Vec<(Vec<u8>, Object)>);

impl Dict {
    /// The value of `key`, or `None` if the dictionary has no entry for it. ISO 32000-2 §7.3.7:
    /// an entry whose value is `null` is the same as no entry, so a key with one entry, a
    /// null, has none (#558). Keys are unique in a well-formed dictionary; with duplicates the
    /// first entry wins, as before #558, null or not: `/K null /K 1` and `/K null /K null`
    /// return the null, so a duplicate key reads as it did before #558 (qpdf, mutool and
    /// pdfinfo keep the last value instead, #739).
    ///
    /// A value that is a reference is returned as it is: a reference to a null object is
    /// still an entry here, and a caller that resolves it decides what null means there.
    pub fn get(&self, key: &[u8]) -> Option<&Object> {
        let mut values = self
            .0
            .iter()
            .filter(|(k, _)| k.as_slice() == key)
            .map(|(_, v)| v);
        let first = values.next()?;
        if matches!(first, Object::Null) && values.next().is_none() {
            return None;
        }
        Some(first)
    }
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
}

impl Object {
    pub fn as_dict(&self) -> Option<&Dict> {
        match self {
            Self::Dict(d) => Some(d),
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

#[cfg(test)]
mod tests {
    use super::{Dict, Object};

    fn dict(entries: &[(&str, Object)]) -> Dict {
        Dict(
            entries
                .iter()
                .map(|(k, v)| (k.as_bytes().to_vec(), v.clone()))
                .collect(),
        )
    }

    /// #558, ISO 32000-2 §7.3.7: a key with one entry, a null, has no entry; otherwise the
    /// first entry wins, null or not, as before #558 (#739).
    #[test]
    fn get_reads_a_null_value_as_no_entry() {
        let (one, two, null) = (Object::Integer(1), Object::Integer(2), Object::Null);
        let cases = [
            (dict(&[]), None),
            (dict(&[("K", null.clone())]), None),
            (
                dict(&[("K", null.clone()), ("K", null.clone())]),
                Some(&null),
            ),
            (dict(&[("K", one.clone())]), Some(&one)),
            (
                dict(&[("K", null.clone()), ("K", one.clone())]),
                Some(&null),
            ),
            (dict(&[("K", one.clone()), ("K", null.clone())]), Some(&one)),
            (dict(&[("K", one.clone()), ("K", two.clone())]), Some(&one)),
            (
                dict(&[("K", null.clone()), ("K", null.clone()), ("K", one.clone())]),
                Some(&null),
            ),
            // Another key's value, null or not, is not this key's.
            (dict(&[("L", one.clone()), ("K", Object::Null)]), None),
            (dict(&[("K", Object::Null), ("L", one.clone())]), None),
        ];
        for (d, expected) in &cases {
            assert_eq!(d.get(b"K"), *expected, "{d:?}");
        }
    }
}
