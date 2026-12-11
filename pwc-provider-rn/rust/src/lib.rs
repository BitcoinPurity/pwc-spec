//! The UniFFI binding of the Rust PWC Provider: the native half of `@bitcoinpurity/pwc-provider-rn`, whose
//! TypeScript layer turns its records into the package's types and its `NativeError` into the package's errors.

uniffi::setup_scaffolding!();

mod convert;
mod error;
mod memory;
mod records;
