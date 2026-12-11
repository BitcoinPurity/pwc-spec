//! `NativeLoopbackRelay`.

use tokio::sync::Mutex;

use napi_derive::napi;
use pwc_loopback_relay::{LoopbackConfig, LoopbackRelay};

use crate::convert::*;

#[napi]
pub struct NativeLoopbackRelay {
    relay: Mutex<Option<LoopbackRelay>>,
    url: String,
}

#[napi]
impl NativeLoopbackRelay {
    /// Listens on `127.0.0.1:port`; port 0 takes any free port.
    #[napi]
    pub async fn start(port: u32) -> Result<NativeLoopbackRelay> {
        let port = u16::try_from(port).map_err(|_| invalid(format!("port {port} is not 0 to 65535")))?;
        let config = LoopbackConfig {
            port,
            ..LoopbackConfig::default()
        };
        let relay = LoopbackRelay::start(config).await.map_err(|e| {
            kinded(
                "endpoint",
                "IO",
                format!("cannot start the loopback relay on port {port}: {e}"),
                Some(String::new()),
            )
        })?;
        Ok(NativeLoopbackRelay {
            url: relay.url().to_string(),
            relay: Mutex::new(Some(relay)),
        })
    }

    #[napi]
    pub fn url(&self) -> String {
        self.url.clone()
    }

    /// Stops the relay; resolves once its connections are closed.
    #[napi]
    pub async fn close(&self) {
        let relay = self.relay.lock().await.take();
        if let Some(relay) = relay {
            relay.close().await;
        }
    }
}
