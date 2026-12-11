//! The loopback relay.

#![allow(non_camel_case_types)]

use std::ffi::{c_char, CString};

use ::pwc_loopback_relay::{LoopbackConfig, LoopbackRelay};

use crate::convert::*;
use crate::ffi::*;
use crate::{call, call_void, Error};

pub struct pwc_loopback_relay {
    relay: LoopbackRelay,
    url: CString,
}

#[no_mangle]
pub unsafe extern "C" fn pwc_loopback_relay_start(port: u16, out: *mut *mut pwc_loopback_relay) -> pwc_status {
    call(|| {
        let out = out_arg(out, "out")?;
        let config = LoopbackConfig {
            port,
            ..LoopbackConfig::default()
        };
        let relay = crate::runtime()
            .block_on(LoopbackRelay::start(config))
            .map_err(|e| Error::Endpoint {
                kind: 4,
                message: format!("cannot start the loopback relay on port {port}: {e}"),
                path: String::new(),
            })?;
        let url = cstring(relay.url());
        *out = Box::into_raw(Box::new(pwc_loopback_relay { relay, url }));
        Ok(())
    })
}

#[no_mangle]
pub unsafe extern "C" fn pwc_loopback_relay_url(relay: *const pwc_loopback_relay) -> *const c_char {
    relay.as_ref().map_or(std::ptr::null(), |r| r.url.as_ptr())
}

#[no_mangle]
pub unsafe extern "C" fn pwc_loopback_relay_close(relay: *mut pwc_loopback_relay) {
    if !relay.is_null() {
        call_void(|| {
            let r = *Box::from_raw(relay);
            crate::runtime().block_on(r.relay.close());
        })
    }
}
