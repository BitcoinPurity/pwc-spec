//! The UniFFI binding of the Rust PWC Provider: the native half of `@bitcoinpurity/pwc-provider-rn`, whose
//! TypeScript layer turns its records into the package's types and its `NativeError` into the package's errors.

use std::sync::OnceLock;

use tokio::runtime::Runtime;

uniffi::setup_scaffolding!();

mod backend;
mod convert;
mod error;
mod memory;
mod prompts;
mod provider;
mod records;
mod remote;

/// The runtime of the Provider's tasks and of the REMOTE servers.
fn runtime() -> &'static Runtime {
    static RUNTIME: OnceLock<Runtime> = OnceLock::new();
    RUNTIME.get_or_init(|| {
        tokio::runtime::Builder::new_multi_thread()
            .thread_name("pwc-provider")
            .enable_all()
            .build()
            .expect("start the runtime")
    })
}
