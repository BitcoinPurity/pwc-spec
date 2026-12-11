//! Values between JavaScript and the Rust library: numbers, times, identifiers and wire names, checked with the
//! messages of the Node.js binding.

use std::str::FromStr;
use std::time::{Duration, SystemTime, UNIX_EPOCH};

use pwc_provider::types::{Timestamp, MAX_SAFE_INTEGER};
use serde::de::DeserializeOwned;
use serde::Serialize;
use serde_json::Value;

use crate::error::{invalid, Result};

/// A value of a semantic type of the Rust library, checked as when it is parsed from JSON.
pub fn parse<T: DeserializeOwned>(s: String) -> Result<T> {
    serde_json::from_value(Value::String(s.clone())).map_err(|e| invalid(format!("{s:?}: {e}")))
}

pub fn parse_all<T: DeserializeOwned>(items: Vec<String>) -> Result<Vec<T>> {
    items.into_iter().map(parse).collect()
}

/// The wire name of an enumeration value.
pub fn name<T: Serialize>(v: &T) -> String {
    serde_json::to_value(v)
        .ok()
        .and_then(|v| v.as_str().map(String::from))
        .unwrap_or_default()
}

pub fn static_str(name: &str, values: &[&'static str]) -> Result<&'static str> {
    values
        .iter()
        .find(|v| **v == name)
        .copied()
        .ok_or_else(|| invalid(format!("unexpected value {name:?}")))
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

pub fn opt_u32(v: Option<f64>, what: &str) -> Result<Option<u32>> {
    v.map(|v| u32_of(v, what)).transpose()
}

pub fn int(v: f64, what: &str) -> Result<i64> {
    if v.fract() == 0.0 && v.abs() <= MAX_SAFE_INTEGER as f64 {
        Ok(v as i64)
    } else {
        Err(invalid(format!("{what} is not a safe integer: {v}")))
    }
}

pub fn txid(s: &str) -> Result<bitcoin::Txid> {
    bitcoin::Txid::from_str(s).map_err(|e| invalid(format!("{s:?}: {e}")))
}

/// A `Timestamp` as a `Date`.
pub fn time(t: Timestamp) -> SystemTime {
    t.0.into()
}

/// A `Date` as a `Timestamp`, of a year from 0 to 9999 as in the Rust library.
pub fn from_time(t: SystemTime) -> Result<Timestamp> {
    let nanos = match t.duration_since(UNIX_EPOCH) {
        Ok(d) => d.as_nanos() as i128,
        Err(e) => -(e.duration().as_nanos() as i128),
    };
    time::OffsetDateTime::from_unix_timestamp_nanos(nanos)
        .ok()
        .filter(|t| (0..=9999).contains(&t.year()))
        .map(Timestamp)
        .ok_or_else(|| invalid(format!("invalid Date {}", nanos / 1_000_000)))
}

pub fn ms(d: Duration) -> f64 {
    d.as_millis() as f64
}

pub fn millis(v: f64, what: &str) -> Result<Duration> {
    Ok(Duration::from_millis(uint(v, what)?))
}
