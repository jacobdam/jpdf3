//! jpdf-crypt: the standard security handler (ISO 32000-2 §7.6.4), see PLAN.md §2.3 and
//! specs/core/security-handler.md.
//!
//! It reads the encryption dictionary, derives the file key and checks a password as the user
//! and as the owner password, following ADR 0022 and P12: revisions 2 to 4 with Algorithms 2
//! to 7 (#579), 5 and 6 with Algorithms 2.A, 2.B, 11 and 12 (#910) and the revision 6 `/Perms`
//! check, Algorithm 13 (#911). Decrypting strings and streams is #581.
#![forbid(unsafe_code)]

mod aesv3;
mod dict;
mod error;
mod password;
mod secret;
mod standard;

#[cfg(test)]
mod tests;

pub use dict::{CryptFilter, MAX_AES_FIELD_BYTES, MAX_DICT_ENTRIES, Scheme};
pub use error::CryptError;
pub use password::MAX_PASSWORD_INPUT_BYTES;
pub use standard::{MAX_ID_BYTES, PermsCheck, StandardHandler, Unlock, unlock};
