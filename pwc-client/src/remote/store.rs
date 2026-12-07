//! One authenticated, encrypted pairing per private directory.
use std::fs::{self, File};
use std::io::{self, Read, Write};
use std::os::unix::fs::{DirBuilderExt, MetadataExt, OpenOptionsExt};
use std::path::PathBuf;
use std::sync::Arc;

use ring::aead::{Aad, LessSafeKey, Nonce, UnboundKey, AES_256_GCM};
use rustix::fs::{openat, renameat, unlinkat, AtFlags, Mode, OFlags};
use serde::{Deserialize, Serialize};
use zeroize::Zeroizing;

use super::{Paired, Session};
use crate::{local::random, Client, Error};
use nostr::event::EventId;
use nostr::key::{Keys, PublicKey, SecretKey};

const RECORD: &str = "pairing";
const TEMP: &str = "pairing.tmp";
const FORMAT: &[u8] = b"PWC-REMOTE store v1";
const MAX_RECORD: usize = 32 * 1024 * 1024;

/// Use a separate directory inside the application's private data directory for each pairing.
/// Supply a random 32-byte wrapping key kept in the application's OS keychain on each launch.
#[cfg_attr(feature = "uniffi", derive(uniffi::Object))]
pub struct RemotePairingStore {
    directory: PathBuf,
    key: Arc<LessSafeKey>,
}

impl RemotePairingStore {
    pub fn new(directory: impl Into<PathBuf>, wrapping_key: &[u8; 32]) -> Self {
        Self {
            directory: directory.into(),
            key: Arc::new(LessSafeKey::new(
                UnboundKey::new(&AES_256_GCM, wrapping_key).expect("AES-256 key length"),
            )),
        }
    }

    fn lock(&self, create: bool) -> Result<Slot, Error> {
        if create {
            match fs::DirBuilder::new().mode(0o700).create(&self.directory) {
                Ok(()) => {}
                Err(e) if e.kind() == io::ErrorKind::AlreadyExists => {}
                Err(e) => return Err(e.into()),
            }
        }
        let dir = File::options()
            .read(true)
            .custom_flags(libc::O_DIRECTORY | libc::O_NOFOLLOW)
            .open(&self.directory)
            .map_err(missing)?;
        verify_private(&dir, true)?;
        dir.try_lock()
            .map_err(|e| Error::Io(format!("lock pairing directory: {e}")))?;
        let slot = Slot {
            dir,
            key: self.key.clone(),
        };
        // A crash before rename leaves the old record authoritative.
        slot.remove(TEMP)?;
        Ok(slot)
    }

    pub(super) fn create(&self, record: Record) -> Result<Binding, Error> {
        let slot = self.lock(true)?;
        match slot.open_record() {
            Err(Error::NotPaired) => {}
            Ok(_) => return Err(Error::Io("pairing directory already contains a pairing".into())),
            Err(e) => return Err(e),
        }
        let binding = Binding { slot, record };
        binding.save()?;
        Ok(binding)
    }

    /// Reopen the subscription and verify both session identifiers with the pinned wallet.
    /// A failed connection leaves the saved pairing available for another attempt.
    pub async fn restore(&self) -> Result<Client, Error> {
        let slot = self.lock(false)?;
        let record = slot.load()?;
        let secret = SecretKey::from_slice(&record.transport_key[..]).map_err(|_| invalid())?;
        let keys = Keys::new(secret);
        let peer = PublicKey::from_hex(&record.provider_key).map_err(|_| invalid())?;
        peer.xonly().map_err(|_| invalid())?;
        record.paired.validate().ok_or_else(invalid)?;
        let mut listen = super::relays(&record.client_relays)?;
        if let Some(candidate) = &record.pending_relays {
            for url in super::relays(candidate)? {
                if !listen.contains(&url) {
                    listen.push(url);
                }
            }
        }
        let paired = record.paired.clone();
        let inbox = super::wire::Inbox::restore(&record.seen);
        let session = Session::listen(keys, listen).await?;
        let client = session.connect(peer, paired, inbox, Some(Binding { slot, record }));
        let info = client.get_session_info().await?;
        if info.session_id != client.session_id() || info.client_id != client.client_id() {
            return Err(Error::ProviderAuthFailed);
        }
        Ok(client)
    }

    /// Delete local credentials without contacting the wallet (e.g. after wallet-side revocation).
    /// Close any active client using this directory first.
    pub fn forget(&self) -> Result<(), Error> {
        match self.lock(false) {
            Ok(slot) => slot.delete(),
            Err(Error::NotPaired) => Ok(()),
            Err(e) => Err(e),
        }
    }
}

fn invalid() -> Error {
    Error::Io("invalid or unauthenticated REMOTE pairing record".into())
}

fn missing(e: io::Error) -> Error {
    if e.kind() == io::ErrorKind::NotFound {
        Error::NotPaired
    } else {
        e.into()
    }
}

fn verify_private(file: &File, directory: bool) -> Result<(), Error> {
    let m = file.metadata()?;
    // SAFETY: geteuid has no arguments or preconditions.
    if m.uid() != unsafe { libc::geteuid() }
        || m.mode() & 0o077 != 0
        || !(if directory {
            m.is_dir()
        } else {
            m.is_file() && m.nlink() == 1
        })
    {
        return Err(Error::Io("unsafe REMOTE pairing store permissions or file type".into()));
    }
    Ok(())
}

struct Slot {
    // All operations use this locked directory descriptor, including atomic replacement.
    dir: File,
    key: Arc<LessSafeKey>,
}

impl Slot {
    fn open_record(&self) -> Result<File, Error> {
        let file = File::from(
            openat(
                &self.dir,
                RECORD,
                OFlags::RDONLY | OFlags::NONBLOCK | OFlags::NOFOLLOW | OFlags::CLOEXEC,
                Mode::empty(),
            )
            .map_err(|e| missing(e.into()))?,
        );
        verify_private(&file, false)?;
        Ok(file)
    }

    fn load(&self) -> Result<Record, Error> {
        let mut bytes = Zeroizing::new(Vec::new());
        self.open_record()?
            .take(MAX_RECORD as u64 + 1)
            .read_to_end(&mut bytes)?;
        if bytes.len() > MAX_RECORD || !bytes.starts_with(FORMAT) || bytes.len() < FORMAT.len() + 12 {
            return Err(invalid());
        }
        let (prefix, ciphertext) = bytes.split_at_mut(FORMAT.len() + 12);
        let nonce = Nonce::try_assume_unique_for_key(&prefix[FORMAT.len()..]).map_err(|_| invalid())?;
        let plain = self
            .key
            .open_in_place(nonce, Aad::from(FORMAT), ciphertext)
            .map_err(|_| invalid())?;
        serde_json::from_slice(plain).map_err(|_| invalid())
    }

    fn remove(&self, name: &str) -> Result<(), Error> {
        match unlinkat(&self.dir, name, AtFlags::empty()) {
            Ok(()) | Err(rustix::io::Errno::NOENT) => Ok(()),
            Err(e) => Err(io::Error::from(e).into()),
        }
    }

    fn delete(&self) -> Result<(), Error> {
        self.remove(TEMP)?;
        self.remove(RECORD)?;
        self.dir.sync_all()?;
        Ok(())
    }

    fn write(&self, record: &Record) -> Result<(), Error> {
        let mut bytes = Zeroizing::new(serde_json::to_vec(record).map_err(|_| invalid())?);
        if FORMAT.len() + 12 + bytes.len() + AES_256_GCM.tag_len() > MAX_RECORD {
            return Err(invalid());
        }
        let nonce = random::<12>();
        let tag = self
            .key
            .seal_in_place_separate_tag(Nonce::assume_unique_for_key(nonce), Aad::from(FORMAT), &mut bytes)
            .map_err(|_| invalid())?;
        let mut file = File::from(
            openat(
                &self.dir,
                TEMP,
                OFlags::WRONLY | OFlags::CREATE | OFlags::EXCL | OFlags::NOFOLLOW | OFlags::CLOEXEC,
                Mode::RUSR | Mode::WUSR,
            )
            .map_err(io::Error::from)?,
        );
        let result = (|| -> io::Result<()> {
            file.write_all(FORMAT)?;
            file.write_all(&nonce)?;
            file.write_all(&bytes)?;
            file.write_all(tag.as_ref())?;
            file.sync_all()?;
            renameat(&self.dir, TEMP, &self.dir, RECORD)?;
            self.dir.sync_all()
        })();
        if result.is_err() {
            self.remove(TEMP)?;
        }
        result.map_err(Into::into)
    }
}

#[derive(Serialize, Deserialize)]
pub(super) struct Record {
    pub transport_key: Zeroizing<[u8; 32]>,
    pub provider_key: String,
    pub paired: Paired,
    pub client_relays: Vec<String>,
    pub pending_relays: Option<Vec<String>>,
    pub seen: Vec<(u64, EventId)>,
}

pub(super) struct Binding {
    slot: Slot,
    pub record: Record,
}

impl Binding {
    pub fn save(&self) -> Result<(), Error> {
        self.slot.write(&self.record)
    }
    pub fn delete(&self) -> Result<(), Error> {
        self.slot.delete()
    }
}
