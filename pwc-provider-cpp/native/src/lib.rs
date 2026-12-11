//! C interface of `pwc-provider` for the C++ Provider SDK; declared in `include/pwc_provider.h`.

#![allow(clippy::missing_safety_doc)]

mod backend;
mod convert;
mod ffi;
mod loopback;
mod memory;
mod prompts;
mod provider;
mod records;

use std::cell::RefCell;
use std::ffi::CString;
use std::panic::{catch_unwind, AssertUnwindSafe};
use std::sync::OnceLock;
use std::time::Duration;

use pwc_provider::error::{ErrorCode, PwcError};
use pwc_provider::provider::{Config, Limits, RateLimit};
use pwc_provider::types::FeeRate;
use tokio::runtime::Runtime;

use convert::*;
use ffi::*;

static RUNTIME: OnceLock<Runtime> = OnceLock::new();

/// The runtime that runs every server, connection and timer.
pub(crate) fn runtime() -> &'static Runtime {
    RUNTIME.get_or_init(|| {
        tokio::runtime::Builder::new_multi_thread()
            .enable_all()
            .thread_name("pwc-runtime")
            .build()
            .expect("tokio runtime")
    })
}

/// Why a call did not succeed.
#[derive(Debug)]
pub enum Error {
    Invalid(String),
    Pwc(PwcError),
    State { kind: i32, message: String },
    Endpoint { kind: i32, message: String, path: String },
    Remote { kind: i32, message: String },
    Closed,
    AlreadyAnswered,
    Unsupported(String),
    Internal(String),
}

pub type Result<T> = std::result::Result<T, Error>;

/// The C view of the last failure on a thread and the strings it points to.
struct LastError {
    error: pwc_error,
    _strings: Vec<CString>,
}

thread_local! {
    static LAST: RefCell<Option<LastError>> = const { RefCell::new(None) };
}

fn record(e: Error) -> pwc_status {
    let mut strings = Vec::new();
    let mut keep = |s: &str| {
        let c = cstring(s);
        let p = c.as_ptr();
        strings.push(c);
        p
    };
    let null = std::ptr::null();
    let mut error = pwc_error {
        status: PWC_INTERNAL,
        kind: 0,
        code: 0,
        message: null,
        path: null,
        details: null,
        has_retryable: false,
        retryable: false,
    };
    let message = match e {
        Error::Invalid(m) => {
            error.status = PWC_INVALID_ARGUMENT;
            m
        }
        Error::Pwc(p) => {
            error.status = PWC_CORE_ERROR;
            error.code = error_code_index(p.code);
            error.details = p.details.map_or(null, |d| keep(&d.to_string()));
            error.has_retryable = p.retryable.is_some();
            error.retryable = p.retryable.unwrap_or(false);
            p.message
        }
        Error::State { kind, message } => {
            error.status = PWC_STATE_ERROR;
            error.kind = kind;
            message
        }
        Error::Endpoint { kind, message, path } => {
            error.status = PWC_ENDPOINT_ERROR;
            error.kind = kind;
            error.path = keep(&path);
            message
        }
        Error::Remote { kind, message } => {
            error.status = PWC_REMOTE_ERROR;
            error.kind = kind;
            message
        }
        Error::Closed => {
            error.status = PWC_CLOSED;
            "the server is closed".into()
        }
        Error::AlreadyAnswered => {
            error.status = PWC_ALREADY_ANSWERED;
            "the prompt was already answered".into()
        }
        Error::Unsupported(m) => {
            error.status = PWC_UNSUPPORTED;
            m
        }
        Error::Internal(m) => m,
    };
    error.message = keep(&message);
    let status = error.status;
    LAST.with(|l| {
        *l.borrow_mut() = Some(LastError {
            error,
            _strings: strings,
        })
    });
    status
}

pub(crate) fn error_code_index(code: ErrorCode) -> i32 {
    ErrorCode::ALL
        .iter()
        .position(|c| *c == code)
        .expect("every code is in ALL") as i32
}

fn panic_message(panic: Box<dyn std::any::Any + Send>) -> String {
    panic
        .downcast_ref::<&str>()
        .map(|s| s.to_string())
        .or_else(|| panic.downcast_ref::<String>().cloned())
        .unwrap_or_else(|| "panic in pwc-provider-c".into())
}

/// Runs the body of an exported function inside the runtime, with failures and panics recorded as the last error.
pub(crate) fn call(f: impl FnOnce() -> Result<()>) -> pwc_status {
    let _guard = runtime().enter();
    LAST.with(|l| *l.borrow_mut() = None);
    match catch_unwind(AssertUnwindSafe(f)) {
        Ok(Ok(())) => PWC_OK,
        Ok(Err(e)) => record(e),
        Err(panic) => record(Error::Internal(panic_message(panic))),
    }
}

/// As `call`, for functions that cannot report a failure; a panic is printed.
pub(crate) fn call_void(f: impl FnOnce()) {
    let _guard = runtime().enter();
    if let Err(panic) = catch_unwind(AssertUnwindSafe(f)) {
        eprintln!("pwc-provider: {}", panic_message(panic));
    }
}

#[no_mangle]
pub extern "C" fn pwc_last_error() -> *const pwc_error {
    LAST.with(|l| match &*l.borrow() {
        Some(e) => &e.error as *const pwc_error,
        None => std::ptr::null(),
    })
}

// ---------------------------------------------------------------------------------------------------------
// Configuration

fn ms(d: Duration) -> u64 {
    d.as_millis() as u64
}

fn rate_limit(r: RateLimit) -> pwc_rate_limit {
    pwc_rate_limit {
        max: r.max as u32,
        window_ms: ms(r.window),
    }
}

static DEFAULT_NAME: OnceLock<CString> = OnceLock::new();
static DEFAULT_VERSION: OnceLock<CString> = OnceLock::new();

#[no_mangle]
pub unsafe extern "C" fn pwc_config_default(out: *mut pwc_config) {
    call_void(|| {
        let c = Config::default();
        let l = &c.limits;
        let name = DEFAULT_NAME.get_or_init(|| cstring(&c.provider_name));
        let version = DEFAULT_VERSION.get_or_init(|| cstring(&c.provider_version));
        *out = pwc_config {
            provider_name: name.as_ptr(),
            provider_version: version.as_ptr(),
            limits: pwc_limits {
                max_page_size: l.max_page_size,
                max_psbt_bytes: l.max_psbt_bytes,
                max_combine_psbts: l.max_combine_psbts,
                max_raw_transaction_bytes: l.max_raw_transaction_bytes,
                max_message_bytes: l.max_message_bytes,
                max_concurrent_operations: l.max_concurrent_operations,
                operation_retention_seconds: l.operation_retention_seconds,
                high_fee_rate: l.high_fee_rate.0,
            },
            hello_timeout_ms: ms(c.hello_timeout),
            auth_timeout_ms: ms(c.auth_timeout),
            pairing_timeout_ms: ms(c.pairing_timeout),
            approval_timeout_ms: ms(c.approval_timeout),
            reservation_ttl_ms: ms(c.reservation_ttl),
            pairing_limit: rate_limit(c.pairing_limit),
            auth_failure_limit: rate_limit(c.auth_failure_limit),
            auth_failure_delay_ms: ms(c.auth_failure_delay),
            prompt_limit: rate_limit(c.prompt_limit),
            event_buffer: c.event_buffer as u32,
            delegation: c.delegation,
        };
    })
}

fn from_rate_limit(r: &pwc_rate_limit) -> RateLimit {
    RateLimit {
        max: r.max as usize,
        window: Duration::from_millis(r.window_ms),
    }
}

pub(crate) unsafe fn config_from_c(c: *const pwc_config) -> Result<Config> {
    let c = ref_arg(c, "config")?;
    let l = &c.limits;
    if c.event_buffer == 0 {
        return Err(invalid("event_buffer must be positive"));
    }
    Ok(Config {
        provider_name: str_arg(c.provider_name, "provider_name")?.to_string(),
        provider_version: str_arg(c.provider_version, "provider_version")?.to_string(),
        limits: Limits {
            max_page_size: l.max_page_size,
            max_psbt_bytes: l.max_psbt_bytes,
            max_combine_psbts: l.max_combine_psbts,
            max_raw_transaction_bytes: l.max_raw_transaction_bytes,
            max_message_bytes: l.max_message_bytes,
            max_concurrent_operations: l.max_concurrent_operations,
            operation_retention_seconds: l.operation_retention_seconds,
            high_fee_rate: FeeRate(l.high_fee_rate),
        },
        hello_timeout: Duration::from_millis(c.hello_timeout_ms),
        auth_timeout: Duration::from_millis(c.auth_timeout_ms),
        pairing_timeout: Duration::from_millis(c.pairing_timeout_ms),
        approval_timeout: Duration::from_millis(c.approval_timeout_ms),
        reservation_ttl: Duration::from_millis(c.reservation_ttl_ms),
        pairing_limit: from_rate_limit(&c.pairing_limit),
        auth_failure_limit: from_rate_limit(&c.auth_failure_limit),
        auth_failure_delay: Duration::from_millis(c.auth_failure_delay_ms),
        prompt_limit: from_rate_limit(&c.prompt_limit),
        event_buffer: c.event_buffer as usize,
        delegation: c.delegation,
    })
}
