//! `NativeError`, the one error type of the binding.

use pwc_provider::error::PwcError;

use crate::convert::name;

/// Every function of the binding fails with this error; `errors.ts` converts each variant.
#[derive(Debug, uniffi::Error)]
pub enum NativeError {
    /// An invalid argument or value: a `TypeError`.
    Invalid { message: String },
    /// A closed object: an `Error`.
    Failed { message: String },
    /// `details` is JSON text.
    Pwc {
        code: String,
        message: String,
        details: Option<String>,
        retryable: Option<bool>,
    },
}

impl std::fmt::Display for NativeError {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        match self {
            NativeError::Invalid { message } | NativeError::Failed { message } => f.write_str(message),
            NativeError::Pwc { code, message, .. } => write!(f, "{code}: {message}"),
        }
    }
}

pub type Result<T> = std::result::Result<T, NativeError>;

pub fn invalid(message: impl std::fmt::Display) -> NativeError {
    NativeError::Invalid {
        message: message.to_string(),
    }
}

pub fn closed() -> NativeError {
    NativeError::Failed {
        message: "closed".into(),
    }
}

pub fn pwc(e: PwcError) -> NativeError {
    NativeError::Pwc {
        code: name(&e.code),
        message: e.message,
        details: e.details.map(|d| d.to_string()),
        retryable: e.retryable,
    }
}
