//! jpdf-syntax — see PLAN.md §2.3.
//!
//! Lexer, object parser and classic cross-reference reader. Everything here treats the input
//! as hostile: no panics, bounded recursion, checked arithmetic.
#![forbid(unsafe_code)]
// Input-derived arithmetic is checked; overflow panics in every profile (#77).
#![deny(clippy::arithmetic_side_effects)]

#[cfg(test)]
mod boundary_tests;
mod cancel;
#[cfg(test)]
mod cancel_tests;
mod decode;
mod doc_state;
#[cfg(test)]
mod doc_state_tests;
mod encrypted;
#[cfg(test)]
mod encrypted_tests;
mod error;
mod file_bytes;
mod input;
#[cfg(test)]
mod job_tally_tests;
mod lexer;
mod mem;
#[cfg(test)]
mod mem_tests;
#[cfg(test)]
mod need_data_tests;
mod object;
mod objstm;
#[cfg(test)]
mod objstm_tests;
mod page_walk;
mod recovery;
#[cfg(test)]
mod resume_tests;
mod scan;
#[cfg(test)]
mod scan_tests;
mod stream;
#[cfg(test)]
mod stream_tests;
mod value_cache;
mod xref;
mod xref_stream;
#[cfg(test)]
mod xref_stream_tests;

pub use cancel::{Cancel, CancelSignal};
pub use decode::{NoDecoder, StreamDecoder, StreamKind};
pub use doc_state::{DecodeBudget, Operation};
pub use encrypted::{Decryptor, EncryptedDocument, LOCKED};
pub use error::SyntaxError;
pub use file_bytes::{CHUNK, ChunkSet, FileBytes, FileSlice, SupplyError};
pub use jpdf_traits::Limits;
pub use object::{Dict, ObjRef, Object, Stream};
pub use page_walk::{Deferred, PageWalk};
pub use recovery::{RebuildCause, Recovery, Tolerance, Tolerances};
pub use xref::{Opened, ReadFailure, XrefDocument};

/// The decoder of the tests that read unfiltered streams only.
#[cfg(test)]
pub(crate) fn nd() -> Box<dyn StreamDecoder> {
    Box::new(NoDecoder)
}
