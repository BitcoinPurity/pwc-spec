//! Node-API binding of `pwc-provider` for the Node.js Provider SDK. The TypeScript layer in `../src/` is the
//! public interface; this module is internal to it.

mod backend;
mod convert;
mod loopback;
mod memory;
mod prompts;
mod provider;
mod records;

use std::time::Duration;

use napi_derive::napi;
use pwc_provider::provider::{Config, Limits, RateLimit};
use pwc_provider::types::FeeRate;

use convert::*;

#[napi(object)]
pub struct JsRateLimit {
    pub max: f64,
    pub window_ms: f64,
}

#[napi(object)]
pub struct JsLimits {
    pub max_page_size: f64,
    pub max_psbt_bytes: f64,
    pub max_combine_psbts: f64,
    pub max_raw_transaction_bytes: f64,
    pub max_message_bytes: f64,
    pub max_concurrent_operations: f64,
    pub operation_retention_seconds: f64,
    pub high_fee_rate: f64,
}

#[napi(object)]
pub struct JsConfig {
    pub provider_name: String,
    pub provider_version: String,
    pub limits: JsLimits,
    pub hello_timeout_ms: f64,
    pub auth_timeout_ms: f64,
    pub pairing_timeout_ms: f64,
    pub approval_timeout_ms: f64,
    pub reservation_ttl_ms: f64,
    pub pairing_limit: JsRateLimit,
    pub auth_failure_limit: JsRateLimit,
    pub auth_failure_delay_ms: f64,
    pub prompt_limit: JsRateLimit,
    pub event_buffer: f64,
    pub delegation: bool,
}

fn ms(d: Duration) -> f64 {
    d.as_millis() as f64
}

fn rate_limit(r: RateLimit) -> JsRateLimit {
    JsRateLimit {
        max: r.max as f64,
        window_ms: ms(r.window),
    }
}

#[napi]
pub fn default_config() -> JsConfig {
    let c = Config::default();
    let l = &c.limits;
    JsConfig {
        provider_name: c.provider_name.clone(),
        provider_version: c.provider_version.clone(),
        limits: JsLimits {
            max_page_size: l.max_page_size as f64,
            max_psbt_bytes: l.max_psbt_bytes as f64,
            max_combine_psbts: l.max_combine_psbts as f64,
            max_raw_transaction_bytes: l.max_raw_transaction_bytes as f64,
            max_message_bytes: l.max_message_bytes as f64,
            max_concurrent_operations: l.max_concurrent_operations as f64,
            operation_retention_seconds: l.operation_retention_seconds as f64,
            high_fee_rate: l.high_fee_rate.0 as f64,
        },
        hello_timeout_ms: ms(c.hello_timeout),
        auth_timeout_ms: ms(c.auth_timeout),
        pairing_timeout_ms: ms(c.pairing_timeout),
        approval_timeout_ms: ms(c.approval_timeout),
        reservation_ttl_ms: ms(c.reservation_ttl),
        pairing_limit: rate_limit(c.pairing_limit),
        auth_failure_limit: rate_limit(c.auth_failure_limit),
        auth_failure_delay_ms: ms(c.auth_failure_delay),
        prompt_limit: rate_limit(c.prompt_limit),
        event_buffer: c.event_buffer as f64,
        delegation: c.delegation,
    }
}

#[napi]
pub fn default_directory() -> Option<String> {
    #[cfg(unix)]
    let dir = pwc_provider::local::default_directory();
    #[cfg(windows)]
    let dir: Option<std::path::PathBuf> = None;
    dir.map(|d| d.to_string_lossy().into_owned())
}

fn duration(v: f64, what: &str) -> Result<Duration> {
    Ok(Duration::from_millis(uint(v, what)?))
}

fn from_rate_limit(r: JsRateLimit, what: &str) -> Result<RateLimit> {
    Ok(RateLimit {
        max: uint(r.max, &format!("{what}.max"))? as usize,
        window: duration(r.window_ms, &format!("{what}.windowMs"))?,
    })
}

pub(crate) fn config_from_js(c: JsConfig) -> Result<Config> {
    let l = c.limits;
    let limits = Limits {
        max_page_size: uint(l.max_page_size, "maxPageSize")?,
        max_psbt_bytes: uint(l.max_psbt_bytes, "maxPsbtBytes")?,
        max_combine_psbts: uint(l.max_combine_psbts, "maxCombinePsbts")?,
        max_raw_transaction_bytes: uint(l.max_raw_transaction_bytes, "maxRawTransactionBytes")?,
        max_message_bytes: uint(l.max_message_bytes, "maxMessageBytes")?,
        max_concurrent_operations: uint(l.max_concurrent_operations, "maxConcurrentOperations")?,
        operation_retention_seconds: uint(l.operation_retention_seconds, "operationRetentionSeconds")?,
        high_fee_rate: FeeRate(uint(l.high_fee_rate, "highFeeRate")?),
    };
    let event_buffer = uint(c.event_buffer, "eventBuffer")? as usize;
    if event_buffer == 0 {
        return Err(invalid("eventBuffer must be positive"));
    }
    Ok(Config {
        provider_name: c.provider_name,
        provider_version: c.provider_version,
        limits,
        hello_timeout: duration(c.hello_timeout_ms, "helloTimeoutMs")?,
        auth_timeout: duration(c.auth_timeout_ms, "authTimeoutMs")?,
        pairing_timeout: duration(c.pairing_timeout_ms, "pairingTimeoutMs")?,
        approval_timeout: duration(c.approval_timeout_ms, "approvalTimeoutMs")?,
        reservation_ttl: duration(c.reservation_ttl_ms, "reservationTtlMs")?,
        pairing_limit: from_rate_limit(c.pairing_limit, "pairingLimit")?,
        auth_failure_limit: from_rate_limit(c.auth_failure_limit, "authFailureLimit")?,
        auth_failure_delay: duration(c.auth_failure_delay_ms, "authFailureDelayMs")?,
        prompt_limit: from_rate_limit(c.prompt_limit, "promptLimit")?,
        delegation: c.delegation,
        event_buffer,
    })
}
