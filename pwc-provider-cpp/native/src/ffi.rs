//! The C types of `include/pwc_provider.h`, in the same order.

#![allow(non_camel_case_types)]

use std::ffi::{c_char, c_void};

pub type pwc_status = i32;
pub const PWC_OK: pwc_status = 0;
pub const PWC_INVALID_ARGUMENT: pwc_status = 1;
pub const PWC_CORE_ERROR: pwc_status = 2;
pub const PWC_STATE_ERROR: pwc_status = 3;
pub const PWC_ENDPOINT_ERROR: pwc_status = 4;
pub const PWC_REMOTE_ERROR: pwc_status = 5;
pub const PWC_CLOSED: pwc_status = 6;
pub const PWC_ALREADY_ANSWERED: pwc_status = 7;
pub const PWC_UNSUPPORTED: pwc_status = 8;
pub const PWC_INTERNAL: pwc_status = 9;

#[repr(C)]
pub struct pwc_error {
    pub status: pwc_status,
    pub kind: i32,
    pub code: i32,
    pub message: *const c_char,
    pub path: *const c_char,
    pub details: *const c_char,
    pub has_retryable: bool,
    pub retryable: bool,
}

#[repr(C)]
#[derive(Clone, Copy)]
pub struct pwc_bytes {
    pub data: *const u8,
    pub len: usize,
}

#[repr(C)]
#[derive(Clone, Copy)]
pub struct pwc_str {
    pub data: *const c_char,
    pub len: usize,
}

#[repr(C)]
#[derive(Clone, Copy)]
pub struct pwc_strings {
    pub items: *const *const c_char,
    pub len: usize,
}

#[repr(C)]
#[derive(Clone, Copy)]
pub struct pwc_u32s {
    pub items: *const u32,
    pub len: usize,
}

#[repr(C)]
#[derive(Clone, Copy)]
pub struct pwc_outpoint {
    pub txid: *const c_char,
    pub vout: u32,
}

#[repr(C)]
#[derive(Clone, Copy)]
pub struct pwc_outpoints {
    pub items: *const pwc_outpoint,
    pub len: usize,
}

#[repr(C)]
#[derive(Clone, Copy)]
pub struct pwc_txout {
    pub value_sats: u64,
    pub script_pub_key: pwc_bytes,
}

pub type pwc_bytes_fn = Option<unsafe extern "C" fn(*mut c_void, *const u8, usize)>;
pub type pwc_string_fn = Option<unsafe extern "C" fn(*mut c_void, *const c_char)>;

#[repr(C)]
#[derive(Clone, Copy)]
pub struct pwc_rate_limit {
    pub max: u32,
    pub window_ms: u64,
}

#[repr(C)]
#[derive(Clone, Copy)]
pub struct pwc_limits {
    pub max_page_size: u64,
    pub max_psbt_bytes: u64,
    pub max_combine_psbts: u64,
    pub max_raw_transaction_bytes: u64,
    pub max_message_bytes: u64,
    pub max_concurrent_operations: u64,
    pub operation_retention_seconds: u64,
    pub high_fee_rate: u64,
}

#[repr(C)]
pub struct pwc_config {
    pub provider_name: *const c_char,
    pub provider_version: *const c_char,
    pub limits: pwc_limits,
    pub hello_timeout_ms: u64,
    pub auth_timeout_ms: u64,
    pub pairing_timeout_ms: u64,
    pub approval_timeout_ms: u64,
    pub reservation_ttl_ms: u64,
    pub pairing_limit: pwc_rate_limit,
    pub auth_failure_limit: pwc_rate_limit,
    pub auth_failure_delay_ms: u64,
    pub prompt_limit: pwc_rate_limit,
    pub event_buffer: u32,
    pub delegation: bool,
}

#[repr(C)]
pub struct pwc_wallet_info {
    pub wallet_id: *const c_char,
    pub display_name: *const c_char,
    pub network: *const c_char,
    pub kind: i32,
    pub state: i32,
    pub account_ids: pwc_strings,
}

#[repr(C)]
pub struct pwc_account_info {
    pub account_id: *const c_char,
    pub wallet_id: *const c_char,
    pub display_name: *const c_char,
    pub network: *const c_char,
    pub can_sign: bool,
    pub script_type: i32,
    pub methods: pwc_strings,
}

#[repr(C)]
pub struct pwc_balance {
    pub account_id: *const c_char,
    pub network: *const c_char,
    pub confirmed_sats: u64,
    pub pending_self_sats: u64,
    pub pending_external_sats: u64,
    pub pending_outgoing_sats: u64,
    pub unconfirmed_delta_sats: i64,
    pub spendable_sats: u64,
    pub locked_sats: u64,
    pub immature_sats: u64,
    pub updated_at_ms: i64,
    pub sync_state: i32,
    pub has_tip_height: bool,
    pub tip_height: u32,
}

#[repr(C)]
pub struct pwc_address_record {
    pub account_id: *const c_char,
    pub network: *const c_char,
    pub address: *const c_char,
    pub role: i32,
    pub state: i32,
    pub label: *const c_char,
}

#[repr(C)]
pub struct pwc_utxo {
    pub txid: *const c_char,
    pub vout: u32,
    pub account_id: *const c_char,
    pub network: *const c_char,
    pub value_sats: u64,
    pub confirmations: u32,
    pub has_block_height: bool,
    pub block_height: u32,
    pub address: *const c_char,
    pub script_pub_key: pwc_bytes,
    pub spendable: bool,
    pub restrictions: *const i32,
    pub restrictions_len: usize,
    pub is_change: bool,
}

#[repr(C)]
pub struct pwc_transaction_record {
    pub account_id: *const c_char,
    pub network: *const c_char,
    pub txid: *const c_char,
    pub status: i32,
    pub confirmations: u32,
    pub has_block_height: bool,
    pub block_height: u32,
    pub has_first_seen_at: bool,
    pub first_seen_at_ms: i64,
    pub has_confirmed_at: bool,
    pub confirmed_at_ms: i64,
    pub net_change_sats: i64,
    pub has_fee_sats: bool,
    pub fee_sats: u64,
    pub replaced_by_txid: *const c_char,
}

#[repr(C)]
pub struct pwc_create_request {
    pub outputs: *const pwc_txout,
    pub outputs_len: usize,
    pub fee_rate: u64,
    pub has_selected: bool,
    pub selected: pwc_outpoints,
    pub replaceable: bool,
}

#[repr(C)]
pub struct pwc_created_psbt {
    pub psbt: pwc_bytes,
    pub fee: u64,
    pub vsize: u64,
    pub change_output_indexes: pwc_u32s,
    pub inputs: pwc_outpoints,
}

#[repr(C)]
pub struct pwc_signed_psbt {
    pub psbt: pwc_bytes,
    pub signed_inputs: pwc_u32s,
}

/// Opaque to C: see `backend::Outcome`.
pub use crate::backend::pwc_result;

#[repr(C)]
#[derive(Clone, Copy)]
pub struct pwc_backend {
    pub ctx: *mut c_void,
    pub wallets: Option<unsafe extern "C" fn(*mut c_void, *mut pwc_result)>,
    pub wallet: Option<unsafe extern "C" fn(*mut c_void, *const c_char, *mut pwc_result)>,
    pub account: Option<unsafe extern "C" fn(*mut c_void, *const c_char, *mut pwc_result)>,
    pub balance: Option<unsafe extern "C" fn(*mut c_void, *const c_char, pwc_outpoints, *mut pwc_result)>,
    pub receive_address: Option<unsafe extern "C" fn(*mut c_void, *const c_char, *mut pwc_result)>,
    pub create_address: Option<unsafe extern "C" fn(*mut c_void, *const c_char, *const c_char, *mut pwc_result)>,
    pub addresses: Option<unsafe extern "C" fn(*mut c_void, *const c_char, *mut pwc_result)>,
    pub utxos: Option<unsafe extern "C" fn(*mut c_void, *const c_char, pwc_outpoints, *mut pwc_result)>,
    pub transactions: Option<unsafe extern "C" fn(*mut c_void, *const c_char, *mut pwc_result)>,
    pub owns_script: Option<unsafe extern "C" fn(*mut c_void, *const c_char, pwc_bytes, *mut pwc_result)>,
    pub is_unspent: Option<unsafe extern "C" fn(*mut c_void, *const c_char, *const pwc_outpoint, *mut pwc_result)>,
    pub fee_estimate: Option<unsafe extern "C" fn(*mut c_void, *const c_char, u64, *mut pwc_result)>,
    pub create_psbt: Option<
        unsafe extern "C" fn(*mut c_void, *const c_char, *const pwc_create_request, pwc_outpoints, *mut pwc_result),
    >,
    pub owned_output: Option<unsafe extern "C" fn(*mut c_void, *const c_char, *const pwc_outpoint, *mut pwc_result)>,
    pub sign_psbt: Option<unsafe extern "C" fn(*mut c_void, *const c_char, pwc_bytes, pwc_u32s, *mut pwc_result)>,
    pub sign_message:
        Option<unsafe extern "C" fn(*mut c_void, *const c_char, pwc_bytes, pwc_str, i32, *mut pwc_result)>,
    pub broadcast: Option<unsafe extern "C" fn(*mut c_void, *const c_char, pwc_bytes, *mut pwc_result)>,
    pub release: Option<unsafe extern "C" fn(*mut c_void)>,
}

#[repr(C)]
pub struct pwc_peer_info {
    pub has_pid: bool,
    pub pid: i32,
    pub executable: *const c_char,
}

#[repr(C)]
pub struct pwc_remote_peer {
    pub client_key: *const c_char,
    pub relays: pwc_strings,
}

#[repr(C)]
pub struct pwc_delegation {
    pub origin: *const c_char,
    pub is_private: bool,
    pub via_client_id: *const c_char,
    pub via_name: *const c_char,
}

#[repr(C)]
pub struct pwc_grant_constraints {
    pub has_max_amount_sats_per_request: bool,
    pub max_amount_sats_per_request: u64,
    pub has_valid_until: bool,
    pub valid_until_ms: i64,
}

#[repr(C)]
pub struct pwc_requester {
    pub client_id: *const c_char,
    pub claimed_name: *const c_char,
    pub peer: pwc_peer_info,
    pub remote: *const pwc_remote_peer,
    pub delegation: *const pwc_delegation,
}

#[repr(C)]
pub struct pwc_pairing_request {
    pub claimed_name: *const c_char,
    pub claimed_description: *const c_char,
    pub pairing_code: *const c_char,
    pub peer: pwc_peer_info,
}

#[repr(C)]
pub struct pwc_remote_pairing_request {
    pub claimed_name: *const c_char,
    pub relays: pwc_strings,
    pub sas: *const c_char,
    pub client_key: *const c_char,
    pub delegator: bool,
}

#[repr(C)]
pub struct pwc_permission_request {
    pub requester: pwc_requester,
    pub scopes: pwc_strings,
    pub network: *const c_char,
    pub wallet_ids: pwc_strings,
    pub account_ids: pwc_strings,
    pub has_expires_at: bool,
    pub expires_at_ms: i64,
    pub constraints: *const pwc_grant_constraints,
}

#[repr(C)]
pub struct pwc_output_summary {
    pub address: *const c_char,
    pub script_pub_key: *const c_char,
    pub amount_sats: u64,
    pub to_this_account: bool,
}

#[repr(C)]
pub struct pwc_psbt_sign_request {
    pub requester: pwc_requester,
    pub account_id: *const c_char,
    pub network: *const c_char,
    pub inputs_to_sign: pwc_u32s,
    pub input_count: u64,
    pub outputs: *const pwc_output_summary,
    pub outputs_len: usize,
    pub fee_sats: u64,
    pub fee_rate_sat_per_kvb: u64,
    pub psbt: pwc_bytes,
}

#[repr(C)]
pub struct pwc_message_sign_request {
    pub requester: pwc_requester,
    pub account_id: *const c_char,
    pub network: *const c_char,
    pub address: *const c_char,
    pub message: pwc_str,
    pub format: i32,
}

pub const PWC_PROMPT_PAIRING: i32 = 0;
pub const PWC_PROMPT_REMOTE_PAIRING: i32 = 1;
pub const PWC_PROMPT_PERMISSION: i32 = 2;
pub const PWC_PROMPT_SIGN_PSBT: i32 = 3;
pub const PWC_PROMPT_SIGN_MESSAGE: i32 = 4;

#[repr(C)]
pub struct pwc_prompt_info {
    pub kind: i32,
    pub text: *const c_char,
    pub pairing: *const pwc_pairing_request,
    pub remote_pairing: *const pwc_remote_pairing_request,
    pub permission: *const pwc_permission_request,
    pub sign_psbt: *const pwc_psbt_sign_request,
    pub sign_message: *const pwc_message_sign_request,
}

#[repr(C)]
pub struct pwc_grant_choice {
    pub network: *const c_char,
    pub scopes: pwc_strings,
    pub wallet_ids: pwc_strings,
    pub account_ids: pwc_strings,
    pub has_expires_at: bool,
    pub expires_at_ms: i64,
    pub constraints: *const pwc_grant_constraints,
}

pub use crate::prompts::pwc_prompt;

#[repr(C)]
#[derive(Clone, Copy)]
pub struct pwc_prompt_handler {
    pub ctx: *mut c_void,
    pub on_prompt: Option<unsafe extern "C" fn(*mut c_void, *mut pwc_prompt, *const pwc_prompt_info)>,
    pub release: Option<unsafe extern "C" fn(*mut c_void)>,
}

#[repr(C)]
pub struct pwc_paired_client {
    pub client_id: *const c_char,
    pub claimed_name: *const c_char,
    pub claimed_description: *const c_char,
    pub paired_at_ms: i64,
    pub last_connected_at_ms: i64,
    pub peer: pwc_peer_info,
    pub remote: *const pwc_remote_peer,
    pub delegator: bool,
}

#[repr(C)]
pub struct pwc_grant {
    pub grant_id: *const c_char,
    pub client_id: *const c_char,
    pub network: *const c_char,
    pub scopes: pwc_strings,
    pub wallet_ids: pwc_strings,
    pub account_ids: pwc_strings,
    pub created_at_ms: i64,
    pub has_expires_at: bool,
    pub expires_at_ms: i64,
    pub status: i32,
    pub constraints: *const pwc_grant_constraints,
}

#[repr(C)]
pub struct pwc_delegated_principal {
    pub client_id: *const c_char,
    pub origin: *const c_char,
    pub is_private: bool,
}

pub type pwc_paired_client_fn = Option<unsafe extern "C" fn(*mut c_void, *const pwc_paired_client)>;

pub const PWC_EVENT_WALLET_LOCKED: i32 = 0;
pub const PWC_EVENT_WALLET_UNLOCKED: i32 = 1;
pub const PWC_EVENT_WALLET_SYNC_CHANGED: i32 = 2;
pub const PWC_EVENT_BALANCE_CHANGED: i32 = 3;
pub const PWC_EVENT_TRANSACTION_CHANGED: i32 = 4;

#[repr(C)]
pub struct pwc_backend_event {
    pub kind: i32,
    pub wallet_id: *const c_char,
    pub account_id: *const c_char,
    pub txid: *const c_char,
    pub status: i32,
}
