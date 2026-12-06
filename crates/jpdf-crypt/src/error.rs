use std::fmt;

use jpdf_traits::BackendError;

/// Errors of the standard security handler (ADR 0022 point 10).
///
/// No variant carries a password, a candidate, a key or a decrypted byte (P12): the payloads
/// are static texts and the backend's error, whose variants hold static texts only.
#[derive(Debug, Clone, PartialEq, Eq)]
pub enum CryptError {
    /// The encryption dictionary or `/ID` violates ISO 32000-2 (exit 2).
    Malformed(&'static str),
    /// A scheme or a form this build doesn't read (exit 3).
    Unsupported(&'static str),
    /// The caller gave a password and it unlocks neither as user nor as owner password.
    IncorrectPassword,
    /// The caller gave no password and the empty password doesn't unlock the document.
    PasswordRequired,
    /// The password text is longer than [`crate::MAX_PASSWORD_INPUT_BYTES`] bytes of UTF-8.
    PasswordInputTooLong,
    /// A hash or cipher backend failed.
    Backend(BackendError),
}

impl fmt::Display for CryptError {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        match self {
            Self::Malformed(what) => write!(f, "malformed encryption dictionary: {what}"),
            Self::Unsupported(what) => write!(f, "not implemented: {what}"),
            Self::IncorrectPassword => f.write_str("incorrect password"),
            Self::PasswordRequired => f.write_str("a password is required"),
            Self::PasswordInputTooLong => f.write_str("password longer than 1024 bytes"),
            Self::Backend(e) => write!(f, "crypto backend: {e}"),
        }
    }
}

impl std::error::Error for CryptError {}

impl From<BackendError> for CryptError {
    fn from(e: BackendError) -> Self {
        Self::Backend(e)
    }
}
