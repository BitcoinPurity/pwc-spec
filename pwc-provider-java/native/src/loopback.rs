//! Native methods of `LoopbackRelay`.

use jni::objects::JClass;
use jni::sys::{jint, jlong, jstring};
use jni::JNIEnv;
use pwc_loopback_relay::{LoopbackConfig, LoopbackRelay};

use crate::convert::*;
use crate::native;
use crate::provider::into_ptr;

#[no_mangle]
pub extern "system" fn Java_org_bitcoinpurity_pwc_provider_Native_loopbackStart<'l>(
    mut env: JNIEnv<'l>,
    _: JClass<'l>,
    port: jint,
) -> jlong {
    native(&mut env, 0, |_| {
        let port = u16::try_from(port).map_err(|_| invalid(format!("port {port} is not 0 to 65535")))?;
        let config = LoopbackConfig {
            port,
            ..LoopbackConfig::default()
        };
        let relay = crate::runtime()
            .block_on(LoopbackRelay::start(config))
            .map_err(|e| Error::Kind {
                class: "org/bitcoinpurity/pwc/provider/EndpointException",
                kind: "IO",
                message: format!("cannot start the loopback relay on port {port}: {e}"),
                path: Some(String::new()),
            })?;
        Ok(into_ptr(relay))
    })
}

#[no_mangle]
pub extern "system" fn Java_org_bitcoinpurity_pwc_provider_Native_loopbackUrl<'l>(
    mut env: JNIEnv<'l>,
    _: JClass<'l>,
    r: jlong,
) -> jstring {
    native(&mut env, std::ptr::null_mut(), |env| {
        // SAFETY: called by the LoopbackRelay constructor with the live handle.
        let relay = unsafe { crate::provider::get::<LoopbackRelay>(r) };
        Ok(string(env, relay.url())?.into_raw())
    })
}

/// Stops the relay; returns once its connections are closed.
#[no_mangle]
pub extern "system" fn Java_org_bitcoinpurity_pwc_provider_Native_loopbackClose<'l>(
    mut env: JNIEnv<'l>,
    _: JClass<'l>,
    r: jlong,
) {
    native(&mut env, (), |_| {
        // SAFETY: called once by the Java handle's cleaner.
        let relay = unsafe { Box::from_raw(r as *mut LoopbackRelay) };
        crate::runtime().block_on(relay.close());
        Ok(())
    })
}
