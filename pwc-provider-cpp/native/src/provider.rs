//! The Provider, its host management calls and the LOCAL and REMOTE servers.

#![allow(non_camel_case_types)]

use std::ffi::{c_char, c_void, CString};
use std::sync::{Arc, Mutex};

use ::pwc_provider::backend::{BackendEvent, WalletBackend};
use ::pwc_provider::local::{self, EndpointError};
use ::pwc_provider::provider::{Provider, StateError};
use ::pwc_provider::remote::{self, Remote, RemoteError};
use ::pwc_provider::types::{Hash256, Id};
use tokio::sync::watch;
use tokio::task::JoinHandle;

use crate::backend::CBackend;
use crate::convert::*;
use crate::ffi::*;
use crate::memory::pwc_memory;
use crate::records::*;
use crate::{call, call_void, config_from_c, prompts, Error, Result};

pub struct pwc_provider(Arc<Provider>);

unsafe fn open(
    backend: Arc<dyn WalletBackend>,
    config: *const pwc_config,
    handler: *const pwc_prompt_handler,
    snapshot: *const u8,
    snapshot_len: usize,
    out: *mut *mut pwc_provider,
) -> Result<()> {
    let out = out_arg(out, "out")?;
    let handler = *ref_arg(handler, "prompts")?;
    if handler.on_prompt.is_none() {
        return Err(invalid("prompts.on_prompt is NULL"));
    }
    let config = config_from_c(config)?;
    let (provider, prompts) = if snapshot.is_null() {
        Provider::new(backend, config)
    } else {
        let bytes = slice_arg(snapshot, snapshot_len, "snapshot")?;
        Provider::with_state(backend, config, bytes).map_err(|e| Error::State {
            kind: match e {
                StateError::Corrupt(_) => 0,
                StateError::UnsupportedVersion(_) => 1,
            },
            message: e.to_string(),
        })?
    };
    prompts::spawn(prompts, handler);
    *out = Box::into_raw(Box::new(pwc_provider(provider)));
    Ok(())
}

#[no_mangle]
pub unsafe extern "C" fn pwc_provider_create(
    backend: *const pwc_backend,
    config: *const pwc_config,
    prompts: *const pwc_prompt_handler,
    snapshot: *const u8,
    snapshot_len: usize,
    out: *mut *mut pwc_provider,
) -> pwc_status {
    call(|| {
        let backend = Arc::new(CBackend::new(ref_arg(backend, "backend")?)?);
        open(backend.clone(), config, prompts, snapshot, snapshot_len, out)?;
        backend.arm();
        Ok(())
    })
}

#[no_mangle]
pub unsafe extern "C" fn pwc_provider_create_memory(
    memory: *const pwc_memory,
    config: *const pwc_config,
    prompts: *const pwc_prompt_handler,
    snapshot: *const u8,
    snapshot_len: usize,
    out: *mut *mut pwc_provider,
) -> pwc_status {
    call(|| {
        let backend = ref_arg(memory, "memory")?.0.clone();
        open(backend, config, prompts, snapshot, snapshot_len, out)
    })
}

#[no_mangle]
pub unsafe extern "C" fn pwc_provider_free(provider: *mut pwc_provider) {
    if !provider.is_null() {
        call_void(|| drop(Box::from_raw(provider)));
    }
}

unsafe fn with(provider: *const pwc_provider, f: impl FnOnce(&Arc<Provider>) -> Result<()>) -> pwc_status {
    call(|| f(&ref_arg(provider, "provider")?.0))
}

fn callback<F>(f: Option<F>) -> Result<F> {
    f.ok_or_else(|| invalid("fn is NULL"))
}

#[no_mangle]
pub unsafe extern "C" fn pwc_provider_save_state(
    provider: *const pwc_provider,
    ctx: *mut c_void,
    f: pwc_bytes_fn,
) -> pwc_status {
    with(provider, |p| {
        let f = callback(f)?;
        let state = p.save_state();
        f(ctx, state.as_ptr(), state.len());
        Ok(())
    })
}

#[no_mangle]
pub unsafe extern "C" fn pwc_provider_paired_clients(
    provider: *const pwc_provider,
    ctx: *mut c_void,
    f: Option<unsafe extern "C" fn(*mut c_void, *const pwc_paired_client, usize)>,
) -> pwc_status {
    with(provider, |p| {
        let f = callback(f)?;
        let mut a = Arena::default();
        let items: Vec<pwc_paired_client> = p.paired_clients().iter().map(|c| paired_client(&mut a, c)).collect();
        f(ctx, items.as_ptr(), items.len());
        Ok(())
    })
}

#[no_mangle]
pub unsafe extern "C" fn pwc_provider_grants(
    provider: *const pwc_provider,
    ctx: *mut c_void,
    f: Option<unsafe extern "C" fn(*mut c_void, *const pwc_grant, usize)>,
) -> pwc_status {
    with(provider, |p| {
        let f = callback(f)?;
        let mut a = Arena::default();
        let items = p
            .grants()
            .iter()
            .map(|g| grant(&mut a, g))
            .collect::<Result<Vec<_>>>()?;
        f(ctx, items.as_ptr(), items.len());
        Ok(())
    })
}

#[no_mangle]
pub unsafe extern "C" fn pwc_provider_revoke_grant(
    provider: *const pwc_provider,
    grant_id: *const c_char,
    revoked: *mut bool,
) -> pwc_status {
    with(provider, |p| {
        let id = str_arg(grant_id, "grant_id")?;
        *out_arg(revoked, "revoked")? = p.revoke_grant(id);
        Ok(())
    })
}

#[no_mangle]
pub unsafe extern "C" fn pwc_provider_unpair_client(
    provider: *const pwc_provider,
    client_id: *const c_char,
) -> pwc_status {
    with(provider, |p| {
        p.unpair_client(str_arg(client_id, "client_id")?);
        Ok(())
    })
}

#[no_mangle]
pub unsafe extern "C" fn pwc_provider_delegated_principals(
    provider: *const pwc_provider,
    client_id: *const c_char,
    ctx: *mut c_void,
    f: Option<unsafe extern "C" fn(*mut c_void, *const pwc_delegated_principal, usize)>,
) -> pwc_status {
    with(provider, |p| {
        let id = str_arg(client_id, "client_id")?;
        let f = callback(f)?;
        let mut a = Arena::default();
        let items: Vec<pwc_delegated_principal> = p
            .delegated_principals(id)
            .iter()
            .map(|d| pwc_delegated_principal {
                client_id: a.str(d.client_id.as_str()),
                origin: a.str(&d.origin),
                is_private: d.private,
            })
            .collect();
        f(ctx, items.as_ptr(), items.len());
        Ok(())
    })
}

#[no_mangle]
pub unsafe extern "C" fn pwc_provider_revoke_delegated(
    provider: *const pwc_provider,
    client_id: *const c_char,
    revoked: *mut bool,
) -> pwc_status {
    with(provider, |p| {
        let id = str_arg(client_id, "client_id")?;
        *out_arg(revoked, "revoked")? = p.revoke_delegated(id);
        Ok(())
    })
}

unsafe fn event(e: &pwc_backend_event) -> Result<BackendEvent> {
    let id = |p: *const c_char, name: &str| -> Result<Id> { parse(str_arg(p, name)?) };
    Ok(match e.kind {
        PWC_EVENT_WALLET_LOCKED => BackendEvent::WalletLocked {
            wallet_id: id(e.wallet_id, "wallet_id")?,
        },
        PWC_EVENT_WALLET_UNLOCKED => BackendEvent::WalletUnlocked {
            wallet_id: id(e.wallet_id, "wallet_id")?,
        },
        PWC_EVENT_WALLET_SYNC_CHANGED => BackendEvent::WalletSyncChanged {
            wallet_id: id(e.wallet_id, "wallet_id")?,
        },
        PWC_EVENT_BALANCE_CHANGED => BackendEvent::BalanceChanged {
            account_id: id(e.account_id, "account_id")?,
        },
        PWC_EVENT_TRANSACTION_CHANGED => BackendEvent::TransactionChanged {
            account_id: id(e.account_id, "account_id")?,
            txid: parse::<Hash256>(str_arg(e.txid, "txid")?)?.0,
            status: enum_arg(e.status, &TRANSACTION_STATUSES, "status")?,
        },
        k => return Err(invalid(format!("event kind {k} is not a known value"))),
    })
}

#[no_mangle]
pub unsafe extern "C" fn pwc_provider_notify(provider: *const pwc_provider, e: *const pwc_backend_event) -> pwc_status {
    with(provider, |p| {
        p.notify(event(ref_arg(e, "event")?)?);
        Ok(())
    })
}

// ---------------------------------------------------------------------------------------------------------
// LOCAL server

pub struct pwc_local_server {
    task: JoinHandle<()>,
    path: CString,
}

#[no_mangle]
pub unsafe extern "C" fn pwc_local_default_directory(ctx: *mut c_void, f: pwc_string_fn) -> pwc_status {
    call(|| {
        let f = callback(f)?;
        #[cfg(unix)]
        let dir = local::default_directory();
        #[cfg(windows)]
        let dir: Option<std::path::PathBuf> = None;
        if let Some(d) = dir {
            f(ctx, cstring(&d.to_string_lossy()).as_ptr());
        }
        Ok(())
    })
}

fn endpoint_error(e: EndpointError) -> Error {
    let (kind, path) = match &e {
        EndpointError::UnsafeDirectory(p) => (0, p),
        EndpointError::PathTooLong(p) => (1, p),
        EndpointError::AlreadyRunning(p) => (2, p),
        EndpointError::NameTaken(p) => (3, p),
        EndpointError::Io(p, _) => (4, p),
    };
    Error::Endpoint {
        kind,
        path: path.to_string_lossy().into_owned(),
        message: e.to_string(),
    }
}

/// The endpoint in `dir`, or the platform's default endpoint when `dir` is `None`.
#[cfg(unix)]
fn bind(dir: Option<&str>, provider_id: &str) -> Result<local::Endpoint> {
    let dir = match dir {
        Some(d) => std::path::PathBuf::from(d),
        None => local::default_directory().ok_or_else(|| Error::Endpoint {
            kind: 4,
            message: "cannot determine the endpoint directory: neither XDG_RUNTIME_DIR nor HOME is usable".into(),
            path: String::new(),
        })?,
    };
    local::bind(&dir, provider_id).map_err(endpoint_error)
}

#[cfg(windows)]
fn bind(dir: Option<&str>, provider_id: &str) -> Result<local::Endpoint> {
    if dir.is_some() {
        return Err(Error::Unsupported(
            "Windows endpoints are named pipes and have no directory".into(),
        ));
    }
    local::bind_pipe(provider_id).map_err(endpoint_error)
}

#[no_mangle]
pub unsafe extern "C" fn pwc_local_server_start(
    provider: *const pwc_provider,
    dir: *const c_char,
    provider_id: *const c_char,
    out: *mut *mut pwc_local_server,
) -> pwc_status {
    with(provider, |p| {
        let out = out_arg(out, "out")?;
        let dir = opt_str_arg(dir, "dir")?;
        let endpoint = bind(dir, str_arg(provider_id, "provider_id")?)?;
        let path = cstring(&endpoint.path().to_string_lossy());
        let task = crate::runtime().spawn(local::serve(p.clone(), endpoint));
        *out = Box::into_raw(Box::new(pwc_local_server { task, path }));
        Ok(())
    })
}

#[no_mangle]
pub unsafe extern "C" fn pwc_local_server_path(server: *const pwc_local_server) -> *const c_char {
    server.as_ref().map_or(std::ptr::null(), |s| s.path.as_ptr())
}

#[no_mangle]
pub unsafe extern "C" fn pwc_local_server_close(server: *mut pwc_local_server) {
    if server.is_null() {
        return;
    }
    call_void(|| {
        let server = Box::from_raw(server);
        server.task.abort();
        while !server.task.is_finished() {
            std::thread::sleep(std::time::Duration::from_millis(1));
        }
    })
}

// ---------------------------------------------------------------------------------------------------------
// REMOTE server

pub struct pwc_remote_server {
    /// Taken out by close; calls of pair that hold a clone end when `closed` changes.
    remote: Mutex<Option<Arc<Remote>>>,
    closed: watch::Sender<()>,
}

fn remote_error(e: RemoteError) -> Error {
    let kind = match &e {
        RemoteError::InvalidRelay(_) => 0,
        RemoteError::InvalidUri(_) => 1,
        RemoteError::Refused => 2,
        RemoteError::Expired => 3,
        RemoteError::RelayUnavailable => 4,
        RemoteError::DelegationDisabled => 5,
    };
    Error::Remote {
        kind,
        message: e.to_string(),
    }
}

#[no_mangle]
pub unsafe extern "C" fn pwc_remote_server_start(
    provider: *const pwc_provider,
    provider_id: *const c_char,
    relays: pwc_strings,
    out: *mut *mut pwc_remote_server,
) -> pwc_status {
    with(provider, |p| {
        let out = out_arg(out, "out")?;
        let id = str_arg(provider_id, "provider_id")?;
        let relays = strings_arg(relays, "relays")?;
        let remote = remote::start(p.clone(), id, &relays).map_err(remote_error)?;
        *out = Box::into_raw(Box::new(pwc_remote_server {
            remote: Mutex::new(Some(Arc::new(remote))),
            closed: watch::channel(()).0,
        }));
        Ok(())
    })
}

#[no_mangle]
pub unsafe extern "C" fn pwc_remote_server_pair(
    server: *mut pwc_remote_server,
    uri: *const c_char,
    ctx: *mut c_void,
    f: pwc_paired_client_fn,
) -> pwc_status {
    call(|| {
        let server = ref_arg(server, "server")?;
        let uri = str_arg(uri, "uri")?;
        let f = callback(f)?;
        let mut closed = server.closed.subscribe();
        let remote = server.remote.lock().unwrap().clone().ok_or(Error::Closed)?;
        let client = crate::runtime().block_on(async {
            tokio::select! {
                paired = remote.pair(uri) => paired.map_err(remote_error),
                _ = closed.changed() => Err(Error::Closed),
            }
        })?;
        let mut a = Arena::default();
        let c = paired_client(&mut a, &client);
        f(ctx, &c);
        Ok(())
    })
}

#[no_mangle]
pub unsafe extern "C" fn pwc_remote_server_close(server: *mut pwc_remote_server) {
    if let Some(s) = server.as_ref() {
        call_void(|| {
            drop(s.remote.lock().unwrap().take());
            s.closed.send_replace(());
        })
    }
}

#[no_mangle]
pub unsafe extern "C" fn pwc_remote_server_free(server: *mut pwc_remote_server) {
    if !server.is_null() {
        pwc_remote_server_close(server);
        call_void(|| drop(Box::from_raw(server)));
    }
}
