use std::fmt;
use std::fs;
use std::io::Write;
use std::os::unix::fs::{DirBuilderExt, OpenOptionsExt};
use std::path::PathBuf;

use serde::de::DeserializeOwned;
use serde::{Deserialize, Serialize};

use crate::error::Error;
use crate::local::valid_provider_id;
use crate::types::LocalProvider;

/// What a Client keeps after pairing (LOCAL §5.3). `client_secret` is 64 hexadecimal characters; never log it,
/// pass it on a command line or put it in an environment variable (LOCAL §7).
#[derive(Clone, PartialEq, Eq, Serialize, Deserialize)]
#[cfg_attr(feature = "uniffi", derive(uniffi::Record))]
pub struct Credential {
    pub provider_id: String,
    pub client_id: String,
    pub client_secret: String,
}

impl fmt::Debug for Credential {
    fn fmt(&self, f: &mut fmt::Formatter) -> fmt::Result {
        f.debug_struct("Credential")
            .field("provider_id", &self.provider_id)
            .field("client_id", &self.client_id)
            .field("client_secret", &"<redacted>")
            .finish()
    }
}

/// Where the application keeps its credentials, one per Provider. Implement it over the operating system's
/// credential store where there is one (LOCAL §7).
pub trait CredentialStore: Send + Sync {
    fn load(&self, provider_id: &str) -> Result<Option<Credential>, Error>;
    /// Replaces any credential stored for `credential.provider_id`.
    fn save(&self, credential: &Credential) -> Result<(), Error>;
    fn delete(&self, provider_id: &str) -> Result<(), Error>;
}

/// What a Client keeps after pairing over REMOTE (REMOTE §3, §4.3). `transport_key` is the Client's transport
/// private key of this pairing, 64 hexadecimal characters; never log it, and delete it when the pairing ends.
#[derive(Clone, PartialEq, Eq, Serialize, Deserialize)]
#[cfg_attr(feature = "uniffi", derive(uniffi::Record))]
pub struct RemotePairing {
    pub provider_id: String,
    pub client_id: String,
    pub session_id: String,
    pub transport_key: String,
    /// The Provider's transport public key, pinned at pairing.
    pub provider_key: String,
    /// The relays the Client listens on.
    pub relays: Vec<String>,
    /// The relays the Provider listens on.
    pub provider_relays: Vec<String>,
    pub provider: LocalProvider,
    pub pwc_version: String,
    pub max_message_bytes: u64,
}

impl fmt::Debug for RemotePairing {
    fn fmt(&self, f: &mut fmt::Formatter) -> fmt::Result {
        f.debug_struct("RemotePairing")
            .field("provider_id", &self.provider_id)
            .field("client_id", &self.client_id)
            .field("session_id", &self.session_id)
            .field("transport_key", &"<redacted>")
            .field("provider_key", &self.provider_key)
            .field("relays", &self.relays)
            .field("provider_relays", &self.provider_relays)
            .field("provider", &self.provider)
            .field("pwc_version", &self.pwc_version)
            .field("max_message_bytes", &self.max_message_bytes)
            .finish()
    }
}

/// Where the application keeps its REMOTE pairings, one per Provider. Implement it over the operating
/// system's credential store where there is one (REMOTE §3).
pub trait RemotePairingStore: Send + Sync {
    fn load(&self, provider_id: &str) -> Result<Option<RemotePairing>, Error>;
    /// Replaces any pairing stored for `pairing.provider_id`.
    fn save(&self, pairing: &RemotePairing) -> Result<(), Error>;
    fn delete(&self, provider_id: &str) -> Result<(), Error>;
}

/// The files of a directory, one per `provider_id`, readable by the current user only.
struct PrivateFiles {
    dir: PathBuf,
    suffix: &'static str,
}

impl PrivateFiles {
    fn file(&self, provider_id: &str) -> Result<PathBuf, Error> {
        if !valid_provider_id(provider_id) {
            return Err(Error::Protocol(format!("invalid provider_id {provider_id:?}")));
        }
        Ok(self.dir.join(format!("{provider_id}{}", self.suffix)))
    }

    fn load<T: DeserializeOwned>(&self, provider_id: &str) -> Result<Option<T>, Error> {
        match fs::read(self.file(provider_id)?) {
            Ok(bytes) => serde_json::from_slice(&bytes)
                .map(Some)
                .map_err(|e| Error::Io(format!("credential file: {e}"))),
            Err(e) if e.kind() == std::io::ErrorKind::NotFound => Ok(None),
            Err(e) => Err(e.into()),
        }
    }

    fn save<T: Serialize>(&self, provider_id: &str, value: &T) -> Result<(), Error> {
        let path = self.file(provider_id)?;
        fs::DirBuilder::new().recursive(true).mode(0o700).create(&self.dir)?;
        self.delete(provider_id)?;
        let mut file = fs::OpenOptions::new()
            .write(true)
            .create_new(true)
            .mode(0o600)
            .open(path)?;
        file.write_all(&serde_json::to_vec(value).expect("a credential serializes"))?;
        Ok(())
    }

    fn delete(&self, provider_id: &str) -> Result<(), Error> {
        match fs::remove_file(self.file(provider_id)?) {
            Err(e) if e.kind() != std::io::ErrorKind::NotFound => Err(e.into()),
            _ => Ok(()),
        }
    }
}

/// Keeps each credential in `<dir>/<provider_id>.json`, readable by the current user only.
pub struct FileCredentialStore {
    files: PrivateFiles,
}

impl FileCredentialStore {
    pub fn new(dir: impl Into<PathBuf>) -> FileCredentialStore {
        let (dir, suffix) = (dir.into(), ".json");
        FileCredentialStore {
            files: PrivateFiles { dir, suffix },
        }
    }
}

impl CredentialStore for FileCredentialStore {
    fn load(&self, provider_id: &str) -> Result<Option<Credential>, Error> {
        self.files.load(provider_id)
    }

    fn save(&self, credential: &Credential) -> Result<(), Error> {
        self.files.save(&credential.provider_id, credential)
    }

    fn delete(&self, provider_id: &str) -> Result<(), Error> {
        self.files.delete(provider_id)
    }
}

/// Keeps each pairing in `<dir>/<provider_id>.remote.json`, readable by the current user only. The directory
/// may be the one of a `FileCredentialStore`.
pub struct FileRemotePairingStore {
    files: PrivateFiles,
}

impl FileRemotePairingStore {
    pub fn new(dir: impl Into<PathBuf>) -> FileRemotePairingStore {
        let (dir, suffix) = (dir.into(), ".remote.json");
        FileRemotePairingStore {
            files: PrivateFiles { dir, suffix },
        }
    }
}

impl RemotePairingStore for FileRemotePairingStore {
    fn load(&self, provider_id: &str) -> Result<Option<RemotePairing>, Error> {
        self.files.load(provider_id)
    }

    fn save(&self, pairing: &RemotePairing) -> Result<(), Error> {
        self.files.save(&pairing.provider_id, pairing)
    }

    fn delete(&self, provider_id: &str) -> Result<(), Error> {
        self.files.delete(provider_id)
    }
}
