//! Reading C arguments and building C views of Rust values.

use std::any::Any;
use std::ffi::{c_char, CStr, CString};
use std::str::FromStr;

use pwc_provider::types::Timestamp;
use serde::de::DeserializeOwned;
use serde_json::Value;

use crate::ffi::*;
use crate::{Error, Result};

pub fn invalid(what: impl std::fmt::Display) -> Error {
    Error::Invalid(what.to_string())
}

/// A C string of `s`; a NUL inside it, possible only in free text such as a message, becomes U+FFFD.
pub fn cstring(s: &str) -> CString {
    CString::new(s.replace('\0', "\u{fffd}")).expect("no NUL left")
}

// ---------------------------------------------------------------------------------------------------------
// C to Rust

pub unsafe fn ref_arg<'a, T>(p: *const T, name: &str) -> Result<&'a T> {
    p.as_ref().ok_or_else(|| invalid(format!("{name} is NULL")))
}

pub unsafe fn out_arg<'a, T>(p: *mut T, name: &str) -> Result<&'a mut T> {
    p.as_mut().ok_or_else(|| invalid(format!("{name} is NULL")))
}

pub unsafe fn str_arg<'a>(p: *const c_char, name: &str) -> Result<&'a str> {
    if p.is_null() {
        return Err(invalid(format!("{name} is NULL")));
    }
    CStr::from_ptr(p)
        .to_str()
        .map_err(|_| invalid(format!("{name} is not UTF-8")))
}

pub unsafe fn opt_str_arg<'a>(p: *const c_char, name: &str) -> Result<Option<&'a str>> {
    if p.is_null() {
        return Ok(None);
    }
    str_arg(p, name).map(Some)
}

pub unsafe fn slice_arg<'a, T>(p: *const T, len: usize, name: &str) -> Result<&'a [T]> {
    if len == 0 {
        return Ok(&[]);
    }
    if p.is_null() {
        return Err(invalid(format!("{name} is NULL")));
    }
    Ok(std::slice::from_raw_parts(p, len))
}

pub unsafe fn strings_arg(s: pwc_strings, name: &str) -> Result<Vec<String>> {
    slice_arg(s.items, s.len, name)?
        .iter()
        .map(|p| str_arg(*p, name).map(String::from))
        .collect()
}

pub unsafe fn bytes_arg<'a>(b: pwc_bytes, name: &str) -> Result<&'a [u8]> {
    slice_arg(b.data, b.len, name)
}

pub unsafe fn text_arg<'a>(s: pwc_str, name: &str) -> Result<&'a str> {
    std::str::from_utf8(slice_arg(s.data.cast::<u8>(), s.len, name)?)
        .map_err(|_| invalid(format!("{name} is not UTF-8")))
}

pub unsafe fn u32s_arg(s: pwc_u32s, name: &str) -> Result<Vec<u32>> {
    slice_arg(s.items, s.len, name).map(<[u32]>::to_vec)
}

/// A value of a validated string type of `pwc_provider::types`.
pub fn parse<T: DeserializeOwned>(s: &str) -> Result<T> {
    serde_json::from_value(Value::String(s.to_string())).map_err(|e| invalid(format!("{s:?}: {e}")))
}

pub fn parse_all<T: DeserializeOwned>(items: &[String]) -> Result<Vec<T>> {
    items.iter().map(|s| parse(s)).collect()
}

pub fn txid(s: &str) -> Result<bitcoin::Txid> {
    bitcoin::Txid::from_str(s).map_err(|e| invalid(format!("{s:?}: {e}")))
}

pub unsafe fn txid_arg(p: *const c_char, name: &str) -> Result<bitcoin::Txid> {
    txid(str_arg(p, name)?)
}

pub unsafe fn outpoint_arg(o: &pwc_outpoint) -> Result<bitcoin::OutPoint> {
    Ok(bitcoin::OutPoint {
        txid: txid_arg(o.txid, "txid")?,
        vout: o.vout,
    })
}

pub unsafe fn outpoints_arg(o: pwc_outpoints, name: &str) -> Result<Vec<bitcoin::OutPoint>> {
    slice_arg(o.items, o.len, name)?
        .iter()
        .map(|o| outpoint_arg(o))
        .collect()
}

pub fn timestamp(ms: i64) -> Result<Timestamp> {
    time::OffsetDateTime::from_unix_timestamp_nanos(ms as i128 * 1_000_000)
        .map(Timestamp)
        .map_err(invalid)
}

pub fn opt_timestamp(has: bool, ms: i64) -> Result<Option<Timestamp>> {
    has.then(|| timestamp(ms)).transpose()
}

pub fn millis(t: Timestamp) -> i64 {
    (t.0.unix_timestamp_nanos() / 1_000_000) as i64
}

/// The element of `values` at the C enumeration value `v`.
pub fn enum_arg<T: Copy>(v: i32, values: &[T], name: &str) -> Result<T> {
    usize::try_from(v)
        .ok()
        .and_then(|i| values.get(i).copied())
        .ok_or_else(|| invalid(format!("{name} {v} is not a known value")))
}

/// The C enumeration value of `v` in `values`.
pub fn enum_value<T: PartialEq>(v: &T, values: &[T]) -> i32 {
    values.iter().position(|x| x == v).expect("a known value") as i32
}

// ---------------------------------------------------------------------------------------------------------
// Rust to C

/// Owns what the C views built from Rust values point to, until it is dropped.
#[derive(Default)]
pub struct Arena(Vec<Box<dyn Any>>);

impl Arena {
    pub fn str(&mut self, s: &str) -> *const c_char {
        let c = cstring(s);
        let p = c.as_ptr();
        self.0.push(Box::new(c));
        p
    }

    pub fn opt_str(&mut self, s: Option<&str>) -> *const c_char {
        s.map_or(std::ptr::null(), |s| self.str(s))
    }

    /// The items of `v`, which stay where they are when the arena grows.
    pub fn vec<T: 'static>(&mut self, v: Vec<T>) -> (*const T, usize) {
        let (p, n) = (v.as_ptr(), v.len());
        self.0.push(Box::new(v));
        (p, n)
    }

    pub fn keep<T: 'static>(&mut self, v: T) -> *const T {
        let b = Box::new(v);
        let p: *const T = &*b;
        self.0.push(b);
        p
    }

    pub fn strs<S: AsRef<str>>(&mut self, items: &[S]) -> pwc_strings {
        let ptrs: Vec<*const c_char> = items.iter().map(|s| self.str(s.as_ref())).collect();
        let (items, len) = self.vec(ptrs);
        pwc_strings { items, len }
    }

    pub fn bytes(&mut self, b: Vec<u8>) -> pwc_bytes {
        let (data, len) = self.vec(b);
        pwc_bytes { data, len }
    }

    pub fn u32s(&mut self, v: Vec<u32>) -> pwc_u32s {
        let (items, len) = self.vec(v);
        pwc_u32s { items, len }
    }

    pub fn outpoints<'a>(&mut self, items: impl IntoIterator<Item = &'a bitcoin::OutPoint>) -> pwc_outpoints {
        let v: Vec<pwc_outpoint> = items
            .into_iter()
            .map(|o| pwc_outpoint {
                txid: self.str(&o.txid.to_string()),
                vout: o.vout,
            })
            .collect();
        let (items, len) = self.vec(v);
        pwc_outpoints { items, len }
    }
}

/// Writes a txid and its NUL into a buffer of `PWC_TXID_SIZE` bytes.
pub unsafe fn write_txid(out: *mut c_char, txid: &bitcoin::Txid) -> Result<()> {
    if out.is_null() {
        return Err(invalid("txid is NULL"));
    }
    let s = txid.to_string();
    std::ptr::copy_nonoverlapping(s.as_ptr().cast::<c_char>(), out, s.len());
    *out.add(s.len()) = 0;
    Ok(())
}
