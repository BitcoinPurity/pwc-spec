/*
 * C interface of the Rust PWC Provider (pwc-provider-c), for host wallets written in C or C++.
 *
 * Every protocol behavior, value and limit is that of the Rust library pwc-provider; this interface adds none.
 *
 * Conventions:
 * - Strings are UTF-8 and NUL-terminated, except pwc_str, which has a length and may contain NUL.
 * - A pointer passed to the library, or by the library to a callback, is valid only during that call. The
 *   receiver copies what it keeps. Handles (pwc_provider, pwc_memory, ...) are the exception: they live until
 *   they are freed or closed.
 * - Results are handed to a callback of the caller, called at most once, before the function returns.
 * - A function returning pwc_status returns PWC_OK or a failure. After a failure, pwc_last_error() describes it
 *   until the next call of this library on the same thread.
 * - Callbacks of a pwc_backend and a pwc_prompt_handler are called on threads of the library. They must not
 *   unwind (throw) into the library.
 * - Optional numbers and timestamps come with a has_<name> flag. Timestamps are Unix times in milliseconds.
 */
#ifndef PWC_PROVIDER_H
#define PWC_PROVIDER_H

#include <stdbool.h>
#include <stddef.h>
#include <stdint.h>

#ifdef __cplusplus
extern "C" {
#endif

/* The default provider identifier (LOCAL §3.1, REMOTE §4.3). */
#define PWC_PROVIDER_ID "pwc-provider"

/* ---------------------------------------------------------------------------------------------------------- */
/* Status and errors */

typedef int32_t pwc_status;
enum {
    PWC_OK = 0,
    /* An argument is not valid: a null pointer, an identifier, a network, a txid, a PSBT, ... */
    PWC_INVALID_ARGUMENT = 1,
    /* A Core error (Core §10) of the in-memory backend: code, message, details and retryable are set. */
    PWC_CORE_ERROR = 2,
    /* A snapshot was refused: kind is a PWC_STATE_* value. */
    PWC_STATE_ERROR = 3,
    /* An endpoint could not be bound: kind is a PWC_ENDPOINT_* value, path the path or pipe name. */
    PWC_ENDPOINT_ERROR = 4,
    /* A REMOTE failure: kind is a PWC_REMOTE_* value. */
    PWC_REMOTE_ERROR = 5,
    /* The server was closed, also while the call waited. */
    PWC_CLOSED = 6,
    /* The prompt was already answered. */
    PWC_ALREADY_ANSWERED = 7,
    /* The function is not available on this platform. */
    PWC_UNSUPPORTED = 8,
    /* The library failed (a Rust panic); the in-memory backend is then unusable. */
    PWC_INTERNAL = 9
};

enum { PWC_STATE_CORRUPT = 0, PWC_STATE_UNSUPPORTED_VERSION = 1 };

enum {
    PWC_ENDPOINT_UNSAFE_DIRECTORY = 0,
    PWC_ENDPOINT_PATH_TOO_LONG = 1,
    PWC_ENDPOINT_ALREADY_RUNNING = 2,
    /* Windows: the pipe name exists and is not served by another instance under this user. */
    PWC_ENDPOINT_NAME_TAKEN = 3,
    PWC_ENDPOINT_IO = 4
};

enum {
    PWC_REMOTE_INVALID_RELAY = 0,
    PWC_REMOTE_INVALID_URI = 1,
    PWC_REMOTE_REFUSED = 2,
    PWC_REMOTE_EXPIRED = 3,
    PWC_REMOTE_RELAY_UNAVAILABLE = 4,
    PWC_REMOTE_DELEGATION_DISABLED = 5
};

/* Core §10 error codes. */
typedef int32_t pwc_error_code;
enum {
    PWC_CODE_INVALID_ARGUMENT = 0,
    PWC_CODE_PAYLOAD_TOO_LARGE = 1,
    PWC_CODE_UNSUPPORTED_METHOD = 2,
    PWC_CODE_UNSUPPORTED_OPERATION = 3,
    PWC_CODE_UNSUPPORTED_PSBT_VERSION = 4,
    PWC_CODE_UNSUPPORTED_SCRIPT = 5,
    PWC_CODE_UNAUTHENTICATED = 6,
    PWC_CODE_PERMISSION_REQUIRED = 7,
    PWC_CODE_PERMISSION_REVOKED = 8,
    PWC_CODE_GRANT_NOT_FOUND = 9,
    PWC_CODE_GRANT_CONSTRAINT_VIOLATED = 10,
    PWC_CODE_USER_REJECTED = 11,
    PWC_CODE_WALLET_LOCKED = 12,
    PWC_CODE_WALLET_NOT_FOUND = 13,
    PWC_CODE_ACCOUNT_NOT_FOUND = 14,
    PWC_CODE_NETWORK_MISMATCH = 15,
    PWC_CODE_NETWORK_UNAVAILABLE = 16,
    PWC_CODE_SYNC_INCOMPLETE = 17,
    PWC_CODE_STATE_UNAVAILABLE = 18,
    PWC_CODE_SIGNER_UNAVAILABLE = 19,
    PWC_CODE_INSUFFICIENT_FUNDS = 20,
    PWC_CODE_POLICY_VIOLATION = 21,
    PWC_CODE_PSBT_VALIDATION_FAILED = 22,
    PWC_CODE_PSBT_CONFLICT = 23,
    PWC_CODE_TRANSACTION_REJECTED = 24,
    PWC_CODE_TRANSACTION_NOT_FOUND = 25,
    PWC_CODE_RESERVATION_NOT_FOUND = 26,
    PWC_CODE_OPERATION_NOT_FOUND = 27,
    PWC_CODE_OPERATION_NOT_CANCELABLE = 28,
    PWC_CODE_OPERATION_EXPIRED = 29,
    PWC_CODE_OPERATION_CANCELED = 30,
    PWC_CODE_IDEMPOTENCY_CONFLICT = 31,
    PWC_CODE_CURSOR_EXPIRED = 32,
    PWC_CODE_RATE_LIMITED = 33,
    PWC_CODE_PROVIDER_UNAVAILABLE = 34,
    PWC_CODE_INTERNAL_ERROR = 35
};

typedef struct pwc_error {
    pwc_status status;
    /* PWC_STATE_ERROR, PWC_ENDPOINT_ERROR, PWC_REMOTE_ERROR: the kind of failure. */
    int32_t kind;
    /* PWC_CORE_ERROR: the Core error code. */
    pwc_error_code code;
    const char *message;
    /* PWC_ENDPOINT_ERROR: the path or pipe name, possibly empty; otherwise NULL. */
    const char *path;
    /* PWC_CORE_ERROR: JSON text or NULL. */
    const char *details;
    bool has_retryable;
    bool retryable;
} pwc_error;

/* The last failure on the calling thread, or NULL if there was none. */
const pwc_error *pwc_last_error(void);

/* ---------------------------------------------------------------------------------------------------------- */
/* Common values */

typedef struct pwc_bytes {
    const uint8_t *data;
    size_t len;
} pwc_bytes;

/* Text that may contain NUL. */
typedef struct pwc_str {
    const char *data;
    size_t len;
} pwc_str;

typedef struct pwc_strings {
    const char *const *items;
    size_t len;
} pwc_strings;

typedef struct pwc_u32s {
    const uint32_t *items;
    size_t len;
} pwc_u32s;

/* txid: 64 lower-case hex characters in display order. */
typedef struct pwc_outpoint {
    const char *txid;
    uint32_t vout;
} pwc_outpoint;

typedef struct pwc_outpoints {
    const pwc_outpoint *items;
    size_t len;
} pwc_outpoints;

typedef struct pwc_txout {
    uint64_t value_sats;
    pwc_bytes script_pub_key;
} pwc_txout;

typedef void (*pwc_bytes_fn)(void *ctx, const uint8_t *data, size_t len);
typedef void (*pwc_string_fn)(void *ctx, const char *value);

/* Room for a txid and its NUL. */
#define PWC_TXID_SIZE 65

/* ---------------------------------------------------------------------------------------------------------- */
/* Enumerations, with the values of the strict schema */

typedef int32_t pwc_wallet_kind;
enum {
    PWC_WALLET_KIND_SOFTWARE = 0,
    PWC_WALLET_KIND_HARDWARE = 1,
    PWC_WALLET_KIND_MULTISIG = 2,
    PWC_WALLET_KIND_WATCH_ONLY = 3,
    PWC_WALLET_KIND_OTHER = 4
};

typedef int32_t pwc_wallet_state;
enum {
    PWC_WALLET_STATE_READY = 0,
    PWC_WALLET_STATE_LOCKED = 1,
    PWC_WALLET_STATE_SYNCING = 2,
    PWC_WALLET_STATE_UNAVAILABLE = 3
};

typedef int32_t pwc_script_type;
enum { PWC_SCRIPT_TYPE_P2WPKH = 0, PWC_SCRIPT_TYPE_P2PKH = 1 };

typedef int32_t pwc_message_format;
enum { PWC_MESSAGE_FORMAT_BIP322_SIMPLE = 0, PWC_MESSAGE_FORMAT_BIP322_FULL = 1, PWC_MESSAGE_FORMAT_LEGACY = 2 };

typedef int32_t pwc_sync_state;
enum { PWC_SYNC_STATE_SYNCED = 0, PWC_SYNC_STATE_SYNCING = 1, PWC_SYNC_STATE_OFFLINE = 2, PWC_SYNC_STATE_UNKNOWN = 3 };

typedef int32_t pwc_address_role;
enum { PWC_ADDRESS_ROLE_RECEIVE = 0, PWC_ADDRESS_ROLE_CHANGE = 1, PWC_ADDRESS_ROLE_UNKNOWN = 2 };

typedef int32_t pwc_address_state;
enum { PWC_ADDRESS_STATE_UNUSED = 0, PWC_ADDRESS_STATE_USED = 1, PWC_ADDRESS_STATE_UNKNOWN = 2 };

typedef int32_t pwc_utxo_restriction;
enum {
    PWC_UTXO_RESTRICTION_FROZEN = 0,
    PWC_UTXO_RESTRICTION_LOCKED = 1,
    PWC_UTXO_RESTRICTION_IMMATURE = 2,
    PWC_UTXO_RESTRICTION_UNCONFIRMED = 3,
    PWC_UTXO_RESTRICTION_UNKNOWN = 4
};

typedef int32_t pwc_transaction_status;
enum {
    PWC_TRANSACTION_STATUS_UNCONFIRMED = 0,
    PWC_TRANSACTION_STATUS_CONFIRMED = 1,
    PWC_TRANSACTION_STATUS_CONFLICTED = 2,
    PWC_TRANSACTION_STATUS_REPLACED = 3,
    PWC_TRANSACTION_STATUS_DROPPED = 4,
    PWC_TRANSACTION_STATUS_UNKNOWN = 5
};

typedef int32_t pwc_grant_status;
enum { PWC_GRANT_STATUS_ACTIVE = 0, PWC_GRANT_STATUS_REVOKED = 1, PWC_GRANT_STATUS_EXPIRED = 2 };

/* ---------------------------------------------------------------------------------------------------------- */
/* Configuration */

typedef struct pwc_rate_limit {
    uint32_t max;
    uint64_t window_ms;
} pwc_rate_limit;

/* Capabilities.limits (Core §4.1); high_fee_rate is in sat/kvB. */
typedef struct pwc_limits {
    uint64_t max_page_size;
    uint64_t max_psbt_bytes;
    uint64_t max_combine_psbts;
    uint64_t max_raw_transaction_bytes;
    uint64_t max_message_bytes;
    uint64_t max_concurrent_operations;
    uint64_t operation_retention_seconds;
    uint64_t high_fee_rate;
} pwc_limits;

typedef struct pwc_config {
    const char *provider_name;
    const char *provider_version;
    pwc_limits limits;
    uint64_t hello_timeout_ms;
    uint64_t auth_timeout_ms;
    uint64_t pairing_timeout_ms;
    uint64_t approval_timeout_ms;
    uint64_t reservation_ttl_ms;
    pwc_rate_limit pairing_limit;
    pwc_rate_limit auth_failure_limit;
    uint64_t auth_failure_delay_ms;
    pwc_rate_limit prompt_limit;
    /* At least 1. */
    uint32_t event_buffer;
    /* Whether REMOTE Clients may pair as delegators (REMOTE §4.6). */
    bool delegation;
} pwc_config;

/* The defaults of the Rust library. The strings point to storage that lives as long as the process. */
void pwc_config_default(pwc_config *out);

/* ---------------------------------------------------------------------------------------------------------- */
/* Backend records */

typedef struct pwc_wallet_info {
    const char *wallet_id;
    const char *display_name;
    const char *network;
    pwc_wallet_kind kind;
    pwc_wallet_state state;
    pwc_strings account_ids;
} pwc_wallet_info;

typedef struct pwc_account_info {
    const char *account_id;
    const char *wallet_id;
    const char *display_name;
    const char *network;
    bool can_sign;
    pwc_script_type script_type;
    /* Core method names; names the library does not know are dropped. */
    pwc_strings methods;
} pwc_account_info;

/* Core §4.3 Balance. */
typedef struct pwc_balance {
    const char *account_id;
    const char *network;
    uint64_t confirmed_sats;
    uint64_t pending_self_sats;
    uint64_t pending_external_sats;
    uint64_t pending_outgoing_sats;
    int64_t unconfirmed_delta_sats;
    uint64_t spendable_sats;
    uint64_t locked_sats;
    uint64_t immature_sats;
    int64_t updated_at_ms;
    pwc_sync_state sync_state;
    bool has_tip_height;
    uint32_t tip_height;
} pwc_balance;

/* Core §4.4 AddressRecord. */
typedef struct pwc_address_record {
    const char *account_id;
    const char *network;
    const char *address;
    pwc_address_role role;
    pwc_address_state state;
    /* NULL when absent. */
    const char *label;
} pwc_address_record;

/* Core §4.5 Utxo. */
typedef struct pwc_utxo {
    const char *txid;
    uint32_t vout;
    const char *account_id;
    const char *network;
    uint64_t value_sats;
    uint32_t confirmations;
    bool has_block_height;
    uint32_t block_height;
    const char *address;
    pwc_bytes script_pub_key;
    bool spendable;
    const pwc_utxo_restriction *restrictions;
    size_t restrictions_len;
    bool is_change;
} pwc_utxo;

/* Core §4.6 TransactionRecord. */
typedef struct pwc_transaction_record {
    const char *account_id;
    const char *network;
    const char *txid;
    pwc_transaction_status status;
    uint32_t confirmations;
    bool has_block_height;
    uint32_t block_height;
    bool has_first_seen_at;
    int64_t first_seen_at_ms;
    bool has_confirmed_at;
    int64_t confirmed_at_ms;
    int64_t net_change_sats;
    bool has_fee_sats;
    uint64_t fee_sats;
    /* NULL when absent. */
    const char *replaced_by_txid;
} pwc_transaction_record;

/* A payment request for psbt.create; fee_rate in sat/kvB. */
typedef struct pwc_create_request {
    const pwc_txout *outputs;
    size_t outputs_len;
    uint64_t fee_rate;
    bool has_selected;
    pwc_outpoints selected;
    bool replaceable;
} pwc_create_request;

/* psbt: BIP-174 bytes. */
typedef struct pwc_created_psbt {
    pwc_bytes psbt;
    uint64_t fee;
    uint64_t vsize;
    pwc_u32s change_output_indexes;
    pwc_outpoints inputs;
} pwc_created_psbt;

/* The signed PSBT, which replaces the given one, and the indexes of the inputs that gained a signature. */
typedef struct pwc_signed_psbt {
    pwc_bytes psbt;
    pwc_u32s signed_inputs;
} pwc_signed_psbt;

/* ---------------------------------------------------------------------------------------------------------- */
/* Wallet backend implemented by the host */

/* Where a backend callback puts its result. Owned by the library. */
typedef struct pwc_result pwc_result;

/*
 * The methods of the Rust WalletBackend trait. Each callback puts its result into `out` with the pwc_result_*
 * function of its type, or its Core error with pwc_result_error. Callbacks are never called concurrently with
 * each other, and may call pwc_provider_notify.
 *
 * A callback that puts no result: account, wallet and owned_output found nothing, fee_estimate has no estimate,
 * wallets and addresses return an empty list, owns_script and is_unspent return false, and every other callback
 * failed, which gives INTERNAL_ERROR. A result of the wrong type, or one the library refuses, is printed on the
 * standard error stream and counts as no result.
 */
typedef struct pwc_backend {
    void *ctx;
    void (*wallets)(void *ctx, pwc_result *out);
    /* May be NULL: the library then looks the wallet up in wallets. */
    void (*wallet)(void *ctx, const char *wallet_id, pwc_result *out);
    void (*account)(void *ctx, const char *account_id, pwc_result *out);
    /* `reserved` outpoints are reported as locked (Core §8.3). */
    void (*balance)(void *ctx, const char *account_id, pwc_outpoints reserved, pwc_result *out);
    void (*receive_address)(void *ctx, const char *account_id, pwc_result *out);
    /* label: NULL when absent. */
    void (*create_address)(void *ctx, const char *account_id, const char *label, pwc_result *out);
    void (*addresses)(void *ctx, const char *account_id, pwc_result *out);
    void (*utxos)(void *ctx, const char *account_id, pwc_outpoints reserved, pwc_result *out);
    /* Newest first. */
    void (*transactions)(void *ctx, const char *account_id, pwc_result *out);
    void (*owns_script)(void *ctx, const char *account_id, pwc_bytes script_pub_key, pwc_result *out);
    void (*is_unspent)(void *ctx, const char *account_id, const pwc_outpoint *outpoint, pwc_result *out);
    /* sat/kvB. */
    void (*fee_estimate)(void *ctx, const char *network, uint64_t target_blocks, pwc_result *out);
    void (*create_psbt)(void *ctx, const char *account_id, const pwc_create_request *request, pwc_outpoints excluded,
                        pwc_result *out);
    void (*owned_output)(void *ctx, const char *account_id, const pwc_outpoint *outpoint, pwc_result *out);
    void (*sign_psbt)(void *ctx, const char *account_id, pwc_bytes psbt, pwc_u32s inputs, pwc_result *out);
    void (*sign_message)(void *ctx, const char *account_id, pwc_bytes script_pub_key, pwc_str message,
                         pwc_message_format format, pwc_result *out);
    /* transaction: consensus serialization. The result is its txid. */
    void (*broadcast)(void *ctx, const char *network, pwc_bytes transaction, pwc_result *out);
    /* Called once, when the library no longer uses the backend. May be NULL. */
    void (*release)(void *ctx);
} pwc_backend;

/* message: NULL or empty is refused; details: JSON text or NULL. */
pwc_status pwc_result_error(pwc_result *out, pwc_error_code code, const char *message, const char *details,
                            bool has_retryable, bool retryable);
pwc_status pwc_result_wallets(pwc_result *out, const pwc_wallet_info *items, size_t len);
pwc_status pwc_result_wallet(pwc_result *out, const pwc_wallet_info *wallet);
pwc_status pwc_result_account(pwc_result *out, const pwc_account_info *account);
pwc_status pwc_result_balance(pwc_result *out, const pwc_balance *balance);
pwc_status pwc_result_address(pwc_result *out, const pwc_address_record *address);
pwc_status pwc_result_addresses(pwc_result *out, const pwc_address_record *items, size_t len);
pwc_status pwc_result_utxos(pwc_result *out, const pwc_utxo *items, size_t len);
pwc_status pwc_result_transactions(pwc_result *out, const pwc_transaction_record *items, size_t len);
pwc_status pwc_result_bool(pwc_result *out, bool value);
pwc_status pwc_result_u64(pwc_result *out, uint64_t value);
pwc_status pwc_result_created_psbt(pwc_result *out, const pwc_created_psbt *created);
pwc_status pwc_result_txout(pwc_result *out, const pwc_txout *txout);
pwc_status pwc_result_signed_psbt(pwc_result *out, const pwc_signed_psbt *signed_psbt);
pwc_status pwc_result_bytes(pwc_result *out, const uint8_t *data, size_t len);
pwc_status pwc_result_txid(pwc_result *out, const char *txid);

/* ---------------------------------------------------------------------------------------------------------- */
/* In-memory backend: simulated wallets and one simulated chain per network */

typedef struct pwc_memory pwc_memory;

/*
 * Per network: a software wallet with a P2WPKH and a P2PKH account and a watch-only wallet with one P2WPKH
 * account, each funded with confirmed coins; tips at height 1000.
 */
pwc_memory *pwc_memory_demo(void);
void pwc_memory_free(pwc_memory *memory);

/* Simulation controls. An unknown identifier gives PWC_INTERNAL and leaves the backend unusable. */
pwc_status pwc_memory_add_wallet(const pwc_memory *memory, const char *wallet_id, const char *name,
                                 const char *network, pwc_wallet_kind kind);
pwc_status pwc_memory_add_account(const pwc_memory *memory, const char *wallet_id, const char *account_id,
                                  const char *name, pwc_script_type script_type, bool can_sign);
pwc_status pwc_memory_set_wallet_state(const pwc_memory *memory, const char *wallet_id, pwc_wallet_state state);
/* A payment of `value` satoshis to the account from a third party; 0 confirmations: pending. */
pwc_status pwc_memory_receive(const pwc_memory *memory, const char *account_id, uint64_t value,
                              uint32_t confirmations, char txid[PWC_TXID_SIZE]);
pwc_status pwc_memory_receive_coinbase(const pwc_memory *memory, const char *account_id, uint64_t value,
                                       uint32_t confirmations, char txid[PWC_TXID_SIZE]);
/* A pending payment to the account that double-spends the input of the pending payment `conflicting`. */
pwc_status pwc_memory_receive_conflicting(const pwc_memory *memory, const char *account_id, const char *conflicting,
                                          uint64_t value, char txid[PWC_TXID_SIZE]);
pwc_status pwc_memory_replace(const pwc_memory *memory, const char *network, const char *txid, const char *by);
pwc_status pwc_memory_drop_pending(const pwc_memory *memory, const char *network, const char *txid);
/* Mines `blocks` blocks; the first confirms every active pending transaction. */
pwc_status pwc_memory_mine(const pwc_memory *memory, const char *network, uint32_t blocks);
pwc_status pwc_memory_reorg(const pwc_memory *memory, const char *network, uint32_t depth);
pwc_status pwc_memory_set_offline(const pwc_memory *memory, const char *network, bool offline);
pwc_status pwc_memory_set_fee_estimate(const pwc_memory *memory, const char *network, bool has_sat_per_kvb,
                                       uint64_t sat_per_kvb);
/* The User spends an output of the account from the wallet itself, paying `value` to a third party. */
pwc_status pwc_memory_spend_by_user(const pwc_memory *memory, const char *account_id, const pwc_outpoint *outpoint,
                                    uint64_t value, char txid[PWC_TXID_SIZE]);
pwc_status pwc_memory_tip(const pwc_memory *memory, const char *network, uint32_t *tip);

/* The backend methods of the in-memory backend. A Core error gives PWC_CORE_ERROR. */
typedef void (*pwc_wallets_fn)(void *ctx, const pwc_wallet_info *items, size_t len);
typedef void (*pwc_account_fn)(void *ctx, const pwc_account_info *account);
typedef void (*pwc_balance_fn)(void *ctx, const pwc_balance *balance);
typedef void (*pwc_address_fn)(void *ctx, const pwc_address_record *address);
typedef void (*pwc_addresses_fn)(void *ctx, const pwc_address_record *items, size_t len);
typedef void (*pwc_utxos_fn)(void *ctx, const pwc_utxo *items, size_t len);
typedef void (*pwc_transactions_fn)(void *ctx, const pwc_transaction_record *items, size_t len);
typedef void (*pwc_created_psbt_fn)(void *ctx, const pwc_created_psbt *created);
typedef void (*pwc_txout_fn)(void *ctx, const pwc_txout *txout);
typedef void (*pwc_signed_psbt_fn)(void *ctx, const pwc_signed_psbt *signed_psbt);

pwc_status pwc_memory_wallets(const pwc_memory *memory, void *ctx, pwc_wallets_fn fn);
/* fn is not called when there is no such account. */
pwc_status pwc_memory_account(const pwc_memory *memory, const char *account_id, void *ctx, pwc_account_fn fn);
pwc_status pwc_memory_balance(const pwc_memory *memory, const char *account_id, pwc_outpoints reserved, void *ctx,
                              pwc_balance_fn fn);
pwc_status pwc_memory_receive_address(const pwc_memory *memory, const char *account_id, void *ctx,
                                      pwc_address_fn fn);
pwc_status pwc_memory_create_address(const pwc_memory *memory, const char *account_id, const char *label,
                                     void *ctx, pwc_address_fn fn);
pwc_status pwc_memory_addresses(const pwc_memory *memory, const char *account_id, void *ctx, pwc_addresses_fn fn);
pwc_status pwc_memory_utxos(const pwc_memory *memory, const char *account_id, pwc_outpoints reserved, void *ctx,
                            pwc_utxos_fn fn);
pwc_status pwc_memory_transactions(const pwc_memory *memory, const char *account_id, void *ctx,
                                   pwc_transactions_fn fn);
pwc_status pwc_memory_owns_script(const pwc_memory *memory, const char *account_id, pwc_bytes script_pub_key,
                                  bool *owns);
pwc_status pwc_memory_is_unspent(const pwc_memory *memory, const char *account_id, const pwc_outpoint *outpoint,
                                 bool *unspent);
pwc_status pwc_memory_fee_estimate(const pwc_memory *memory, const char *network, uint64_t target_blocks,
                                   bool *has_estimate, uint64_t *sat_per_kvb);
pwc_status pwc_memory_create_psbt(const pwc_memory *memory, const char *account_id, const pwc_create_request *request,
                                  pwc_outpoints excluded, void *ctx, pwc_created_psbt_fn fn);
/* fn is not called when the account does not own the output. */
pwc_status pwc_memory_owned_output(const pwc_memory *memory, const char *account_id, const pwc_outpoint *outpoint,
                                   void *ctx, pwc_txout_fn fn);
pwc_status pwc_memory_sign_psbt(const pwc_memory *memory, const char *account_id, pwc_bytes psbt, pwc_u32s inputs,
                                void *ctx, pwc_signed_psbt_fn fn);
pwc_status pwc_memory_sign_message(const pwc_memory *memory, const char *account_id, pwc_bytes script_pub_key,
                                   pwc_str message, pwc_message_format format, void *ctx, pwc_bytes_fn fn);
pwc_status pwc_memory_broadcast(const pwc_memory *memory, const char *network, pwc_bytes transaction,
                                char txid[PWC_TXID_SIZE]);

/* ---------------------------------------------------------------------------------------------------------- */
/* Prompts: requests for a User decision */

/* Operating-system information about a connected process (LOCAL §3.4). */
typedef struct pwc_peer_info {
    bool has_pid;
    int32_t pid;
    /* NULL when unknown. */
    const char *executable;
} pwc_peer_info;

/* The Client of a REMOTE pairing: its transport key, 64 lower-case hex characters, and its relays. */
typedef struct pwc_remote_peer {
    const char *client_key;
    pwc_strings relays;
} pwc_remote_peer;

/* A website on whose behalf a delegator asks (REMOTE §6.2). */
typedef struct pwc_delegation {
    const char *origin;
    bool is_private;
    const char *via_client_id;
    const char *via_name;
} pwc_delegation;

typedef struct pwc_grant_constraints {
    bool has_max_amount_sats_per_request;
    uint64_t max_amount_sats_per_request;
    bool has_valid_until;
    int64_t valid_until_ms;
} pwc_grant_constraints;

/* The requesting Client as recorded at pairing; its name is a claim. */
typedef struct pwc_requester {
    const char *client_id;
    const char *claimed_name;
    pwc_peer_info peer;
    /* NULL for a LOCAL Client. */
    const pwc_remote_peer *remote;
    /* NULL unless the requester is a delegated principal. */
    const pwc_delegation *delegation;
} pwc_requester;

typedef struct pwc_pairing_request {
    const char *claimed_name;
    /* NULL when absent. */
    const char *claimed_description;
    const char *pairing_code;
    pwc_peer_info peer;
} pwc_pairing_request;

typedef struct pwc_remote_pairing_request {
    const char *claimed_name;
    pwc_strings relays;
    /* The short authentication string of REMOTE §4.4, 6 decimal digits. */
    const char *sas;
    const char *client_key;
    /* The Client asks to act on behalf of websites (REMOTE §4.6). */
    bool delegator;
} pwc_remote_pairing_request;

/* Core §8.1. Unknown wallet and account identifiers have been removed. */
typedef struct pwc_permission_request {
    pwc_requester requester;
    pwc_strings scopes;
    /* NULL when absent. */
    const char *network;
    pwc_strings wallet_ids;
    pwc_strings account_ids;
    bool has_expires_at;
    int64_t expires_at_ms;
    /* NULL when absent. */
    const pwc_grant_constraints *constraints;
} pwc_permission_request;

/* One output of a transaction to sign, derived from the PSBT itself (Core §9.2). */
typedef struct pwc_output_summary {
    /* NULL when the script has no address form on the account's network. */
    const char *address;
    /* Hex. */
    const char *script_pub_key;
    uint64_t amount_sats;
    bool to_this_account;
} pwc_output_summary;

typedef struct pwc_psbt_sign_request {
    pwc_requester requester;
    const char *account_id;
    const char *network;
    pwc_u32s inputs_to_sign;
    uint64_t input_count;
    const pwc_output_summary *outputs;
    size_t outputs_len;
    uint64_t fee_sats;
    uint64_t fee_rate_sat_per_kvb;
    /* The exact PSBT the approval binds to. */
    pwc_bytes psbt;
} pwc_psbt_sign_request;

typedef struct pwc_message_sign_request {
    pwc_requester requester;
    const char *account_id;
    const char *network;
    const char *address;
    pwc_str message;
    pwc_message_format format;
} pwc_message_sign_request;

typedef int32_t pwc_prompt_kind;
enum {
    PWC_PROMPT_PAIRING = 0,
    PWC_PROMPT_REMOTE_PAIRING = 1,
    PWC_PROMPT_PERMISSION = 2,
    PWC_PROMPT_SIGN_PSBT = 3,
    PWC_PROMPT_SIGN_MESSAGE = 4
};

/* The request of a prompt: the member of its kind is set, the others are NULL. */
typedef struct pwc_prompt_info {
    pwc_prompt_kind kind;
    /* The text the Rust library shows for this prompt. */
    const char *text;
    const pwc_pairing_request *pairing;
    const pwc_remote_pairing_request *remote_pairing;
    const pwc_permission_request *permission;
    const pwc_psbt_sign_request *sign_psbt;
    const pwc_message_sign_request *sign_message;
} pwc_prompt_info;

/* The User's decision on a permission request. The Provider narrows it to the request (Core §8.1). */
typedef struct pwc_grant_choice {
    const char *network;
    pwc_strings scopes;
    pwc_strings wallet_ids;
    pwc_strings account_ids;
    bool has_expires_at;
    int64_t expires_at_ms;
    /* NULL when absent. */
    const pwc_grant_constraints *constraints;
} pwc_grant_choice;

/* The answer handle of a prompt. */
typedef struct pwc_prompt pwc_prompt;

/*
 * Receives each prompt, one at a time and in order, on a thread of the library. The handler owns `prompt` and
 * frees it with pwc_prompt_free, at once or after answering it later from any thread.
 */
typedef struct pwc_prompt_handler {
    void *ctx;
    void (*on_prompt)(void *ctx, pwc_prompt *prompt, const pwc_prompt_info *info);
    /* Called once, when the Provider and its servers are gone. May be NULL. */
    void (*release)(void *ctx);
} pwc_prompt_handler;

/* Whether the Provider withdrew the prompt: its connection closed, it expired or was canceled. */
bool pwc_prompt_is_withdrawn(const pwc_prompt *prompt);
/* An answer to a withdrawn prompt has no effect. A second answer gives PWC_ALREADY_ANSWERED. A permission prompt is
 * approved only with pwc_prompt_grant: approving one here gives PWC_INVALID_ARGUMENT and leaves it unanswered. */
pwc_status pwc_prompt_answer(pwc_prompt *prompt, bool approve);
/* Only a permission prompt takes a grant choice; any other gives PWC_INVALID_ARGUMENT. */
pwc_status pwc_prompt_grant(pwc_prompt *prompt, const pwc_grant_choice *choice);
/* Frees the handle; a prompt that was not answered is refused. */
void pwc_prompt_free(pwc_prompt *prompt);

/* ---------------------------------------------------------------------------------------------------------- */
/* Provider */

typedef struct pwc_provider pwc_provider;

/* Creates a Provider, or restores one when `snapshot` is not NULL. On failure the library keeps neither the
 * backend nor the handler, and calls neither release. Restoring gives PWC_STATE_ERROR for a snapshot it refuses. */
pwc_status pwc_provider_create(const pwc_backend *backend, const pwc_config *config,
                               const pwc_prompt_handler *prompts, const uint8_t *snapshot, size_t snapshot_len,
                               pwc_provider **out);
/* As pwc_provider_create, on the in-memory backend, used without callbacks. */
pwc_status pwc_provider_create_memory(const pwc_memory *memory, const pwc_config *config,
                                      const pwc_prompt_handler *prompts, const uint8_t *snapshot,
                                      size_t snapshot_len, pwc_provider **out);
/* Releases this handle. Servers and their open connections keep the Provider running until they end. */
void pwc_provider_free(pwc_provider *provider);

/* The paired Clients and their secrets, grants, Operations, idempotency records and reservations. */
pwc_status pwc_provider_save_state(const pwc_provider *provider, void *ctx, pwc_bytes_fn fn);

typedef struct pwc_paired_client {
    const char *client_id;
    const char *claimed_name;
    /* NULL when absent. */
    const char *claimed_description;
    int64_t paired_at_ms;
    int64_t last_connected_at_ms;
    pwc_peer_info peer;
    /* NULL for a LOCAL pairing. */
    const pwc_remote_peer *remote;
    bool delegator;
} pwc_paired_client;

typedef struct pwc_grant {
    const char *grant_id;
    const char *client_id;
    const char *network;
    pwc_strings scopes;
    pwc_strings wallet_ids;
    pwc_strings account_ids;
    int64_t created_at_ms;
    bool has_expires_at;
    int64_t expires_at_ms;
    pwc_grant_status status;
    /* NULL when absent. */
    const pwc_grant_constraints *constraints;
} pwc_grant;

typedef struct pwc_delegated_principal {
    const char *client_id;
    const char *origin;
    bool is_private;
} pwc_delegated_principal;

typedef void (*pwc_paired_client_fn)(void *ctx, const pwc_paired_client *client);
typedef void (*pwc_paired_clients_fn)(void *ctx, const pwc_paired_client *items, size_t len);
typedef void (*pwc_grants_fn)(void *ctx, const pwc_grant *items, size_t len);
typedef void (*pwc_delegated_principals_fn)(void *ctx, const pwc_delegated_principal *items, size_t len);

pwc_status pwc_provider_paired_clients(const pwc_provider *provider, void *ctx, pwc_paired_clients_fn fn);
/* Every grant, for the wallet's grant review interface (Core §6). */
pwc_status pwc_provider_grants(const pwc_provider *provider, void *ctx, pwc_grants_fn fn);
/* `revoked` is false when there is no such grant. */
pwc_status pwc_provider_revoke_grant(const pwc_provider *provider, const char *grant_id, bool *revoked);
/* Same effect as local.unpair or remote.unpair; unpairing a delegator also deletes its delegated principals. */
pwc_status pwc_provider_unpair_client(const pwc_provider *provider, const char *client_id);
/* The websites of a delegator, private ones included; none for a Client that is not a delegator. */
pwc_status pwc_provider_delegated_principals(const pwc_provider *provider, const char *client_id, void *ctx,
                                             pwc_delegated_principals_fn fn);
/* `revoked` is false when client_id is not a delegated principal. */
pwc_status pwc_provider_revoke_delegated(const pwc_provider *provider, const char *client_id, bool *revoked);

typedef int32_t pwc_event_kind;
enum {
    PWC_EVENT_WALLET_LOCKED = 0,
    PWC_EVENT_WALLET_UNLOCKED = 1,
    PWC_EVENT_WALLET_SYNC_CHANGED = 2,
    PWC_EVENT_BALANCE_CHANGED = 3,
    PWC_EVENT_TRANSACTION_CHANGED = 4
};

/* A wallet change. wallet_id is set for the wallet events, account_id for the others; txid and status for
 * PWC_EVENT_TRANSACTION_CHANGED. */
typedef struct pwc_backend_event {
    pwc_event_kind kind;
    const char *wallet_id;
    const char *account_id;
    const char *txid;
    pwc_transaction_status status;
} pwc_backend_event;

/* Queues the event and returns at once; may be called from any thread, also from a backend callback. */
pwc_status pwc_provider_notify(const pwc_provider *provider, const pwc_backend_event *event);

/* ---------------------------------------------------------------------------------------------------------- */
/* LOCAL transport */

typedef struct pwc_local_server pwc_local_server;

/* The endpoint directory of LOCAL §3.2 for the current user. fn is not called on Windows, whose endpoints are
 * pipes, nor when neither XDG_RUNTIME_DIR nor HOME is usable. */
pwc_status pwc_local_default_directory(void *ctx, pwc_string_fn fn);
/*
 * Serves the Provider on a LOCAL endpoint in the background. `dir` NULL: the platform's default endpoint,
 * <default directory>/<provider_id>.sock on macOS and Linux, \\.\pipe\pwc-<sid>-<provider_id> on Windows.
 * Otherwise <dir>/<provider_id>.sock, with `dir` created or checked; PWC_UNSUPPORTED on Windows.
 */
pwc_status pwc_local_server_start(const pwc_provider *provider, const char *dir, const char *provider_id,
                                  pwc_local_server **out);
/* The socket path, or the pipe name on Windows; valid until the server is closed. */
const char *pwc_local_server_path(const pwc_local_server *server);
/* Stops accepting connections; returns once the socket file is removed. Open connections keep running. */
void pwc_local_server_close(pwc_local_server *server);

/* ---------------------------------------------------------------------------------------------------------- */
/* REMOTE transport */

typedef struct pwc_remote_server pwc_remote_server;

/*
 * Serves the pairings in the Provider's state and lets it make new ones. `relays`: the relays the Provider
 * listens on for new pairings, 1 to 8 wss: URLs, or ws: URLs on a loopback host. Keep at most one per Provider.
 */
pwc_status pwc_remote_server_start(const pwc_provider *provider, const char *provider_id, pwc_strings relays,
                                   pwc_remote_server **out);
/*
 * Pairs with the Client of a pwc-remote: URI. The prompt handler receives a remote pairing prompt; this returns
 * once it is approved and the Client was told, with the paired Client given to fn. PWC_CLOSED when the server is
 * closed, also while the call waits.
 */
pwc_status pwc_remote_server_pair(pwc_remote_server *server, const char *uri, void *ctx, pwc_paired_client_fn fn);
/* Closes the relay connections and ends the calls of pair that wait. The pairings stay in the Provider's state.
 * May be called from any thread, more than once. */
void pwc_remote_server_close(pwc_remote_server *server);
/* Closes the server and frees the handle, once no call of pair uses it. */
void pwc_remote_server_free(pwc_remote_server *server);

/* ---------------------------------------------------------------------------------------------------------- */
/* Loopback relay (REMOTE §5.7) */

typedef struct pwc_loopback_relay pwc_loopback_relay;

/* Listens on 127.0.0.1:port; port 0 takes any free port. A taken port gives PWC_ENDPOINT_ERROR of kind
 * PWC_ENDPOINT_IO with an empty path. */
pwc_status pwc_loopback_relay_start(uint16_t port, pwc_loopback_relay **out);
/* ws://127.0.0.1:<port>; valid until the relay is closed. */
const char *pwc_loopback_relay_url(const pwc_loopback_relay *relay);
/* Stops the relay and frees the handle; returns once its connections are closed. */
void pwc_loopback_relay_close(pwc_loopback_relay *relay);

#ifdef __cplusplus
}
#endif

#endif
