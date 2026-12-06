//! jpdf-crypt: the standard security handler (ISO 32000-2 §7.6.4), see PLAN.md §2.3 and
//! specs/core/security-handler.md.
//!
//! This part (#579) reads the encryption dictionary of revisions 2 to 4, derives the file key
//! (Algorithm 2) and checks a password as the user password (Algorithms 4 to 6) and as the
//! owner password (Algorithm 7), following ADR 0022 and P12. Revisions 5 and 6 are #580;
//! decrypting strings and streams is #581.
#![forbid(unsafe_code)]

mod dict;
mod error;
mod password;
mod secret;
mod standard;

#[cfg(test)]
mod tests;

pub use dict::{CryptFilter, MAX_DICT_ENTRIES, Scheme};
pub use error::CryptError;
pub use password::MAX_PASSWORD_INPUT_BYTES;
pub use standard::{MAX_ID_BYTES, StandardHandler, Unlock, unlock};
