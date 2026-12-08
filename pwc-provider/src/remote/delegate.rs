//! The delegated sessions of one delegator pairing (REMOTE §6.2).

use std::collections::HashMap;
use std::sync::Arc;

use serde::Deserialize;
use serde_json::{json, Value};

use crate::error::{err, ErrorCode, PwcError};
use crate::local::params;
use crate::provider::Provider;
use crate::types::{Id, Text};

/// The most delegated sessions one pairing may have open.
pub const MAX_DELEGATED_SESSIONS: usize = 64;

#[derive(Deserialize)]
#[serde(deny_unknown_fields)]
struct OpenParams {
    principal: Principal,
}

#[derive(Deserialize)]
#[serde(deny_unknown_fields)]
struct Principal {
    kind: String,
    origin: String,
    private: bool,
}

#[derive(Deserialize)]
#[serde(deny_unknown_fields)]
struct DelegatedParams {
    delegate_id: Id,
    method: String,
    params: serde_json::Map<String, Value>,
}

#[derive(Deserialize)]
#[serde(deny_unknown_fields)]
struct CloseParams {
    delegate_id: Id,
}

/// Whether `origin` is the serialization of an `https` origin, or of an `http` origin on a loopback host.
fn web_origin(origin: &str) -> bool {
    let (secure, rest) = match origin.split_once("://") {
        Some(("https", rest)) => (true, rest),
        Some(("http", rest)) => (false, rest),
        _ => return false,
    };
    let (host, port) = match rest.rsplit_once(':') {
        Some((h, p)) if !h.ends_with(':') && (!h.starts_with('[') || h.ends_with(']')) => (h, Some(p)),
        _ => (rest, None),
    };
    let port_ok = port.is_none_or(|p| (1..=5).contains(&p.len()) && p.bytes().all(|b| b.is_ascii_digit()));
    let ipv6 = host
        .strip_prefix('[')
        .and_then(|h| h.strip_suffix(']'))
        .and_then(|h| h.parse::<std::net::Ipv6Addr>().ok());
    let host_ok = if secure {
        ipv6.is_some()
            || (!host.is_empty()
                && host
                    .bytes()
                    .all(|b| b.is_ascii_alphanumeric() || b == b'-' || b == b'.'))
    } else {
        host == "localhost"
            || ipv6.is_some_and(|a| a.is_loopback())
            || host.parse::<std::net::Ipv4Addr>().is_ok_and(|a| a.is_loopback())
    };
    port_ok && host_ok && Text::lossy(origin).as_str() == origin
}

/// The delegated sessions of a pairing: `session_id` by `delegate_id`. Dropping it ends them.
pub(super) struct Delegates {
    provider: Arc<Provider>,
    sessions: HashMap<Id, Id>,
}

impl Delegates {
    pub fn new(provider: Arc<Provider>) -> Self {
        Delegates {
            provider,
            sessions: HashMap::new(),
        }
    }

    /// `remote.openDelegate` on the pairing whose session is `pairing`.
    pub fn open(&mut self, pairing: &Id, request: Value) -> Result<Value, PwcError> {
        let OpenParams { principal } = params(request)?;
        if principal.kind != "web_origin" || !web_origin(&principal.origin) {
            return Err(err(
                ErrorCode::InvalidArgument,
                "The principal is not a web origin of this profile",
            ));
        }
        let provider = &self.provider;
        self.sessions.retain(|_, s| provider.has_session(s));
        if self.sessions.len() >= MAX_DELEGATED_SESSIONS {
            return Err(err(ErrorCode::RateLimited, "Too many delegated sessions"));
        }
        let delegate_id = Id::random("dg");
        let (client_id, session_id) = provider
            .open_delegated(pairing, &delegate_id, &principal.origin, principal.private)
            .ok_or_else(|| err(ErrorCode::Unauthenticated, "The pairing ended"))?;
        self.sessions.insert(delegate_id.clone(), session_id.clone());
        Ok(json!({"delegate_id": delegate_id, "client_id": client_id, "session_id": session_id}))
    }

    /// `remote.delegated`: the delegated session, the inner method and its parameters.
    pub fn request(&mut self, request: Value) -> Result<(Id, Id, String, Value), PwcError> {
        let p: DelegatedParams = params(request)?;
        let session_id = self.session(&p.delegate_id)?;
        if p.method.starts_with("local.") || p.method.starts_with("remote.") {
            return Err(err(
                ErrorCode::InvalidArgument,
                "A transport method cannot be delegated",
            ));
        }
        Ok((p.delegate_id, session_id, p.method, Value::Object(p.params)))
    }

    /// `remote.closeDelegate`.
    pub fn close(&mut self, request: Value) -> Result<Value, PwcError> {
        let CloseParams { delegate_id } = params(request)?;
        let session_id = self.session(&delegate_id)?;
        self.sessions.remove(&delegate_id);
        self.provider.close_delegated(&session_id);
        Ok(json!({"closed": true}))
    }

    /// The session of an open `delegate_id`.
    fn session(&mut self, delegate_id: &Id) -> Result<Id, PwcError> {
        match self.sessions.get(delegate_id) {
            Some(s) if self.provider.has_session(s) => Ok(s.clone()),
            _ => {
                self.sessions.remove(delegate_id);
                Err(err(ErrorCode::Unauthenticated, "The delegated session ended"))
            }
        }
    }
}

impl Drop for Delegates {
    fn drop(&mut self) {
        for s in self.sessions.values() {
            self.provider.close_delegated(s);
        }
    }
}

#[cfg(test)]
mod tests {
    use super::web_origin;

    #[test]
    fn web_origins() {
        for good in [
            "https://app.example",
            "https://app.example:8443",
            "https://[2001:db8::1]",
            "https://[2001:db8::1]:443",
            "http://localhost",
            "http://localhost:3000",
            "http://127.0.0.1",
            "http://127.9.9.9:80",
            "http://[::1]:8080",
        ] {
            assert!(web_origin(good), "{good}");
        }
        for bad in [
            "",
            "null",
            "https://",
            "https://app.example/",
            "https://app.example/x",
            "https://app.example?x",
            "https://app.example#x",
            "https://app.example:",
            "https://app.example:123456",
            "https://user@app.example",
            "https://app example",
            "https://a:b:443",
            "https://[2001:db8:1:2]",
            "HTTPS://app.example",
            "http://app.example",
            "http://128.0.0.1",
            "http://localhost.example",
            "http://[::2]",
            "file:///index.html",
            "chrome-extension://abcdefghijklmnop",
        ] {
            assert!(!web_origin(bad), "{bad}");
        }
        assert!(!web_origin(&format!("https://{}.example", "a".repeat(250))));
    }
}
