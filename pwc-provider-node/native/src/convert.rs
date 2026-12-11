//! Values between JavaScript and the Rust library: numbers, times, identifiers, and the errors the TypeScript
//! layer turns into its error classes.

use std::str::FromStr;

use napi::bindgen_prelude::{FromNapiValue, ToNapiValue, TypeName, ValidateNapiValue};
use napi::{sys, Status, ValueType};
use pwc_provider::error::PwcError;
use pwc_provider::types::{Timestamp, MAX_SAFE_INTEGER};
use serde::de::DeserializeOwned;
use serde::Serialize;
use serde_json::{json, Value};

pub type Result<T> = napi::Result<T>;

/// The prefix of a native error message that carries a JSON description for the TypeScript layer.
const MARKER: &str = "pwc-native:";

fn described(description: Value) -> napi::Error {
    napi::Error::new(Status::GenericFailure, format!("{MARKER}{description}"))
}

/// An invalid argument or value: a `TypeError`.
pub fn invalid(message: impl std::fmt::Display) -> napi::Error {
    described(json!({ "type": "invalid", "message": message.to_string() }))
}

/// A Provider, server or backend that was closed.
pub fn closed() -> napi::Error {
    described(json!({ "type": "closed", "message": "closed" }))
}

pub fn pwc(e: PwcError) -> napi::Error {
    described(json!({
        "type": "pwc",
        "code": e.code,
        "message": e.message,
        "details": e.details,
        "retryable": e.retryable,
    }))
}

/// An error with a kind: `endpoint`, `remote` or `state`, as the Java SDK's exceptions.
pub fn kinded(class: &str, kind: &str, message: impl std::fmt::Display, path: Option<String>) -> napi::Error {
    described(json!({ "type": class, "kind": kind, "message": message.to_string(), "path": path }))
}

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

/// A `Timestamp` as a JavaScript `Date`, with millisecond precision as in the Rust library.
pub struct Time(pub Timestamp);

impl TypeName for Time {
    fn type_name() -> &'static str {
        "Date"
    }

    fn value_type() -> ValueType {
        ValueType::Object
    }
}

impl ValidateNapiValue for Time {}

impl ToNapiValue for Time {
    unsafe fn to_napi_value(env: sys::napi_env, val: Time) -> Result<sys::napi_value> {
        let millis = (val.0 .0.unix_timestamp_nanos() / 1_000_000) as f64;
        let mut out = std::ptr::null_mut();
        napi::check_status!(unsafe { sys::napi_create_date(env, millis, &mut out) })?;
        Ok(out)
    }
}

impl FromNapiValue for Time {
    unsafe fn from_napi_value(env: sys::napi_env, value: sys::napi_value) -> Result<Time> {
        let mut millis = 0.0;
        let status = unsafe { sys::napi_get_date_value(env, value, &mut millis) };
        if status != sys::Status::napi_ok {
            return Err(invalid("a Date is expected"));
        }
        let t = time::OffsetDateTime::from_unix_timestamp_nanos(millis as i128 * 1_000_000)
            .ok()
            .filter(|t| millis.is_finite() && (0..=9999).contains(&t.year()))
            .ok_or_else(|| invalid(format!("invalid Date {millis}")))?;
        Ok(Time(Timestamp(t)))
    }
}
