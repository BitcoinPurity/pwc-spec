//! `NativeError`, the one error type of the binding.

use pwc_provider::error::PwcError;

use crate::convert::name;

/// Every function of the binding fails with this error; `errors.ts` converts each variant.
#[derive(Debug, uniffi::Error)]
pub enum NativeError {
    /// An invalid argument or value: a `TypeError`.
    Invalid { message: String },
    /// A closed object or an answered prompt: an `Error`.
    Failed { message: String },
    /// `details` is JSON text.
    Pwc {
        code: String,
        message: String,
        details: Option<String>,
        retryable: Option<bool>,
    },
    /// `kind` is that of `RemoteError` in TypeScript.
    Remote { kind: String, message: String },
    /// `kind` is that of `StateError` in TypeScript.
    State { kind: String, message: String },
}

impl std::fmt::Display for NativeError {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        match self {
            NativeError::Invalid { message } | NativeError::Failed { message } => f.write_str(message),
            NativeError::Pwc { code, message, .. } => write!(f, "{code}: {message}"),
            NativeError::Remote { kind, message } | NativeError::State { kind, message } => {
                write!(f, "{kind}: {message}")
            }
        }
    }
}

pub type Result<T> = std::result::Result<T, NativeError>;

pub fn invalid(message: impl std::fmt::Display) -> NativeError {
    NativeError::Invalid {
        message: message.to_string(),
    }
}

pub fn failed(message: impl std::fmt::Display) -> NativeError {
    NativeError::Failed {
        message: message.to_string(),
    }
}

pub fn closed() -> NativeError {
    failed("closed")
}

pub fn pwc(e: PwcError) -> NativeError {
    NativeError::Pwc {
        code: name(&e.code),
        message: e.message,
        details: e.details.map(|d| d.to_string()),
        retryable: e.retryable,
    }
}

/// A failure of the generated code to convert a value of the TypeScript backend.
impl From<uniffi::UnexpectedUniFFICallbackError> for NativeError {
    fn from(e: uniffi::UnexpectedUniFFICallbackError) -> Self {
        invalid(e.reason)
    }
}
