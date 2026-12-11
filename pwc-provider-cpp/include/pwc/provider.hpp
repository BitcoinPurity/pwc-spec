// C++ interface of the Rust PWC Provider: Core v0.2.1 over the LOCAL and REMOTE transports v0.2.0.
//
// Every protocol behavior, value and limit is that of the Rust library pwc-provider, reached through the C
// interface of pwc_provider.h; this layer adds none. Strings are UTF-8. Transaction ids are lower-case hex strings
// in display order; scripts, transactions and PSBTs (BIP-174) are byte vectors.
#ifndef PWC_PROVIDER_HPP
#define PWC_PROVIDER_HPP

#include <chrono>
#include <cstdint>
#include <functional>
#include <memory>
#include <optional>
#include <set>
#include <stdexcept>
#include <string>
#include <variant>
#include <vector>

struct pwc_prompt;
struct pwc_provider;
struct pwc_memory;
struct pwc_local_server;
struct pwc_remote_server;
struct pwc_loopback_relay;

namespace pwc::provider {

// The default provider identifier (LOCAL §3.1, REMOTE §4.3).
inline constexpr char PROVIDER_ID[] = "pwc-provider";

using Bytes = std::vector<std::uint8_t>;
// Millisecond precision.
using Timestamp = std::chrono::time_point<std::chrono::system_clock, std::chrono::milliseconds>;

// ---------------------------------------------------------------------------------------------------------------
// Errors

// Core §10 error codes.
enum class ErrorCode {
    InvalidArgument,
    PayloadTooLarge,
    UnsupportedMethod,
    UnsupportedOperation,
    UnsupportedPsbtVersion,
    UnsupportedScript,
    Unauthenticated,
    PermissionRequired,
    PermissionRevoked,
    GrantNotFound,
    GrantConstraintViolated,
    UserRejected,
    WalletLocked,
    WalletNotFound,
    AccountNotFound,
    NetworkMismatch,
    NetworkUnavailable,
    SyncIncomplete,
    StateUnavailable,
    SignerUnavailable,
    InsufficientFunds,
    PolicyViolation,
    PsbtValidationFailed,
    PsbtConflict,
    TransactionRejected,
    TransactionNotFound,
    ReservationNotFound,
    OperationNotFound,
    OperationNotCancelable,
    OperationExpired,
    OperationCanceled,
    IdempotencyConflict,
    CursorExpired,
    RateLimited,
    ProviderUnavailable,
    InternalError,
};

// The wire name, for example "INVALID_ARGUMENT".
std::string to_string(ErrorCode code);

// Core §10 PwcError: thrown by the in-memory backend, and by host backends to fail a request.
class PwcError : public std::runtime_error {
public:
    // details: JSON text.
    PwcError(ErrorCode code, const std::string& message, std::optional<std::string> details = std::nullopt,
             std::optional<bool> retryable = std::nullopt);
    ErrorCode code() const noexcept { return code_; }
    const std::optional<std::string>& details() const noexcept { return details_; }
    std::optional<bool> retryable() const noexcept { return retryable_; }

private:
    ErrorCode code_;
    std::optional<std::string> details_;
    std::optional<bool> retryable_;
};

// A snapshot that cannot be restored.
class StateError : public std::runtime_error {
public:
    enum class Kind { Corrupt, UnsupportedVersion };
    StateError(Kind kind, const std::string& message) : std::runtime_error(message), kind_(kind) {}
    Kind kind() const noexcept { return kind_; }

private:
    Kind kind_;
};

// A LOCAL endpoint, or the port of a loopback relay, that cannot be used.
class EndpointError : public std::runtime_error {
public:
    // NameTaken: Windows, the pipe name exists and is not served by another instance under this user.
    enum class Kind { UnsafeDirectory, PathTooLong, AlreadyRunning, NameTaken, Io };
    EndpointError(Kind kind, const std::string& message, std::string path)
        : std::runtime_error(message), kind_(kind), path_(std::move(path)) {}
    Kind kind() const noexcept { return kind_; }
    // The path or pipe name; empty for a loopback relay.
    const std::string& path() const noexcept { return path_; }

private:
    Kind kind_;
    std::string path_;
};

class RemoteError : public std::runtime_error {
public:
    // Closed: the server was closed, also while the call waited.
    enum class Kind { InvalidRelay, InvalidUri, Refused, Expired, RelayUnavailable, DelegationDisabled, Closed };
    RemoteError(Kind kind, const std::string& message) : std::runtime_error(message), kind_(kind) {}
    Kind kind() const noexcept { return kind_; }

private:
    Kind kind_;
};

// Invalid values given to the library throw std::invalid_argument; a second answer to a prompt throws
// std::logic_error; a failure of the library itself (a Rust panic) throws std::runtime_error.

// ---------------------------------------------------------------------------------------------------------------
// Configuration

// At most `max` events per `window`.
struct RateLimit {
    std::uint32_t max = 0;
    std::chrono::milliseconds window{0};
};

// Capabilities.limits (Core §4.1); high_fee_rate is in sat/kvB.
struct Limits {
    std::uint64_t max_page_size = 0;
    std::uint64_t max_psbt_bytes = 0;
    std::uint64_t max_combine_psbts = 0;
    std::uint64_t max_raw_transaction_bytes = 0;
    std::uint64_t max_message_bytes = 0;
    std::uint64_t max_concurrent_operations = 0;
    std::uint64_t operation_retention_seconds = 0;
    std::uint64_t high_fee_rate = 0;

    // The defaults of the Rust library.
    static Limits defaults();
};

// Timeouts and limits of a Provider. `delegation` lets REMOTE Clients pair as delegators, which act on behalf of
// websites (REMOTE §4.6).
struct Config {
    std::string provider_name;
    std::string provider_version;
    Limits limits;
    std::chrono::milliseconds hello_timeout{0};
    std::chrono::milliseconds auth_timeout{0};
    std::chrono::milliseconds pairing_timeout{0};
    std::chrono::milliseconds approval_timeout{0};
    std::chrono::milliseconds reservation_ttl{0};
    RateLimit pairing_limit;
    RateLimit auth_failure_limit;
    std::chrono::milliseconds auth_failure_delay{0};
    RateLimit prompt_limit;
    // At least 1.
    std::uint32_t event_buffer = 0;
    bool delegation = false;

    // The defaults of the Rust library.
    static Config defaults();
};

// ---------------------------------------------------------------------------------------------------------------
// Backend values

enum class WalletKind { Software, Hardware, Multisig, WatchOnly, Other };
enum class WalletState { Ready, Locked, Syncing, Unavailable };
enum class ScriptType { P2wpkh, P2pkh };
enum class MessageFormat { Bip322Simple, Bip322Full, Legacy };
enum class SyncState { Synced, Syncing, Offline, Unknown };
enum class AddressRole { Receive, Change, Unknown };
enum class AddressState { Unused, Used, Unknown };
enum class UtxoRestriction { Frozen, Locked, Immature, Unconfirmed, Unknown };
enum class TransactionStatus { Unconfirmed, Confirmed, Conflicted, Replaced, Dropped, Unknown };

struct OutPoint {
    std::string txid;
    std::uint32_t vout = 0;

    friend bool operator==(const OutPoint& a, const OutPoint& b) { return a.txid == b.txid && a.vout == b.vout; }
    friend bool operator<(const OutPoint& a, const OutPoint& b) {
        return a.txid < b.txid || (a.txid == b.txid && a.vout < b.vout);
    }
};

struct TxOut {
    std::uint64_t value_sats = 0;
    Bytes script_pub_key;
};

// A wallet with all of its accounts, before any grant filtering.
struct WalletInfo {
    std::string wallet_id;
    std::string display_name;
    std::string network;
    WalletKind kind = WalletKind::Software;
    WalletState state = WalletState::Ready;
    std::vector<std::string> account_ids;
};

struct AccountInfo {
    std::string account_id;
    std::string wallet_id;
    std::string display_name;
    std::string network;
    bool can_sign = false;
    ScriptType script_type = ScriptType::P2wpkh;
    // Account-scoped Core methods usable with this account (Core §4.2); unknown names are dropped.
    std::vector<std::string> methods;
};

struct BalanceComponents {
    std::uint64_t confirmed_sats = 0;
    std::uint64_t pending_self_sats = 0;
    std::uint64_t pending_external_sats = 0;
    std::uint64_t pending_outgoing_sats = 0;
    std::int64_t unconfirmed_delta_sats = 0;
    std::uint64_t spendable_sats = 0;
    std::uint64_t locked_sats = 0;
    std::uint64_t immature_sats = 0;
};

struct SyncStatus {
    SyncState state = SyncState::Unknown;
    std::optional<std::uint32_t> tip_height;
};

// Core §4.3 Balance.
struct Balance {
    std::string account_id;
    std::string network;
    BalanceComponents components;
    Timestamp updated_at;
    SyncStatus sync;
};

// Core §4.4 AddressRecord.
struct AddressRecord {
    std::string account_id;
    std::string network;
    std::string address;
    AddressRole role = AddressRole::Unknown;
    AddressState state = AddressState::Unknown;
    std::optional<std::string> label;
};

// Core §4.5 Utxo.
struct Utxo {
    std::string txid;
    std::uint32_t vout = 0;
    std::string account_id;
    std::string network;
    std::uint64_t value_sats = 0;
    std::uint32_t confirmations = 0;
    std::optional<std::uint32_t> block_height;
    std::string address;
    Bytes script_pub_key;
    bool spendable = false;
    std::vector<UtxoRestriction> restrictions;
    bool is_change = false;
};

// Core §4.6 TransactionRecord.
struct TransactionRecord {
    std::string account_id;
    std::string network;
    std::string txid;
    TransactionStatus status = TransactionStatus::Unknown;
    std::uint32_t confirmations = 0;
    std::optional<std::uint32_t> block_height;
    std::optional<Timestamp> first_seen_at;
    std::optional<Timestamp> confirmed_at;
    std::int64_t net_change_sats = 0;
    std::optional<std::uint64_t> fee_sats;
    std::optional<std::string> replaced_by_txid;
};

// A payment request for psbt.create, with addresses already checked against the account's network; fee_rate in
// sat/kvB.
struct CreateRequest {
    std::vector<TxOut> outputs;
    std::uint64_t fee_rate = 0;
    std::optional<std::vector<OutPoint>> selected;
    bool replaceable = false;
};

struct CreatedPsbt {
    Bytes psbt;
    std::uint64_t fee = 0;
    std::uint64_t vsize = 0;
    std::vector<std::uint32_t> change_output_indexes;
    std::vector<OutPoint> inputs;
};

// The signed PSBT, which replaces the given one, and the indexes of the inputs that gained a signature.
struct SignedPsbt {
    Bytes psbt;
    std::vector<std::uint32_t> signed_inputs;
};

// Wallet changes the host reports with Provider::notify (Core §8.6).
struct WalletLocked {
    std::string wallet_id;
};
struct WalletUnlocked {
    std::string wallet_id;
};
struct WalletSyncChanged {
    std::string wallet_id;
};
struct BalanceChanged {
    std::string account_id;
};
struct TransactionChanged {
    std::string account_id;
    std::string txid;
    TransactionStatus status = TransactionStatus::Unknown;
};
using BackendEvent = std::variant<WalletLocked, WalletUnlocked, WalletSyncChanged, BalanceChanged, TransactionChanged>;

// ---------------------------------------------------------------------------------------------------------------
// Wallet backend

// The wallet behind the Provider: inventory, chain data, keys and broadcast; the methods of the Rust
// WalletBackend trait. They are called from the Provider's threads, never concurrently with each other, and only
// for existing accounts of readable wallets where they take an account. A method may call Provider::notify.
//
// A PwcError thrown by a method becomes the request's error. Any other exception is printed on the standard error
// stream and gives INTERNAL_ERROR, except from wallets, wallet, account, addresses, owns_script, is_unspent,
// fee_estimate and owned_output, which cannot fail in the Rust trait: they then return nothing (an empty list, an
// empty optional or false).
class WalletBackend {
public:
    virtual ~WalletBackend() = default;

    virtual std::vector<WalletInfo> wallets() = 0;
    // By default, looked up in wallets().
    virtual std::optional<WalletInfo> wallet(const std::string& wallet_id);
    virtual std::optional<AccountInfo> account(const std::string& account_id) = 0;
    // `reserved` outpoints are reported as locked (Core §8.3).
    virtual Balance balance(const std::string& account_id, const std::set<OutPoint>& reserved) = 0;
    // The current receive address; repeated calls may return the same one.
    virtual AddressRecord receive_address(const std::string& account_id) = 0;
    virtual AddressRecord create_address(const std::string& account_id, const std::optional<std::string>& label) = 0;
    virtual std::vector<AddressRecord> addresses(const std::string& account_id) = 0;
    virtual std::vector<Utxo> utxos(const std::string& account_id, const std::set<OutPoint>& reserved) = 0;
    // Newest first.
    virtual std::vector<TransactionRecord> transactions(const std::string& account_id) = 0;
    virtual bool owns_script(const std::string& account_id, const Bytes& script_pub_key) = 0;
    // Whether the outpoint is an effective unspent output of the account.
    virtual bool is_unspent(const std::string& account_id, const OutPoint& outpoint) = 0;
    // The wallet's fee estimate in sat/kvB, empty if it cannot compute one now.
    virtual std::optional<std::uint64_t> fee_estimate(const std::string& network, std::uint64_t target_blocks) = 0;
    // Selects coins and builds an unsigned PSBT; `excluded` outpoints are not selected.
    virtual CreatedPsbt create_psbt(const std::string& account_id, const CreateRequest& request,
                                    const std::set<OutPoint>& excluded) = 0;
    // The account's output at `outpoint` on the account's network, if the account owns it.
    virtual std::optional<TxOut> owned_output(const std::string& account_id, const OutPoint& outpoint) = 0;
    // Adds the account's SIGHASH_ALL signatures to the given inputs, whose witness_utxo is set.
    virtual SignedPsbt sign_psbt(const std::string& account_id, const Bytes& psbt,
                                 const std::vector<std::uint32_t>& inputs) = 0;
    // Signs the exact UTF-8 bytes of `message` with the account key of `script_pub_key`.
    virtual Bytes sign_message(const std::string& account_id, const Bytes& script_pub_key, const std::string& message,
                               MessageFormat format) = 0;
    // Submits a transaction in consensus serialization and returns its txid; TRANSACTION_REJECTED or
    // NETWORK_UNAVAILABLE on failure.
    virtual std::string broadcast(const std::string& network, const Bytes& transaction) = 0;
};

// The in-memory wallet of the Rust library: simulated wallets and one simulated chain per network. Given to
// Provider::create it is used without callbacks. An unknown identifier given to a simulation control throws
// std::runtime_error and leaves the backend unusable.
class MemoryBackend final : public WalletBackend {
public:
    // Per network: a software wallet with a P2WPKH and a P2PKH account and a watch-only wallet with one P2WPKH
    // account, each funded with confirmed coins; tips at height 1000.
    static std::shared_ptr<MemoryBackend> demo();

    ~MemoryBackend() override;
    MemoryBackend(const MemoryBackend&) = delete;
    MemoryBackend& operator=(const MemoryBackend&) = delete;

    // Return the identifier given.
    std::string add_wallet(const std::string& wallet_id, const std::string& name, const std::string& network,
                           WalletKind kind);
    std::string add_account(const std::string& wallet_id, const std::string& account_id, const std::string& name,
                            ScriptType script_type, bool can_sign);
    void set_wallet_state(const std::string& wallet_id, WalletState state);
    // A payment of `value` satoshis to the account from a third party; 0 confirmations: pending. Returns its txid.
    std::string receive(const std::string& account_id, std::uint64_t value, std::uint32_t confirmations);
    // A coinbase output to the account.
    std::string receive_coinbase(const std::string& account_id, std::uint64_t value, std::uint32_t confirmations);
    // A pending payment to the account that double-spends the input of the pending payment `txid`.
    std::string receive_conflicting(const std::string& account_id, const std::string& txid, std::uint64_t value);
    // The wallet accepts `by` as replacement of the pending transaction `txid`.
    void replace(const std::string& network, const std::string& txid, const std::string& by);
    void drop_pending(const std::string& network, const std::string& txid);
    // Mines `blocks` blocks; the first confirms every active pending transaction.
    void mine(const std::string& network, std::uint32_t blocks);
    // Removes the last `depth` blocks; their transactions return to pending.
    void reorg(const std::string& network, std::uint32_t depth);
    void set_offline(const std::string& network, bool offline);
    // The wallet's fee estimate in sat/kvB; empty when it has none.
    void set_fee_estimate(const std::string& network, std::optional<std::uint64_t> sat_per_kvb);
    // The User spends an output of the account from the wallet itself, paying `value` to a third party.
    std::string spend_by_user(const std::string& account_id, const OutPoint& outpoint, std::uint64_t value);
    std::uint32_t tip(const std::string& network);

    std::vector<WalletInfo> wallets() override;
    std::optional<AccountInfo> account(const std::string& account_id) override;
    Balance balance(const std::string& account_id, const std::set<OutPoint>& reserved) override;
    AddressRecord receive_address(const std::string& account_id) override;
    AddressRecord create_address(const std::string& account_id, const std::optional<std::string>& label) override;
    std::vector<AddressRecord> addresses(const std::string& account_id) override;
    std::vector<Utxo> utxos(const std::string& account_id, const std::set<OutPoint>& reserved) override;
    std::vector<TransactionRecord> transactions(const std::string& account_id) override;
    bool owns_script(const std::string& account_id, const Bytes& script_pub_key) override;
    bool is_unspent(const std::string& account_id, const OutPoint& outpoint) override;
    std::optional<std::uint64_t> fee_estimate(const std::string& network, std::uint64_t target_blocks) override;
    CreatedPsbt create_psbt(const std::string& account_id, const CreateRequest& request,
                            const std::set<OutPoint>& excluded) override;
    std::optional<TxOut> owned_output(const std::string& account_id, const OutPoint& outpoint) override;
    SignedPsbt sign_psbt(const std::string& account_id, const Bytes& psbt,
                         const std::vector<std::uint32_t>& inputs) override;
    Bytes sign_message(const std::string& account_id, const Bytes& script_pub_key, const std::string& message,
                       MessageFormat format) override;
    std::string broadcast(const std::string& network, const Bytes& transaction) override;

private:
    explicit MemoryBackend(pwc_memory* handle) : handle_(handle) {}
    friend class Provider;
    pwc_memory* handle_;
};

// ---------------------------------------------------------------------------------------------------------------
// Prompts

// Operating-system information about a connected process (LOCAL §3.4).
struct PeerInfo {
    std::optional<std::int32_t> pid;
    std::optional<std::string> executable;
};

// The Client of a REMOTE pairing: its transport key, 64 lower-case hex characters, and its relays.
struct RemotePeer {
    std::string client_key;
    std::vector<std::string> relays;
};

// A website on whose behalf a delegator asks (REMOTE §6.2); the wallet cannot check the origin.
struct Delegation {
    std::string origin;
    bool is_private = false;
    std::string via_client_id;
    std::string via_name;
};

struct GrantConstraints {
    std::optional<std::uint64_t> max_amount_sats_per_request;
    std::optional<Timestamp> valid_until;
};

// The requesting Client as recorded at pairing; its name is a claim. For a delegated principal, claimed_name is
// its origin and remote is the delegator's.
struct Requester {
    std::string client_id;
    std::string claimed_name;
    PeerInfo peer;
    std::optional<RemotePeer> remote;
    std::optional<Delegation> delegation;
};

// LOCAL §5.3.
struct PairingRequest {
    std::string claimed_name;
    std::optional<std::string> claimed_description;
    std::string pairing_code;
    PeerInfo peer;
};

// REMOTE §4.2.
struct RemotePairingRequest {
    std::string claimed_name;
    std::vector<std::string> relays;
    // The short authentication string of REMOTE §4.4, 6 decimal digits.
    std::string sas;
    std::string client_key;
    // The Client asks to act on behalf of websites (REMOTE §4.6).
    bool delegator = false;
};

// Core §8.1. Unknown wallet and account identifiers have been removed.
struct PermissionRequest {
    Requester requester;
    std::vector<std::string> scopes;
    std::optional<std::string> network;
    std::vector<std::string> wallet_ids;
    std::vector<std::string> account_ids;
    std::optional<Timestamp> expires_at;
    std::optional<GrantConstraints> constraints;
};

// The User's decision on a permission request. The Provider narrows it to the request (Core §8.1).
struct GrantChoice {
    std::string network;
    std::vector<std::string> scopes;
    std::vector<std::string> wallet_ids;
    std::vector<std::string> account_ids;
    std::optional<Timestamp> expires_at;
    std::optional<GrantConstraints> constraints;
};

// One output of a transaction to sign, derived from the PSBT itself (Core §9.2).
struct OutputSummary {
    std::optional<std::string> address;
    // Hex.
    std::string script_pub_key;
    std::uint64_t amount_sats = 0;
    bool to_this_account = false;
};

// Every field is computed from the PSBT and the wallet, not from the Client.
struct PsbtSignRequest {
    Requester requester;
    std::string account_id;
    std::string network;
    std::vector<std::uint32_t> inputs_to_sign;
    std::uint64_t input_count = 0;
    std::vector<OutputSummary> outputs;
    std::uint64_t fee_sats = 0;
    std::uint64_t fee_rate_sat_per_kvb = 0;
    // The exact PSBT the approval binds to.
    Bytes psbt;
};

struct MessageSignRequest {
    Requester requester;
    std::string account_id;
    std::string network;
    std::string address;
    std::string message;
    MessageFormat format = MessageFormat::Bip322Simple;
};

// A request for a User decision. A prompt that is never answered is refused when its last shared_ptr is
// destroyed. An answer to a withdrawn prompt has no effect; a second answer throws std::logic_error. A prompt may
// be answered from any thread.
class Prompt {
public:
    enum class Kind { Pairing, RemotePairing, Permission, SignPsbt, SignMessage };

    virtual ~Prompt();
    Prompt(const Prompt&) = delete;
    Prompt& operator=(const Prompt&) = delete;

    Kind kind() const noexcept { return kind_; }
    // Whether the Provider withdrew the prompt: its connection closed, it expired or was canceled.
    bool is_withdrawn() const;
    void reject();
    // The text the Rust library shows for this prompt.
    const std::string& text() const noexcept { return text_; }

protected:
    Prompt(pwc_prompt* handle, Kind kind, std::string text);
    void answer(bool approve);
    void answer(const GrantChoice& choice);

private:
    pwc_prompt* handle_;
    Kind kind_;
    std::string text_;
};

class PairingPrompt final : public Prompt {
public:
    PairingPrompt(pwc_prompt* handle, std::string text, PairingRequest request)
        : Prompt(handle, Kind::Pairing, std::move(text)), request_(std::move(request)) {}
    const PairingRequest& request() const noexcept { return request_; }
    void approve() { answer(true); }

private:
    PairingRequest request_;
};

class RemotePairingPrompt final : public Prompt {
public:
    RemotePairingPrompt(pwc_prompt* handle, std::string text, RemotePairingRequest request)
        : Prompt(handle, Kind::RemotePairing, std::move(text)), request_(std::move(request)) {}
    const RemotePairingRequest& request() const noexcept { return request_; }
    void approve() { answer(true); }

private:
    RemotePairingRequest request_;
};

class PermissionPrompt final : public Prompt {
public:
    PermissionPrompt(pwc_prompt* handle, std::string text, PermissionRequest request)
        : Prompt(handle, Kind::Permission, std::move(text)), request_(std::move(request)) {}
    const PermissionRequest& request() const noexcept { return request_; }
    // Throws std::invalid_argument for a choice the library refuses, for example an invalid network.
    void grant(const GrantChoice& choice) { answer(choice); }

private:
    PermissionRequest request_;
};

class PsbtSignPrompt final : public Prompt {
public:
    PsbtSignPrompt(pwc_prompt* handle, std::string text, PsbtSignRequest request)
        : Prompt(handle, Kind::SignPsbt, std::move(text)), request_(std::move(request)) {}
    const PsbtSignRequest& request() const noexcept { return request_; }
    void approve() { answer(true); }

private:
    PsbtSignRequest request_;
};

class MessageSignPrompt final : public Prompt {
public:
    MessageSignPrompt(pwc_prompt* handle, std::string text, MessageSignRequest request)
        : Prompt(handle, Kind::SignMessage, std::move(text)), request_(std::move(request)) {}
    const MessageSignRequest& request() const noexcept { return request_; }
    void approve() { answer(true); }

private:
    MessageSignRequest request_;
};

// Called on one thread of the library, one prompt at a time and in order. A handler that throws refuses its
// prompt, and the exception is printed on the standard error stream.
using PromptHandler = std::function<void(std::shared_ptr<Prompt>)>;

// ---------------------------------------------------------------------------------------------------------------
// Provider

// A paired Client as shown in the Provider's list of paired Clients (LOCAL §5.7). A REMOTE pairing has `remote`
// and an empty `peer`.
struct PairedClient {
    std::string client_id;
    std::string claimed_name;
    std::optional<std::string> claimed_description;
    Timestamp paired_at;
    // For a REMOTE pairing: the time of its last accepted request.
    Timestamp last_connected_at;
    PeerInfo peer;
    std::optional<RemotePeer> remote;
    bool is_delegator = false;
};

enum class GrantStatus { Active, Revoked, Expired };

struct Grant {
    std::string grant_id;
    std::string client_id;
    std::string network;
    std::vector<std::string> scopes;
    std::vector<std::string> wallet_ids;
    std::vector<std::string> account_ids;
    Timestamp created_at;
    std::optional<Timestamp> expires_at;
    GrantStatus status = GrantStatus::Active;
    std::optional<GrantConstraints> constraints;
};

// A website a delegator acts for (REMOTE §6.2).
struct DelegatedPrincipal {
    std::string client_id;
    std::string origin;
    bool is_private = false;
};

// A PWC Provider: Core v0.2.1 semantics, state and approval flow, implemented by the Rust library. Serve it with
// LocalServer, RemoteServer or both. Its member functions may be called from any thread.
class Provider {
public:
    // A MemoryBackend is used without callbacks. Throws std::invalid_argument for an invalid config.
    static Provider create(std::shared_ptr<WalletBackend> backend, Config config, PromptHandler prompts);
    // Restores a Provider from a snapshot made by save_state. Operations that were waiting for the User fail with a
    // retryable INTERNAL_ERROR. Throws StateError for a snapshot it refuses.
    static Provider with_state(std::shared_ptr<WalletBackend> backend, Config config, PromptHandler prompts,
                               const Bytes& snapshot);

    Provider(Provider&& other) noexcept;
    Provider& operator=(Provider&& other) noexcept;
    Provider(const Provider&) = delete;
    Provider& operator=(const Provider&) = delete;
    // Releases this handle. Servers and their open connections keep the Provider running until they end.
    ~Provider();

    // The paired Clients and their secrets, grants, Operations, idempotency records and reservations. It contains
    // secrets: store it at least as safely as the wallet files (LOCAL §7).
    Bytes save_state() const;
    const Config& config() const noexcept { return config_; }
    std::vector<PairedClient> paired_clients() const;
    // Every grant, for the wallet's grant review interface (Core §6).
    std::vector<Grant> grants() const;
    // Revokes a grant from the wallet's own interface; false if there is no such grant.
    bool revoke_grant(const std::string& grant_id) const;
    // Same effect as local.unpair (LOCAL §5.7) or remote.unpair (REMOTE §6); unpairing a delegator also deletes
    // its delegated principals.
    void unpair_client(const std::string& client_id) const;
    // The websites of a delegator, private ones included; empty for a Client that is not a delegator.
    std::vector<DelegatedPrincipal> delegated_principals(const std::string& client_id) const;
    // Deletes a delegated principal and its grants, and ends its sessions; false if client_id is not one.
    bool revoke_delegated(const std::string& client_id) const;
    // Reports a wallet change; authorized Clients receive the corresponding event. Queued: returns at once, and may
    // be called from any thread, also from inside a WalletBackend method.
    void notify(const BackendEvent& event) const;

private:
    Provider(pwc_provider* handle, Config config) : handle_(handle), config_(std::move(config)) {}
    static Provider open(std::shared_ptr<WalletBackend> backend, Config config, PromptHandler prompts,
                         const Bytes* snapshot);
    friend class LocalServer;
    friend class RemoteServer;
    pwc_provider* handle_;
    Config config_;
};

// Serves a Provider on a LOCAL endpoint (PWC-TRANSPORT-LOCAL-001) in the background. Stops accepting connections
// when closed or destroyed; open connections keep running.
class LocalServer {
public:
    // The endpoint directory of LOCAL §3.2 for the current user; empty on Windows, whose endpoints are pipes.
    static std::optional<std::string> default_directory();
    // Serves on the platform's default endpoint: <default_directory>/<provider_id>.sock on macOS and Linux,
    // \\.\pipe\pwc-<sid>-<provider_id> on Windows (LOCAL §3).
    static LocalServer start(const Provider& provider, const std::string& provider_id = PROVIDER_ID);
#ifndef _WIN32
    // Creates or checks `dir` and serves on <dir>/<provider_id>.sock.
    static LocalServer start_in(const Provider& provider, const std::string& dir,
                                const std::string& provider_id = PROVIDER_ID);
#endif

    LocalServer(LocalServer&& other) noexcept;
    LocalServer& operator=(LocalServer&& other) noexcept;
    LocalServer(const LocalServer&) = delete;
    LocalServer& operator=(const LocalServer&) = delete;
    ~LocalServer();

    // The socket path, or the pipe name on Windows.
    const std::string& path() const noexcept { return path_; }
    // Returns once the socket file is removed. Further calls do nothing.
    void close();

private:
    explicit LocalServer(pwc_local_server* handle);
    static LocalServer open(const Provider& provider, const char* dir, const std::string& provider_id);
    pwc_local_server* handle_;
    std::string path_;
};

// Serves a Provider to Clients on other devices through Nostr relays (PWC-TRANSPORT-REMOTE-001) in the
// background. Keep at most one per Provider.
class RemoteServer {
public:
    // Serves the pairings in the Provider's state and lets it make new ones. `relays` are the relays the Provider
    // listens on for new pairings, at most 8: wss: URLs, or ws: URLs on a loopback host such as that of a
    // LoopbackRelay. An existing pairing keeps the relays it was made with. Throws RemoteError.
    static RemoteServer start(const Provider& provider, const std::vector<std::string>& relays,
                              const std::string& provider_id = PROVIDER_ID);

    RemoteServer(RemoteServer&& other) noexcept;
    RemoteServer& operator=(RemoteServer&& other) noexcept;
    RemoteServer(const RemoteServer&) = delete;
    RemoteServer& operator=(const RemoteServer&) = delete;
    ~RemoteServer();

    // Pairs with the Client whose pwc-remote: URI the User scanned or opened. The prompt handler receives a
    // RemotePairingPrompt; this returns once it is approved and the Client was told, and throws RemoteError when
    // the pairing is refused, expires or cannot be delivered, or the server is closed, also while it waits.
    PairedClient pair(const std::string& uri);
    // Closes the relay connections and ends the calls of pair that wait; the pairings stay in the Provider's state.
    // May be called from any thread, also while pair waits, and more than once.
    void close();

private:
    explicit RemoteServer(pwc_remote_server* handle) : handle_(handle) {}
    pwc_remote_server* handle_;
};

// A relay on 127.0.0.1 for REMOTE Clients on this computer, such as a browser extension (REMOTE §5.7).
class LoopbackRelay {
public:
    // The default port of loopback relays (PWC-REGISTRY-001).
    static constexpr std::uint16_t DEFAULT_PORT = 27180;

    // Port 0 takes any free port. A taken port throws EndpointError of kind Io with an empty path.
    static LoopbackRelay start(std::uint16_t port);

    LoopbackRelay(LoopbackRelay&& other) noexcept;
    LoopbackRelay& operator=(LoopbackRelay&& other) noexcept;
    LoopbackRelay(const LoopbackRelay&) = delete;
    LoopbackRelay& operator=(const LoopbackRelay&) = delete;
    ~LoopbackRelay();

    // ws://127.0.0.1:<port>
    const std::string& url() const noexcept { return url_; }
    // Returns once the relay's connections are closed. Further calls do nothing.
    void close();

private:
    explicit LoopbackRelay(pwc_loopback_relay* handle);
    pwc_loopback_relay* handle_;
    std::string url_;
};

}  // namespace pwc::provider

#endif
