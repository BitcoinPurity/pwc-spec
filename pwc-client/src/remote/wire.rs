//! Authenticated plaintext and multipart messages (REMOTE §5).
use std::collections::{BTreeMap, HashMap, VecDeque};
use std::time::Duration;

use base64::{engine::general_purpose::STANDARD, Engine};
use nostr::event::{Event, EventId, Kind};
use nostr::key::{Keys, PublicKey};
use nostr::nips::nip44;
use nostr::types::Timestamp;
use serde::Deserialize;
use serde_json::{json, Value};
use tokio::time::Instant;

use crate::local::{hex, random};

const WHOLE: usize = 8192;
const SLICE: usize = 6000;
const LIMIT: usize = 16_777_216;
// Also bound metadata from sparse messages with single-byte slices.
const MAX_PARTIAL_MESSAGES: usize = 128;
const MAX_HELD_SLICES: usize = 65_536;
const PART_TTL: Duration = Duration::from_secs(120);
const REPLAY_TTL: Duration = Duration::from_secs(600);

pub(super) fn plaintexts(message: Vec<u8>) -> Vec<Vec<u8>> {
    if message.len() <= WHOLE {
        return vec![message];
    }
    let id = hex(&random::<16>());
    let count = message.len().div_ceil(SLICE);
    message
        .chunks(SLICE)
        .enumerate()
        .map(|(index, bytes)| {
            serde_json::to_vec(&json!({"pwc_part": {
                "message_id":id, "index":index, "count":count, "data":STANDARD.encode(bytes)
            }}))
            .unwrap()
        })
        .collect()
}

#[derive(Deserialize)]
#[serde(deny_unknown_fields)]
struct Part {
    message_id: String,
    index: u32,
    count: u32,
    data: String,
}

struct Partial {
    started: Instant,
    count: u32,
    bytes: usize,
    slices: BTreeMap<u32, Vec<u8>>,
}

#[derive(Default)]
pub(super) struct Inbox {
    ids: std::collections::HashSet<EventId>,
    accepted: VecDeque<(Instant, EventId)>,
    parts: HashMap<(PublicKey, String), Partial>,
    held: usize,
    slices: usize,
}

impl Inbox {
    /// Absolute expiry times preserve duplicate suppression through a restart.
    pub(super) fn snapshot(&self) -> Vec<(u64, EventId)> {
        let now = Instant::now();
        let wall = Timestamp::now().as_secs();
        self.accepted
            .iter()
            .filter_map(|(at, id)| {
                let age = now.duration_since(*at);
                (age < REPLAY_TTL).then(|| (wall + REPLAY_TTL.as_secs() - age.as_secs(), *id))
            })
            .collect()
    }

    pub(super) fn restore(seen: &[(u64, EventId)]) -> Self {
        let mut inbox = Self::default();
        let now = Instant::now();
        let wall = Timestamp::now().as_secs();
        for &(until, id) in seen {
            if until > wall {
                let left = Duration::from_secs(until - wall).min(REPLAY_TTL);
                let at = now.checked_sub(REPLAY_TTL - left).unwrap_or(now);
                inbox.accepted.push_back((at, id));
                inbox.ids.insert(id);
            }
        }
        inbox
    }

    pub(super) fn expire(&mut self, now: Instant) {
        self.parts.retain(|_, p| {
            if now - p.started >= PART_TTL {
                self.held -= p.bytes;
                self.slices -= p.slices.len();
                return false;
            }
            true
        });
        while self.accepted.front().is_some_and(|(t, _)| now - *t >= REPLAY_TTL) {
            self.ids.remove(&self.accepted.pop_front().unwrap().1);
        }
    }

    pub(super) fn accept(&mut self, keys: &Keys, peer: Option<PublicKey>, e: &Event) -> Option<Value> {
        let now = Instant::now();
        self.expire(now);
        if peer.is_some_and(|key| key != e.pubkey)
            || e.kind != Kind::Custom(pwc_relay::KIND)
            || e.tags.len() != 1
            || e.tags.iter().next()?.as_slice() != ["p", &keys.public_key().to_hex()]
            || Timestamp::now().as_secs().abs_diff(e.created_at.as_secs()) > 300
            || self.ids.contains(&e.id)
            || e.verify().is_err()
        {
            return None;
        }
        let plain = nip44::decrypt_to_bytes(keys.secret_key(), &e.pubkey, &e.content).ok()?;
        self.ids.insert(e.id);
        self.accepted.push_back((now, e.id));
        let v: Value = serde_json::from_slice(&plain).ok()?;
        if let Some(part) = v.get("pwc_part") {
            if v.as_object()?.len() != 1 {
                return None;
            }
            let part = serde_json::from_value(part.clone()).ok()?;
            self.add(e.pubkey, part, now)
        } else {
            (plain.len() <= WHOLE).then_some(v)
        }
    }

    fn add(&mut self, sender: PublicKey, p: Part, now: Instant) -> Option<Value> {
        if p.message_id.len() != 32
            || !p
                .message_id
                .bytes()
                .all(|b| b.is_ascii_digit() || (b'a'..=b'f').contains(&b))
            || p.count < 2
            || p.index >= p.count
            || p.count as usize > LIMIT
            || p.data.len() > 8000
        {
            return None;
        }
        let data = STANDARD.decode(p.data).ok()?;
        if data.is_empty() || data.len() > SLICE {
            return None;
        }
        let key = (sender, p.message_id);
        if self
            .parts
            .get(&key)
            .is_some_and(|m| m.count != p.count || m.slices.contains_key(&p.index))
        {
            return None;
        }
        if self.parts.len() >= MAX_PARTIAL_MESSAGES && !self.parts.contains_key(&key) {
            return None;
        }
        if self.held + data.len() > LIMIT || self.slices >= MAX_HELD_SLICES {
            if let Some(m) = self.parts.remove(&key) {
                self.held -= m.bytes;
                self.slices -= m.slices.len();
            }
            return None;
        }
        let m = self.parts.entry(key.clone()).or_insert_with(|| Partial {
            started: now,
            count: p.count,
            bytes: 0,
            slices: BTreeMap::new(),
        });
        self.held += data.len();
        self.slices += 1;
        m.bytes += data.len();
        m.slices.insert(p.index, data);
        if m.slices.len() != m.count as usize {
            return None;
        }
        let m = self.parts.remove(&key)?;
        self.held -= m.bytes;
        self.slices -= m.slices.len();
        let mut bytes = Vec::with_capacity(m.bytes);
        for slice in m.slices.into_values() {
            bytes.extend(slice);
        }
        serde_json::from_slice(&bytes).ok()
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use nostr::event::{EventBuilder, FinalizeEvent, Tag};

    fn signed(from: &Keys, to: PublicKey, t: u64, bytes: &[u8]) -> Event {
        let payload = nip44::encrypt(from.secret_key(), &to, bytes, nip44::Version::V2).unwrap();
        EventBuilder::new(Kind::Custom(pwc_relay::KIND), payload)
            .tag(Tag::public_key(to))
            .custom_created_at(Timestamp::from(t))
            .finalize(from)
            .unwrap()
    }

    #[test]
    fn authenticated_parts_out_of_order_duplicates_and_stale_events() {
        let (client, peer) = (Keys::generate(), Keys::generate());
        let (own, pin) = (client.public_key(), Some(peer.public_key()));
        let value = json!({"result":"界".repeat(6666)});
        let mut parts = plaintexts(serde_json::to_vec(&value).unwrap());
        assert_eq!(parts.len(), 4);
        assert_eq!(plaintexts(vec![0; WHOLE]).len(), 1);
        let mut inbox = Inbox::default();
        let now = Timestamp::now().as_secs();
        let first = parts.pop().unwrap();
        let event = signed(&peer, own, now, &first);
        assert!(inbox.accept(&client, Some(own), &event).is_none());
        assert!(inbox
            .accept(&client, pin, &signed(&peer, own, now - 301, &first))
            .is_none());
        let mut altered = event.clone();
        altered.content.push('x');
        assert!(inbox.accept(&client, pin, &altered).is_none());
        assert_eq!(inbox.held, 0);
        assert!(inbox.accept(&client, pin, &event).is_none());
        assert!(inbox.held > 0);
        let mut completed = None;
        for plain in parts.into_iter().rev() {
            completed = inbox.accept(&client, pin, &signed(&peer, own, now, &plain));
        }
        assert_eq!(completed, Some(value));
        assert!(inbox.accept(&client, pin, &event).is_none());
        assert_eq!(inbox.held, 0);
    }

    #[test]
    fn partial_message_count_timeout_and_receive_limit() {
        let key = Keys::generate().public_key();
        let part = |index, count| Part {
            message_id: "00".repeat(16),
            index,
            count,
            data: STANDARD.encode(b"1"),
        };
        let mut inbox = Inbox::default();
        let now = Instant::now();
        inbox.add(key, part(0, 2), now);
        inbox.add(key, part(1, 3), now);
        assert_eq!(inbox.held, 1);
        inbox.expire(now + PART_TTL);
        assert_eq!(inbox.held, 0);
        assert!(inbox.add(key, part(1, 2), now + PART_TTL).is_none());
        inbox.held = LIMIT;
        assert!(inbox.add(key, part(0, 2), now + PART_TTL).is_none());
        assert!(inbox.parts.is_empty());
    }
}
