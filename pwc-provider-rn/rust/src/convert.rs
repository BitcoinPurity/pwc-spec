//! Values between JavaScript and the Rust library: numbers, times, identifiers and wire names, checked with the
//! messages of the Node.js binding.

use std::str::FromStr;
use std::time::SystemTime;

use pwc_provider::types::{Timestamp, MAX_SAFE_INTEGER};
use serde::de::DeserializeOwned;
use serde::Serialize;
use serde_json::Value;

use crate::error::{invalid, Result};

/// A value of a semantic type of the Rust library, checked as when it is parsed from JSON.
pub fn parse<T: DeserializeOwned>(s: String) -> Result<T> {
    serde_json::from_value(Value::String(s.clone())).map_err(|e| invalid(format!("{s:?}: {e}")))
}

/// The wire name of an enumeration value.
pub fn name<T: Serialize>(v: &T) -> String {
    serde_json::to_value(v)
        .ok()
        .and_then(|v| v.as_str().map(String::from))
        .unwrap_or_default()
}

pub fn uint(v: f64, what: &str) -> Result<u64> {
    if v.fract() == 0.0 && (0.0..=MAX_SAFE_INTEGER as f64).contains(&v) {
        Ok(v as u64)
    } else {
        Err(invalid(format!("{what} is not a non-negative safe integer: {v}")))
    }
}

pub fn u32_of(v: f64, what: &str) -> Result<u32> {
    u32::try_from(uint(v, what)?).map_err(|_| invalid(format!("{what} is too large: {v}")))
}

pub fn txid(s: &str) -> Result<bitcoin::Txid> {
    bitcoin::Txid::from_str(s).map_err(|e| invalid(format!("{s:?}: {e}")))
}

/// A `Timestamp` as a `Date`.
pub fn time(t: Timestamp) -> SystemTime {
    t.0.into()
}
