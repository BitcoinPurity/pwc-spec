//! `NativeRemoteServer`: the REMOTE transport of a Provider.

use std::sync::{Arc, Mutex};

use pwc_provider::remote::{self, Remote, RemoteError};
use tokio::sync::watch;

use crate::error::{closed, NativeError, Result};
use crate::provider::{paired_client, JsPairedClient, NativeProvider};
use crate::runtime;

fn remote_error(e: RemoteError) -> NativeError {
    let kind = match &e {
        RemoteError::InvalidRelay(_) => "INVALID_RELAY",
        RemoteError::InvalidUri(_) => "INVALID_URI",
        RemoteError::Refused => "REFUSED",
        RemoteError::Expired => "EXPIRED",
        RemoteError::RelayUnavailable => "RELAY_UNAVAILABLE",
        RemoteError::DelegationDisabled => "DELEGATION_DISABLED",
    };
    NativeError::Remote {
        kind: kind.into(),
        message: e.to_string(),
    }
}

#[derive(uniffi::Object)]
pub struct NativeRemoteServer {
    remote: Mutex<Option<Arc<Remote>>>,
    /// Dropped by `close`, which ends the pairings that wait for the User.
    closed: Mutex<Option<watch::Sender<()>>>,
}

#[uniffi::export]
impl NativeRemoteServer {
    #[uniffi::constructor]
    pub fn start(provider: Arc<NativeProvider>, provider_id: String, relays: Vec<String>) -> Result<Arc<Self>> {
        let provider = provider.get()?;
        let _runtime = runtime().enter();
        let remote = remote::start(provider, &provider_id, &relays).map_err(remote_error)?;
        Ok(Arc::new(NativeRemoteServer {
            remote: Mutex::new(Some(Arc::new(remote))),
            closed: Mutex::new(Some(watch::channel(()).0)),
        }))
    }

    /// Resolves once the pairing is made; rejects if it fails or the server is closed. It runs on the binding's
    /// runtime, whichever thread polls this future.
    pub async fn pair(&self, uri: String) -> Result<JsPairedClient> {
        let remote = self.remote.lock().unwrap().clone().ok_or_else(closed)?;
        let mut ended = self.closed.lock().unwrap().as_ref().ok_or_else(closed)?.subscribe();
        runtime()
            .spawn(async move {
                tokio::select! {
                    paired = remote.pair(&uri) => paired.map(|c| paired_client(&c)).map_err(remote_error),
                    _ = ended.changed() => Err(closed()),
                }
            })
            .await
            .expect("the pairing task does not panic")
    }

    /// Closes the relay connections. The pairings stay in the Provider's state for the next `start`.
    pub fn close(&self) {
        self.remote.lock().unwrap().take();
        self.closed.lock().unwrap().take();
    }
}
